//! The deeds of each committed occurrence (CR 603.2c, 603.2g): only settled
//! facts make one, never an attempt, a replaced event or a combat flag.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// The acts some ability watches for.
#[derive(Clone, Copy)]
pub(in crate::engine) struct Watched(u128);

/// One act of a set of them.
pub(in crate::engine) fn act_bit(act: EventAct) -> u128 {
    1 << act as u32
}

/// The acts one ability watches for.
pub(in crate::engine) fn watched_acts(ability: &TriggeredAbility) -> u128 {
    (ability.condition.event_alternatives())
        .filter_map(EventPattern::happening)
        .fold(0, |acts, one| acts | act_bit(one.act))
}

impl Watched {
    /// What the abilities of `game` may watch for: those of its objects,
    /// printed, gained or given and even if lost now, those waiting
    /// (CR 603.7) and those of emblems (CR 114.4).
    pub(in crate::engine) fn by(game: &RulesTxn) -> Result<Self, String> {
        let held = *(game.state.rules.watched_acts_cache()).get_or_init(|| {
            let summary = game.static_summary();
            if summary.unresolved {
                return u128::MAX;
            }
            let holders = triggers::intrinsic_trigger_cards(game).iter();
            let objects = holders.filter_map(|card| game.state.rules.objects.get(card));
            objects.fold(summary.given_acts, |all, object| {
                all | own_acts(game, object).unwrap_or(u128::MAX)
            })
        });
        let mut all = held;
        for ability in game.waiting_abilities() {
            all |= watched_acts(ability);
        }
        for emblem in &game.state.rules.emblems {
            for ability in game.emblem_abilities(emblem)?.0 {
                all |= watched_acts(ability);
            }
        }
        Ok(Self(all))
    }

    pub(in crate::engine) fn has(self, act: EventAct) -> bool {
        self.0 & act_bit(act) != 0
    }
}

/// CR 707.9a: what the printed and the copied abilities of `object` watch.
fn own_acts(game: &RulesTxn, object: &Object) -> Result<u128, String> {
    let printed = &game.copiable_definition(object.id)?.triggered;
    let mut all = printed.iter().fold(0, |all, one| all | watched_acts(one));
    for origin in game.gained_abilities(object) {
        if let copiable_identity::Gained::Triggered(gained) = origin.resolve(game)? {
            all |= watched_acts(gained);
        }
    }
    Ok(all)
}

/// Everything one member of an occurrence was, under each name it goes by.
#[derive(Debug, Default)]
pub(in crate::engine) struct Bundle {
    pub(in crate::engine) deeds: Vec<Deed>,
    /// The simultaneous group its member settled in.
    pub(in crate::engine) group: Option<GroupId>,
}

impl From<Deed> for Bundle {
    fn from(deed: Deed) -> Self {
        Self {
            deeds: vec![deed],
            group: None,
        }
    }
}

impl Bundle {
    pub(in crate::engine) fn first(&self) -> Option<&Deed> {
        self.deeds.first()
    }

    /// The card it put somewhere, as it is there.
    pub(in crate::engine) fn landed(&self) -> Option<ObjectId> {
        let deed = self.first()?;
        (!deed.is(EventAct::PlaysLand))
            .then(|| deed.change().map(|change| change.successor))
            .flatten()
    }
}

fn thing(game: &RulesTxn, object: ObjectId, zone: Zone) -> Result<Thing, String> {
    match game.current(object) {
        // CR 406.3a: a card exiled face down has no characteristics to keep.
        Ok(row) if row.exiled_face_down.is_none() => game.object_before(object).map(Thing::from),
        _ => Ok(Thing::Named { object, zone }),
    }
}

/// Makes the deeds of one publication, whose games just before and just
/// after are `before` and `after`.
pub(in crate::engine) struct Deeds<'a> {
    before: &'a RulesTxn,
    after: &'a RulesTxn,
    /// What abilities watch for that must exist before or after it.
    then: Watched,
    now: Watched,
    /// CR 509.3a-d,f, 509.4: becoming a blocker, forming a pair and becoming
    /// blocked are independent transitions, each counted once in a settlement.
    blockers: BTreeSet<ObjectId>,
    pairs: BTreeSet<(ObjectId, ObjectId)>,
    attackers: BTreeSet<ObjectId>,
}

impl RulesTxn {
    /// CR 603.10: the current battlefield appearance after damage. CR 113.7a,
    /// 608.2h: if a resolving instruction's dealer has left or phased out
    /// (CR 702.26b), the damage-time receipt carries its last one.
    pub(in crate::engine) fn damage_dealer(
        &self,
        hit: &ActualDamage,
        resolving: Option<&ObjectBefore>,
    ) -> Result<ObjectBefore, String> {
        match self.current(hit.source.object) {
            Ok(object) if object.present_on_battlefield() => self.object_before(object.id),
            Ok(object) if object.phased_out.is_none() => Ok(hit.source.clone()),
            _ => Ok(resolving.unwrap_or(&hit.source).clone()),
        }
    }
}

