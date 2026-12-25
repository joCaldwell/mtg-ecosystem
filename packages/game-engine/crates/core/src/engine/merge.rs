//! CR 702.140, 731.2: a mutating creature spell merging with its target, and
//! which objects a merged permanent's one row stands for.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

impl Object {
    /// CR 731.2: every object this row stands for, topmost first.
    pub(crate) fn components(&self) -> &[ObjectId] {
        components(&self.id, &self.merged)
    }

    /// CR 731.2a, 731.2d: the component whose identity this permanent shows.
    pub(crate) fn top(&self) -> ObjectId {
        self.components()[0]
    }

    /// CR 731.2e-f: whether `part`, one of its components, is face down:
    /// its own, on top or covered, or one turned down with the whole.
    pub(super) fn hides(&self, part: ObjectId) -> bool {
        if part == self.id {
            return self.component_face_down().is_some();
        }
        let turned = self.copy.as_ref().map(CopiedValues::turned_components);
        turned.is_some_and(|turned| turned.contains(&part.card))
    }

    /// CR 731.2e: how that component is face down.
    pub(super) fn component_face_down(&self) -> Option<FaceDown> {
        let covered = || self.copy.as_ref().and_then(CopiedValues::covered);
        self.face_down.or_else(covered)
    }
}

impl ObjectBefore {
    /// CR 731.2: every object this permanent was, topmost first.
    pub(crate) fn components(&self) -> &[ObjectId] {
        components(&self.object, &self.merged)
    }
}

impl history_query::HistoryAppearance {
    /// CR 731.2: every object this was; none for an unsampled one.
    pub(crate) fn components(&self) -> &[ObjectId] {
        match &self.object {
            Some(object) => components(object, &self.merged),
            None => &[],
        }
    }
}

fn components<'a>(own: &'a ObjectId, merged: &'a [ObjectId]) -> &'a [ObjectId] {
    if merged.is_empty() {
        std::slice::from_ref(own)
    } else {
        merged
    }
}

impl RulesTxn {
    /// CR 731.2d: a merged permanent is a token only if its topmost
    /// component is one.
    #[inline]
    pub(crate) fn is_token_card(&self, components: &[ObjectId]) -> bool {
        is_token_card(self, components)
    }

    /// CR 903.3c: the player whose commander is one of `components`.
    #[inline]
    pub(crate) fn commander_of(&self, components: &[ObjectId]) -> Option<PlayerId> {
        commander_of(self, components)
    }

    /// CR 903.3c, 903.10a: every commander card among `components`.
    #[inline]
    pub(super) fn commander_cards(&self, components: &[ObjectId]) -> Vec<CardId> {
        commander_cards(self, components)
    }

    /// Whether `id`'s card rightly has no row of its own: a token or copy
    /// that ceased to exist, a card whose owner left, or one that has since
    /// become part of a merged permanent (CR 731.2).
    #[inline]
    pub(super) fn is_rowless(&self, id: ObjectId) -> bool {
        is_rowless(self, id)
    }

    #[inline]
    pub(super) fn begin_merge(&mut self, frame: Resolving) -> Result<(), RuleError> {
        begin_merge(self, frame)
    }

    #[inline]
    pub(super) fn merge_place_request(
        &self,
        frame: &Resolving,
    ) -> Result<Option<Decision<Rules>>, String> {
        merge_place_request(self, frame)
    }

    #[inline]
    pub(super) fn merge_place_step(&mut self, frame: Resolving) -> Result<(), String> {
        merge_place_step(self, frame)
    }
}

fn is_token_card(txn: &RulesTxn, components: &[ObjectId]) -> bool {
    components
        .first()
        .is_some_and(|top| txn.state.rules.tokens.contains_key(&top.card))
}
fn commander_of(txn: &RulesTxn, components: &[ObjectId]) -> Option<PlayerId> {
    let commanders = &txn.state.rules.commanders;
    components.iter().find_map(|id| commanders.owner(id.card))
}
fn commander_cards(txn: &RulesTxn, components: &[ObjectId]) -> Vec<CardId> {
    let commanders = &txn.state.rules.commanders;
    let cards = components.iter().map(|id| id.card);
    cards
        .filter(|&card| commanders.history(card).is_some())
        .collect()
}

fn is_rowless(txn: &RulesTxn, id: ObjectId) -> bool {
    let rules = &txn.state.rules;
    !rules.objects.contains_key(&id.card)
        && (rules.tokens.contains_key(&id.card)
            || (rules.cards.get(&id.card)).is_some_and(|card| !txn.is_live(card.owner))
            || rules.objects.values().any(|row| {
                (row.merged.iter())
                    .any(|part| part.card == id.card && part.incarnation > id.incarnation)
            }))
}

/// The spell `frame` resolves and the creature it merges with; none once
/// either has left (CR 608.2b, 800.4a).
pub(super) fn merging(
    txn: &RulesTxn,
    frame: &Resolving,
) -> Result<Option<(ObjectId, ObjectId)>, String> {
    let entry = txn.entry(frame.stack_id)?;
    let program = txn.program_for(entry)?;
    if program.resolution != SpellResolution::Merge
        || frame.cursor as usize != program.instructions.len()
        || frame.legal_targets != [[true]]
    {
        return Err("no merging spell is resolving".into());
    }
    let host = merge_host(entry).ok_or("a merging spell has one target")?;
    let spell = entry.source_id()?;
    Ok((txn.current(spell).is_ok()
        && (txn.current(host)).is_ok_and(Object::present_on_battlefield))
    .then_some((spell, host)))
}

