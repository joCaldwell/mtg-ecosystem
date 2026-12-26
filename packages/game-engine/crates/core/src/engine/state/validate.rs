//! The complete structural invariant of a state. A decoded snapshot must
//! satisfy it before replay proves the rest; debug builds also check it after
//! every committed transaction.
use crate::engine::*;

impl RulesTxn {
    #[inline]
    pub(crate) fn validate_stack_links(&self) -> Result<(), RuleError> {
        validate_stack_links(self)
    }

    #[inline]
    pub(crate) fn seats_fit(&self) -> Result<(), RuleError> {
        seats_fit(self)
    }

    pub(crate) fn validate_state(&self) -> Result<(), RuleError> {
        validate_state(self)
    }
}

/// Every list with one place for each seat, or for each seat and member, fits
/// this game's seating. Everything after this may read by seat.
fn seats_fit(txn: &RulesTxn) -> Result<(), RuleError> {
    let (rules, seating) = (&txn.state.rules, txn.seating());
    let tables = [
        rules.players.len(),
        rules.graveyards.len(),
        rules.cast_uses.len(),
        txn.state.knowledge.visibility.len(),
    ];
    let matched = rules.match_state.as_ref().is_none_or(|state| {
        let opening = state.setup.as_ref().map(|setup| setup.players.seating());
        [
            state.library_shuffles.seating(),
            state.random.seat_random.seating(),
            opening.unwrap_or(seating),
        ] == [seating; 3]
    });
    let whole =
        |handles: &[publish::StoredObjectHandle]| handles.len().is_multiple_of(seating.len());
    let mut entries = rules.stack.iter().chain(rules.detached.values());
    let mut effects = rules.effects.iter().chain(&rules.pending_effects);
    if tables.iter().any(|rows| *rows != seating.len())
        || !matched
        || !entries.all(|entry| whole(&entry.effect_source_handles))
        || !effects.all(|e| whole(&e.origin.source_handles) && whole(&e.target_handles))
        || !(rules.pending_triggers.iter()).all(|trigger| whole(&trigger.source_handles))
    {
        return Err("snapshot seating invariant".into());
    }
    Ok(())
}

