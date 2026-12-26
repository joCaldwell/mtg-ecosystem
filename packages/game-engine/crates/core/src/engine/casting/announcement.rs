//! Spell proposal checks, announcement staging, resolution casts, departure rules, and next-spell-rule spending.

use super::permits::Leave;
use super::{CastOfferRoute, PlayPermissionId, ResolutionCast, SpellAnnouncement};
use crate::engine::copiable_identity::CopiableView;
use crate::engine::proposals::{self, Prices};
use crate::engine::{
    AnnouncementOrigin, BatchCause, Binder, CardFace, CastDeparture, CastKeyword, CastOption,
    CastZone, Casting, Characteristics, ChosenOption, Definition, EffectId, Event, FaceDown, Frame,
    Object, ObjectBefore, ObjectId, PlayerId, Quantity, ResolvedEffectKind, RuleError, RulesTxn,
    SpellTiming, StackDeparture, StackId, StackInstance, StackKind, Zone, attachments, cast,
    cast_from, costs, history_query, optional_costs, play_window, publish, spell_gifts,
    stack_costs, triggers,
};
use mtg_contracts::kir::{CastBy, Follows, Permit};
use std::borrow::Cow;

/// CR 601.3, 702.62c: permission to start casting precedes the
/// proposal's targets, mode choices and payment (CR 601.2b-h). When a player
/// may cast it themselves is for [`in_time`].
pub(in crate::engine) fn begin_cast_values<'a>(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    (face, face_down): (CardFace, bool),
    definition: &'a Definition,
) -> Result<Cow<'a, Characteristics>, RuleError> {
    definition.spell.as_ref().ok_or("missing cast program")?;
    let printed = &definition.characteristics;
    let values = proposal_values(txn, object, face, face_down, player, printed)?;
    if txn.cast_prohibited(
        (player, object.zone),
        &proposed_names(txn, object, face, face_down)?,
        &values,
    )? {
        return Err(RuleError::illegal(
            "a rule says this player can't cast this spell",
        ));
    }
    if !play_window::allows_cast(txn, player, &values, definition)? {
        return Err(RuleError::illegal("this spell can't be cast now"));
    }
    Ok(values)
}

/// CR 201.2a, 708.2a, 709.4b: the names of the spell `face` would be: none
/// face down, and both halves' when they are fused.
pub(in crate::engine) fn proposed_names<'a>(
    txn: &'a RulesTxn,
    object: &Object,
    face: CardFace,
    face_down: bool,
) -> Result<Vec<&'a str>, String> {
    if face_down {
        return Ok(vec![]);
    }
    let card = txn.card_definition(object.id.card)?;
    let named = |face| card.face(face).map(|face| face.name.as_str());
    let names = match face {
        CardFace::Fused => [Some(CardFace::Front), Some(CardFace::Back)],
        face => [Some(face), None],
    };
    Ok(names.into_iter().flatten().filter_map(named).collect())
}

/// Whether a proposal is legal; an error of any other kind passes through.
fn lawful<T>(proposal: Result<T, RuleError>) -> Result<bool, RuleError> {
    match proposal {
        Ok(_) => Ok(true),
        Err(RuleError::Illegal(_)) => Ok(false),
        Err(error) => Err(error),
    }
}

pub(in crate::engine) const OUT_OF_TIME: &str =
    "main-phase spell casting requires active-player main-phase priority and empty stack";

/// CR 117.1a, 601.3b, 702.8a: whether the rules let `player` begin to cast
/// this spell now, apart from what an option of its own allows.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(in crate::engine) fn in_time(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    (face, face_down): (CardFace, bool),
    definition: &Definition,
) -> Result<bool, String> {
    let program = definition.spell.as_ref().ok_or("missing cast program")?;
    Ok(program.timing != SpellTiming::MainPhase
        || txn.main_phase_action(player)
        || txn.has_flash_permission(object, face, face_down, player)?)
}

