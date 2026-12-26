//! Phasing out a set of permanents and their return timing. Phasing uses
//! exact battlefield incarnations (CR 502.1, 702.26a, 702.26d, 702.26g–i,
//! 702.26k, 702.26n).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// Rule-owned projection of phased-out incarnations. Each indirect member is
/// tied to its parent, even when the instruction also selected it directly.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PhasingSchedule {
    members: BTreeMap<ObjectId, PhaseReturn>,
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum PhaseReturn {
    Direct {
        controller_at_phase_out: PlayerId,
        /// CR 702.26n: that player left, and their next turn would have begun
        /// by now, so it phases in during the next untap step, whoever's.
        due: bool,
    },
    /// CR 702.26g: phased out with `attached_to`, a phased-out host that
    /// still exists, and phases in with it.
    Indirect { attached_to: ObjectId },
    /// CR 702.26g, 702.26k: phased out indirectly, and the host has since
    /// left the battlefield. It holds no reference to the host and never
    /// phases in; it leaves the game with its own owner.
    Stranded,
}

impl PhasingSchedule {
    /// Construct the simultaneous status transition from one unmodified game
    /// state: each selected permanent and, by CR 702.26g, every attachment
    /// on one of them. A member selected with its host phases out
    /// indirectly (702.26h). Every selected object must be a present
    /// battlefield incarnation.
    fn phase_out(
        &self,
        game: &RulesTxn,
        objects: &[ObjectId],
    ) -> Result<Vec<(ObjectId, PhaseReturn)>, String> {
        let mut direct = BTreeSet::new();
        for &id in objects {
            if !game.current(id)?.present_on_battlefield() || self.members.contains_key(&id) {
                return Err("phase-out member is not a present permanent".into());
            }
            direct.insert(id);
        }
        let mut attachments = BTreeMap::<ObjectId, Vec<ObjectId>>::new();
        for o in game.state.rules.objects.values() {
            if !o.present_on_battlefield() || self.members.contains_key(&o.id) {
                continue;
            }
            if let Some(parent) = o.attached_to.and_then(AttachmentHost::object) {
                attachments.entry(parent).or_default().push(o.id);
            }
        }
        let mut selected = direct.clone();
        let mut frontier: Vec<_> = direct.into_iter().collect();
        while let Some(id) = frontier.pop() {
            if let Some(children) = attachments.get(&id) {
                for &child in children {
                    if selected.insert(child) {
                        frontier.push(child);
                    }
                }
            }
        }
        let mut changes = BTreeMap::new();
        for &id in &selected {
            let o = game.current(id)?;
            let status = match o.attached_to.and_then(AttachmentHost::object) {
                Some(parent) if selected.contains(&parent) => PhaseReturn::Indirect {
                    attached_to: parent,
                },
                _ => PhaseReturn::Direct {
                    controller_at_phase_out: o.controller,
                    due: false,
                },
            };
            changes.insert(id, status);
        }
        for &id in &selected {
            let mut path = BTreeSet::new();
            let mut current = id;
            while let Some(PhaseReturn::Indirect { attached_to }) = changes.get(&current) {
                if !path.insert(current) {
                    return Err("cyclic phasing attachment selection".into());
                }
                current = *attached_to;
            }
        }
        Ok(changes.into_iter().collect())
    }

    /// CR 502.1, 702.26a: what `active` controlled as it phased out phases in
    /// during their untap step. CR 702.26n: so does what is due, or becomes so
    /// as the turn begins (`TurnAdvance::began`).
    fn returning(
        &self,
        game: &RulesTxn,
        active: Option<PlayerId>,
        began: &[PlayerId],
    ) -> Vec<ObjectId> {
        let mut attachments = BTreeMap::<ObjectId, Vec<ObjectId>>::new();
        let mut ready = BTreeSet::new();
        for (&id, &status) in &self.members {
            if game.zone(id) != Some(Zone::Battlefield) {
                continue;
            }
            match status {
                PhaseReturn::Direct {
                    controller_at_phase_out: player,
                    due,
                } if due || active == Some(player) || began.contains(&player) => {
                    ready.insert(id);
                }
                PhaseReturn::Indirect { attached_to } => {
                    attachments.entry(attached_to).or_default().push(id)
                }
                _ => {}
            }
        }
        let mut frontier: Vec<_> = ready.iter().copied().collect();
        while let Some(parent) = frontier.pop() {
            if let Some(children) = attachments.get(&parent) {
                for &id in children {
                    if ready.insert(id) {
                        frontier.push(id);
                    }
                }
            }
        }
        ready.into_iter().collect()
    }
}

