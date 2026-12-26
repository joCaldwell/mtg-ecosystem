//! CR 608.2h: a description with everything it compares things with read
//! once, before any thing is tested: the players and objects it names, its
//! numbers, a chosen type, and the names, types or colours of other objects.
use super::*;
use crate::query::PlayerView;
use kir::control;
use mtg_contracts::kir::{Cond, Past, SetExpr, SharedCharacteristic};
use std::borrow::Cow;
use triggers::SharedValues;

/// What one term names here, apart from the thing tested.
enum Known {
    Controllers(Vec<PlayerId>),
    Owners(Vec<PlayerId>),
    /// The objects a term names, or with `other` excludes.
    Objects {
        named: Vec<ObjectId>,
        other: bool,
    },
    Stands {
        how: Relation,
        others: Vec<ObjectId>,
        /// The one it names as it last was, once that has left.
        last: Option<Box<ObjectBefore>>,
    },
    Shares(SharedValues),
    /// Nothing says what it names.
    Unknown,
}

/// A description as it reads here.
pub(in crate::engine) struct Meaning<'a> {
    players: PlayerView,
    source: Option<ObjectId>,
    is: Cow<'a, Pred>,
    known: Vec<(Atom, Known)>,
}

/// What a [`Meaning`] is asked of: an object as it is now, or as it was.
#[derive(Clone, Copy)]
pub(in crate::engine) struct Thing {
    pub id: ObjectId,
    pub controller: PlayerId,
}

impl From<&Object> for Thing {
    fn from(object: &Object) -> Self {
        Self {
            id: object.id,
            controller: object.controller,
        }
    }
}
impl From<&ObjectBefore> for Thing {
    fn from(facts: &ObjectBefore) -> Self {
        Self {
            id: facts.object,
            controller: facts.controller,
        }
    }
}

impl<'a> Meaning<'a> {
    /// Whether an object now in `zone` is what is described.
    pub(super) fn found(
        &self,
        txn: &RulesTxn,
        row: &Object,
        zone: &ZoneExpr,
    ) -> Result<Tri, String> {
        crate::query::matches_zone_pred_with(
            &txn.object_facts(row),
            self.players,
            zone,
            &self.is,
            &|atom| self.answer(txn, &txn.object_facts(row), row.into(), atom),
        )
    }

    /// Whether a thing with `facts` is what is described, wherever it is.
    pub(in crate::engine) fn holds(
        &self,
        txn: &RulesTxn,
        facts: &impl crate::query::ObjectFacts,
        thing: Thing,
    ) -> Result<bool, String> {
        crate::query::matches_pred_with(facts, self.players, &self.is, &|atom| {
            self.answer(txn, facts, thing, atom)
        })
        .map(Tri::is_yes)
    }

    /// Those of `objects` that are what is described, as they are now.
    pub(in crate::engine) fn among(
        &self,
        txn: &RulesTxn,
        objects: impl IntoIterator<Item = ObjectId>,
    ) -> Result<Vec<ObjectId>, String> {
        let mut found = vec![];
        for object in objects {
            let row = txn.current(object)?;
            if self.is.is_empty() || self.holds(txn, &txn.object_facts(row), row.into())? {
                found.push(object);
            }
        }
        Ok(found)
    }

    /// Whether an object is, or as it last was had been, what is described.
    pub(in crate::engine) fn held_by(
        &self,
        txn: &RulesTxn,
        facts: &ObjectBefore,
    ) -> Result<bool, String> {
        self.holds(txn, &txn.before_facts(facts, None), facts.into())
    }

    /// What was attached to a permanent it names that has left since.
    fn last_attached(&self) -> impl Iterator<Item = &ObjectBefore> {
        let lasts = self.known.iter().filter_map(|(_, known)| match known {
            Known::Stands {
                how: Relation::Attached,
                last,
                ..
            } => last.as_deref(),
            _ => None,
        });
        lasts.flat_map(|last| &last.bearing)
    }

    /// What a term that reads more than the thing itself answers for it.
    pub(super) fn answer(
        &self,
        txn: &RulesTxn,
        facts: &impl crate::query::ObjectFacts,
        thing: Thing,
        atom: &Atom,
    ) -> Result<Option<Tri>, String> {
        if let Atom::Related {
            source: None,
            kind: mtg_contracts::kir::LinkKind::Paired,
            ..
        } = atom
        {
            return Ok(Some(txn.partner(thing.id).is_some().into()));
        }
        if let Atom::History { query, cmp, value } = atom {
            let observed = (facts.did(query, self.players.you, self.source))
                .ok_or("a history nothing here holds")?;
            return Ok(Some(condition::compare(&observed, *cmp, value).into()));
        }
        let Some((_, known)) = self.known.iter().find(|(term, _)| term == atom) else {
            return Ok(None);
        };
        Ok(Some(match known {
            Known::Controllers(players) => players.contains(&thing.controller).into(),
            Known::Owners(players) => {
                let card = txn.state.rules.cards.get(&thing.id.card);
                card.is_some_and(|card| players.contains(&card.owner))
                    .into()
            }
            Known::Objects { named, other } => (named.contains(&thing.id) != *other).into(),
            Known::Stands { how, others, last } => {
                let row = txn.current(thing.id);
                let now = row
                    .is_ok_and(|row| others.iter().any(|&other| txn.is_related(row, *how, other)));
                let last = last.as_deref();
                (now || last.is_some_and(|last| txn.was_related(thing.id, *how, last))).into()
            }
            Known::Shares(values) => values.shared_by(facts).into(),
            Known::Unknown => Tri::Unknown,
        }))
    }
}