impl<'a> Deeds<'a> {
    pub(in crate::engine) fn between(
        before: &'a RulesTxn,
        after: &'a RulesTxn,
    ) -> Result<Self, String> {
        Ok(Self {
            before,
            after,
            then: Watched::by(before)?,
            now: Watched::by(after)?,
            blockers: BTreeSet::new(),
            pairs: BTreeSet::new(),
            attackers: BTreeSet::new(),
        })
    }

    fn watched(&self, act: EventAct) -> bool {
        if act.looks_back() {
            self.then
        } else {
            self.now
        }
        .has(act)
    }

    /// CR 603.2b-c: what one occurrence did, in the order its abilities are
    /// found.
    pub(in crate::engine) fn of(
        &mut self,
        occurrence: &OccurrenceResult,
        members: &[Actual],
    ) -> Result<Vec<Bundle>, String> {
        let mut out = vec![];
        let mut taps = (members.iter())
            .filter_map(|member| match member.facet(FacetKind::TapStatus) {
                Some(Facet::TapStatus { object, tapped, .. }) => {
                    Some((*object, *tapped, &member.id))
                }
                _ => None,
            })
            .peekable();
        self.proposed(occurrence, &mut taps, &mut out)?;
        if let (ProposedEvent::Damage { group }, Some(settled)) =
            (&occurrence.proposed, &occurrence.actual.damage)
        {
            prevented(group, settled, &mut out);
        }
        for member in members {
            self.damage(member, &mut out)?;
        }
        for member in members {
            self.player_acts(occurrence, member, &mut out)?;
        }
        self.attachments(occurrence, &mut out)?;
        for member in members {
            self.moves(member, &mut out)?;
        }
        for member in members {
            self.entered_unlocked(member, &mut out)?;
        }
        for (object, tapped, member) in taps {
            self.tap(object, tapped, member, Some(occurrence), &mut out)?;
        }
        life(members, &mut out);
        self.blocks(occurrence, &mut out)?;
        self.damaged(members, &mut out)?;
        for member in members {
            self.zone_action(member, members, &mut out)?;
        }
        for member in members {
            self.land_play(member, &mut out)?;
        }
        for member in members {
            self.mana_and_counters(member, &mut out)?;
        }
        Ok(out)
    }