/// CR 702.187b: whether the card's own option to cast it from the graveyard
/// is open to `player` now.
pub(in crate::engine) fn opens_graveyard(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    definition: &Definition,
) -> Result<bool, String> {
    let when = definition
        .opening(CastZone::Graveyard)
        .and_then(|(_, option)| option.when.as_ref());
    let context = Binder::sourced(player, Some(object));
    Ok(definition.can_cast_from_graveyard()
        && when.map_or(Ok(true), |when| txn.evaluate_condition(&context, when))?)
}

/// CR 702.127a, 709.3a: the chosen half's prohibition applies under
/// every permission, including a cast during resolution (CR 608.2g).
/// CR 702.102a: a split card is cast fused only from its owner's hand.
pub(in crate::engine) fn allows_cast_origin(
    face: CardFace,
    definition: &Definition,
    from: Zone,
) -> bool {
    let fused_origin = match face {
        CardFace::Front | CardFace::Back => true,
        CardFace::Fused => matches!(from, Zone::Hand { .. }),
    };
    fused_origin && (!definition.only_from_graveyard || matches!(from, Zone::Graveyard { .. }))
}

/// CR 601.2f, 601.3e: `object` cast by `player` as `face`, read with the
/// values it would have on the stack, which a cast prohibition and the
/// proposal checks see.
pub(in crate::engine) fn proposal_values<'a>(
    txn: &RulesTxn,
    object: &Object,
    face: CardFace,
    face_down: bool,
    player: PlayerId,
    printed: &'a Characteristics,
) -> Result<Cow<'a, Characteristics>, String> {
    let spell = Object {
        choices: vec![],
        completion_costs: None,
        id: ObjectId { face, ..object.id },
        controller: player,
        face_down: FaceDown::cast(txn, object.id.card, face_down)?,
        ..object.clone()
    };
    txn.proposal_characteristics(&spell, printed)
}