/// CR 702.140a: the creature a mutating spell targets.
fn merge_host(entry: &StackInstance) -> Option<ObjectId> {
    let mut picks = entry.targets.iter();
    let host = picks.next()?.target.object();
    host.filter(|_| picks.next().is_none())
}

/// CR 702.140c: its controller chooses where the spell merges.
fn begin_merge(txn: &mut RulesTxn, frame: Resolving) -> Result<(), RuleError> {
    if merging(txn, &frame)?.is_none() {
        // CR 702.140b, 608.3b: the creature spell resolves on its own.
        return txn.finish_spell(frame.stack_id, true);
    }
    txn.rules_mut().frame = Frame::ResolutionChoice {
        frame,
        choice: ResolutionChoice::MergePlace,
    };
    Ok(())
}

fn merge_place_request(
    txn: &RulesTxn,
    frame: &Resolving,
) -> Result<Option<Decision<Rules>>, String> {
    let controller = txn.entry(frame.stack_id)?.controller;
    Ok(merging(txn, frame)?.map(|_| {
        txn.pick(
            controller,
            Reason::ChooseValue {
                kind: ChooseValueKind::Instruction,
            },
            (0..PLACES.len() as u8)
                .map(|index| Candidate::Instruction { index })
                .collect(),
            1,
            1,
        )
    }))
}

/// The places a merging object can take, as a decision indexes them.
pub(super) const PLACES: [&str; 2] = ["On top", "On the bottom"];

fn merge_place_step(txn: &mut RulesTxn, frame: Resolving) -> Result<(), String> {
    let Some((spell, host)) = merging(txn, &frame)? else {
        txn.rules_mut().frame = Frame::Resolve { frame };
        return Ok(());
    };
    let input = txn.rules_mut().pending.take();
    let input = input.ok_or("missing merge place")?;
    let Candidate::Instruction { index } = input.one()? else {
        return Err("expected a merge place".into());
    };
    let over = *index == 0;
    let id = frame.stack_id;
    let player = txn.entry(id)?.controller;
    txn.commit_batch(
        BatchCause::SpellCompletion {
            stack_id: id,
            player,
            source: spell,
            resolved: true,
        },
        EventGroup::Occurrence {
            proposed: ProposedEvent::Mutate {
                object: host,
                spell,
                over,
            },
        },
    )?;
    let index = txn
        .resolving_entry_index(id)?
        .ok_or("missing merging spell")?;
    txn.unstack(index)?;
    Ok(txn.complete_spell_resolution(id, true)?)
}

/// CR 731.2: `part` becomes one more component of the permanent `object`,
/// and its own row goes. Nothing is recorded as having happened.
pub(super) fn join(
    txn: &mut RulesTxn,
    object: ObjectId,
    part: ObjectId,
    over: bool,
    prior: Option<&RulesTxn>,
) -> Result<(), String> {
    let timestamp = txn.allocate_timestamp(prior)?;
    let host = txn.current(object)?;
    // CR 731.2e: a face-up component on top turns the permanent face up,
    // which is not turning it face up; what it covers stays face down.
    let covered = host.face_down.filter(|_| over);
    let copy = copiable_identity::merge_values(txn, host, part, over, covered, timestamp)?;
    let rules = txn.rules_mut();
    rules.objects.remove(&part.card);
    let row = rules
        .objects
        .get_mut(&object.card)
        .ok_or("missing merging permanent")?;
    row.copy = Some(copy);
    if covered.is_some() {
        row.face_down = None;
    }
    if row.merged.is_empty() {
        row.merged.push(object);
    }
    let place = if over { 0 } else { row.merged.len() };
    row.merged.insert(place, part);
    Ok(())
}

/// CR 731.2b-c, 702.140c: the spell's row goes; the permanent stays the
/// object it was, with one more component.
pub(super) fn apply(
    txn: &mut RulesTxn,
    object: ObjectId,
    spell: ObjectId,
    over: bool,
    movement: MoveContext<'_>,
) -> Result<EventFacts, String> {
    let host = txn.current(object)?;
    let stack = movement
        .completing_spell
        .ok_or("a merge outside its spell's resolution")?;
    let entry = txn.entry(stack)?;
    if !host.present_on_battlefield()
        || txn.current(spell)?.zone != Zone::Stack
        || entry.source != Some(spell)
        || merge_host(entry) != Some(object)
        || txn.program_for(entry)?.resolution != SpellResolution::Merge
    {
        return Err("a merge needs its resolving spell and target".into());
    }
    txn.retain_source_lki(spell, false)?;
    txn.remove_object_bound_effects(spell);
    join(txn, object, spell, over, movement.prior)?;
    // CR 400.7a, 702.140f: what changed the spell goes on changing what it
    // became part of.
    txn.carry_spell_changes(spell, object)?;
    txn.record_event(Event::Mutated {
        object,
        component: spell,
        over,
    })?;
    Ok(EventFacts {
        object: Some(object),
        ..Default::default()
    })
}