    fn proposed<'m>(
        &self,
        occurrence: &OccurrenceResult,
        taps: &mut std::iter::Peekable<impl Iterator<Item = (ObjectId, bool, &'m EventId)>>,
        out: &mut Vec<Bundle>,
    ) -> Result<(), String> {
        match &occurrence.proposed {
            ProposedEvent::DeclareAttackers { .. } => self.attacks(occurrence, taps, out),
            ProposedEvent::DeclareBlockers { player, .. } => self.unblocked(*player, out),
            // CR 732.1a: from neither, night didn't become day.
            ProposedEvent::SetDayNight { to } => {
                if (self.before.state.rules.day_night).is_some_and(|was| was != *to) {
                    out.push(
                        Deed {
                            proof: Proof::Turned((*to).into()),
                            ..Deed::of(EventAct::DayNightChanges)
                        }
                        .into(),
                    );
                }
                Ok(())
            }
            ProposedEvent::ChangeFace { object, change, x } => {
                let act = match change {
                    // No ability triggers on a permanent turning face down.
                    FaceChange::TurnDown { .. } => return Ok(()),
                    FaceChange::TurnUp => EventAct::TurnedFaceUp,
                    _ => EventAct::Transforms,
                };
                self.status(act, *object, x.clone(), out)
            }
            // CR 702.140d: every component's ability triggers.
            ProposedEvent::Mutate { object, .. } => {
                self.status(EventAct::Mutates, *object, None, out)
            }
            // CR 603.10: read what a new level gives after it takes effect.
            ProposedEvent::Mark { holder, mark, by } => self.mark(*holder, *mark, *by, out),
            // CR 603.2b, 503.1a, 504.1, 117.5: at the actual boundary, before
            // what entering the step does.
            ProposedEvent::TurnTransition { advance } => {
                out.push(
                    Deed {
                        who: self.after.state.rules.active,
                        proof: Proof::Step {
                            turn: Box::new(advance.next.clone()),
                            owner: advance.owner,
                        },
                        ..Deed::of(EventAct::StepBegins)
                    }
                    .into(),
                );
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// CR 701.37, 702.37e, 708.8: a permanent after its change, with the
    /// abilities it now has.
    fn status(
        &self,
        act: EventAct,
        object: ObjectId,
        x: Option<Quantity>,
        out: &mut Vec<Bundle>,
    ) -> Result<(), String> {
        let current = self.after.current(object)?;
        if self.watched(act) && current.present_on_battlefield() && current.face_down.is_none() {
            out.push(
                Deed {
                    what: Some(self.after.object_before(object)?.into()),
                    x,
                    ..Deed::of(act)
                }
                .into(),
            );
        }
        Ok(())
    }

    fn mark(
        &self,
        holder: AttachmentHost,
        mark: Mark,
        by: PlayerId,
        out: &mut Vec<Bundle>,
    ) -> Result<(), String> {
        // CR 726.2: the initiative's own ability needs no watcher.
        if mark.name != MarkName::Initiative && !self.watched(EventAct::GainsMark) {
            return Ok(());
        }
        let (what, who) = match holder {
            AttachmentHost::Object(object) => (Some(self.after.object_before(object)?.into()), by),
            AttachmentHost::Player { player } => (None, player),
        };
        out.push(
            Deed {
                who: Some(who),
                what,
                proof: Proof::Mark(mark),
                ..Deed::of(EventAct::GainsMark)
            }
            .into(),
        );
        Ok(())
    }

    /// CR 603.2e, 701.26a-b: a committed change. Entry tapped, a tap of a
    /// tapped object, a stun counter's replaced untap and mana reversal have
    /// none.
    fn tap(
        &self,
        object: ObjectId,
        tapped: bool,
        member: &EventId,
        occurrence: Option<&OccurrenceResult>,
        out: &mut Vec<Bundle>,
    ) -> Result<(), String> {
        let act = if tapped {
            EventAct::BecomesTapped
        } else {
            EventAct::BecomesUntapped
        };
        if !self.watched(act) {
            return Ok(());
        }
        let current = self.after.current(object)?;
        if !current.present_on_battlefield() || current.tapped != tapped {
            return Ok(());
        }
        let mut deed = Deed {
            what: Some(self.after.object_before(object)?.into()),
            member: Some(member.clone()),
            ..Deed::of(act)
        };
        if let Some(paid) = occurrence.and_then(|one| one.actual.contribution.as_ref())
            && let Some((payment, source)) = paid.witness(self.after, member)?
        {
            deed.other = Some(source.into());
            deed.proof = Proof::Payment(payment);
        }
        out.push(deed.into());
        Ok(())
    }

    /// CR 508.1f-m, 508.2a-b, 508.3a, 508.4, 603.2c,g: only the completed,
    /// validated declaration is an attack event. Each attacker is seen as it
    /// was just before it.
    fn attacks<'m>(
        &self,
        occurrence: &OccurrenceResult,
        taps: &mut std::iter::Peekable<impl Iterator<Item = (ObjectId, bool, &'m EventId)>>,
        out: &mut Vec<Bundle>,
    ) -> Result<(), String> {
        let after = self.after;
        let active =
            (self.before.state.rules.active).ok_or("attack declaration has no active player")?;
        let mut declared = Vec::with_capacity(occurrence.actual.attacks.len());
        // CR 508.1k, 508.1m, 506.5, 702.149a, 702.105a: only the actual
        // attackers count. Power and life read the completed declaration,
        // after its costs and taps.
        let life = |p: PlayerId| &after.state.rules.players[p.0 as usize].life;
        let most_life = after.apnap_players().into_iter().map(life).max();
        for (attacker, defender, planeswalker) in &occurrence.actual.attacks {
            let current = after.object_before(*attacker)?;
            if current.controller != active || !current.characteristics.has_type(CardKind::Creature)
            {
                continue;
            }
            // CR 508.1b, 508.3a, 508.5, 506.4c: keep the announced destination
            // even if payment removed the planeswalker from combat before the
            // declaration settled.
            let defender = match planeswalker {
                Some(object) => AttackDestination::Planeswalker {
                    object: *object,
                    controller: *defender,
                },
                None => AttackDestination::Player {
                    player: *defender,
                    marks: after.player(*defender).marks.clone(),
                    most_life: after.is_live(*defender) && most_life == Some(life(*defender)),
                },
            };
            declared.push(DeclaredAttacker {
                attacker: current,
                defender,
            });
        }
        let power = |row: &DeclaredAttacker| row.attacker.characteristics.power.clone();
        let greatest = declared.iter().filter_map(power).max();
        for row in &declared {
            let attacker = row.attacker.object;
            // Consume only the declaration's CR 508.1f taps.
            if let Some((_, _, member)) =
                taps.next_if(|&(object, tapped, _)| object == attacker && tapped)
            {
                self.tap(attacker, true, member, None, out)?;
            }
            let there = |other: &&DeclaredAttacker| other.defender == row.defender;
            let facts = self.before.object_before(attacker)?;
            out.push(
                Deed {
                    who: Some(facts.controller),
                    whom: Some(row.defender.defending_player()),
                    what: Some(facts.into()),
                    proof: Proof::Attack {
                        defender: row.defender.clone(),
                        alone: declared.len() == 1,
                        alone_there: matches!(row.defender, AttackDestination::Player { .. })
                            && declared.iter().filter(there).count() == 1,
                        outpowered: power(row).is_some_and(|own| Some(own) < greatest),
                    },
                    ..Deed::of(EventAct::Attacks)
                }
                .into(),
            );
        }
        declarations(active, declared.clone(), false, out);
        if !declared.is_empty() {
            out.push(declaration(active, declared, false, false).into());
        }
        Ok(())
    }

    /// CR 509.1h, 509.3g, 802.4: one declaration for each actual defending
    /// player. A previously blocked attacker stays blocked. Those that attack
    /// one player or one planeswalker are also one event (CR 603.2c).
    fn unblocked(&self, player: PlayerId, out: &mut Vec<Bundle>) -> Result<(), String> {
        let after = self.after;
        let mut rows = vec![];
        for attack in &after.state.rules.combat {
            if attack.defender != player || attack.blocked {
                continue;
            }
            let attacker = after.object_before(attack.attacker)?;
            let defender = match attack.planeswalker {
                Some(object) => AttackDestination::Planeswalker {
                    object,
                    controller: player,
                },
                None => AttackDestination::Player {
                    player,
                    most_life: false,
                    marks: after.player(player).marks.clone(),
                },
            };
            out.push(
                Deed {
                    who: Some(attacker.controller),
                    whom: Some(player),
                    what: Some(attacker.clone().into()),
                    proof: Proof::Attack {
                        defender: defender.clone(),
                        alone: false,
                        alone_there: false,
                        outpowered: false,
                    },
                    ..Deed::of(EventAct::AttacksUnblocked)
                }
                .into(),
            );
            rows.push(DeclaredAttacker { attacker, defender });
        }
        if let Some(active) = rows.first().map(|row| row.attacker.controller) {
            declarations(active, rows, true, out);
        }
        Ok(())
    }

    /// CR 120.4b, 120.8, 510.2, 603.2g, 615.6: only positive published hits
    /// are damage dealt by a source.
    fn damage(&self, member: &Actual, out: &mut Vec<Bundle>) -> Result<(), String> {
        let Some(Facet::Damage {
            transaction,
            kind,
            hit,
            resolving_source,
            ..
        }) = member.facet(FacetKind::Damage)
        else {
            return Ok(());
        };
        if hit.amount <= Quantity::zero() {
            return Ok(());
        }
        let source = self.after.damage_dealer(hit, resolving_source.as_deref())?;
        let (other, whom) = match hit.recipient {
            DamageRecipient::Player { player } => (None, Some(player)),
            // CR 603.10: the damaged permanent before state-based actions.
            DamageRecipient::Permanent { object } if self.watched(EventAct::DealsDamage) => {
                (Some(thing(self.after, object, Zone::Battlefield)?), None)
            }
            DamageRecipient::Permanent { .. } => (None, None),
        };
        out.push(Bundle {
            deeds: vec![Deed {
                what: Some(source.into()),
                other,
                whom,
                much: Some(hit.amount.clone()),
                member: Some(member.id.clone()),
                proof: Proof::Hit {
                    kind: *kind,
                    transaction: *transaction,
                    hit: hit.clone(),
                },
                ..Deed::of(EventAct::DealsDamage)
            }],
            group: member.group.clone(),
        });
        Ok(())
    }

    fn player_acts(
        &self,
        occurrence: &OccurrenceResult,
        member: &Actual,
        out: &mut Vec<Bundle>,
    ) -> Result<(), String> {
        let id = Some(member.id.clone());
        if let Some(Facet::Draw {
            player,
            status: DrawStatus::Completed,
        }) = member.facet(FacetKind::Draw)
        {
            out.push(
                Deed {
                    who: Some(*player),
                    member: id.clone(),
                    ..Deed::of(EventAct::Draws)
                }
                .into(),
            );
        }
        if let Some(&Facet::StaticApplied { object, ability }) =
            member.facet(FacetKind::StaticApplied)
        {
            let zone = self.after.current(object)?.zone;
            out.push(
                Deed {
                    what: Some(Thing::Named { object, zone }),
                    member: id.clone(),
                    proof: Proof::Link(ability),
                    ..Deed::of(EventAct::StaticApplied)
                }
                .into(),
            );
        }
        if let Some(Facet::Did {
            player,
            action,
            completion,
        }) = member.facet(FacetKind::Did)
            && self.watched(*action)
        {
            let completion = completion.as_deref();
            // CR 603.10, 608.2h: the current incarnation, or its last
            // battlefield appearance.
            let what = match completion.and_then(CompletedAction::object) {
                Some(start) => Some(Thing::from(match self.after.current(start.object) {
                    Ok(now) if now.present_on_battlefield() => {
                        self.after.object_before(start.object)?
                    }
                    _ => start.clone(),
                })),
                None => None,
            };
            let looked = (occurrence.actual.library.as_ref())
                .filter(|_| *action == EventAct::Scries)
                .map(|seen| Quantity::from((seen.top.len() + seen.bottom.len()) as i64));
            out.push(
                Deed {
                    who: Some(*player),
                    what,
                    much: looked,
                    member: id,
                    proof: (completion.and_then(CompletedAction::chosen))
                        .map_or(Proof::None, Proof::Chose),
                    ..Deed::of(*action)
                }
                .into(),
            );
        }
        Ok(())
    }

    /// CR 701.3a, d, 603.10c: what this occurrence attached, and what it
    /// unattached by moving the attachment or its host or by detaching it.
    fn attachments(
        &self,
        occurrence: &OccurrenceResult,
        out: &mut Vec<Bundle>,
    ) -> Result<(), String> {
        let actual = &occurrence.actual;
        let mut pair = |act, game: &RulesTxn, attachment, host| {
            out.push(
                Deed {
                    what: Some(game.object_before(attachment)?.into()),
                    other: Some(game.object_before(host)?.into()),
                    ..Deed::of(act)
                }
                .into(),
            );
            Ok::<_, String>(())
        };
        let mut ended: Vec<ObjectId> = vec![];
        if let Some(change) = &actual.attachment
            && change.previous != change.target
            && let Some(object) =
                (actual.object).or_else(|| actual.moves().next().map(|moved| moved.successor))
        {
            ended.extend(change.previous.map(|_| object));
            if let Some(AttachmentHost::Object(host)) = change.target
                && self.watched(EventAct::Attached)
            {
                pair(EventAct::Attached, self.after, object, host)?;
            }
        }
        if !self.watched(EventAct::Unattached) {
            return Ok(());
        }
        let present =
            |game: &RulesTxn, id| game.current(id).is_ok_and(Object::present_on_battlefield);
        let objects = &self.before.state.rules.objects;
        for left in actual.moves().filter(|left| left.from == Zone::Battlefield) {
            ended.push(left.previous);
            // The host's leaving frees each attachment that stays.
            ended.extend(
                (objects.outside_libraries().iter())
                    .filter_map(|card| objects.get(card))
                    .filter(|object| {
                        object.attached_to == Some(AttachmentHost::Object(left.previous))
                            && present(self.after, object.id)
                    })
                    .map(|object| object.id),
            );
        }
        for id in ended {
            let was = self.before.current(id).ok();
            if let Some(host) = was.and_then(|was| was.attached_to?.object())
                && present(self.before, host)
            {
                pair(EventAct::Unattached, self.before, id, host)?;
            }
        }
        Ok(())
    }

    /// CR 603.6a, 603.6c, 603.10a, 111.13: an entry, creation or other move.
    /// CR 731.3: a merged permanent leaves once, and each of its cards is put
    /// into a zone.
    fn moves(&self, member: &Actual, out: &mut Vec<Bundle>) -> Result<(), String> {
        let group = &member.group;
        let mut push = |deeds: Vec<Deed>| {
            if deeds
                .iter()
                .any(|deed| deed.act.is_some_and(|act| self.watched(act)))
            {
                out.push(Bundle {
                    deeds,
                    group: group.clone(),
                });
            }
        };
        let deed = |act, what| Deed {
            what: Some(what),
            member: Some(member.id.clone()),
            ..Deed::of(act)
        };
        match member.facet(FacetKind::Moved) {
            Some(Facet::Moved { change, .. }) => {
                let parts = change.components.iter().map(|part| Some(part.successor));
                for part in std::iter::once(None).chain(parts) {
                    let moved = Moved {
                        change: change.clone(),
                        part,
                    };
                    if !moved.acts().any(|act| self.watched(act)) {
                        continue;
                    }
                    let mut deeds = vec![];
                    for act in moved.acts() {
                        let what = if act.looks_back() {
                            thing(self.before, change.previous, change.from)?
                        } else {
                            let id = moved.part.unwrap_or(change.successor);
                            thing(self.after, id, change.destination)?
                        };
                        deeds.push(Deed {
                            moved: Some(Box::new(moved.clone())),
                            ..deed(act, what)
                        });
                    }
                    push(deeds);
                }
            }
            // CR 800.4a: a departed player's permanents leave the game.
            Some(Facet::LeftGame {
                object,
                prior: Some(_),
                ..
            }) => {
                let acts = [EventAct::Leaves, EventAct::LeavesWithoutDying];
                if acts.into_iter().any(|act| self.watched(act)) {
                    let gone = thing(self.before, *object, Zone::Battlefield)?;
                    push(acts.map(|act| deed(act, gone.clone())).into());
                }
            }
            Some(_) => {}
            // CR 111.1, 111.13: a created token enters without a zone move.
            None => {
                let acts = [EventAct::Enters, EventAct::IsCreated];
                if let Some(token) = member.entrant()
                    && acts.into_iter().any(|act| self.watched(act))
                {
                    let token = thing(self.after, token, Zone::Battlefield)?;
                    push(acts.map(|act| deed(act, token.clone())).into());
                }
            }
        }
        Ok(())
    }

    /// CR 709.5h: a Room entering with a door unlocked unlocks it then;
    /// phasing in is no move and unlocks nothing.
    fn entered_unlocked(&self, member: &Actual, out: &mut Vec<Bundle>) -> Result<(), String> {
        if let Some(change) = member.zone_change()
            && change.destination == Zone::Battlefield
            && let Ok(entrant) = self.after.current(change.successor)
        {
            for half in entrant.marks.halves() {
                let holder = AttachmentHost::Object(entrant.id);
                self.mark(holder, Mark::unlocked(half), entrant.controller, out)?;
            }
        }
        Ok(())
    }

    fn blocks(
        &mut self,
        occurrence: &OccurrenceResult,
        out: &mut Vec<Bundle>,
    ) -> Result<(), String> {
        let (before, after) = (self.before, self.after);
        for &(blocker, attacker) in &occurrence.actual.blocks {
            let attack = |game: &'a RulesTxn| {
                (game.state.rules.combat.iter()).find(move |a| a.attacker == attacker)
            };
            let was = attack(before);
            let now = attack(after)
                .filter(|a| a.blocked && a.blockers.contains(&blocker))
                .ok_or("unestablished blocking pair")?;
            if was.is_some_and(|a| a.blockers.contains(&blocker))
                || !self.pairs.insert((blocker, attacker))
            {
                continue;
            }
            // A new incarnation entering blocking never "blocks". An effect
            // assigning an existing creature uses its pre-event status.
            let entering = (occurrence.actual.moves())
                .any(|m| m.successor == blocker && m.destination == Zone::Battlefield);
            let one = |facts: &ObjectBefore| Some(Thing::from(facts.clone()));
            let b = if entering { after } else { before }.object_before(blocker)?;
            let a = before.object_before(attacker)?;
            // CR 509.3f: creatures of one block, each as it was declared.
            let declared = |ids: &mut dyn Iterator<Item = ObjectId>| {
                (ids.filter(|id| before.current(*id).is_ok()))
                    .map(|id| before.object_before(id))
                    .collect::<Result<Vec<_>, _>>()
                    .map(Proof::Opposed)
            };
            if !entering {
                out.push(
                    Deed {
                        what: one(&b),
                        other: one(&a),
                        ..Deed::of(EventAct::BlocksCreature)
                    }
                    .into(),
                );
            }
            out.push(
                Deed {
                    what: one(&a),
                    other: one(&b),
                    ..Deed::of(EventAct::BecomesBlockedByCreature)
                }
                .into(),
            );
            if !entering
                && !before.state.rules.blocking_creatures.contains(&blocker)
                && self.blockers.insert(blocker)
            {
                let combat = &after.state.rules.combat;
                let blocked = combat.iter().filter(|a| a.blockers.contains(&blocker));
                out.push(
                    Deed {
                        what: one(&b),
                        proof: declared(&mut blocked.map(|a| a.attacker))?,
                        ..Deed::of(EventAct::Blocks)
                    }
                    .into(),
                );
            }
            if was.is_some_and(|old| !old.blocked) && self.attackers.insert(attacker) {
                out.push(
                    Deed {
                        what: one(&a),
                        whom: Some(now.defender),
                        proof: declared(&mut now.blockers.iter().copied())?,
                        ..Deed::of(EventAct::BecomesBlocked)
                    }
                    .into(),
                );
            }
        }
        Ok(())
    }

    /// CR 120.3, 603.2c: each permanent dealt positive damage by this
    /// simultaneous event, once however many sources dealt it.
    fn damaged(&self, members: &[Actual], out: &mut Vec<Bundle>) -> Result<(), String> {
        if !self.watched(EventAct::IsDealtDamage) {
            return Ok(());
        }
        let mut totals: Vec<(DamageKind, ObjectId, Quantity)> = Vec::new();
        for member in members {
            if let Some(Facet::Damage { kind, hit, .. }) = member.facet(FacetKind::Damage)
                && let DamageRecipient::Permanent { object } = hit.recipient
            {
                match totals.iter_mut().find(|(_, seen, _)| *seen == object) {
                    Some((_, _, total)) => total.add(&hit.amount),
                    None => totals.push((*kind, object, hit.amount.clone())),
                }
            }
        }
        for (kind, object, amount) in totals {
            if (self.before.current(object)).is_ok_and(Object::present_on_battlefield) {
                out.push(
                    Deed {
                        what: Some(self.before.object_before(object)?.into()),
                        much: Some(amount),
                        proof: Proof::Damaged(kind),
                        ..Deed::of(EventAct::IsDealtDamage)
                    }
                    .into(),
                );
            }
        }
        Ok(())
    }

    /// CR 701.9a, 701.17a, 701.21a, 702.29d: the action and the move share
    /// one member.
    fn zone_action(
        &self,
        member: &Actual,
        members: &[Actual],
        out: &mut Vec<Bundle>,
    ) -> Result<(), String> {
        let id = Some(member.id.clone());
        let deed = match member.facet(FacetKind::ZoneAction) {
            Some(Facet::ZoneAction(ZoneAction::Sacrifice { player }))
                if self.watched(EventAct::Sacrifices) =>
            {
                let (prior, _) = member.departure().ok_or("missing sacrifice prior")?;
                Some(Deed {
                    who: Some(*player),
                    what: Some(prior.clone().into()),
                    member: id.clone(),
                    proof: self.performing(&member.cause)?,
                    ..Deed::of(EventAct::Sacrifices)
                })
            }
            Some(Facet::ZoneAction(ZoneAction::Discard { player, cycled }))
                if self.watched(EventAct::Discards) =>
            {
                let change = member.zone_change().ok_or("missing discard movement")?;
                Some(Deed {
                    who: Some(*player),
                    what: Some(thing(self.after, change.successor, change.destination)?),
                    moved: Some(Box::new(Moved {
                        change: change.clone(),
                        part: None,
                    })),
                    member: id.clone(),
                    // CR 602.2b: the ability being paid for is on top.
                    x: match cycled {
                        true => self.after.top()?.declaration.x.clone(),
                        false => None,
                    },
                    proof: Proof::Discard {
                        cycled: *cycled,
                        cause: match &member.cause {
                            BatchCause::Instruction { player, .. } => Some(*player),
                            _ => None,
                        },
                    },
                    ..Deed::of(EventAct::Discards)
                })
            }
            _ => None,
        };
        out.extend(deed.map(|deed| Bundle {
            deeds: vec![deed],
            group: member.group.clone(),
        }));
        // CR 701.17a,c, 603.2c: a mill action that moved a card, each read
        // where it was put.
        if let Some(Facet::Mill { player, .. }) = member.facet(FacetKind::Mill)
            && self.watched(EventAct::Mills)
        {
            let cards = (members.iter().filter_map(Actual::zone_change))
                .filter(|moved| moved.from == (Zone::Library { owner: *player }))
                .filter(|moved| matches!(moved.destination, Zone::Graveyard { .. } | Zone::Exile))
                .map(|moved| thing(self.after, moved.successor, moved.destination))
                .collect::<Result<Vec<_>, _>>()?;
            if !cards.is_empty() {
                out.push(
                    Deed {
                        who: Some(*player),
                        member: id,
                        proof: Proof::Milled(cards),
                        ..Deed::of(EventAct::Mills)
                    }
                    .into(),
                );
            }
        }
        Ok(())
    }

    /// CR 702.110b: the permanent whose keyword action the instruction is part
    /// of, as it was just before the event; none once it has left.
    fn performing(&self, cause: &BatchCause) -> Result<Proof, String> {
        let BatchCause::Instruction { stack_id, .. } = cause else {
            return Ok(Proof::None);
        };
        let binding = (self.after.state.rules.frames.iter().rev()).find_map(|frame| {
            let Frame::Kernel { task } = frame else {
                return None;
            };
            (task.pending_action()).filter(|binding| binding.origin.stack == *stack_id)
        });
        Ok(match binding {
            Some(binding)
                if (self.before.current(binding.participant.object))
                    .is_ok_and(Object::present_on_battlefield) =>
            {
                Proof::During(Box::new(ActionDone {
                    action: binding.action,
                    by: self.before.object_before(binding.participant.object)?,
                }))
            }
            _ => Proof::None,
        })
    }

    /// CR 116.2a, 305.4: the played land's own entry move is the play; a land
    /// an effect puts onto the battlefield isn't played.
    fn land_play(&self, member: &Actual, out: &mut Vec<Bundle>) -> Result<(), String> {
        if let BatchCause::LandPlay { player, source, .. } = &member.cause
            && self.watched(EventAct::PlaysLand)
            && let Some(change) = member.zone_change()
            && change.previous.card == source.card
            && change.previous.incarnation == source.incarnation
            && change.destination == Zone::Battlefield
        {
            out.push(
                Deed {
                    who: Some(*player),
                    what: Some(thing(self.after, change.successor, Zone::Battlefield)?),
                    moved: Some(Box::new(Moved {
                        change: change.clone(),
                        part: None,
                    })),
                    member: Some(member.id.clone()),
                    ..Deed::of(EventAct::PlaysLand)
                }
                .into(),
            );
        }
        Ok(())
    }

    fn mana_and_counters(&self, member: &Actual, out: &mut Vec<Bundle>) -> Result<(), String> {
        // CR 106.12a: one positive production from a permanent's own ability.
        if let Some(Facet::ManaProduced { production, .. }) = member.facet(FacetKind::ManaProduced)
            && self.watched(EventAct::TapsForMana)
            && let Some(activation) = &production.activation
        {
            let mut production = production.clone();
            if let Some(producer) = production.producer.take() {
                out.push(
                    Deed {
                        who: Some(activation.activator),
                        what: Some(Thing::Seen(producer)),
                        member: Some(member.id.clone()),
                        proof: Proof::Mana(production),
                        ..Deed::of(EventAct::TapsForMana)
                    }
                    .into(),
                );
            }
        }
        if let Some(change) = member.counters()
            && let CounterHolder::Object { object, .. } = change.holder
            && change.current != change.previous
        {
            let put = change.current > change.previous;
            let act = if put {
                EventAct::CountersPut
            } else {
                EventAct::CountersRemoved
            };
            // CR 406.3a: nothing asks for counters on a card exiled face down.
            let seen = (self.after.current(object))
                .is_ok_and(|row| row.holds_counters() && row.exiled_face_down.is_none());
            if self.watched(act) && seen {
                let mut much = change.delta();
                if !put {
                    much = change.previous.clone();
                    much.subtract(&change.current);
                }
                out.push(Bundle {
                    deeds: vec![Deed {
                        what: Some(self.after.object_before(object)?.into()),
                        much: Some(much),
                        member: Some(member.id.clone()),
                        proof: Proof::Counters {
                            change: Box::new(change.clone()),
                            ordinal: None,
                        },
                        ..Deed::of(act)
                    }],
                    group: member.group.clone(),
                });
            }
        }
        Ok(())
    }
}

fn declaration(
    player: PlayerId,
    attackers: Vec<DeclaredAttacker>,
    per_defender: bool,
    unblocked: bool,
) -> Deed {
    // CR 508.3e: a planeswalker attack never names its controller here.
    let whom = match attackers.first().map(|row| row.defender.key()) {
        Some(AttackDefenderKey::Player(player)) if per_defender => Some(player),
        _ => None,
    };
    Deed {
        who: Some(player),
        whom,
        proof: Proof::Declaration {
            attackers,
            per_defender,
            unblocked,
        },
        ..Deed::of(EventAct::DeclaresAttack)
    }
}

/// CR 508.3b: a declaration's part for each exact destination.
fn declarations(
    player: PlayerId,
    declared: Vec<DeclaredAttacker>,
    unblocked: bool,
    out: &mut Vec<Bundle>,
) {
    let mut parts: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for row in declared {
        parts.entry(row.defender.key()).or_default().push(row);
    }
    out.extend((parts.into_values()).map(|part| declaration(player, part, true, unblocked).into()));
}

/// CR 615.13: what each prevention effect prevented of the damage this event
/// would have dealt to each player, however many sources would deal it. Damage
/// whose recipient left is neither dealt nor prevented.
fn prevented(group: &DamageGroup, settled: &DamageSettlement, out: &mut Vec<Bundle>) {
    let mut prevented: Vec<(EffectKey, PlayerId, Quantity)> = vec![];
    for (hit, recipient, application) in group.received() {
        let DamageRecipient::Player { player } = recipient else {
            continue;
        };
        if settled.cancelled.contains(&hit.id) || application.prevented <= Quantity::zero() {
            continue;
        }
        let same = |row: &&mut (EffectKey, PlayerId, Quantity)| {
            (row.0, row.1) == (application.effect, player)
        };
        match prevented.iter_mut().find(same) {
            Some((_, _, amount)) => amount.add(&application.prevented),
            None => prevented.push((application.effect, player, application.prevented.clone())),
        }
    }
    out.extend(
        (prevented.into_iter().zip(0..)).map(|((_, player, amount), ordinal)| {
            Bundle::from(Deed {
                whom: Some(player),
                much: Some(amount),
                proof: Proof::Prevented(ordinal),
                ..Deed::of(EventAct::DamagePrevented)
            })
        }),
    );
}

/// CR 119.9, 120.3f: each source's positive life gain is its own event;
/// lifelink gains arrive grouped by source. CR 120.3a, 510.2: the damage one
/// player is dealt at once is one loss.
fn life(members: &[Actual], out: &mut Vec<Bundle>) {
    for member in members {
        if let Some(Facet::Life(change)) = member.facet(FacetKind::Life)
            && change.current != change.previous
        {
            let act = if change.current > change.previous {
                EventAct::GainsLife
            } else {
                EventAct::LosesLife
            };
            out.push(
                Deed {
                    who: Some(change.player),
                    much: Some(change.amount()),
                    member: Some(member.id.clone()),
                    ..Deed::of(act)
                }
                .into(),
            );
        }
    }
}