impl RulesTxn {
    #[inline]
    pub(super) fn installed_phasing(&self) -> PhasingSchedule {
        installed_phasing(self)
    }

    #[inline]
    pub(super) fn validate_phasing_state(&self) -> Result<(), String> {
        validate_phasing_state(self)
    }

    /// CR 702.26g, h: the members one phase-out of `objects` changes, with
    /// their statuses. Access, touched objects and the apply all read it.
    #[inline]
    pub(super) fn phase_out_members(
        &self,
        objects: &[ObjectId],
    ) -> Result<Vec<(ObjectId, PhaseReturn)>, String> {
        phase_out_members(self, objects)
    }

    /// CR 702.26g, 702.26k: `host`, a phased-out permanent, is leaving the
    /// battlefield (its owner left the game, or CR 800.4a/c exiled it).
    /// Every attachment phased out indirectly with it stays phased out with
    /// no host. Both applies that end a battlefield incarnation, a move and
    /// leaving the game, call this.
    #[inline]
    pub(super) fn strand_indirect_members(&mut self, host: ObjectId) {
        strand_indirect_members(self, host)
    }

    /// CR 702.26i: whether `object`, phased out directly, will phase in
    /// unattached because its host has gone.
    #[inline]
    pub(super) fn lost_host(&self, object: &Object) -> bool {
        lost_host(self, object)
    }

    #[inline]
    pub(super) fn apply_phase_out(&mut self, objects: &[ObjectId]) -> Result<EventFacts, String> {
        let phased = self.phase_out_members(objects)?;
        apply_members(self, &phased, &[])?;
        self.settle_relations()?;
        Ok(EventFacts {
            phased,
            ..Default::default()
        })
    }

    /// Test boards phase permanents out through the same event, committed
    /// as a fixture batch.
    #[cfg(feature = "testkit")]
    #[inline]
    pub(crate) fn phase_out_permanents(
        &mut self,
        objects: &[ObjectId],
    ) -> Result<CommittedBatch, String> {
        phase_out_permanents(self, objects)
    }
}

/// CR 502.1, 702.26a, g–h: both directions use the same snapshot.
/// Returning grantors cannot change which permanents phase out this step.
pub(super) fn at_untap(
    txn: &mut RulesTxn,
    began: &[PlayerId],
    facts: &mut EventFacts,
) -> Result<Vec<ObjectId>, String> {
    let rules = &txn.state.rules;
    let schedule = txn.installed_phasing();
    let returning = schedule.returning(txn, rules.active, began);
    let mut direct = vec![];
    for card in rules.battlefield_cards() {
        let object = &rules.objects[card];
        if Some(object.controller) == rules.active
            && object.present_on_battlefield()
            && txn.has_keyword(object.id, KeywordAbility::Phasing)?
        {
            direct.push(object.id);
        }
    }
    if !direct.is_empty() {
        facts.phased = schedule.phase_out(txn, &direct)?;
    }
    if !facts.phased.is_empty() || !returning.is_empty() {
        apply_members(txn, &facts.phased, &returning)?;
        txn.settle_relations()?;
    }
    Ok(returning)
}

/// CR 702.26n: a turn of each player in `began` would have begun, but no untap
/// step begins with it. What a departed one controlled waits for the next.
pub(super) fn mark_due(txn: &mut RulesTxn, began: &[PlayerId]) {
    let departed: Vec<_> = (began.iter().copied())
        .filter(|player| !txn.is_live(*player))
        .collect();
    if departed.is_empty() {
        return;
    }
    let waits = |status: &Option<PhaseReturn>| {
        matches!(status, Some(PhaseReturn::Direct {
            controller_at_phase_out,
            due: false,
        }) if departed.contains(controller_at_phase_out))
    };
    txn.rules_mut().objects.mutate_where(
        |o| waits(&o.phased_out),
        |o| {
            if let Some(PhaseReturn::Direct { due, .. }) = &mut o.phased_out {
                *due = true;
            }
        },
    );
}

fn lost_host(txn: &RulesTxn, object: &Object) -> bool {
    matches!(object.phased_out, Some(PhaseReturn::Direct { .. }))
        && object.attached_to.is_some_and(|host| match host {
            AttachmentHost::Object(host) => txn.zone(host) != Some(Zone::Battlefield),
            AttachmentHost::Player { player } => !txn.is_live(player),
        })
}