fn validate_stack_links(txn: &RulesTxn) -> Result<(), RuleError> {
    let rules = &txn.state.rules;
    for (depth, frame) in rules
        .frames
        .iter()
        .chain(std::iter::once(&rules.frame))
        .enumerate()
    {
        if frame.parent().map(|link| link.0) != depth.checked_sub(1) {
            return Err("invalid continuation stack link".into());
        }
    }
    Ok(())
}
/// CR 731.2, 702.140b: a merged permanent lists its own card and every
/// other component once, topmost first, as its values put them; no other
/// component has a row, and one player owns them all.
fn validate_merged(txn: &RulesTxn, object: &Object) -> Result<(), RuleError> {
    let listed: BTreeSet<_> = object.merged.iter().map(|id| id.card).collect();
    let owner = txn.card_owner(object.id.card);
    let cards = object.merged.iter().map(|id| (id.card, id.face));
    let valid = object.zone == Zone::Battlefield
        && object.merged.len() > 1
        && listed.len() == object.merged.len()
        && object.merged.contains(&object.id)
        && object.merged.iter().all(|id| {
            *id == object.id
                || txn.card_owner(id.card) == owner
                    && !txn.state.rules.objects.contains_key(&id.card)
        })
        && CopiedValues::components(
            object.copy.as_ref(),
            (object.id.card, object.id.face),
            object.merged.len() - 1,
        )
        .is_some_and(|(order, _)| cards.eq(order));
    if valid {
        Ok(())
    } else {
        Err("snapshot has an impossible merged permanent".into())
    }
}
/// What one row shows by itself, wherever it is kept: live, or saved with a
/// cast that may be reversed ([`cast_from::CastFrom`]).
pub(in crate::engine) fn validate_object_row(
    txn: &RulesTxn,
    object: &Object,
) -> Result<(), RuleError> {
    let s = &txn.state;
    let num_players = s.rules.players.len();
    let turn_number = s.rules.turn.number;
    // CR 606.3: loyalty counters & used turn.
    if object.loyalty_counters.is_negative()
        || object
            .loyalty_used_turn
            .is_some_and(|turn| turn == 0 || turn > turn_number)
        || (object.zone != Zone::Battlefield
            && (object.loyalty_counters > Quantity::zero() || object.loyalty_used_turn.is_some()))
    {
        return Err("snapshot loyalty invariant".into());
    }
    if !(object.zone == Zone::Battlefield || object.marks.is_empty())
        || !(object.marks).valid(false, |p| usize::from(p.0) < num_players)
    {
        return Err("invalid marks of a permanent".into());
    }
    let physical = txn.physical_definition(object.id.card)?;
    // CR 709.5: a battlefield Room is its whole card.
    if physical.room.is_some()
        && object.zone == Zone::Battlefield
        && object.id.face != CardFace::Front
    {
        return Err("snapshot has an impossible Room".into());
    }
    if object
        .battlefield_entry_turn
        .is_some_and(|turn| object.zone != Zone::Battlefield || turn > turn_number)
    {
        return Err("invalid battlefield entry turn".into());
    }
    if !object.id.face.is_front() {
        if !faces::arrived_admitted(txn, object.id, object.zone == Zone::Battlefield)? {
            return Err("snapshot has an impossible back face for its zone".into());
        }
        let card = txn.copiable_definition(object.id)?;
        if object.exiled_face_down.is_some()
            || match object.zone {
                Zone::Stack => card.spell.is_none(),
                // CR 702.102a: a fused split spell exists only on the stack.
                Zone::Battlefield if object.id.face == CardFace::Fused => true,
                Zone::Battlefield => matches!(
                    card.characteristics.kind,
                    CardKind::Instant | CardKind::Sorcery
                ),
                _ => true,
            }
        {
            return Err("snapshot has an impossible back face for its zone".into());
        }
    }
    if !faces::turns_admitted(txn, object)? {
        return Err("snapshot has an impossible transformed object".into());
    }
    if let Some(origin) = object.face_down {
        let spell = s
            .rules
            .stack
            .iter()
            .any(|entry| entry.kind.is_spell() && entry.source == Some(object.id));
        if !(object.zone == Zone::Battlefield || (object.zone == Zone::Stack && spell))
            || object.exiled_face_down.is_some()
            || object.exile_permission.is_some()
            || object.transforms != 0
            || object.id.face != CardFace::Front
            || s.rules.tokens.contains_key(&object.id.card)
                && !matches!(origin, FaceDown::Turned | FaceDown::Listed(_))
            || match origin {
                FaceDown::Cast | FaceDown::Disguised => {
                    FaceDown::cast(txn, object.id.card, true)? != Some(origin)
                }
                FaceDown::Cloaked
                | FaceDown::Manifested
                | FaceDown::Turned
                | FaceDown::Listed(_) => {
                    object.zone != Zone::Battlefield || origin.definition(txn).is_err()
                }
            }
        {
            return Err("snapshot has an impossible face-down object".into());
        }
    }
    // CR 707.5: only a permanent whose own values enter as a copy is one,
    // and a copied key names a card face.
    if !object.merged.is_empty() {
        validate_merged(txn, object)?;
    }
    if let Some(copy) = &object.copy {
        if !copy.valid(txn) {
            return Err("snapshot has an impossible copy".into());
        }
        let merges = object.merged.len().saturating_sub(1);
        let (_, entered) =
            CopiedValues::components(Some(copy), (object.id.card, object.id.face), merges)
                .ok_or("snapshot merged values disagree with its components")?;
        if (entered.is_some() || object.copy_ends.is_some())
            && (object.zone != Zone::Battlefield
                || !physical.face(object.id.face).is_some_and(|face| {
                    face.static_abilities
                        .iter()
                        .any(|a| matches!(a.effect, StaticEffect::EnterAsCopy { .. }))
                }))
        {
            return Err("snapshot has an impossible copy".into());
        }
        // CR 514.2, 611.2a: an end-of-turn entry copy ends in this turn's
        // cleanup, and only a timed rule leaves no copy behind it.
        if let Some(CopyEnd { then }) = &object.copy_ends
            && (object.battlefield_entry_turn != Some(turn_number)
                || then.as_ref().is_some_and(|then| !then.valid(txn))
                || then.is_none()
                    && !physical
                        .face(object.id.face)
                        .and_then(battlefield_entry::own_entry_copy)
                        .is_some_and(|(_, rule)| {
                            matches!(
                                rule,
                                StaticEffect::EnterAsCopy {
                                    duration: Some(_),
                                    ..
                                }
                            )
                        }))
        {
            return Err("snapshot has an impossible copy end".into());
        }
    } else if object.copy_ends.is_some() {
        return Err("snapshot has an impossible copy end".into());
    }
    history_query::validate_receipt(
        txn,
        object.id,
        object.zone,
        object.completion_costs.as_deref(),
    )?;
    if !kept::valid(object, num_players) {
        return Err("snapshot has an impossible entry choice".into());
    }
    // CR 702.103b, f: only an attached permanent is bestowed. It stays so as a
    // copy of a card without bestow (CR 613.1a, d).
    if object.bestowed && (object.zone != Zone::Battlefield || object.attached_to.is_none()) {
        return Err("snapshot has an impossible bestowed object".into());
    }
    // CR 702.151b: nor is any other called attached that way.
    if object.reconfigured && (object.zone != Zone::Battlefield || object.attached_to.is_none()) {
        return Err("snapshot has an impossible reconfigured object".into());
    }
    if object.exiled_face_down.is_some() && object.zone != Zone::Exile {
        return Err("snapshot has a face-down card outside exile".into());
    }
    if let Some(grant) = object.exile_permission
        && (object.zone != Zone::Exile
            || object.id.face != CardFace::Front
            || grant.player.0 as usize >= num_players
            || !match grant.designation {
                ExileDesignation::Adventure => {
                    grant.action == mtg_contracts::kir::PlayAction::Play
                        && grant.after_turn.is_none()
                        && object.exiled_face_down.is_none()
                }
                ExileDesignation::Foretold
                | ExileDesignation::Plotted
                | ExileDesignation::Warped => {
                    grant.action == mtg_contracts::kir::PlayAction::Cast
                        && grant.after_turn.is_some()
                        && object.exiled_face_down.is_some()
                            == (grant.designation == ExileDesignation::Foretold)
                        && object.controller == grant.player
                }
            }
            || !casting::designates(physical, grant.designation))
    {
        return Err("snapshot has an impossible exile permission".into());
    }
    // CR 702.30a: upkeep control history.
    match object.control_upkeeps {
        Some(n) => {
            if object.zone != Zone::Battlefield
                || s.rules
                    .players
                    .get(object.controller.0 as usize)
                    .is_none_or(|p| n > p.steps.upkeeps())
            {
                return Err("invalid upkeep control history".into());
            }
        }
        None => {
            if object.zone == Zone::Battlefield {
                return Err("invalid upkeep control history".into());
            }
        }
    }
    // CR 614.1c, 702.109a: only a battlefield incarnation entered with any.
    if !object.entered_with.is_empty() && object.zone != Zone::Battlefield {
        return Err("battlefield-only rule grant outside the battlefield".into());
    }
    Ok(())
}
/// The rest of [`validate_object_row`] for a physical card's row.
pub(in crate::engine) fn validate_card_row(txn: &RulesTxn, o: &Object) -> Result<(), RuleError> {
    if !txn.seating().has(o.controller)
        || !txn.seating().has(o.default_controller)
        || !txn.is_live(o.controller)
        || (o.tapped && o.zone != Zone::Battlefield)
        || (o.deathtouch_damage && (o.zone != Zone::Battlefield))
    {
        return Err("snapshot object invariant".into());
    }
    if let Zone::Hand { owner } | Zone::Graveyard { owner } = o.zone
        && Some(owner) != txn.card_owner(o.id.card)
    {
        return Err("snapshot zone-owner invariant".into());
    }
    // CR 304.4, 307.4: no instant or sorcery is ever a permanent.
    if o.zone == Zone::Battlefield
        && matches!(
            txn.copiable_definition(o.id)
                .map_err(|_| "snapshot battlefield definition")?
                .characteristics
                .kind,
            CardKind::Instant | CardKind::Sorcery
        )
    {
        return Err("snapshot instant or sorcery on the battlefield".into());
    }
    Ok(())
}
fn validate_state(txn: &RulesTxn) -> Result<(), RuleError> {
    txn.seats_fit()?;
    replacement::body::validate(txn)?;
    match replacement::body::views(txn).split_first() {
        None => validate_tables(txn),
        // The stack belongs to the work no body started.
        Some((base, bodies)) => {
            for body in bodies.iter().chain([txn]) {
                validate_tasks(body)?;
                body.validate_counter_placement_state()?;
                body.validate_choices_state()?;
                body.validate_commander_state()?;
                body.validate_actions_state()?;
                validate_work(body)?;
            }
            validate_tables(base)
        }
    }
}
fn validate_tasks(txn: &RulesTxn) -> Result<(), RuleError> {
    txn.validate_stack_links()?;
    let rules = &txn.state.rules;
    for (depth, frame) in rules
        .frames
        .iter()
        .chain(std::iter::once(&rules.frame))
        .enumerate()
    {
        if let Frame::Kernel { task } = frame {
            txn.validate_kernel_task(task, depth)?;
        }
    }
    Ok(())
}
/// Everything, read with the installed work as the stack's.
fn validate_tables(txn: &RulesTxn) -> Result<(), RuleError> {
    validate_tasks(txn)?;
    let rules = &txn.state.rules;
    txn.validate_match_state()?;
    txn.validate_phasing_state()?;
    txn.validate_random_outcomes()?;
    txn.validate_votes()?;
    if rules
        .players
        .iter()
        .any(|player| !player.counters.values().all(Quantity::is_positive))
    {
        return Err("snapshot player counter quantity invariant".into());
    }
    let s = &txn.state;
    // An invocation has one owner: its stack entry, or the detached entry
    // of an invocation the frame still resumes (CR 608.2m).
    if s.rules.detached.iter().any(|(id, entry)| {
        entry.id != *id
            || id.0 >= s.rules.next_stack_id
            || s.rules.stack.iter().any(|stacked| stacked.id == *id)
            || !s.rules.resumes(*id)
    }) {
        return Err("snapshot detached invocation ownership invariant".into());
    }
    for entry in s.rules.detached.values() {
        txn.validate_paid_chosen_cost(entry)?;
        payment_receipt::validate(txn, entry)?;
        spell_copy::validate_live_target_update(txn, entry)?;
    }
    let mut unowned = false;
    for (frame, frames) in s.rules.levels() {
        frame.for_each_held(frames, &mut |held| {
            if let frame::Held::Invocation(id) = held {
                unowned |= txn.entry(id).is_err();
            }
        });
    }
    if unowned {
        return Err("snapshot frame names an invocation without an owner".into());
    }
    // Single fused scan over all objects for per-object invariants.
    for object in s.rules.objects.values() {
        validate_object_row(txn, object)?;
    }
    if (s.rules.previous_turn_owner).is_some_and(|p| usize::from(p.0) >= s.rules.players.len()) {
        return Err("snapshot previous turn owner is absent".into());
    }
    let mut unique = BTreeSet::new();
    if !s.rules.players.iter().all(|row| {
        row.marks.valid(true, |_| false)
            && row
                .marks
                .iter()
                .filter(|m| m.name.share() == mtg_contracts::marks::MarkShare::One)
                .all(|m| row.status == PlayerStatus::Live && unique.insert(m.name))
    }) {
        return Err("invalid marks of a player".into());
    }
    // CR 113.7a, 701.27g: an ability's face and transform baseline name
    // a face its source card has; a spell has neither.
    for entry in s.rules.stack.iter().chain(s.rules.detached.values()) {
        if let StackKind::Triggered { ability, .. } = entry.kind
            && (matches!(ability, EffectiveTriggerAbility::Rule { .. })
                || ability.emblem_origin(txn).is_some())
        {
            continue; // validate_trigger_state checks entries with no card source.
        }
        let definition = txn.physical_definition(entry.source_id()?.card)?;
        let invalid = if entry.kind.is_spell() {
            entry.source_key.is_some() || entry.source_transforms != 0
        } else if definition.transforms() {
            // CR 113.7a, 400.7: the source is the incarnation that existed
            // when the ability was created, with the face it entered with.
            !faces::arrived_admitted(txn, entry.source_id()?, true)?
                || txn
                    .current(entry.source_id()?)
                    .is_ok_and(|live| live.transforms < entry.source_transforms)
        } else {
            entry.source_transforms != 0
        };
        // CR 113.7a: an ability's saved key names a printed face.
        if invalid
            || entry
                .source_key
                .is_some_and(|key| txn.face_definition(key).is_err())
        {
            return Err("snapshot has an impossible ability face".into());
        }
    }
    // CR 500.1, 500.8: the turn has each printed phase once and in order,
    // the current phase holds the current step, and no added phase is a
    // precombat main or an ending phase. CR 614.10, 725.1d: only a combat phase
    // that would have begun can be missing, unless an effect ended the turn.
    let schedule = &s.rules.turn.schedule;
    let split = |phases: &[TurnPhase]| -> (Vec<TurnPhase>, Vec<TurnPhase>) {
        phases.iter().partition(|entry| entry.added)
    };
    let (mut added, begun) = split(&schedule.begun);
    let (more, to_come) = split(&schedule.to_come);
    added.extend(more);
    let mut printed = PhaseSchedule::printed_at(TurnStep::Cleanup).begun;
    let in_order = printed.ends_with(&to_come) && {
        printed.truncate(printed.len() - to_come.len());
        let ended = s.rules.turn.ending || s.rules.turn.step == TurnStep::Cleanup;
        printed.retain(|entry| begun.contains(entry) || !(ended || entry.phase == Phase::Combat));
        printed == begun
    };
    if !in_order
        || s.rules.turn.ending && !schedule.to_come.iter().all(|e| e.phase == Phase::Ending)
        || schedule
            .begun
            .last()
            .is_none_or(|entry| entry.phase != s.rules.turn.step.phase())
        || added
            .iter()
            .any(|entry| matches!(entry.phase, Phase::PrecombatMain | Phase::Ending))
    {
        return Err("turn phase schedule invariant".into());
    }
    s.rules.turn.validate_skipped()?;
    (s.rules.turn_order).validate(txn.seating(), &s.rules.turn, s.rules.turn_owner)?;
    // Cleanup can remove land allowances before the next turn resets usage.
    // Replay proves the land count at the boundaries where it was incremented.
    let passes_unique = {
        let mut mask = 0u8;
        s.rules.passes.iter().all(|p| {
            if !txn.seating().has(*p) {
                return false;
            }
            let bit = 1u8 << p.0;
            let fresh = (mask & bit) == 0;
            mask |= bit;
            fresh
        })
    };
    if !txn.seating().has(s.rules.turn_owner)
        || s.rules.turn.round == 0
        || s.rules.active.is_some_and(|p| !txn.is_live(p))
        || !txn.seating().has(s.rules.priority)
        || (!txn.is_live(s.rules.priority) && !matches!(s.rules.frame, Frame::Draw))
        || s.rules.passes.len() > txn.live_players().len()
        || s.rules.passes.iter().any(|p| !txn.is_live(*p))
        || !passes_unique
        || s.rules.cards.len() != txn.prepared.config.cards.len() + s.rules.tokens.len()
        || s.rules.objects.len() > s.rules.cards.len()
        || s.rules.stack.len() > txn.stack_limit()
    {
        return Err("snapshot seating/table invariant".into());
    }
    for (seat, knowledge) in s.knowledge.visibility.iter().enumerate() {
        if knowledge.history_len == 0 {
            if knowledge.last_view.is_some() {
                return Err("snapshot empty visibility history invariant".into());
            }
        } else {
            let Some(last) = &knowledge.last_view else {
                return Err("snapshot missing last published view".into());
            };
            if last.viewer != PlayerId(seat as u8) {
                return Err("snapshot visibility history invariant".into());
            }
        }
    }
    for setup in &txn.prepared.config.cards {
        let card = s
            .rules
            .cards
            .get(&setup.id)
            .ok_or("snapshot missing card")?;
        if card.owner != setup.owner || card.oracle_id != setup.oracle_id {
            return Err("snapshot physical identity invariant".into());
        }
        let Some(o) = s.rules.objects.get(&setup.id) else {
            // CR 731.2: one merged permanent holds a component's card.
            let holders = (s.rules.objects.values())
                .filter(|object| object.merged.iter().any(|id| id.card == setup.id))
                .count();
            if holders != usize::from(txn.is_live(setup.owner)) {
                return Err("snapshot missing live owner's object".into());
            }
            continue;
        };
        if !txn.is_live(card.owner) {
            return Err("departed owner still has an object".into());
        }
        if o.id.card != setup.id {
            return Err("snapshot object invariant".into());
        }
        validate_card_row(txn, o)?;
    }
    txn.validate_attachment_state()?;
    txn.validate_control_state()?;
    txn.validate_tokens_state()?;
    txn.validate_emblems_state()?;
    txn.validate_counter_placement_state()?;
    txn.validate_activation_uses()?;
    txn.validate_ability_uses()?;
    txn.validate_activated_entries()?;
    txn.validate_turn_history()?;
    txn.validate_resolution_triggers()?;
    txn.validate_trigger_state()?;
    txn.validate_library_position_memory()?;
    let mut graveyard_members = BTreeSet::new();
    for (seat, pile) in s.rules.graveyards.iter().enumerate() {
        let owner = PlayerId(seat as u8);
        for &id in pile {
            if !graveyard_members.insert(id)
                || txn.current(id)?.zone != (Zone::Graveyard { owner })
                || s.rules
                    .cards
                    .get(&id.card)
                    .is_none_or(|card| card.owner != owner)
            {
                return Err("snapshot graveyard membership invariant".into());
            }
        }
    }
    if s.rules.objects.values().any(|object| {
        matches!(object.zone, Zone::Graveyard { .. }) && !graveyard_members.contains(&object.id)
    }) {
        return Err("snapshot graveyard member missing from pile".into());
    }
    txn.validate_effect_state()?;
    txn.validate_choices_state()?;
    txn.validate_commander_state()?;
    txn.validate_actions_state()?;

    // CR 608.2h, 702.26b: a retained row is an earlier incarnation's or a
    // phased-out permanent's, last seen on the battlefield, or a targeted
    // card's that left a graveyard.
    let ledger = &s.rules.departed_facts;
    if !ledger
        .windows(2)
        .all(|pair| pair[0].object < pair[1].object)
    {
        return Err("snapshot departed facts invariant".into());
    }
    for fact in ledger {
        let object = fact.object;
        if !matches!(fact.zone, Zone::Battlefield | Zone::Graveyard { .. })
            || s.rules
                .objects
                .get(&object.card)
                .is_some_and(|o| o.id == object && o.phased_out.is_none())
        {
            return Err("snapshot departed facts invariant".into());
        }
        txn.validate_fact_identity(fact)?;
    }
    last_known::validate_named_facts(txn)?;
    for p in &s.rules.players {
        if (p.status == PlayerStatus::Left) != p.last_known.is_some()
            || p.last_known
                .as_ref()
                .is_some_and(|last| last.life != p.life || last.mana != p.mana)
        {
            return Err("snapshot departed-player history invariant".into());
        }
        if !mana_units::valid(&p.mana) {
            return Err("snapshot invalid mana pool".into());
        }
    }
    let ids: BTreeSet<_> = s.rules.stack.iter().map(|entry| entry.id).collect();
    let sources: BTreeSet<_> = s
        .rules
        .stack
        .iter()
        .filter(|entry| entry.kind.is_spell())
        .filter_map(|entry| entry.source.map(|source| source.card))
        .collect();
    if ids.len() != s.rules.stack.len()
        || sources.len()
            != s.rules
                .stack
                .iter()
                .filter(|entry| entry.kind.is_spell())
                .count()
        || !s.rules.stack.windows(2).all(|w| w[0].id < w[1].id)
    {
        return Err("snapshot duplicate or unordered stack identity".into());
    }
    for (index, stack) in s.rules.stack.iter().enumerate() {
        if stack.id.0 >= s.rules.next_stack_id
            || !txn.is_live(stack.controller)
            || (stack.kind.is_spell() && txn.current(stack.source_id()?)?.zone != Zone::Stack)
        {
            return Err("snapshot stack identity invariant".into());
        }
        txn.validate_stack_bindings(stack)?;
        txn.validate_stack_cast_history(stack)?;
        let program = txn.program_for(stack)?;
        let incomplete_top = index + 1 == s.rules.stack.len()
            && (matches!(
                txn.underlying_mana_frame(&s.rules.frame)?,
                Frame::TriggerTargets { .. }
                    | Frame::TriggerDivide { .. }
                    | Frame::Divide { .. }
                    | Frame::ChooseModes { .. }
                    | Frame::AdditionalCosts { .. }
                    | Frame::HybridCost { .. }
                    | Frame::AnnounceX { .. }
                    | Frame::AnnounceCounterRemoval { .. }
                    | Frame::Targets { .. }
                    | Frame::Mana { .. }
                    | Frame::SpendMana { .. }
                    | Frame::ChosenObjectCost { .. }
                    | Frame::Payment { .. }
            ) || (matches!(
                txn.underlying_mana_frame(&s.rules.frame)?,
                Frame::Finished { .. } | Frame::Fault { .. }
            ) && stack.payment.paid.is_none()
                && !txn.is_spell_copy(stack)));
        // CR 601.2c, 601.2f, 602.2b: targets are bound before the cost
        // locks, so a locked entry keeps them even when the game ends unpaid.
        if !incomplete_top || stack.payment.lock.is_some() || !stack.targets.unannounced() {
            txn.validate_targets(stack)?;
        }
        // CR 700.2e: named only until the modes or targets are chosen.
        if stack.declaration.named.is_some()
            && (!incomplete_top || stack.payment.lock.is_some() || txn.targets_announced(stack)?)
        {
            return Err("snapshot of a player still to choose targets or modes".into());
        }
        if !txn.division_valid(program, stack)? {
            return Err("snapshot division invariant".into());
        }
        if !incomplete_top && !txn.stack_entry_complete(stack) {
            return Err("snapshot completed lower/top cast invariant".into());
        }
    }
    let stack_cards: BTreeSet<_> = s
        .rules
        .stack
        .iter()
        .filter(|entry| entry.kind.is_spell())
        .filter_map(|entry| entry.source.map(|source| source.card))
        .collect();
    if s.rules
        .objects
        .values()
        .any(|o| (o.zone == Zone::Stack) != stack_cards.contains(&o.id.card))
    {
        return Err("snapshot stack/zone invariant".into());
    }
    txn.validate_linked_returns()?;
    validate_work(txn)?;
    Ok(txn.validate_combat_state()?)
}
/// The installed work's own frames.
fn validate_work(txn: &RulesTxn) -> Result<(), RuleError> {
    let s = &txn.state;
    txn.validate_battlefield_entry()?;
    txn.validate_replacement_order()?;
    txn.validate_pending_batch()?;
    txn.validate_nested_mana_frame(&s.rules.frame)?;
    // Paid mana damage can retain the resolving instruction even after its
    // payer departs and the activation no longer has a live mana window.
    if let Frame::Paying { payment } =
        frame::retained_effect_frame(&txn.state.rules.frames, &s.rules.frame)
    {
        payment::paying::validate(txn, payment)?;
    }
    match txn.underlying_mana_frame(&s.rules.frame)? {
        Frame::ChooseModes { cast }
        | Frame::AdditionalCosts { cast }
        | Frame::HybridCost { cast }
        | Frame::AnnounceX { cast }
        | Frame::AnnounceCounterRemoval { cast }
        | Frame::Divide { cast }
        | Frame::Targets { cast }
        | Frame::Mana { cast }
        | Frame::SpendMana { cast }
        | Frame::ChosenObjectCost { cast, .. }
        | Frame::Payment { cast, .. } => {
            let top = txn.top()?;
            let prior_top = match top.cast_zone() {
                Some(Zone::Library { owner }) if cast.pile_slot == Some(0) => {
                    Some((owner, cast.original_object))
                }
                _ => None,
            };
            let pile = match top.cast_zone() {
                Some(Zone::Graveyard { owner }) => Some((owner, txn.graveyard(owner).len())),
                Some(Zone::Library { owner }) => Some((
                    owner,
                    s.rules.libraries.get(&owner).map_or(0, |pile| pile.len()),
                )),
                _ => None,
            };
            let valid_pile_slot = match pile {
                Some((owner, len)) => {
                    s.rules
                        .cards
                        .get(&cast.original_object.card)
                        .is_some_and(|card| card.owner == owner)
                        && cast.pile_slot.is_some_and(|slot| slot <= len)
                }
                None => cast.pile_slot.is_none(),
            };
            if (!cast.picks.is_empty()
                && !matches!(
                    txn.underlying_mana_frame(&s.rules.frame)?,
                    Frame::ChosenObjectCost { .. }
                ))
                || cast.origin.is_spell() != top.kind.is_spell()
                || !valid_pile_slot
                || !txn.valid_look_tops(&cast.look_tops, prior_top, &cast.mana_activations)?
                || cast.stack_id != top.id
                || cast.original_object.card != top.source_id()?.card
                || if cast.origin.is_spell() {
                    cast.original_object.incarnation.checked_add(1)
                        != Some(top.source_id()?.incarnation)
                } else {
                    cast.original_object != top.source_id()?
                }
                || top.payment.paid.is_some()
                || !cast_from::valid(txn, cast, top)?
                || (cast.revealed_hand_consumed
                    && top.cast_zone()
                        != Some(Zone::Hand {
                            owner: s.rules.cards[&top.source_id()?.card].owner,
                        }))
            {
                return Err("snapshot casting frame invariant".into());
            }
            txn.validate_mana_receipt_conditions(&cast.mana_activations)?;
            if cast
                .mana_activations
                .iter()
                .any(|a| a.player != top.controller)
                || (matches!(
                    txn.underlying_mana_frame(&s.rules.frame)?,
                    Frame::ChooseModes { .. }
                        | Frame::AdditionalCosts { .. }
                        | Frame::HybridCost { .. }
                        | Frame::AnnounceX { .. }
                        | Frame::AnnounceCounterRemoval { .. }
                        | Frame::Divide { .. }
                        | Frame::Targets { .. }
                ) && (!cast.mana_activations.is_empty() || cast.undo_mana))
                || (matches!(
                    txn.underlying_mana_frame(&s.rules.frame)?,
                    Frame::Mana { .. }
                ) && cast.undo_mana)
            {
                return Err("snapshot casting mana receipt invariant".into());
            }
            let stage = txn.underlying_mana_frame(&s.rules.frame)?;
            if cast.tap_payment.is_some() {
                let valid_stage = matches!(
                    stage,
                    Frame::Mana { .. }
                        | Frame::SpendMana { .. }
                        | Frame::ChosenObjectCost { .. }
                        | Frame::Payment { order: Some(_), .. }
                );
                if !valid_stage || cast.tap_payment.as_ref().is_some_and(Vec::is_empty) {
                    return Err("snapshot spell payment stage invariant".into());
                }
                txn.mana_due(top, cast)?;
            }
            let target_stage = matches!(stage, Frame::Targets { .. });
            let before_targets = matches!(
                stage,
                Frame::ChooseModes { .. }
                    | Frame::AdditionalCosts { .. }
                    | Frame::HybridCost { .. }
                    | Frame::AnnounceX { .. }
                    | Frame::AnnounceCounterRemoval { .. }
            );
            if before_targets && !top.targets.unannounced()
                || target_stage && txn.targets_announced(top)?
            {
                return Err("snapshot announcement target invariant".into());
            }
            // CR 601.2b-c: the X or payments announced leave that many
            // targets to choose.
            if target_stage && !txn.top_has_required_targets()? {
                return Err("snapshot announced target invariant".into());
            }
            if matches!(
                txn.underlying_mana_frame(&s.rules.frame)?,
                Frame::Mana { .. }
                    | Frame::SpendMana { .. }
                    | Frame::ChosenObjectCost { .. }
                    | Frame::Payment { .. }
            ) {
                txn.validate_targets(top)?;
            }
            if let Frame::ChosenObjectCost { counter_source, .. } = stage {
                txn.validate_chosen_cost_frame(top, cast, *counter_source)?;
            }
            if let Frame::Payment {
                order: Some(order), ..
            } = stage
            {
                txn.validate_payment_order(cast, order)?;
            }
            if matches!(stage, Frame::Payment { order: None, .. })
                && cast.spending.is_some()
                && (cast.origin.is_spell()
                    || top.payment.total != zero_mana_cost()
                    || chosen_cost::asks_objects(txn, top)?)
            {
                return Err("snapshot payment lacks its bound order".into());
            }
        }
        Frame::Resolve { frame } | Frame::ResolutionChoice { frame, .. } => {
            txn.validate_resolving(frame)?
        }
        Frame::TurnDraw { player, remaining }
            if s.rules.turn.step != TurnStep::Draw
                || s.rules.turn_owner != *player
                || s.rules.active != txn.is_live(*player).then_some(*player)
                || !remaining.valid() =>
        {
            return Err("snapshot turn draw sequence invariant".into());
        }
        _ => {}
    }
    if let Some(pending) = &s.rules.pending {
        // A replacement's body can ask between an input's acceptance and the
        // end of the work that reads it.
        let mut journal = s.audit.journal.iter().rev();
        let accepted = journal.any(|input| *input == pending.input);
        if pending.decision_id >= s.rules.revision || !accepted {
            return Err("snapshot pending-input invariant".into());
        }
        if !matches!(s.rules.frame, Frame::Fault { .. }) {
            txn.validate_pending(pending)?;
        }
    }
    txn.validate_legend_state()?;
    Ok(txn.validate_untap_step_state()?)
}
