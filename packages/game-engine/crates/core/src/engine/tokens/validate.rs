//! Snapshot validation for token identities, copy provenance, counters, and capacity faults.

use mtg_contracts::{
    CardFace, Definition, Instruction, SpellProgram,
    kir::{Change, CounterKind, GrantedAbility, Lasting, Node, StaticEffect, Verb},
};

use super::{
    IdentityForm, RuleFault, TOKEN_ID_START, TokenIdentity, TokenOrigin, TokenTemplate,
    copies::{
        creator_program_holds, matches_origin_recipe, origin_copy, own_copy_exceptions,
        token_copy_definition,
    },
    create::replacement_made,
};
use crate::engine::{
    CardId, CopiableValues, CopiableView, CopiedValues, CounterStack, FaceDown, Frame, Object,
    ObjectId, Quantity, RulesTxn, StackId, Zone, capacities, copiable_identity, faces,
    history_query, resolution_triggers,
};

impl RulesTxn {
    #[inline]
    pub(crate) fn validate_tokens_state(&self) -> Result<(), String> {
        validate_tokens_state(self)
    }
}

/// The counters one object row holds, live or saved with a cast.
pub(in crate::engine) fn validate_row_counters(txn: &RulesTxn, o: &Object) -> Result<(), String> {
    // CR 122.1a, 122.2: counters remain on a permanent after a
    // layer-4 animation ends. Replay proves the original placement.
    if o.plus_one_counters.is_negative()
        || (o.plus_one_counters > Quantity::zero()
            && !matches!(o.zone, Zone::Battlefield | Zone::Exile))
    {
        return Err("snapshot counter invariant".into());
    }
    // CR 122.1, 122.2: other kinds are positive, in kind order, and
    // exist on permanents (even phased out) and exiled cards.
    if !counter_kinds_valid(&o.counters) {
        return Err("snapshot counter kind admission".into());
    }
    if !counter_stacks_valid(&o.counters)
        || o.counters.iter().any(|stack| {
            !matches!(o.zone, Zone::Battlefield | Zone::Exile)
                || !txn.state.rules.timestamps.contains(stack.timestamp)
        })
    {
        return Err("snapshot counter invariant".into());
    }
    Ok(())
}

