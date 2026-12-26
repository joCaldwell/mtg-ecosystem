//! Hidden-zone inspection and unshown manifest-prefix checking (CR 701.20, 701.40).
use super::*;

/// A fixed positive number of cards.
fn fixed_count(count: &Amount) -> Option<u32> {
    count.as_fixed()?.to_u32().filter(|count| *count > 0)
}

impl Walk<'_, '_> {
    pub(super) fn inspect(
        &mut self,
        var: u32,
        viewer: &PlayerExpr,
        source: &InspectSource,
        visibility: InspectVisibility,
        body: &Node,
    ) -> Result<(), KirError> {
        // CR 701.23i: several players search their own zones at once.
        if let InspectSource::Search { of, .. } = source
            && of.is_group()
            && viewer == of
        {
            self.control_player(viewer, false)?;
        } else {
            self.single_player(viewer)?;
            if visibility == InspectVisibility::Unshown {
                return self.manifest_prefix(var, viewer, source, body);
            }
            // CR 701.20e: a look shows cards to one player, who stays the one
            // viewer while the body is performed.
            self.inspected_player(viewer)?;
        }
        let until = match source {
            InspectSource::Outside { owner } => {
                if owner != viewer
                    || !owner.is_you()
                    || visibility != InspectVisibility::Private
                    || !outside_import(var, owner, body)
                {
                    return unaudited("outside inspection");
                }
                None
            }
            InspectSource::LibraryTop {
                player,
                count,
                until,
            } => {
                // CR 608.2e: opponents reveal "until" as one action, or you
                // look at the top of each library; the cards all move at once.
                let looked =
                    *player == PlayerExpr::EachPlayer && visibility == InspectVisibility::Private;
                let group = player.is_opponents_of_you() || looked;
                if group {
                    let admitted = if looked {
                        until.is_none()
                            && fixed_count(count).is_some()
                            && library::moves_every_revealed_card(
                                var,
                                body,
                                &Destination::Exile {
                                    counters: vec![],
                                    face_down: true,
                                },
                            )
                    } else {
                        visibility == InspectVisibility::Public
                            && until.is_some()
                            && library::moves_every_revealed_card(
                                var,
                                body,
                                &Destination::OwnerGraveyard,
                            )
                    };
                    // A scan reads an inspection before its body is folded.
                    if !admitted && !self.scan {
                        return unaudited("inspected library group");
                    }
                    self.player(player)?;
                } else {
                    self.inspected_player(player)?;
                }
                self.shows_cards(count)?;
                // CR 701.20a: only a reveal runs "until" a match.
                if until.is_some() && visibility != InspectVisibility::Public {
                    return unaudited("private inspection until");
                }
                until.as_ref()
            }
            InspectSource::Hand { player } => {
                self.inspected_player(player)?;
                None
            }
            // CR 701.20a: revealing cards an enclosing inspection already
            // bound, or picked in a hand.
            InspectSource::Objects { set } => {
                if visibility != InspectVisibility::Public {
                    return unaudited("inspected objects");
                }
                match set {
                    // CR 121.6c, 400.7j: only the actual draws that remain
                    // in this player's hand. No test of hidden characteristics.
                    SetExpr::Past {
                        of: Past::Step { id },
                        reached: Some(ZoneExpr::Hand { of }),
                        filter,
                    } if of.is_you() && of == viewer && filter.is_empty() => {
                        self.expect(
                            &Ref::kept(*id, StepRole::Objects),
                            &[RefKind::Pool],
                            "drawn cards",
                        )?;
                        if !self.scan
                            && self.producer(*id).and_then(StepProducer::verb)
                                != Some(EvaluatedVerb::Draw)
                        {
                            return unaudited("reveal without a draw");
                        }
                    }
                    set if set.shown_cards().is_some() => self.control_set(set)?,
                    SetExpr::Pool {
                        pool: Ref::BoundVar { id },
                    } if self.scan || self.card_pool(*id).is_some_and(|pool| pool.hand) => {
                        self.set(set)?;
                    }
                    _ => return unaudited("inspected objects"),
                }
                None
            }
            InspectSource::Search { of, zones } => {
                if of != viewer {
                    self.inspected_player(of)?;
                }
                if visibility != InspectVisibility::Private
                    || zones.is_empty()
                    || zones.iter().collect::<BTreeSet<_>>().len() != zones.len()
                {
                    return unaudited("searched zones");
                }
                None
            }
        };
        self.bind(var, RefKind::Inspected)?;
        let one = matches!(source, InspectSource::LibraryTop { player, count, .. }
            if !player.is_group() && count.as_fixed() == Some(&Quantity::from(1)));
        let single = one && until.is_none()
            || matches!(source, InspectSource::Objects {
                set: SetExpr::Past { of: Past::Shown { var }, .. } | SetExpr::Pool { pool: Ref::BoundVar { id: var } },
            } if self.single_vars.contains(var));
        self.pick(var, single, visibility == InspectVisibility::Public);
        // CR 701.20a: the found cards are revealed library cards;
        // their filter reads no hidden or private state.
        if let Some(until) = until {
            let found = (self.pred(&until.filter))
                .and_then(|()| match self.scan {
                    true => Ok(()),
                    false => self.reads_cards(&until.filter),
                })
                .and_then(|()| self.bind(until.found, RefKind::Inspected));
            self.pick(until.found, one, true);
            if let Err(error) = found {
                self.bound.pop();
                return Err(error);
            }
        }
        let outer = self.inspected_zones.len();
        let zone = match source {
            InspectSource::Outside { owner } => Some((owner.clone(), false)),
            InspectSource::LibraryTop { player, .. } => Some((player.clone(), false)),
            InspectSource::Hand { player } => Some((player.clone(), true)),
            InspectSource::Search { of, zones } => {
                Some((of.clone(), zones[..] == [SearchZone::Hand]))
            }
            InspectSource::Objects { set } => match set.whole() {
                SetExpr::Past {
                    of: Past::Step { .. },
                    reached: Some(ZoneExpr::Hand { of }),
                    ..
                } => Some((of.clone(), true)),
                SetExpr::Past {
                    of: Past::Shown { var },
                    ..
                } => self
                    .inspected_zone(*var)
                    .map(|zone| (zone.player.clone(), zone.hand)),
                SetExpr::Pool {
                    pool: Ref::BoundVar { id },
                } => (self.card_pool(*id))
                    .and_then(|pool| pool.owner.clone())
                    .map(|owner| (owner, true)),
                _ => None,
            },
        };
        let searched = matches!(source, InspectSource::Search { .. });
        if let Some((player, hand)) = zone.filter(|(player, _)| searched || !player.is_group()) {
            for var in std::iter::once(var).chain(until.map(|until| until.found)) {
                self.inspected_zones.push(InspectedZone {
                    var,
                    player: player.clone(),
                    hand,
                    searched,
                    outside: matches!(source, InspectSource::Outside { .. }),
                    viewer: (visibility == InspectVisibility::Private).then(|| viewer.clone()),
                });
            }
        }
        let looked = visibility == InspectVisibility::Private
            && viewer.is_you()
            && matches!(
                source,
                InspectSource::LibraryTop { .. } | InspectSource::Search { .. }
            );
        if looked {
            self.looked.push(var);
        }
        // CR 608.2c: a look or a reveal performs its body once.
        let result = self.nested_with(body, true, false);
        if looked {
            self.looked.pop();
        }
        self.inspected_zones.truncate(outer);
        if until.is_some() {
            self.bound.pop();
        }
        self.bound.pop();
        result
    }