#[inline]
fn phase_out_members(
    txn: &RulesTxn,
    objects: &[ObjectId],
) -> Result<Vec<(ObjectId, PhaseReturn)>, String> {
    txn.installed_phasing().phase_out(txn, objects)
}
#[inline]
fn strand_indirect_members(txn: &mut RulesTxn, host: ObjectId) {
    let stranded: Vec<CardId> = txn
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.phased_out == Some(PhaseReturn::Indirect { attached_to: host }))
        .map(|o| o.id.card)
        .collect();
    for card in stranded {
        let o = txn
            .rules_mut()
            .objects
            .get_mut(&card)
            .expect("stranded member");
        o.phased_out = Some(PhaseReturn::Stranded);
        o.attached_to = None;
        o.bestowed = false;
        o.reconfigured = false;
        o.attachment_timestamp = None;
    }
}
#[cfg(feature = "testkit")]
#[inline]
fn phase_out_permanents(
    txn: &mut RulesTxn,
    objects: &[ObjectId],
) -> Result<CommittedBatch, String> {
    txn.commit_batch(
        BatchCause::Fixture,
        EventGroup::Simultaneous {
            occurrences: vec![ProposedEvent::PhaseOut {
                objects: objects.to_vec(),
            }],
        },
    )
}

fn installed_phasing(txn: &RulesTxn) -> PhasingSchedule {
    PhasingSchedule {
        members: txn
            .state
            .rules
            .objects
            .values()
            .filter_map(|o| o.phased_out.map(|status| (o.id, status)))
            .collect(),
    }
}
fn validate_phasing_state(txn: &RulesTxn) -> Result<(), String> {
    for object in txn.state.rules.objects.values() {
        let Some(status) = object.phased_out else {
            continue;
        };
        if object.zone != Zone::Battlefield
            || txn.state.rules.blocking_creatures.contains(&object.id)
            || txn
                .state
                .rules
                .combat
                .iter()
                .any(|a| a.attacker == object.id || a.blockers.contains(&object.id))
        {
            return Err("invalid phased-out battlefield or combat membership".into());
        }
        match status {
            PhaseReturn::Direct {
                controller_at_phase_out,
                ..
            } if !txn.seating().has(controller_at_phase_out) => {
                return Err("invalid phasing return seat".into());
            }
            // CR 702.26g: an indirect member's host is a phased-out
            // permanent that still exists.
            PhaseReturn::Indirect { attached_to } => {
                if object.attached_to != Some(AttachmentHost::Object(attached_to)) {
                    return Err("invalid indirect phasing attachment".into());
                }
                let mut seen = BTreeSet::from([object.id]);
                let mut parent = attached_to;
                loop {
                    let host = txn
                        .current(parent)
                        .map_err(|_| "indirectly phased attachment has no host")?;
                    if host.zone != Zone::Battlefield || !seen.insert(parent) {
                        return Err("invalid indirect phasing host".into());
                    }
                    match host.phased_out {
                        Some(PhaseReturn::Indirect { attached_to }) => parent = attached_to,
                        Some(PhaseReturn::Direct { .. } | PhaseReturn::Stranded) => break,
                        None => {
                            return Err("indirectly phased attachment has present host".into());
                        }
                    }
                }
            }
            // CR 702.26g, 702.26k: a stranded member names no host.
            PhaseReturn::Stranded if object.attached_to.is_some() => {
                return Err("stranded phased attachment names a host".into());
            }
            _ => {}
        }
    }
    Ok(())
}
/// CR 702.26b, d, g, h: the closure phases out at once. Every holder of a
/// member's last-known facts is refreshed first (CR 608.2h), so an ability
/// whose source phased out reads it as it last existed.
fn apply_members(
    txn: &mut RulesTxn,
    members: &[(ObjectId, PhaseReturn)],
    ids: &[ObjectId],
) -> Result<(), String> {
    for &(id, _) in members {
        txn.retain_source_lki(id, false)?;
    }
    for &(id, status) in members {
        txn.rules_mut()
            .objects
            .get_mut(&id.card)
            .ok_or("missing phase-out member")?
            .phased_out = Some(status);
        txn.remove_from_combat(id);
    }
    for id in ids {
        let lost_host = txn.lost_host(txn.current(*id)?);
        let returning = txn.rules_mut().objects.get_mut(&id.card).unwrap();
        returning.phased_out = None;
        if lost_host {
            returning.attached_to = None;
            // CR 702.103g.
            returning.bestowed = false;
            returning.reconfigured = false;
            returning.attachment_timestamp = None;
        }
    }
    txn.reconcile_controllers()?;
    for &id in ids {
        last_known::forget_undone(txn.rules_mut(), id);
        tokens::settle_entry(txn, id, tokens::Entry::PhasedIn)?;
    }
    Ok(())
}