impl<'a> Binder<'a> {
    /// What `is` describes here, or why something it needs is missing.
    pub(in crate::engine) fn bind<'t>(
        &self,
        txn: &'t RulesTxn,
        is: &'t Pred,
    ) -> Result<Resolved<Meaning<'t>>, String> {
        let mut known = vec![];
        let is = match self.values(txn, is)? {
            Resolved::Present(is) => is,
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        };
        if let Resolved::Absent(reason) = self.terms(txn, &is, &mut known)? {
            return Ok(Resolved::Absent(reason));
        }
        let mut players = PlayerView::from(self.you);
        if is.attacks_chosen() {
            players.chosen = Kept::all(&self.source_kept(txn).unwrap_or_default()).players();
        }
        Ok(Resolved::Present(Meaning {
            players,
            source: self.source,
            is,
            known,
        }))
    }

    /// The description with its numbers and its chosen values read.
    pub(super) fn values<'p>(
        &self,
        txn: &RulesTxn,
        is: &'p Pred,
    ) -> Result<Resolved<Cow<'p, Pred>>, String> {
        let mut is = Cow::Borrowed(is);
        // CR 113.7a, 607.2d, 608.2b-d: an enclosing choice's answer, or what
        // the source keeps, read from it as it is now or, once it has left,
        // as it last existed.
        if self.task.is_some() && is.reads_bound_answer() || is.reads_kept_answer() {
            let kept = match is.reads_kept_answer() {
                true => self.source_kept(txn).unwrap_or_default(),
                false => Default::default(),
            };
            is = Cow::Owned(is.answered(&mut |of| match (of.answer_link(), self.task) {
                (Some(link), _) => Ok(Some(Kept::all(&kept).value(link).cloned())),
                (None, Some(task)) => {
                    control::bound_answer(task, of).map(|value| Some(Some(value)))
                }
                (None, None) => Ok::<_, String>(None),
            })?);
        }
        if is.computed_bounds().next().is_some() {
            is = match is.measured(&mut |value| match self.waits_for_x(value) {
                true => Ok(None),
                false => self.number(txn, value).map(Some),
            })? {
                Resolved::Present(is) => Cow::Owned(is),
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            };
        }
        Ok(Resolved::Present(is))
    }

    fn terms(
        &self,
        txn: &RulesTxn,
        is: &Pred,
        known: &mut Vec<(Atom, Known)>,
    ) -> Result<Resolved<()>, String> {
        for atom in &is.0 {
            let meaning = match atom {
                Atom::ControlledBy { player } => match self.players(txn, player)? {
                    None => continue,
                    Some(Resolved::Present(players)) => Known::Controllers(players),
                    Some(Resolved::Absent(reason)) => return Ok(Resolved::Absent(reason)),
                },
                Atom::OwnedBy { player } => match self.players(txn, player)? {
                    None => continue,
                    Some(Resolved::Present(players)) => Known::Owners(players),
                    Some(Resolved::Absent(reason)) => return Ok(Resolved::Absent(reason)),
                },
                Atom::Is { object } | Atom::IsNot { object } => match self.objects(txn, object)? {
                    Some(named) => Known::Objects {
                        named,
                        other: matches!(atom, Atom::IsNot { .. }),
                    },
                    None => Known::Unknown,
                },
                Atom::SharesValue {
                    characteristic,
                    set,
                } => Known::Shares(self.shared(txn, *characteristic, set)?),
                // CR 113.7a, 607.2a, 607.5: also those of a source that left,
                // read as the ability on the stack does.
                exiled if *exiled == Atom::exiled_with_source() => match self.source {
                    Some(source) => Known::Objects {
                        named: txn.linked_cards(source, self.entry),
                        other: false,
                    },
                    None => Known::Unknown,
                },
                Atom::AnyOf { .. } | Atom::Not { .. } => {
                    for alternative in atom.parts() {
                        if let Resolved::Absent(reason) = self.terms(txn, alternative, known)? {
                            return Ok(Resolved::Absent(reason));
                        }
                    }
                    continue;
                }
                atom => match atom.relation() {
                    None => continue,
                    // CR 301.5, 303.4, 509.1g, 608.2c: "attached to it" reads
                    // what the pronoun names; a missing one leaves nothing.
                    Some((how, other)) => {
                        let last = self.departed(txn, other)?;
                        let others = match (self.task, self.frame) {
                            (Some(task), _) => match txn.evaluated_object(task, other)? {
                                Resolved::Present(other) => Some(vec![other]),
                                Resolved::Absent(_) if last.is_some() => Some(vec![]),
                                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
                            },
                            (None, frame) => match self.objects(txn, other)? {
                                Some(others) if others.is_empty() && frame.is_some() => {
                                    return Ok(Resolved::Absent(AbsentReason::Unattached));
                                }
                                others => others,
                            },
                        };
                        others.map_or(Known::Unknown, |others| Known::Stands { how, others, last })
                    }
                },
            };
            known.push((atom.clone(), meaning));
        }
        Ok(Resolved::Present(()))
    }

    /// CR 608.2b, 608.2h: the permanent `other` names as it last was, when
    /// it has left.
    fn departed(&self, txn: &RulesTxn, other: &Ref) -> Result<Option<Box<ObjectBefore>>, String> {
        let here = |id| {
            // CR 702.26b: a phased-out permanent is read as it last was.
            txn.current(id)
                .is_ok_and(|row| row.present_on_battlefield())
        };
        if matches!(other, Ref::AttachedTo) && self.entry.is_some() {
            let host = self.host(txn)?.filter(|host| !here(*host));
            let last = host.and_then(|host| last_known::departed(txn, host));
            return Ok(last.cloned().map(Box::new));
        }
        let kept = match other {
            Ref::Source if self.source.is_some_and(here) => false,
            // Only something on the stack keeps what its source was.
            Ref::Source => self.frame.is_some() || self.entry.is_some(),
            Ref::EventObject { .. } => true,
            Ref::Target { .. } => self.frame.is_some(),
            Ref::Past { .. } => self.task.is_some(),
            _ => false,
        };
        if !kept {
            return Ok(None);
        }
        let last = self.measured(txn, other)?;
        Ok(last
            .filter(|last| last.zone == Zone::Battlefield && !here(last.object))
            .map(Box::new))
    }

    /// CR 201.2a, 205.3m, 105.2c: the values the objects of `set` have; none
    /// where nothing is left to compare with (CR 608.2b).
    pub(in crate::engine) fn shared(
        &self,
        txn: &RulesTxn,
        what: SharedCharacteristic,
        set: &SetExpr,
    ) -> Result<SharedValues, String> {
        SharedValues::of(txn, what, &self.facts(txn, set)?)
    }

    /// The things of `set` with their values, none when there is no set.
    pub(super) fn facts(&self, txn: &RulesTxn, set: &SetExpr) -> Result<Vec<ObjectBefore>, String> {
        match set {
            SetExpr::One { object } => Ok(self.measured(txn, object)?.into_iter().collect()),
            set => match self.known_things(txn, set)? {
                Resolved::Present(found) => (found.iter())
                    .filter_map(|found| match found {
                        Found::Now(row) => Some(txn.object_before(row.id)),
                        Found::Last(_) => None,
                    })
                    .collect(),
                Resolved::Absent(_) => Ok(vec![]),
            },
        }
    }

    /// CR 608.2h: one named object, as it is or as it last was.
    pub(in crate::engine) fn measured(
        &self,
        txn: &RulesTxn,
        object: &Ref,
    ) -> Result<Option<ObjectBefore>, String> {
        match (self.frame, object) {
            (Some(frame), Ref::Target { slot, member }) => {
                let at = TargetUse::of(slot, member);
                let facts = frame.legal(at).then(|| frame.facts(at)).flatten();
                Ok(facts.and_then(|facts| facts.object()).cloned())
            }
            (_, Ref::AttachedTo) => {
                let host = self.host(txn)?;
                Ok(host.and_then(|host| last_known::known(txn, host)))
            }
            (Some(frame), object) => control::measured_object(txn, frame, self.task, object),
            (None, Ref::EventObject { role }) => match self.event() {
                Some(event) => event.measured_object(txn, *role),
                None => Ok(None),
            },
            (None, Ref::Source) => match (self.trigger, self.entry, self.source) {
                (Some(read), ..) => Ok(condition::trigger_source_facts(txn, &read)),
                (None, Some(entry), _) => txn.source_facts(entry).map(Some),
                (None, None, Some(source)) => {
                    let here = txn.current(source).is_ok_and(|row| {
                        row.zone != Zone::Battlefield || row.present_on_battlefield()
                    });
                    Ok(
                        match (here, last_known::departed(txn, source).or(self.last)) {
                            (true, _) => Some(txn.object_before(source)?),
                            (false, last) => last.cloned(),
                        },
                    )
                }
                // CR 707.10: a copy with no identity yet is as printed.
                (None, None, None) => Ok(None),
            },
            _ => Err("a comparison with an unnamed object".into()),
        }
    }

    /// The players `player` names here; `None` when the thing tested answers
    /// for itself (you, an opponent, anyone).
    pub(super) fn players(
        &self,
        txn: &RulesTxn,
        player: &PlayerExpr,
    ) -> Result<Option<Resolved<Vec<PlayerId>>>, String> {
        if player.is_you() || player.is_opponents_of_you() || *player == PlayerExpr::EachPlayer {
            return Ok(None);
        }
        self.named(txn, player).map(Some)
    }

    /// The players `player` names, those who left included where the event or
    /// a step still names them; in turn order while something resolves, else
    /// in seat order.
    pub(in crate::engine) fn named(
        &self,
        txn: &RulesTxn,
        player: &PlayerExpr,
    ) -> Result<Resolved<Vec<PlayerId>>, String> {
        if let PlayerExpr::Is {
            who: Ref::BoundVar { id },
        } = player
            && let Some(Named::Player(player)) = self.var(*id)
        {
            return Ok(Resolved::Present(vec![player]));
        }
        // CR 608.2h: "its controller" of each thing the step acts on.
        if let PlayerExpr::ControllerOf {
            object: Ref::Recipient,
        } = player
            && let Some(recipient) = self.recipient()
        {
            return Ok(Resolved::Present(vec![txn.current(recipient)?.controller]));
        }
        if let Some(frame) = self.frame {
            return control::denoted_players_in_frame(txn, frame, self.task, player);
        }
        if let PlayerExpr::Where {
            players,
            var,
            condition,
        } = player
            && !player.is_each_other_than_you()
        {
            return self.those_who(txn, players, *var, condition);
        }
        let absent = Ok(Resolved::Absent(AbsentReason::NoEventMember));
        Ok(Resolved::Present(match player {
            player if player.is_you() => vec![self.you],
            PlayerExpr::EachPlayer => txn.live_players(),
            player if player.is_opponents_of_you() || player.is_each_other_than_you() => {
                txn.opponents(self.you)
            }
            PlayerExpr::Is {
                who: Ref::ActivePlayer,
            } => txn.state.rules.active.into_iter().collect(),
            // CR 603.3d, 603.4, 608.2b: the player the trigger bound.
            PlayerExpr::Is {
                who: Ref::EventPlayer { role },
            } => {
                let named = match self.trigger {
                    Some(read) => read.deed.player(*role),
                    None => self.event().and_then(|event| event.role_player(*role)),
                };
                match named {
                    Some(player) => vec![player],
                    None => return absent,
                }
            }
            // CR 601.2c, 800.4a: the player a per-player pick was made for,
            // while that player is in the game.
            PlayerExpr::Is {
                who: Ref::PickPlayer,
            } => (self.pick.into_iter())
                .filter(|player| txn.is_live(*player))
                .collect(),
            // CR 702.140a: the same owner as the spell.
            PlayerExpr::OwnerOf {
                object: Ref::Source,
            } => {
                let owner = self.owner.or_else(|| {
                    let card = txn.state.rules.cards.get(&self.source?.card)?;
                    Some(card.owner)
                });
                owner.into_iter().collect()
            }
            // CR 113.7a, 607.2d: the player the source chose last.
            player if let Some(link) = player.answer_link() => {
                let kept = self.source_kept(txn).unwrap_or_default();
                match Kept::all(&kept).player(link) {
                    Some(player) => vec![player],
                    None => return Ok(Resolved::Absent(AbsentReason::NotChosen)),
                }
            }
            _ => return Err("nobody here is the player a card names".into()),
        }))
    }

    /// CR 608.2h: those of `players` for whom `condition` holds, one by one.
    pub(in crate::engine) fn those_who(
        &self,
        txn: &RulesTxn,
        players: &PlayerExpr,
        var: u32,
        condition: &Cond,
    ) -> Result<Resolved<Vec<PlayerId>>, String> {
        let players = match self.named(txn, players)? {
            Resolved::Present(players) => players,
            absent => return Ok(absent),
        };
        let asked = self.asked_of_each(txn, players, var, condition)?;
        let holds = asked.into_iter().filter(|(_, held)| *held == Some(true));
        Ok(Resolved::Present(holds.map(|(player, _)| player).collect()))
    }

    /// What `condition` answers of each player, bound as `var`.
    pub(super) fn asked_of_each(
        &self,
        txn: &RulesTxn,
        players: Vec<PlayerId>,
        var: u32,
        condition: &Cond,
    ) -> Result<Vec<(PlayerId, Option<bool>)>, String> {
        (players.into_iter())
            .map(|player| {
                self.for_each(var, player, |binder| {
                    txn.condition_answer(binder, condition)
                })
                .map(|held| (player, held))
            })
            .collect()
    }

    /// CR 800.4i: every player a domain names, with those who left: what
    /// happened to them this turn still did.
    pub(super) fn with_departed(
        &self,
        txn: &RulesTxn,
        players: &PlayerExpr,
    ) -> Result<Resolved<Vec<PlayerId>>, String> {
        let opponents = players.is_opponents_of_you();
        if !opponents && *players != PlayerExpr::EachPlayer {
            return self.acting(txn, players);
        }
        let seats = txn.apnap_seats();
        Ok(Resolved::Present(
            seats
                .filter(|seat| !opponents || *seat != self.you)
                .collect(),
        ))
    }

    /// The players of a set who are still in the game (CR 800.4a), with every
    /// member of a step that acts for several.
    pub(in crate::engine) fn acting(
        &self,
        txn: &RulesTxn,
        players: &PlayerExpr,
    ) -> Result<Resolved<Vec<PlayerId>>, String> {
        if let Some(task) = self.task {
            return txn.evaluated_players(task, players);
        }
        Ok(match self.named(txn, players)? {
            Resolved::Present(mut named) => {
                named.retain(|player| txn.is_live(*player));
                Resolved::Present(named)
            }
            absent => absent,
        })
    }

    /// CR 608.2h, 800.4i: the one player a number is of, also one who left.
    pub(in crate::engine) fn one(
        &self,
        txn: &RulesTxn,
        player: &PlayerExpr,
    ) -> Result<Resolved<PlayerId>, String> {
        Ok(match self.named(txn, player)? {
            Resolved::Present(named) => match named.as_slice() {
                [player] => Resolved::Present(*player),
                [] => Resolved::Absent(AbsentReason::NoMatchingPlayer),
                _ => return Err("a number of one player asked of several".into()),
            },
            Resolved::Absent(reason) => Resolved::Absent(reason),
        })
    }

    /// The objects `reference` names here, none when it names nothing;
    /// `None` when nothing says what it names.
    fn objects(&self, txn: &RulesTxn, reference: &Ref) -> Result<Option<Vec<ObjectId>>, String> {
        Ok(Some(match reference {
            Ref::Source => self.source.into_iter().collect(),
            // CR 301.5, 303.4: "enchanted creature".
            Ref::AttachedTo => self.host(txn)?.into_iter().collect(),
            // CR 400.7e, 603.3d, 608.2b: the exact object the trigger's event
            // named, even if it has moved again. With none known, neither
            // "that" nor "other than that" is answered.
            Ref::EventObject { role } => {
                let mut named = (self.event())
                    .map(|event| event.captured_objects_at_match(*role))
                    .unwrap_or_default();
                if (self.frame.is_some() || self.trigger.is_some()) && named.is_empty() {
                    named.extend(self.event().and_then(|event| event.named_object(*role)));
                }
                return Ok((!named.is_empty()).then_some(named));
            }
            Ref::Recipient => self.recipient().into_iter().collect(),
            // CR 608.2b: an illegal target names nothing.
            Ref::Target { slot, member }
                if let (Some(frame), Some(entry)) = (self.frame, self.entry) =>
            {
                let at = TargetUse::of(slot, member);
                frame.legal_object(entry, at).into_iter().collect()
            }
            reference => match self.task {
                Some(task) => return control::chosen_or_kept(txn, task, reference),
                None => return Ok(None),
            },
        }))
    }

    /// CR 608.2h: the objects a set names, as they are now: permanents, cards
    /// in graveyards or in exile, a hand, or the cards exiled with the source.
    pub(in crate::engine) fn evaluated_set(
        &self,
        txn: &RulesTxn,
        set: &SetExpr,
    ) -> Result<Resolved<Vec<ObjectId>>, String> {
        if let SetExpr::Past {
            of: Past::Cost { term },
            filter,
            ..
        } = set
        {
            let paid = self.found_paid(txn, *term, filter)?;
            return Ok(match paid {
                Resolved::Present(paid) => Resolved::Present(
                    (paid.iter())
                        .filter_map(|paid| match paid {
                            Found::Last(paid) => txn.became(paid.object),
                            Found::Now(row) => Some(row.id),
                        })
                        .collect(),
                ),
                Resolved::Absent(reason) => Resolved::Absent(reason),
            });
        }
        Ok(match self.found(txn, set)? {
            Resolved::Present(found) => Resolved::Present(
                (found.into_iter())
                    .filter_map(|found| match found {
                        Found::Now(row) => Some(row.id),
                        Found::Last(_) => None,
                    })
                    .collect(),
            ),
            Resolved::Absent(reason) => Resolved::Absent(reason),
        })
    }

    /// What a set names for an amount that only measures it: also the cards a
    /// player's graveyard held as that player left the game (CR 800.4a).
    pub(in crate::engine) fn found<'t>(
        &'t self,
        txn: &'t RulesTxn,
        set: &'t SetExpr,
    ) -> Result<Resolved<Vec<Found<'t>>>, String> {
        let (zone, filter) = match set {
            // CR 608.2h: a part that names nobody's cards adds none.
            SetExpr::Union { parts } => {
                let mut found = vec![];
                for part in parts {
                    if let Resolved::Present(part) = self.found(txn, part)? {
                        found.extend(part);
                    }
                }
                return Ok(Resolved::Present(found));
            }
            SetExpr::Matching { zone, filter } => (Some(zone), filter),
            SetExpr::Past {
                of: Past::Linked { .. },
                filter,
                ..
            } => (None, filter),
            SetExpr::Targets { slots } => {
                let frame = self.frame.ok_or("targets outside resolution")?;
                let entry = txn.entry(frame.stack_id)?;
                let mut members = Vec::new();
                for pick in frame.legal_picks(entry, slots) {
                    let object = pick
                        .target
                        .object()
                        .ok_or("nonobject in measured targets")?;
                    if let Ok(row) = txn.current(object) {
                        if row.exiled_face_down.is_some() {
                            return Ok(Resolved::Absent(AbsentReason::NotPerformed));
                        }
                        members.push(Found::Now(row));
                    } else if let Some(last) = last_known::known(txn, object) {
                        members.push(Found::Last(Cow::Owned(last)));
                    } else {
                        return Ok(Resolved::Absent(AbsentReason::NotPerformed));
                    }
                }
                return Ok(Resolved::Present(members));
            }
            SetExpr::One { object } => return self.found_one(txn, object),
            SetExpr::Past {
                of: Past::Cost { term },
                filter,
                ..
            } => return self.found_paid(txn, *term, filter),
            set => return self.found_before(txn, set),
        };
        // CR 607.2a: a static ability reads them at its own moment.
        if let (Some(holder), None) = (self.holder, zone) {
            let cards = match self.entering {
                // CR 601.2h, 607.2q, 614.12: as it enters, what its spell's
                // cost exiled.
                Some((_, spell)) => (spell.and_then(|spell| spell.payment.receipt.as_deref()))
                    .map(|paid| paid.exiles.iter().map(|(id, _)| *id).collect())
                    .unwrap_or_default(),
                None => (self.source)
                    .map(|source| txn.linked_cards(source, None))
                    .unwrap_or_default(),
            };
            let exiled = txn.static_linked(holder, &cards, filter, self.at, self.vars)?;
            return Ok(Resolved::Present(
                exiled.into_iter().map(Found::Now).collect(),
            ));
        }
        if let (Some(holder), Some(zone)) = (self.holder, zone) {
            // CR 614.12: what is there before it enters.
            let members = match self.entering.is_some() && *zone == ZoneExpr::Battlefield {
                true => (txn
                    .entry_candidates(holder.object().ok_or("no emblem enters")?, filter)?)
                .into_iter()
                .map(|id| txn.current(id))
                .collect::<Result<Vec<_>, _>>()?,
                false => txn.static_members(holder, set, self.at, self.vars)?,
            };
            let mut found: Vec<_> = members.into_iter().map(Found::Now).collect();
            // CR 800.4i: the graveyard of a chosen player who has left.
            if let ZoneExpr::Graveyard { of } = zone
                && let Some(Some(player)) = txn.seats(holder).chosen(of)
                && let Some(last) = &txn.state.rules.players[usize::from(player.0)].last_known
                && let Resolved::Present(meaning) = self.bind(txn, filter)?
            {
                for card in &last.graveyard {
                    if meaning.held_by(txn, card)? {
                        found.push(Found::Last(Cow::Borrowed(card)));
                    }
                }
            }
            return Ok(Resolved::Present(found));
        }
        let meaning = match self.bind(txn, filter)? {
            Resolved::Present(meaning) => meaning,
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        };
        // CR 400.3, 404.2, 408.3: whose hand, graveyard or commanders.
        let owners = match zone {
            Some(
                ZoneExpr::Hand { of }
                | ZoneExpr::Library { of }
                | ZoneExpr::Graveyard { of }
                | ZoneExpr::Command { of },
            ) => match self.owners(txn, of)? {
                Resolved::Present(owners) => owners,
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            },
            _ => vec![],
        };
        // CR 111.7, 406.3a: a token is no card, and only its owner is known of
        // a card exiled face down.
        let card = |row: &Object| !txn.state.rules.tokens.contains_key(&row.id.card);
        let there = |row: &Object| match (zone, row.zone) {
            // CR 800.4a: "as long as" doesn't see what a departing player owns.
            (Some(ZoneExpr::Battlefield), _) => {
                row.present_on_battlefield() && (!self.lasting || txn.duration_battlefield(row.id))
            }
            (Some(ZoneExpr::Exile), Zone::Exile) => {
                card(row) && (row.exiled_face_down.is_none() || filter.asks_public())
            }
            (Some(ZoneExpr::Graveyards), Zone::Graveyard { .. }) => card(row),
            (Some(ZoneExpr::Graveyard { .. }), Zone::Graveyard { owner }) => {
                card(row) && owners.contains(&owner)
            }
            (Some(ZoneExpr::Hand { .. }), Zone::Hand { owner })
            | (Some(ZoneExpr::Library { .. }), Zone::Library { owner })
            | (Some(ZoneExpr::Command { .. }), Zone::Command { owner }) => owners.contains(&owner),
            _ => false,
        };
        let rows: Vec<&Object> = match (zone, self.source) {
            // CR 607.2a: also a card exiled face down.
            (None, Some(source)) => (txn.linked_cards(source, self.entry).into_iter())
                .filter_map(|id| txn.current(id).ok())
                .collect(),
            (None, None) => vec![],
            (Some(_), _) => (txn.state.rules.objects.values())
                .filter(|row| there(row))
                .collect(),
        };
        let mut found = vec![];
        for row in rows {
            if meaning.holds(txn, &txn.object_facts(row), row.into())? {
                found.push(Found::Now(row));
            }
        }
        // CR 608.2h: what was attached to a permanent that has left counts as
        // it was then, once it has left too.
        if let Some(ZoneExpr::Battlefield) = zone {
            for facts in meaning.last_attached() {
                let here = (txn.current(facts.object)).is_ok_and(Object::present_on_battlefield);
                if !here && meaning.holds(txn, &txn.frozen_event_fact(facts), facts.into())? {
                    found.push(Found::Last(Cow::Owned(facts.clone())));
                }
            }
        }
        if let Some(ZoneExpr::Graveyard { .. }) = zone {
            let left = (owners.iter()).filter_map(|owner| {
                txn.state.rules.players[owner.0 as usize]
                    .last_known
                    .as_ref()
            });
            for facts in left.flat_map(|left| &left.graveyard) {
                if meaning.holds(txn, &txn.frozen_event_fact(facts), facts.into())? {
                    found.push(Found::Last(Cow::Borrowed(facts)));
                }
            }
        }
        Ok(Resolved::Present(found))
    }

    /// CR 406.3a: what a set names whose characteristics can be measured: a
    /// card exiled face down has none.
    pub(super) fn known_things<'t>(
        &'t self,
        txn: &'t RulesTxn,
        set: &'t SetExpr,
    ) -> Result<Resolved<Vec<Found<'t>>>, String> {
        let mut found = self.found(txn, set)?;
        if let Resolved::Present(found) = &mut found {
            found.retain(|one| !matches!(one, Found::Now(row) if row.exiled_face_down.is_some()));
        }
        Ok(found)
    }

    /// One named thing, as it is here or as it last was.
    fn found_one<'t>(
        &'t self,
        txn: &'t RulesTxn,
        object: &Ref,
    ) -> Result<Resolved<Vec<Found<'t>>>, String> {
        if let Some(row) = self.live(txn, object)? {
            return Ok(Resolved::Present(vec![Found::Now(row)]));
        }
        Ok(match self.measured(txn, object)? {
            Some(facts) => Resolved::Present(vec![Found::Last(Cow::Owned(facts))]),
            None => Resolved::Absent(AbsentReason::NoEventMember),
        })
    }

    /// CR 601.2h, 608.2h: what the cost took, as it last was.
    fn found_paid<'t>(
        &self,
        txn: &'t RulesTxn,
        term: Option<u8>,
        filter: &Pred,
    ) -> Result<Resolved<Vec<Found<'t>>>, String> {
        let entry = self.entry.ok_or("a paid group before its cost is paid")?;
        let meaning = match self.bind(txn, filter)? {
            Resolved::Present(meaning) => meaning,
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        };
        let mut found = vec![];
        for facts in txn.paid_cost_objects(entry, term)? {
            if meaning.holds(txn, &txn.frozen_event_fact(facts), facts.into())? {
                found.push(Found::Last(Cow::Owned(facts.clone())));
            }
        }
        Ok(Resolved::Present(found))
    }

    /// CR 608.2c, 608.2h, 701.20a: the things an earlier step moved or shows.
    fn found_before<'t>(
        &self,
        txn: &'t RulesTxn,
        set: &SetExpr,
    ) -> Result<Resolved<Vec<Found<'t>>>, String> {
        let task = self
            .task
            .ok_or("an earlier step's things outside its steps")?;
        let facts = match set {
            SetExpr::Past {
                of: Past::Step { id },
                reached,
                filter,
            } => match txn.result_facts(task, *id, filter, reached.as_ref())? {
                Resolved::Present(facts) => facts,
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            },
            set if let Some(shown) = set.shown_cards() => {
                let shown = txn.shown_before(task, shown)?.into_iter();
                shown.map(|(_, facts)| facts).collect()
            }
            _ => return Err("a set no number measures".into()),
        };
        let found = facts
            .into_iter()
            .map(|facts| Found::Last(Cow::Owned(facts)));
        Ok(Resolved::Present(found.collect()))
    }

    /// CR 400.3: the players whose hand or graveyard a set names.
    fn owners(&self, txn: &RulesTxn, of: &PlayerExpr) -> Result<Resolved<Vec<PlayerId>>, String> {
        Ok(match self.players(txn, of)? {
            None if of.is_you() => Resolved::Present(vec![self.you]),
            None => Resolved::Present(
                (txn.apnap_players().into_iter())
                    .filter(|player| !of.is_opponents_of_you() || *player != self.you)
                    .collect(),
            ),
            Some(Resolved::Present(owners)) if owners.is_empty() => {
                Resolved::Absent(AbsentReason::NoMatchingPlayer)
            }
            Some(owners) => owners,
        })
    }
}