    /// CR 115.1, 608.2c, 608.2h: the one player who inspects, or whose cards
    /// are inspected, read from public facts as the inspection begins.
    fn inspected_player(&mut self, player: &PlayerExpr) -> Result<(), KirError> {
        self.single_player(player)?;
        if self.scan || self.dread_actor(player) {
            return Ok(());
        }
        if !player.names_one() {
            return unaudited("inspecting player");
        }
        self.names(player)
    }

    /// CR 107.3a, 608.2h: how many cards an inspection shows: a fixed
    /// positive number, the announced X, or a number the game state supplies
    /// as it begins. A reveal "until" stops at that many matches.
    fn shows_cards(&mut self, count: &Amount) -> Result<(), KirError> {
        self.amount(count)?;
        if fixed_count(count).is_some() {
            return Ok(());
        }
        if count.as_fixed().is_some() {
            return unaudited("inspected library count");
        }
        if self.scan || count.is_announced_x() {
            return Ok(());
        }
        self.counts(Read::Step, count)
    }

    /// CR 701.40a, 701.40e: a player manifests the top cards of their own
    /// library one at a time. The prefix is bound without being shown, and
    /// its only reader is the face-down move of each member under that
    /// player's control. The player is the controller, or the current or
    /// last known controller of the sole announced target (CR 608.2h).
    /// Or cards leave it for exile, face down.
    fn manifest_prefix(
        &mut self,
        var: u32,
        viewer: &PlayerExpr,
        source: &InspectSource,
        body: &Node,
    ) -> Result<(), KirError> {
        let InspectSource::LibraryTop {
            player,
            count,
            until: None,
        } = source
        else {
            return unaudited("unshown inspection source");
        };
        // CR 406.3: cards exiled face down from one player's library, which
        // nobody sees.
        if let Node::Do(Verb::Move { what, to }) = body
            && *what == SetExpr::shown(var, Pred::default())
            && match to {
                Destination::ExileLinkedToSource { face_down } => *face_down,
                Destination::Exile {
                    counters,
                    face_down,
                } => *face_down && counters.is_empty(),
                _ => false,
            }
        {
            self.inspected_player(player)?;
            return self.shows_cards(count);
        }
        let actor = self.scan
            || viewer.is_you()
            || matches!(viewer, PlayerExpr::ControllerOf { object: Ref::Target { slot, .. } }
                if self.env.targets.len() == 1 && *slot == 0);
        // CR 701.40a: you may manifest from the event player's library.
        let library = self.scan
            || viewer == player
            || (viewer.is_you() && self.supplies_event_player(player));
        if !actor || !library || fixed_count(count).is_none() {
            return unaudited("unshown inspection subject");
        }
        let Node::ForEach {
            var: member,
            over:
                Domain::Objects {
                    set:
                        SetExpr::Past {
                            of: Past::Shown { var: pool },
                            filter,
                            ..
                        },
                },
            body: step,
        } = body
        else {
            return unaudited("unshown inspection body");
        };
        let Node::Do(Verb::Move {
            what: SetExpr::One {
                object: Ref::BoundVar { id },
            },
            to:
                Destination::Battlefield {
                    controller,
                    tapped: false,
                    counters,
                    face:
                        EntryFace::FaceDown(FaceDownEntry {
                            listing: None,
                            mana_turn_up: true,
                            ..
                        }),
                    ..
                },
        }) = step.as_ref()
        else {
            return unaudited("unshown inspection body");
        };
        if *pool != var
            || !filter.is_empty()
            || id != member
            || controller != viewer
            || !counters.is_empty()
        {
            return unaudited("unshown inspection body");
        }
        self.single_player(player)?;
        self.bind(var, RefKind::Inspected)?;
        self.manifested.push((*member, controller.clone()));
        // One look performs its body once.
        let result = self.nested_with(body, true, false);
        self.manifested.pop();
        self.bound.pop();
        result
    }
}

/// CR 400.11: an outside pool has a single reader. Only the picked card
/// can be revealed and imported, with no further use of either binding.
fn outside_import(pool: u32, owner: &PlayerExpr, body: &Node) -> bool {
    let Node::Choose {
        var,
        chooser,
        keep: None,
        domain:
            ChoiceDomain::Objects {
                set:
                    SetExpr::Past {
                        of: Past::Shown { var: from },
                        reached: None,
                        ..
                    },
                minimum,
                maximum,
                together: None,
            },
        body,
    } = body
    else {
        return false;
    };
    let Node::Inspect {
        viewer,
        source: InspectSource::Objects { set },
        visibility: InspectVisibility::Public,
        body,
        ..
    } = &**body
    else {
        return false;
    };
    *from == pool
        && *var != pool
        && *chooser == ChoiceBy::decision(owner.clone())
        && *minimum == Amount::fixed(0)
        && *maximum == Amount::fixed(1)
        && viewer == owner
        && *set == SetExpr::shown(*var, Pred::default())
        && matches!(&**body, Node::Do(Verb::Move { what, to: Destination::OwnerHand }) if what == set)
}
