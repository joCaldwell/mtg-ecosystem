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
        self.single_player(viewer)?;
        if visibility == InspectVisibility::Unshown {
            return self.manifest_prefix(var, viewer, source, body);
        }
        // CR 701.20e: a look shows cards only to the controller,
        // who stays the one viewer while the body is performed.
        if visibility == InspectVisibility::Private && !viewer.is_you() && !self.dread_actor(viewer)
        {
            return unaudited("private inspection viewer");
        }
        // The inspected player is the controller, an announced target or
        // the owner of one, or the trigger event's player (CR 115.1, 608.2c).
        let actor = self.action.as_ref().map(|(id, _)| *id);
        let event_player = match source {
            InspectSource::LibraryTop { player, .. } | InspectSource::Hand { player } => {
                self.supplies_event_player(player)
            }
            _ => false,
        };
        let inspected = |player: &PlayerExpr| {
            player.is_you()
                || matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } } if Some(*id) == actor)
                || player.target_slot().is_some()
                || event_player
                || matches!(
                    player,
                    PlayerExpr::OwnerOf {
                        object: Ref::Target { .. }
                    }
                )
        };
        let until = match source {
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
                    self.single_player(player)?;
                }
                if !(group || inspected(player)) {
                    return unaudited("inspected library subject");
                }
                self.inspected_count(count, until.is_some())?;
                // CR 701.20a: only a reveal runs "until" a match.
                if until.is_some() && visibility != InspectVisibility::Public {
                    return unaudited("private inspection until");
                }
                until.as_ref()
            }
            InspectSource::Hand { player } => {
                self.single_player(player)?;
                if !inspected(player) {
                    return unaudited("inspected hand subject");
                }
                None
            }
            // CR 701.20a: revealing cards an enclosing inspection
            // already bound.
            InspectSource::Objects { set } => {
                if visibility != InspectVisibility::Public
                    || !matches!(set, SetExpr::Revealed { .. })
                {
                    return unaudited("inspected objects");
                }
                self.control_set(set)?;
                None
            }
        };
        self.bind(var, RefKind::Inspected)?;
        let single = matches!(source, InspectSource::LibraryTop { player, count, until: None }
            if !player.is_group() && count.as_fixed() == Some(&Quantity::from(1)))
            || matches!(source, InspectSource::Objects { set: SetExpr::Revealed { var, .. } }
                if self.single_vars.contains(var));
        self.pick(var, single, visibility == InspectVisibility::Public);
        // CR 701.20a: the found cards are revealed library cards;
        // their filter reads no hidden or private state.
        if let Some(until) = until {
            let found = self
                .until_filter(&until.filter)
                .and_then(|()| self.bind(until.found, RefKind::Inspected));
            if let Err(error) = found {
                self.bound.pop();
                return Err(error);
            }
        }
        let outer = self.inspected_zones.len();
        let zone = match source {
            InspectSource::LibraryTop { player, .. } => Some((player, false)),
            InspectSource::Hand { player } => Some((player, true)),
            InspectSource::Objects { .. } => None,
        };
        let own = matches!(zone, Some((player, false)) if player.is_you());
        if let Some((player, hand)) = zone.filter(|(player, _)| !player.is_group()) {
            for var in std::iter::once(var).chain(until.map(|until| until.found)) {
                self.inspected_zones.push(InspectedZone {
                    var,
                    player: player.clone(),
                    hand,
                });
            }
        }
        let looked = visibility == InspectVisibility::Private
            && viewer.is_you()
            && matches!(source, InspectSource::LibraryTop { .. });
        if looked {
            self.looked.push(var);
        }
        let previous = self.public_prefix;
        if own
            && visibility == InspectVisibility::Public
            && let InspectSource::LibraryTop {
                count, until: None, ..
            } = source
        {
            // CR 700.3: only a prefix of a fixed size is split into piles.
            self.public_prefix = fixed_count(count).map(|count| (var, count));
        }
        let result = self.nested(body, true);
        self.public_prefix = previous;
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

    /// CR 107.3a, 608.2h: how many cards an inspection shows: a fixed
    /// positive number, the announced X, or a number the game state supplies
    /// as it begins. A reveal "until" stops at a fixed number of matches.
    fn inspected_count(&mut self, count: &Amount, until: bool) -> Result<(), KirError> {
        self.amount(count)?;
        if fixed_count(count).is_some() {
            return Ok(());
        }
        if until || count.as_fixed().is_some() {
            return unaudited("inspected library count");
        }
        if self.scan || count.is_announced_x() {
            return Ok(());
        }
        self.audit_verb_amount(count)
    }

    /// CR 701.40a, 701.40e: a player manifests the top cards of their own
    /// library one at a time. The prefix is bound without being shown, and
    /// its only reader is the face-down move of each member under that
    /// player's control. The player is the controller, or the current or
    /// last known controller of the sole announced target (CR 608.2h).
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
        let actor = self.scan
            || viewer.is_you()
            || matches!(viewer, PlayerExpr::ControllerOf { object: Ref::Target { slot } }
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
                        SetExpr::Revealed {
                            var: pool,
                            filter,
                            except: None,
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
                    face: EntryFace::FaceDown(FaceDownEntry { listing: None, .. }),
                    attacking: None,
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
        let result = self.nested(body, true);
        self.manifested.pop();
        self.bound.pop();
        result
    }
}