/// CR 113.7a, 113.10a: an ability a static grants in quotes resolves
/// from its grantor, whose grant may end before the token does; any
/// card with text in this game whose face grants the recipe may be its
/// origin.
fn granted_creates(
    txn: &RulesTxn,
    creates: &dyn Fn(&SpellProgram) -> bool,
) -> Result<bool, String> {
    for id in txn.prepared.cards_with_text() {
        let found = txn.prepared.catalog.definition_by_oracle_id(id);
        let definition = found.ok_or("a card of the game is not in the catalog")?;
        let mut granted = [CardFace::Front, CardFace::Back]
            .into_iter()
            .filter_map(|face| definition.face(face))
            .flat_map(|face| &face.static_abilities)
            .filter_map(|ability| match &ability.effect {
                StaticEffect::Continuous(Lasting { changes, .. }) => Some(changes),
                _ => None,
            })
            .flatten()
            .flat_map(|change| match change {
                Change::GrantAbility {
                    ability: GrantedAbility::Activated(ability),
                } => ability.programs().collect(),
                Change::GrantAbility {
                    ability: GrantedAbility::Triggered(ability),
                } => ability.programs().collect(),
                _ => Vec::new(),
            });
        if granted.any(creates) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn validate_prepare_copy(
    txn: &RulesTxn,
    id: CardId,
    t: &TokenIdentity,
    prepare_oracle_id: &str,
) -> Result<(), String> {
    // CR 723.3c: after casting, the source may be unprepared or gone.
    // Replay proves the selected printing at creation, even if the
    // source has since acquired different copiable values.
    let source = t.source.ok_or("missing prepare source")?;
    if t.definition.is_some()
        || t.origin.is_some()
        || source.card >= id
        || !txn.state.rules.cards.contains_key(&source.card)
        || !(txn.prepared.cards_with_text()).contains(prepare_oracle_id)
        || txn.physical_definition(id)?.oracle_id != *prepare_oracle_id
        || txn
            .state
            .rules
            .cards
            .get(&id)
            .is_none_or(|c| !txn.seating().has(c.owner) || c.oracle_id != format!("token:{}", id.0))
        || txn.state.rules.objects.get(&id).is_some_and(|o| {
            // CR 704.3: a departed or phased-out source can still
            // have a pending cessation during resolution. A present
            // source never loses its mark with the copy in exile.
            o.zone == Zone::Exile
                && txn.cessation(o).is_some()
                && (matches!(txn.state.rules.frame, Frame::Priority)
                    || txn
                        .current(source)
                        .is_ok_and(|p| p.present_on_battlefield()))
        })
    {
        return Err("snapshot prepare copy provenance invariant".into());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn validate_token_copy(
    txn: &RulesTxn,
    id: CardId,
    t: &TokenIdentity,
    origin: Option<&TokenOrigin>,
    original: ObjectId,
    original_face_down: Option<FaceDown>,
    original_copy: Option<&CopiedValues>,
    copied_oracle_id: Option<&String>,
) -> Result<Definition, String> {
    // CR 111.1, 707.2: the original was an earlier token or
    // a card of this game, copied by a `Copy` recipe of the
    // source's own program. Only a card is turned face down
    // by this engine, on its front (face-down casting or
    // manifest, CR 701.40a, 708.2), and its copy is face up
    // (CR 707.2, 708.2). Host replay proves the face-down
    // origin at copy time.
    let provenance = match txn.state.rules.tokens.get(&original.card) {
        Some(prior) => {
            original.card.0 < id.0
                && original.incarnation == u32::from(prior.is_copy())
                && original_face_down.is_none()
        }
        None => {
            txn.prepared
                .config
                .cards
                .iter()
                .any(|c| c.id == original.card)
                && resolution_triggers::valid_capture_incarnation(txn, original)
                && (original_face_down.is_none()
                    || original.face == CardFace::Front
                        && txn
                            .state
                            .rules
                            .objects
                            .get(&id)
                            .is_none_or(|token| token.id.face == CardFace::Front))
        }
    };
    if !provenance
        || t.source.is_some_and(|source| {
            txn.state.rules.tokens.contains_key(&source.card) && source.card.0 >= id.0
        })
        || !creator_program_holds(txn, t.origin.as_ref(), &mut |program| {
            // CR 707.2: a sibling instruction's copy does
            // not establish the origin of this one.
            origin_copy(program, origin).is_some()
        })? && !granted_creates(txn, &|program: &SpellProgram| {
            // CR 113.10, 603.7e: or a static grant's.
            origin_copy(program, origin).is_some()
        })?
    {
        return Err("snapshot token copy provenance invariant".into());
    }
    // CR 707.2, 707.8a: the copied values, read from the
    // original's identity with no face (`copied_definition`);
    // the face up is the token's own, and a back face is up
    // only on a copy of a two-faced card.
    // CR 707.3, 707.9a: the original's copied values name
    // real faces and gained abilities.
    if original_copy.is_some_and(|copy| !copy.valid(txn)) {
        return Err("snapshot token copy provenance invariant".into());
    }
    let copied = match txn.copied_definition(original, original_face_down, original_copy) {
        Ok(copied)
            if txn
                .state
                .rules
                .objects
                .get(&id)
                .is_none_or(|object| faces::token_admitted(txn, object.id)) =>
        {
            copied
        }
        _ => return Err("snapshot token copy provenance invariant".into()),
    };
    // CR 707.2, 707.3: the saved card is the one these same
    // values came from.
    if copied_oracle_id != txn.copied_oracle_id(&copied)?.as_ref() {
        return Err("snapshot token copy provenance invariant".into());
    }
    // CR 707.9: and changed by the exceptions of the recipe
    // at its origin, which no snapshot field restates.
    let mut base = copied.changed_definition();
    let exceptions = own_copy_exceptions(txn, id, t, &base)?;
    copiable_identity::change_definition(&mut base, &exceptions);
    Ok(token_copy_definition(&base, id))
}

fn validate_spell_copy(
    txn: &RulesTxn,
    id: CardId,
    t: &TokenIdentity,
    original: ObjectId,
    stack_id: StackId,
    (original_face_down, changes): (bool, &[mtg_contracts::kir::CopyChange]),
    copied_oracle_id: Option<&String>,
) -> Result<Definition, String> {
    if Some(original) != t.source
        || original.card >= id
        || !changes.iter().all(|change| change.admitted(false).is_ok())
        || stack_id.0 >= txn.state.rules.next_stack_id
        || (original_face_down
            && (original.face != CardFace::Front
                || txn.state.rules.tokens.contains_key(&original.card)
                || txn.physical_definition(original.card)?.face_down.is_none()))
        || txn.current(original).is_ok_and(|object| {
            object.zone == Zone::Stack && object.face_down.is_some() != original_face_down
        })
        || txn.state.rules.history.records.iter().any(|row| {
            matches!(&row.fact, history_query::HistoryFact::Cast { cast }
                    if cast.spell.object == Some(original)
                        && cast.spell.face_down.is_some() != original_face_down)
        })
    {
        return Err("snapshot spell copy provenance invariant".into());
    }
    let values = txn.copiable_values(CopiableView::Spell {
        original,
        face_down: original_face_down,
    })?;
    // CR 707.10, 707.3: the saved card is the one these same
    // values came from.
    if copied_oracle_id != txn.copied_oracle_id(&values)?.as_ref() {
        return Err("snapshot spell copy provenance invariant".into());
    }
    let CopiableValues {
        definition, face, ..
    } = values;
    if txn.state.rules.objects.get(&id).is_some_and(|object| {
        object.zone == Zone::Stack
            && (object.id.face != face
                || object.face_down.is_some()
                || !txn
                    .state
                    .rules
                    .stack
                    .iter()
                    .any(|entry| entry.source == Some(object.id) && entry.id == stack_id))
    }) {
        return Err("snapshot spell copy stack appearance invariant".into());
    }
    let mut definition = token_copy_definition(definition, id);
    copiable_identity::change_definition(&mut definition, changes);
    Ok(definition)
}

fn validate_card_copy(
    txn: &RulesTxn,
    id: CardId,
    t: &TokenIdentity,
    origin: Option<&TokenOrigin>,
    original: ObjectId,
    card_oracle_id: &str,
) -> Result<Definition, String> {
    // CR 707.12: a copy of an earlier card of this game, made
    // by the `CopyCard` verb at the copy's origin address in
    // its source's own program, with that card's values.
    let copies = |program: &SpellProgram| {
        origin.is_some_and(|origin| {
            program
                .instructions
                .get(origin.instruction as usize)
                .is_some_and(|Instruction::Kernel { node, .. }| {
                    matches!(
                        node.performed_once_at(&origin.path),
                        Some(Node::Do(Verb::CopyCard { .. }))
                    )
                })
        })
    };
    if !txn
        .prepared
        .config
        .cards
        .iter()
        .any(|c| c.id == original.card)
        || txn
            .state
            .rules
            .cards
            .get(&original.card)
            .is_none_or(|card| card.oracle_id != *card_oracle_id)
        || original.card >= id
        || !resolution_triggers::valid_capture_incarnation(txn, original)
        || !creator_program_holds(txn, t.origin.as_ref(), &mut |program| copies(program))?
    {
        return Err("snapshot card copy provenance invariant".into());
    }
    Ok(token_copy_definition(
        txn.physical_definition(original.card)?,
        id,
    ))
}

fn expected_token_definition(
    txn: &RulesTxn,
    id: CardId,
    t: &TokenIdentity,
) -> Result<Definition, String> {
    // CR 111.1: the recipe at the token's origin address, never another
    // instruction or node of the same program.
    let origin = t.origin.as_ref();
    let recipe = t.spec.creation_recipe();
    if let (Some(key), TokenTemplate::Recipe(created)) = (t.replaced_by, &t.spec) {
        if !replacement_made(txn, key, created)? {
            return Err("snapshot token differs from creating instruction".into());
        }
    } else if let Some(recipe) = &recipe {
        let creates = |program: &SpellProgram| {
            origin.is_some_and(|origin| matches_origin_recipe(program, origin, recipe))
        };
        // CR 111.1: the source may be a spell, an activation, or a
        // triggered ability (including a quoted or resolving trigger).
        if !creator_program_holds(txn, origin, &mut |program| creates(program))?
            && !granted_creates(txn, &creates)?
        {
            return Err("snapshot token differs from creating instruction".into());
        }
    }
    match &t.spec {
        TokenTemplate::PrepareCopy { .. } => Err("unexpected prepared copy".into()),
        TokenTemplate::BoardCopy { .. } => Err("unexpected board copy".into()),
        TokenTemplate::Recipe(recipe) => {
            recipe.validate()?;
            if !recipe.evaluated() {
                return Err("snapshot token power and toughness not determined".into());
            }
            Ok(recipe.definition(format!("token:{}", id.0)))
        }
        TokenTemplate::TokenCopy {
            original,
            original_face_down,
            original_copy,
            copied_oracle_id,
        } => validate_token_copy(
            txn,
            id,
            t,
            origin,
            *original,
            *original_face_down,
            original_copy.as_ref(),
            copied_oracle_id.as_ref(),
        ),
        TokenTemplate::SpellCopy {
            original,
            stack_id,
            original_face_down,
            copied_oracle_id,
            changes,
        } => validate_spell_copy(
            txn,
            id,
            t,
            *original,
            *stack_id,
            (*original_face_down, changes),
            copied_oracle_id.as_ref(),
        ),
        TokenTemplate::CardCopy {
            original,
            card_oracle_id,
        } => validate_card_copy(txn, id, t, origin, *original, card_oracle_id),
    }
}

fn validate_typed_fault(txn: &RulesTxn, fault: &RuleFault) -> Result<(), String> {
    let expected = match fault {
        RuleFault::TriggerIdCapacityExceeded { next, additional }
            if *next >= txn.state.rules.next_trigger_id
                && next.checked_add(*additional).is_none() =>
        {
            "trigger ID resource limit"
        }
        RuleFault::StackIdCapacityExceeded { next, additional }
            if *next >= txn.state.rules.next_stack_id
                && u64::from(*next)
                    .checked_add(*additional)
                    .is_none_or(|end| end > u64::from(u32::MAX)) =>
        {
            "stack ID resource limit"
        }
        RuleFault::HistoryCapacityExceeded {
            capacity,
            requested,
        } if *capacity == capacities::HISTORY_LIMIT && requested > capacity => {
            "history capacity exceeded"
        }
        RuleFault::TokenHistoryCapacityExceeded {
            capacity,
            created,
            requested,
        } if *capacity == capacities::TOKEN_HISTORY_LIMIT
            && *created == txn.state.rules.tokens.len()
            && *requested as usize > capacity - created =>
        {
            "token history capacity exceeded"
        }
        RuleFault::EventGroupDepthCapacityExceeded {
            capacity,
            requested,
        } if *capacity == capacities::EVENT_GROUP_DEPTH && requested > capacity => {
            "event group depth capacity exceeded"
        }
        RuleFault::EffectCapacityExceeded {
            capacity,
            requested,
        } if *capacity == txn.effect_limit() && *requested > *capacity => {
            "effect capacity exceeded"
        }
        RuleFault::TokenCapacityExceeded {
            capacity,
            created,
            requested,
        } if *capacity == txn.token_capacity()
            && *created == txn.allocated_capacity_count() as u32
            && *requested > capacity - created =>
        {
            "token capacity exceeded"
        }
        RuleFault::DamageCapacityExceeded {
            capacity,
            requested,
        } if *capacity == txn.damage_limit() && *requested > *capacity => {
            "damage capacity exceeded"
        }
        RuleFault::StackCapacityExceeded {
            capacity,
            requested,
        } if *capacity == txn.stack_limit() && *requested > *capacity => "stack capacity exceeded",
        RuleFault::EventGroupCapacityExceeded {
            capacity,
            requested,
        } if *capacity == txn.event_group_limit() && *requested > *capacity => {
            "event group capacity exceeded"
        }
        _ => return Err("snapshot typed capacity fault invariant".into()),
    };
    if !matches!(&txn.state.rules.frame, Frame::Fault { reason } if reason == expected) {
        return Err("snapshot typed fault frame invariant".into());
    }
    Ok(())
}

fn validate_tokens_state(txn: &RulesTxn) -> Result<(), String> {
    if !capacities::ROOMS.contains(&txn.state.rules.room) {
        return Err("snapshot room invariant".into());
    }
    if txn.allocated_capacity_count() > txn.token_capacity() as usize
        || txn.state.rules.tokens.len() > capacities::TOKEN_HISTORY_LIMIT
    {
        return Err("snapshot token capacity invariant".into());
    }
    let board = txn.prepared.loaded_board();
    if board.is_some_and(|board| txn.state.rules.tokens.len() < board.token_count()) {
        return Err("snapshot board token invariant".into());
    }
    for (i, (id, t)) in txn.state.rules.tokens.iter().enumerate() {
        if Some(id.0)
            != u32::try_from(i)
                .ok()
                .and_then(|i| TOKEN_ID_START.checked_add(i))
            || txn.prepared.config.cards.iter().any(|c| c.id == *id)
            || txn.state.rules.commanders.history(*id).is_some()
            || t.origin.as_ref().is_some_and(|origin| {
                origin.stack_id.0 >= txn.state.rules.next_stack_id || t.is_copy() || origin.key.face().is_some()!=t.source.is_some()
            })
            // CR 707.12: a card copy always records the verb that made it.
            || t.origin.is_none() && t.form() == IdentityForm::CardCopy
            // CR 614.6: a creation replacement's recipe makes a token an
            // instruction was creating, never a copy; a token source is an
            // earlier one.
            || t.replaced_by.is_some_and(|key| {
                t.origin.is_none()
                    || !matches!(t.spec, TokenTemplate::Recipe(_))
                    || !txn.earlier_key(key, *id)
            })
        {
            return Err("snapshot token physical identity invariant".into());
        }
        // No instruction made a board's own token: the board gives it whole.
        if let Some(loaded) = board.and_then(|board| board.token(*id)) {
            let card = txn.state.rules.cards.get(id);
            if *t != loaded.identity
                || card.is_none_or(|card| {
                    card.owner != loaded.owner || card.oracle_id != format!("token:{}", id.0)
                })
            {
                return Err("snapshot board token invariant".into());
            }
            continue;
        }
        if let TokenTemplate::PrepareCopy { prepare_oracle_id } = &t.spec {
            validate_prepare_copy(txn, *id, t, prepare_oracle_id)?;
            continue;
        }
        let expected = expected_token_definition(txn, *id, t)?;
        if t.generated_definition()? != &expected
            || txn
                .state
                .rules
                .cards
                .get(id)
                .is_none_or(|c| !txn.seating().has(c.owner) || c.oracle_id != expected.oracle_id)
        {
            return Err("snapshot token characteristic identity invariant".into());
        }
    }
    for (id, o) in &txn.state.rules.objects {
        validate_row_counters(txn, o)?;
        if txn.state.rules.tokens.contains_key(&id)
            && (o.id.card != id
                || !txn.seating().has(o.controller)
                || !txn.seating().has(o.default_controller)
                || !txn.is_live(o.controller)
                || !txn.is_live(txn.state.rules.cards[&id].owner)
                || !txn.state.rules.tokens[&id].valid_incarnation(o)
                || (o.zone != Zone::Battlefield
                    && (o.tapped || o.attack_ready || o.deathtouch_damage)))
        {
            return Err("snapshot token object invariant".into());
        }
    }
    if let Some(fault) = txn.typed_fault() {
        validate_typed_fault(txn, fault)?;
    }
    Ok(())
}

/// CR 122.1: every stack is an admitted kind other than +1/+1, which
/// `Object::plus_one_counters` holds.
pub(in crate::engine) fn counter_kinds_valid(stacks: &[CounterStack]) -> bool {
    stacks
        .iter()
        .all(|stack| stack.kind != CounterKind::PlusOnePlusOne && stack.kind.valid())
}

/// CR 122.1: positive stacks of admitted non-+1/+1 kinds in strictly
/// increasing kind order, as every placement leaves them.
pub(in crate::engine) fn counter_stacks_valid(stacks: &[CounterStack]) -> bool {
    counter_kinds_valid(stacks)
        && stacks.windows(2).all(|w| w[0].kind < w[1].kind)
        && stacks.iter().all(|stack| stack.count > Quantity::zero())
}