/// CR 601.2b: what a cast offer calls the route it takes.
pub(in crate::engine) fn cast_offer_route<'a>(
    txn: &'a RulesTxn,
    cast: &SpellAnnouncement,
) -> Result<CastOfferRoute<'a>, String> {
    let (source, from) = (cast.source(), cast.cast_from);
    let definition = txn.proposal_definition(source, cast.face_down)?;
    let permission = cast.play_permission.as_ref();
    let in_graveyard = matches!(from, Zone::Graveyard { .. });
    let permission_cost = permission.and_then(|id| txn.permission_cost(id));
    let granted = permission_cost.is_some() || in_graveyard && permission.is_some();
    let aftermath = !granted && in_graveyard && definition.only_from_graveyard;
    let keyword = if granted {
        // CR 702.34a: a permission that exiles the spell is flashback.
        permission_cost
            .is_some_and(|cost| cost.exiles())
            .then_some(CastKeyword::Flashback)
    } else if aftermath {
        None
    } else {
        let opened = costs::opening_option(txn, source.card, definition, from, permission)?;
        costs::opened_or_transformed(txn, source, from, opened)?
            .and_then(|(_, (_, option))| option.keyword)
    };
    Ok(CastOfferRoute {
        keyword,
        aftermath,
        terms: (txn.route_terms(definition, from, permission, cast.price.as_ref())).into(),
    })
}
pub(super) fn resolution_spell_announcement(
    txn: &RulesTxn,
    player: PlayerId,
    (object, face): (ObjectId, CardFace),
    owner: StackId,
    named: &[ObjectId],
    permit: &Permit,
) -> Result<Option<SpellAnnouncement>, String> {
    let Ok(current) = txn.current(object) else {
        return Ok(None);
    };
    let id = PlayPermissionId::Resolution(owner);
    let leave = Leave::named(id, Cow::Borrowed(permit), named, player);
    let root = txn.card_definition(object.card)?;
    // CR 709.3, 712.8b, 716.3: the caster chooses a split half, a modal
    // face or the Adventure. A transforming card is cast front face up
    // unless a rule casts it transformed (CR 712.8, 712.8a).
    // CR 702.102a: a fused split card too, only from the caster's hand.
    let castable = match face {
        CardFace::Front => true,
        CardFace::Back => root.layout.selectable_back() && root.back_face.is_some(),
        CardFace::Fused => root.fused.is_some() && current.zone == (Zone::Hand { owner: player }),
    };
    if !castable
        || txn.validate_cast_permission(player).is_err()
        || current.face_down.is_some()
        || !leave.admits(txn, player, current, face, false)?
    {
        return Ok(None);
    }
    let definition = root.face(face).ok_or("missing cast face")?;
    if !allows_cast_origin(face, definition, current.zone) {
        return Ok(None);
    }
    if definition.spell.is_none() {
        return Ok(None);
    }
    // CR 702.103d: the same permission read for the Aura it could be instead.
    let as_printed = match attachments::as_bestowed(current, definition) {
        Some(aura) => {
            let admitted = leave.admits(txn, player, &aura, face, false)?;
            !admitted
                || !lawful(begin_cast_values(
                    txn,
                    player,
                    &aura,
                    (face, false),
                    definition,
                ))?
        }
        None => false,
    };
    let cast = SpellAnnouncement {
        player,
        original_object: current.id,
        cast_from: current.zone,
        face,
        face_down: false,
        play_permission: Some(leave.id),
        price: match permit.by {
            Some(CastBy::Suspend) => super::permits::suspend_price(root),
            _ => permit.price.clone(),
        },
        then: permit.then.clone(),
        late: false,
        as_printed,
    };
    // CR 101.2, 608.2g, 702.85a: a cast an instruction permits is still
    // one a rule can prohibit; the card stays where it is.
    let legal = begin_cast_values(txn, player, current, (face, false), definition)
        .and_then(|values| proposals::legal_prices(txn, &cast, definition, &values, Prices::Own));
    match legal {
        Ok(_) => Ok(Some(cast)),
        Err(RuleError::Illegal(_)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}
pub(super) fn begin_spell_announcement(
    txn: &mut RulesTxn,
    announcement: SpellAnnouncement,
    resolution: Option<ResolutionCast>,
) -> Result<(), String> {
    let SpellAnnouncement {
        player,
        original_object,
        cast_from,
        face,
        face_down,
        play_permission,
        price: asked,
        then,
        late,
        as_printed,
    } = announcement;
    let card = original_object.card;
    txn.check_stack_capacity(1)?;
    // CR 702.37c, 708.4: a face-down spell's cost is priced from its
    // face-down characteristics once it is on the stack.
    let price = |txn: &RulesTxn, source| {
        let permission = play_permission.as_ref();
        // A required alternative is still to be announced (CR 601.2b).
        // There is no initial quote for a missing printed price.
        if !face_down
            && txn
                .proposal_definition(source, false)?
                .characteristics
                .payable_cost()
                .is_none()
        {
            let base = costs::base_price(txn, source, cast_from, permission, asked.as_ref(), &[])?;
            if base.is_mana_cost(txn, permission) {
                return Ok((base, Default::default()));
            }
        }
        let announced = Default::default();
        costs::price_cast(
            txn,
            source,
            player,
            cast_from,
            permission,
            asked.as_ref(),
            &announced,
        )
    };
    let printed_cost = if face_down {
        None
    } else {
        let source = ObjectId {
            face,
            ..original_object
        };
        Some(price(txn, source)?)
    };
    let id = StackId(txn.state.rules.next_stack_id);
    txn.rules_mut().next_stack_id = txn
        .state
        .rules
        .next_stack_id
        .checked_add(1)
        .ok_or("stack ID resource limit")?;
    txn.record_event(Event::SpellProposed { card, stack_id: id })?;
    let known_before = txn.known_hand_count(original_object.card);
    let look_tops = txn.look_tops(None)?;
    let pile_slot = match cast_from {
        Zone::Graveyard { owner } => Some(
            txn.graveyard(owner)
                .iter()
                .position(|id| *id == original_object)
                .ok_or("missing graveyard cast source")?,
        ),
        Zone::Library { owner } => Some(
            txn.state.rules.libraries[&owner]
                .iter()
                .position(|card| *card == original_object.card)
                .ok_or("missing library cast source")?,
        ),
        _ => None,
    };
    let before = cast_from::CastFrom::capture(txn, original_object)?;
    let source = txn
        .move_object_for(
            original_object,
            Zone::Stack,
            BatchCause::Casting {
                stack_id: id,
                player,
                source: original_object,
                face,
                face_down,
            },
        )?
        .successor;
    let (base, total) = match printed_cost {
        Some(cost) => cost,
        None => price(txn, source)?,
    };
    // CR 400.2, 708.4: a face-down departure could have been any hand
    // card, so it consumed one copy of every known identity; a reversal
    // restores none of them rather than naming this card.
    let revealed_hand_consumed =
        !face_down && txn.known_hand_count(original_object.card) < known_before;
    let effect_source_handles = txn.capture_trigger_source_handles(source)?;
    let source_facts = txn.object_before(source)?;
    spend_next_spell_rules(txn, id, player, cast_from, &source_facts);
    let mut entry = StackInstance {
        payment: cast::Payment::owed(total),
        cast: Some(cast::CastFacts {
            late,
            as_printed,
            then,
            ..cast::CastFacts::new(cast_from, play_permission, base)
        }),
        effect_source_handles,
        source_facts: Some(source_facts),
        ..StackInstance::ability(id, player, Some(source), StackKind::Spell)
    };
    entry.departure = txn.printed_departure(&entry);
    if entry.departure == StackDeparture::Unchanged && exiles_instead(txn, &entry)? {
        entry.departure = StackDeparture::ExileInsteadOfGraveyard;
    }
    txn.rules_mut().stack.push(entry);
    if let Some(events) = &mut txn.table_events {
        events.push(publish::table_events::Beat::Push(id));
    }
    // CR 608.2g: the new spell is topmost, above the resolving owner.
    if let Some(resolution) = &resolution {
        let rules = txn.rules_mut();
        rules
            .stack
            .iter_mut()
            .chain(rules.cold.detached.values_mut())
            .find(|entry| entry.id == resolution.owner)
            .ok_or("missing resolving cast owner")?
            .cast_children
            .push(id);
    }
    // CR 601.2a-b: the spell is on the stack; its printed alternative
    // condition is read now, once.
    txn.record_alternative_condition()?;
    let cast = Casting {
        look_tops,
        picks: vec![],
        origin: AnnouncementOrigin::Spell,
        spending: None,
        tap_payment: None,
        stack_id: id,
        original_object,
        pile_slot,
        before,
        prior_passes: txn.state.rules.passes.to_vec(),
        mana_activations: vec![],
        undo_mana: false,
        revealed_hand_consumed,
        resume: resolution.map(|r| r.resume),
    };
    txn.rules_mut().frame = txn.spell_announcement_frame(cast)?;
    txn.rules_mut().passes.clear();
    Ok(())
}
pub(super) fn spell_announcement_frame(txn: &mut RulesTxn, cast: Casting) -> Result<Frame, String> {
    let stack = txn.top()?;
    if stack.id != cast.stack_id || !stack.kind.is_spell() || !cast.origin.is_spell() {
        return Err("spell announcement binding invariant".into());
    }
    let definition = txn.stack_definition(stack)?;
    let optional_first = definition
        .modal_spell
        .as_ref()
        .and_then(|modal| modal.conditional_count.as_ref())
        .is_some_and(|range| {
            matches!(
                range.condition,
                mtg_contracts::ModalCountCondition::ChosenOption { .. }
            )
        });
    let modes_pending = definition.modal_spell.is_some() && stack.declaration.modes.is_none();
    if modes_pending && !optional_first {
        return Ok(Frame::ChooseModes { cast });
    }
    definition.spell.as_ref().ok_or("missing spell")?;
    if !txn.optional_cost_declarations(stack)?.is_empty() && stack.declaration.options.is_none() {
        // A private restriction on an optional term must not disclose
        // hand eligibility through the presence of a question.
        let public = txn.publicly_offered_optional_costs(stack)?;
        let selected = match public.as_slice() {
            [] => vec![],
            [(key, _)]
                if (key.one_of()
                    || (txn.required_option(stack)?)
                        .is_some_and(|needed| needed.contains(key)))
                    && txn.offered_optional_costs(stack)? == public =>
            {
                let selected = vec![ChosenOption::once(key.clone())];
                txn.validate_additional_cost_selection(stack.controller, &selected)?;
                selected
            }
            _ => return Ok(Frame::AdditionalCosts { cast }),
        };
        optional_costs::declare_options(txn, selected)?;
        return txn.spell_announcement_frame(cast);
    }
    // CR 601.2b, 601.2f: how many objects are picked can change the price.
    if optional_costs::open_pick(txn, stack)?.is_some() {
        return Ok(Frame::AdditionalCosts { cast });
    }
    if modes_pending {
        return Ok(Frame::ChooseModes { cast });
    }
    // CR 601.2b: X is announced before the hybrid symbols' payments.
    if definition.cost_announces_x() && stack.declaration.x.is_none() {
        let x = costs::entry_symbols(txn, stack)?.x;
        if x > 0 || definition.required_costs_announce_x() {
            return Ok(Frame::AnnounceX { cast });
        }
        // CR 107.3b: paying neither a mana cost nor an alternative
        // cost that includes X, the only legal choice for X is 0.
        txn.rules_mut()
            .stack
            .last_mut()
            .ok_or("missing announced spell")?
            .declaration
            .x = Some(Quantity::zero());
        return txn.spell_announcement_frame(cast);
    }
    if !txn.entry_hybrid_symbols(stack)?.is_empty() && stack.declaration.hybrid.is_empty() {
        return Ok(Frame::HybridCost { cast });
    }
    let program = txn.program_for(stack)?;
    if program.targets.is_empty() {
        txn.announcement_mana_frame(cast)
    } else {
        stack_costs::target_frame(txn, cast)
    }
}
fn graveyard_spell(entry: &StackInstance) -> bool {
    matches!(entry.cast_zone(), Some(Zone::Graveyard { .. }))
}

/// CR 702.34a: a grant can supply flashback even on a spell with no
/// printed flashback. A different permission supersedes the printed route.
pub(in crate::engine) fn cast_with_flashback(txn: &RulesTxn, entry: &StackInstance) -> bool {
    graveyard_spell(entry)
        && match opened_graveyard(txn, entry) {
            Some(option) => option.keyword == Some(CastKeyword::Flashback),
            None => exiling_permission(txn, entry),
        }
}

/// CR 601.3b: the spell's own option it was cast from its graveyard with.
pub(in crate::engine) fn opened_graveyard<'d>(
    txn: &'d RulesTxn,
    entry: &StackInstance,
) -> Option<&'d CastOption> {
    let definition = (graveyard_spell(entry) && entry.permission().is_none())
        .then(|| txn.stack_definition(entry).ok())??;
    Some(definition.opening(CastZone::Graveyard)?.1)
}