impl<'a> Binder<'a> {
    /// CR 402.2, 608.2h: how many objects a set names, a departed player's
    /// hand included.
    pub(in crate::engine) fn size(
        &self,
        txn: &RulesTxn,
        set: &SetExpr,
    ) -> Result<Resolved<Quantity>, String> {
        let count = match set {
            SetExpr::Union { parts } => {
                let mut sum = Quantity::zero();
                for part in parts {
                    if let Resolved::Present(part) = self.size(txn, part)? {
                        sum.add(&part);
                    }
                }
                return Ok(Resolved::Present(sum));
            }
            SetExpr::One {
                object: Ref::Source,
            } if self.holder.is_some() => 1,
            SetExpr::Matching {
                zone: ZoneExpr::Hand { of },
                filter,
            } if filter.is_empty() => match self.owners(txn, of)? {
                Resolved::Present(owners) => owners
                    .iter()
                    .map(|owner| txn.player_hand_count(*owner))
                    .sum(),
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            },
            // CR 401.3: a library's size is public.
            SetExpr::Matching {
                zone: ZoneExpr::Library { of },
                filter,
            } if filter.is_empty() => match self.owners(txn, of)? {
                Resolved::Present(owners) => (owners.iter())
                    .map(|owner| txn.player_library_count(*owner))
                    .sum(),
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            },
            set if let Some(task) = self.task
                && !matches!(
                    set,
                    SetExpr::Matching { .. }
                        | SetExpr::Past {
                            of: Past::Linked { .. } | Past::Cost { .. },
                            ..
                        }
                ) =>
            {
                match txn.counted_objects(task, set)? {
                    Resolved::Present(objects) => objects.len(),
                    // A step that wasn't performed did nothing to anything.
                    Resolved::Absent(AbsentReason::NotPerformed) => 0,
                    Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
                }
            }
            set => match self.found(txn, set)? {
                Resolved::Present(found) => found.len(),
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            },
        };
        let count = i64::try_from(count).map_err(|_| "set size exceeds object limit")?;
        Ok(Resolved::Present(count.into()))
    }
}