/// CR 702.34a: the permission it was cast under exiles it as it leaves.
fn exiling_permission(txn: &RulesTxn, entry: &StackInstance) -> bool {
    (entry.permission())
        .and_then(|id| txn.permission_cost(id))
        .is_some_and(|cost| cost.exiles())
}

/// CR 614.1a: its permission exiles it instead of putting it into a graveyard.
pub(in crate::engine) fn exiles_instead(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<bool, String> {
    Ok(follows(txn, entry)?.any(|does| *does == Follows::ExiledInstead))
}

/// CR 400.7h, 614.1: what the permission it was cast with, and each `next`
/// rule it spent, does to it.
pub(in crate::engine) fn follows<'t>(
    txn: &'t RulesTxn,
    entry: &'t StackInstance,
) -> Result<impl Iterator<Item = &'t Follows>, String> {
    let then = entry.cast.as_ref().map_or(&[][..], |cast| &cast.then);
    let cast = match then.iter().any(|then| !then.spell.is_empty()) {
        true => spell_gifts::SpellCast::of(txn, entry)?,
        false => None,
    };
    Ok(then
        .iter()
        .filter(move |then| {
            then.spell.is_empty()
                || (cast.as_ref()).is_some_and(|cast| cast.reaches(None, &then.spell))
        })
        .map(|then| &then.does)
        .chain(
            spell_gifts::spent(txn, entry.id).filter_map(|(_, gives)| match gives {
                crate::engine::SpellGift::Follows { does } => Some(does),
                _ => None,
            }),
        ))
}