impl RulesTxn {
    /// CR 608.2h: the objects `set` names as the step `task` is performed.
    pub(in crate::engine) fn evaluated_set(
        &self,
        task: &kir::Task,
        set: &SetExpr,
    ) -> Result<Resolved<Vec<ObjectId>>, String> {
        Binder::resolving(self, self.kernel_root()?, Some(task))?.evaluated_set(self, set)
    }

    /// CR 608.2b,h: the objects `set` names to an instruction with no steps;
    /// none when something it reads is missing.
    pub(in crate::engine) fn kernel_set(
        &self,
        frame: &Resolving,
        set: &SetExpr,
    ) -> Result<Vec<ObjectId>, String> {
        let found = Binder::resolving(self, frame, None)?.evaluated_set(self, set)?;
        Ok(match found {
            Resolved::Present(objects) => objects,
            Resolved::Absent(_) => vec![],
        })
    }

    /// CR 608.2h: `filter` with its numbers and chosen values read as the step
    /// `task` is performed. An illegal target supplies nothing (CR 608.2b).
    /// CR 107.1b: a comparison keeps a negative value.
    pub(in crate::engine) fn measured_filter(
        &self,
        task: &kir::Task,
        filter: &Pred,
    ) -> Result<Resolved<Pred>, String> {
        let values = Binder::resolving(self, self.kernel_root()?, Some(task))?;
        Ok(match values.values(self, filter)? {
            Resolved::Present(filter) => Resolved::Present(filter.into_owned()),
            Resolved::Absent(reason) => Resolved::Absent(reason),
        })
    }
}

/// An object a measured set names, as it is now or as it last was.
pub(in crate::engine) enum Found<'a> {
    Now(&'a Object),
    Last(Cow<'a, ObjectBefore>),
}