pub(super) fn printed_departure(txn: &RulesTxn, entry: &StackInstance) -> StackDeparture {
    if !graveyard_spell(entry) {
        return StackDeparture::Unchanged;
    }
    if exiling_permission(txn, entry)
        || (txn.stack_definition(entry)).is_ok_and(|definition| definition.only_from_graveyard)
        || opened_graveyard(txn, entry)
            .is_some_and(|option| option.then == Some(CastDeparture::Exile))
    {
        StackDeparture::ExileOnLeaveStack
    } else {
        StackDeparture::Unchanged
    }
}
pub(super) fn validate_cast_permission(txn: &RulesTxn, player: PlayerId) -> Result<(), String> {
    if !txn.is_live(player) {
        return Err("departed player cannot cast spells".into());
    }
    if txn.stack_restricts_actions()? {
        return Err("a spell on the stack prohibits casting".into());
    }
    Ok(())
}
/// CR 601.2a, 611.2f: a spell put on the stack spends every unspent `next`
/// rule its caster has whose zone and filter it matches; rules with other
/// filters wait for their own spells. A copy is never put on the stack
/// this way (CR 707.10), so it spends none. Everything but bestow that
/// changes what the spell is was chosen before it moved.
fn spend_next_spell_rules(
    txn: &mut RulesTxn,
    id: StackId,
    player: PlayerId,
    cast_from: Zone,
    facts: &ObjectBefore,
) {
    let spent: Vec<EffectId> = txn
        .state
        .rules
        .effects
        .iter()
        .filter(|e| match &e.kind {
            ResolvedEffectKind::SpellRule {
                caster,
                spells,
                from,
                next: true,
                spent_by: None,
                ..
            } => {
                *caster == player
                    && from.is_none_or(|zone| {
                        history_query::zone_matches(zone, Some(cast_from), player)
                    })
                    && triggers::cast_facts_hold(
                        txn,
                        spells,
                        id,
                        facts,
                        player.into(),
                        true,
                        &|_| None,
                    )
            }
            _ => false,
        })
        .map(|e| e.id)
        .collect();
    set_spell_rules_spent_by(txn, &spent, Some(id));
}

/// CR 611.2f, 702.103b: the spell `id` is cast bestowed, so it was put on the
/// stack as an Aura and spends the `next` rules for that one alone.
pub(in crate::engine) fn respend_next_spell_rules(
    txn: &mut RulesTxn,
    id: StackId,
) -> Result<(), String> {
    release_next_spell_rules(txn, id);
    let entry = txn.entry(id)?;
    let (player, source) = (entry.controller, entry.source_id()?);
    let from = entry.cast_facts()?.from;
    let facts = txn.object_before(source)?;
    spend_next_spell_rules(txn, id, player, from, &facts);
    Ok(())
}

/// Gives back every `next` rule the spell `id` spent.
pub(super) fn release_next_spell_rules(txn: &mut RulesTxn, id: StackId) {
    let spent = |kind: &ResolvedEffectKind| matches!(kind, ResolvedEffectKind::SpellRule { spent_by: Some(by), .. } if *by == id);
    let effects = txn.state.rules.effects.iter();
    let rules: Vec<_> = effects.filter(|e| spent(&e.kind)).map(|e| e.id).collect();
    set_spell_rules_spent_by(txn, &rules, None);
}

fn set_spell_rules_spent_by(txn: &mut RulesTxn, rules: &[EffectId], value: Option<StackId>) {
    for effect in txn
        .rules_mut()
        .effects
        .iter_mut()
        .filter(|e| rules.contains(&e.id))
    {
        if let ResolvedEffectKind::SpellRule { spent_by, .. } = &mut effect.kind {
            *spent_by = value;
        }
    }
}
pub(in crate::engine) fn proposal_definition(
    txn: &RulesTxn,
    object: ObjectId,
    face_down: bool,
) -> Result<&Definition, String> {
    txn.copiable_values(CopiableView::Spell {
        original: object,
        face_down,
    })?
    .current()
}
