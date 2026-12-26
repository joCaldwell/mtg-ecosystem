//! `DecisionSource`, instruction lines, and frame/effect provenance.

use super::{
    block_line, identified_candidate_object, object_candidate_text, player_name, reminders,
    triggers,
};
use crate::engine::{
    AbilityKey, ActivatedAbilityIdentity, DecisionContext, DecisionInstruction, DecisionSource,
    DecisionSourceKind, Definition, EffectKey, EffectiveTriggerAbility, Frame,
    GainedAbilityLocation, Instruction, ObjectHandle, ObjectId, PlayerId, Reason, RulesTxn,
    StackInstance, StackKind, Viewer, ability_layers, copiable_identity, emblems, face_down, kir,
    mana_permanents, publish, untap_step,
};
use crate::engine::{StaticAt, StaticSource};
use mtg_contracts::ClauseAt;

pub(super) fn described_source(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: ObjectId,
    kind: DecisionSourceKind,
    ability: Option<u32>,
) -> Option<DecisionSource> {
    txn.described_face_source(viewer, object, None, kind, ability)
}

pub(super) fn described_face_source(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: ObjectId,
    definition: Option<&Definition>,
    kind: DecisionSourceKind,
    ability: Option<u32>,
) -> Option<DecisionSource> {
    if txn
        .current(object)
        .is_ok_and(|o| o.exiled_face_down.is_some())
    {
        return None;
    }
    let definition = match definition {
        Some(definition) => definition,
        None => txn.copiable_definition(object).ok()?,
    };
    let mut granted = txn.granted_mana_abilities(object).ok()?;
    if kind == DecisionSourceKind::ManaAbility
        && !granted.is_empty()
        && (ability.is_none() || definition.mana_abilities.is_empty())
    {
        // CR 113.10a: a granted ability is described by the static line
        // that grants it, after the source's own text.
        let own = definition
            .source_labels
            .as_ref()
            .map(|labels| labels.text.clone())
            .filter(|text| !text.is_empty());
        ability_layers::order_grant_offers(txn, &mut granted, |(key, _)| {
            let handle = key.grantor().and_then(|g| txn.handle_for(viewer, *g).ok());
            Some((*key, handle))
        });
        let lines = granted
            .iter()
            .map(|(grant, _)| {
                let own = ability_layers::grant_source(txn, *grant) == Some(object);
                txn.granted_line(*grant, None, own)
            })
            .collect::<Option<Vec<_>>>()?;
        return Some(DecisionSource {
            kind,
            oracle_id: txn.visible_ability_oracle_id(object).ok()?.into(),
            object: Some(txn.handle_for(viewer, object).ok()?),
            ability: None,
            text: own.into_iter().chain(lines).collect::<Vec<_>>().join("\n"),
        });
    }
    if kind == DecisionSourceKind::ManaAbility && definition.mana_abilities.is_empty() {
        // Use precisely the runtime's intrinsic CR 305.6 production query.
        // Never describe a permanent ability as intrinsic when its labels are missing.
        let colors = txn.intrinsic_mana_colors(object).ok()?;
        if colors.is_empty() {
            return None;
        }
        let symbols = colors
            .iter()
            .map(|color| format!("{{{color:?}}}"))
            .collect::<Vec<_>>()
            .join(" or ");
        return Some(DecisionSource {
            kind,
            oracle_id: txn.visible_ability_oracle_id(object).ok()?.into(),
            object: Some(txn.handle_for(viewer, object).ok()?),
            ability: None,
            text: format!("Tap: Add {symbols}."),
        });
    }
    let labels = definition.source_labels.as_ref()?;
    let blocks = match kind {
        DecisionSourceKind::Spell => None,
        DecisionSourceKind::Activated => Some(&labels.activated),
        DecisionSourceKind::Triggered => Some(&labels.triggered),
        DecisionSourceKind::ManaAbility => Some(&labels.mana),
        DecisionSourceKind::Effect => return None,
    };
    let text = match blocks {
        None => labels.text.clone(),
        Some(_) if kind == DecisionSourceKind::ManaAbility && ability.is_none() => {
            labels.text.clone()
        }
        Some(blocks) => labels
            .blocks
            .get(*blocks.get(ability? as usize)? as usize)?
            .clone(),
    };
    let text = match kind {
        DecisionSourceKind::Triggered => reminders::with_reminder(text.into()).into_owned(),
        _ => text,
    };
    Some(DecisionSource {
        kind,
        oracle_id: txn.visible_ability_oracle_id(object).ok()?.into(),
        object: txn.handle_for(viewer, object).ok(),
        ability,
        text,
    })
}

/// `face` is the grantor's face an ability on the stack recorded; a
/// live grant reads the grantor's current characteristics.
pub(super) fn granted_line(
    txn: &RulesTxn,
    grant: ability_layers::GrantKey,
    key: Option<copiable_identity::ValuesKey>,
    own: bool,
) -> Option<String> {
    if matches!(grant, ability_layers::GrantKey::Borrowed { .. }) {
        let (face, ability_layers::GrantKey::Borrowed { position, .. }) =
            ability_layers::grant_origin(txn, grant).ok()?
        else {
            return None;
        };
        let definition = txn.face_definition(face).ok()?;
        let line = borrowed_line(definition, position)?;
        return Some(format!("From {}: {line}", definition.name));
    }
    let definition = match key {
        Some(key) => txn.face_definition(key).ok()?,
        None => live_grant_definition(txn, grant)?,
    };
    if let ability_layers::GrantKey::Static { static_ability, .. } = grant
        && definition
            .static_abilities
            .get(static_ability as usize)
            .is_some_and(|s| s.functioning_zone == mtg_contracts::FunctioningZone::Exile)
    {
        return Some(mtg_contracts::kir::ENCODED_TRIGGER.to_owned());
    }
    let labels = definition.source_labels.as_ref()?;
    // CR 611.2c: an effect's grant reads its instruction's line.
    let block = match grant {
        ability_layers::GrantKey::Static { static_ability, .. } => {
            *labels.statics.get(static_ability as usize)?
        }
        ability_layers::GrantKey::Effect { step, .. } => {
            definition.grant_steps().get(step as usize)?.0
        }
        ability_layers::GrantKey::Borrowed { .. } => return None,
    };
    let line = block_line(labels, grant_clause_at(grant), block)?;
    // CR 113.7: an object's grant to itself is its own ability.
    Some(match own {
        true => line.to_owned(),
        false => format!("Granted by {}: {line}", definition.name),
    })
}

/// CR 607.2a: the printed line of a borrowed ability, or the intrinsic
/// ability of a basic land type (CR 305.6).
fn borrowed_line(
    definition: &Definition,
    position: mtg_view::BorrowedPosition,
) -> Option<std::borrow::Cow<'_, str>> {
    use mtg_view::BorrowedPosition;
    let labels = definition.source_labels.as_ref();
    let block = match position {
        BorrowedPosition::Gained { .. } => return None,
        BorrowedPosition::Exception { at } => {
            return Some(crate::query::exception(definition, at)?.1.into());
        }
        BorrowedPosition::Intrinsic { color } => {
            return Some(format!("{{T}}: Add {{{color:?}}}.").into());
        }
        BorrowedPosition::Given { place, .. } => {
            let block = match place {
                mtg_view::GivenPlace::Static(index) => *labels?.statics.get(index as usize)?,
                mtg_view::GivenPlace::Effect(step) => {
                    definition.grant_steps().get(step as usize)?.0
                }
            };
            return block_line(labels?, None, block).map(Into::into);
        }
        BorrowedPosition::Activated { index } => labels?.activated.get(index as usize)?,
        BorrowedPosition::Mana { index } => labels?.mana.get(index as usize)?,
    };
    labels?
        .blocks
        .get(*block as usize)
        .map(|line| line.as_str().into())
}

/// The clause key of a grant's change on its face; a borrowed ability is a
/// printed line, not a clause.
fn grant_clause_at(grant: ability_layers::GrantKey) -> Option<ClauseAt> {
    match grant {
        ability_layers::GrantKey::Static {
            static_ability,
            change,
            ..
        } => Some(ClauseAt::Static {
            static_ability,
            change,
        }),
        ability_layers::GrantKey::Effect { step, change, .. } => {
            Some(ClauseAt::Step { step, change })
        }
        ability_layers::GrantKey::Borrowed { .. } => None,
    }
}

/// The clause key of the follow-up or granted ability `entry` is.
fn entry_clause_at(entry: &StackInstance, block: u32) -> Option<ClauseAt> {
    match entry.kind {
        StackKind::Activated {
            ability: ActivatedAbilityIdentity::Exception { at },
            ..
        }
        | StackKind::Triggered {
            ability:
                EffectiveTriggerAbility::Gained {
                    gained:
                        AbilityKey {
                            location: GainedAbilityLocation::Exception { at },
                            ..
                        },
                },
            ..
        } => Some(at),
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Followup { .. },
            ..
        } => Some(ClauseAt::Followup { block }),
        _ => grant_clause_at(entry.kind.granted_origin()?.grant),
    }
}

/// CR 113.10a: the face a live grant reads: its static grantor's, the face
/// whose instruction created the granting effect (CR 611.2c), or the card
/// it is borrowed from.
pub(super) fn live_grant_definition(
    txn: &RulesTxn,
    grant: ability_layers::GrantKey,
) -> Option<&Definition> {
    match grant {
        ability_layers::GrantKey::Static { grantor, .. } => txn.copiable_definition(grantor).ok(),
        ability_layers::GrantKey::Effect { .. } | ability_layers::GrantKey::Borrowed { .. } => txn
            .face_definition(ability_layers::grant_origin(txn, grant).ok()?.0)
            .ok(),
    }
}

/// CR 113.10: the card that lends `object` its only mana ability. With
/// several, the choice between them names each.
pub(super) fn lone_mana_lender<'txn>(
    txn: &'txn RulesTxn,
    viewer: PlayerId,
    object: &ObjectHandle,
) -> Option<&'txn str> {
    let id = txn.resolve_handle(viewer, object).ok()?;
    if txn.mana_ability_selection(id).ok()? {
        return None;
    }
    match txn.current_mana_abilities(id).ok()?.as_slice() {
        [
            (
                mana_permanents::ManaSlot::Granted(
                    grant @ ability_layers::GrantKey::Borrowed { .. },
                ),
                _,
            ),
        ] => Some(&live_grant_definition(txn, *grant)?.name),
        _ => None,
    }
}

pub(super) fn stack_ability_line<'txn>(
    txn: &'txn RulesTxn,
    entry: &StackInstance,
) -> Option<std::borrow::Cow<'txn, str>> {
    use std::borrow::Cow;
    match entry.kind {
        StackKind::Spell => None,
        StackKind::Body { ref program, .. } => {
            let Instruction::Kernel { source_block, .. } = program.instructions.first()?;
            let labels = txn.face_definition(entry.source_key?).ok()?;
            let labels = labels.source_labels.as_ref()?;
            (labels.blocks.get(*source_block as usize)).map(|line| Cow::Borrowed(line.as_str()))
        }
        StackKind::Triggered { ability, .. } => triggers::trigger_source_label(
            txn,
            entry.source_key,
            ability,
            entry.kind.own_grant(entry.source),
        ),
        // CR 113.7a: a granted ability is described by its granting line.
        StackKind::Activated {
            ability: ActivatedAbilityIdentity::Granted { grant },
            ..
        } => granted_line(
            txn,
            grant,
            Some(entry.kind.grantor_key()?),
            entry.kind.own_grant(entry.source),
        )
        .map(Cow::Owned),
        StackKind::Activated {
            ability: ActivatedAbilityIdentity::Exception { at },
            ..
        } => AbilityKey {
            key: entry.program_key().ok()?,
            location: GainedAbilityLocation::Exception { at },
        }
        .text(txn)
        .map(Cow::Borrowed),
        StackKind::Activated { ability, .. } => {
            let labels = txn
                .face_definition(entry.program_key().ok()?)
                .ok()?
                .source_labels
                .as_ref()?;
            labels
                .blocks
                .get(*labels.activated.get(ability.printed_index()? as usize)? as usize)
                .map(|line| Cow::Borrowed(line.as_str()))
        }
    }
}

pub(super) fn emblem_description(
    txn: &RulesTxn,
    grant: emblems::Emblem,
    index: u32,
) -> Option<DecisionSource> {
    Some(DecisionSource {
        kind: DecisionSourceKind::Triggered,
        // The Ring has no card.
        oracle_id: match grant.source.face() {
            Some(face) => txn.face_definition(face).ok()?.oracle_id.clone(),
            None => String::new(),
        },
        object: None,
        ability: Some(index),
        text: txn.emblem_line(&grant, index).ok()?.into(),
    })
}

pub(super) fn stack_description(
    txn: &RulesTxn,
    viewer: PlayerId,
    entry: &StackInstance,
) -> Option<DecisionSource> {
    if let StackKind::Triggered { ability, .. } = entry.kind
        && let Some((grant, index)) = ability.emblem_origin(txn)
    {
        return emblem_description(txn, grant, index);
    }
    let (kind, ability) = match entry.kind {
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::FaceDown { index, .. },
            ref source_handles,
            ..
        } => {
            return Some(DecisionSource {
                kind: DecisionSourceKind::Triggered,
                oracle_id: String::new(),
                object: Some(source_handles.get(usize::from(viewer.0))?.into()),
                ability: Some(index),
                text: face_down::WARD_LABEL.into(),
            });
        }
        StackKind::Spell => (DecisionSourceKind::Spell, None),
        StackKind::Body { ref by, .. } => {
            let kind = match by {
                crate::engine::BodyCause::Replacement { .. } => DecisionSourceKind::Effect,
                crate::engine::BodyCause::ManaAbility { .. } => DecisionSourceKind::ManaAbility,
                crate::engine::BodyCause::ManaTrigger { .. } => DecisionSourceKind::Triggered,
            };
            return recipient_description(txn, viewer, entry, kind);
        }
        StackKind::Activated {
            ability:
                ActivatedAbilityIdentity::Granted { .. } | ActivatedAbilityIdentity::Exception { .. },
            ..
        } => return recipient_description(txn, viewer, entry, DecisionSourceKind::Activated),
        StackKind::Activated { ability, .. } => {
            (DecisionSourceKind::Activated, ability.printed_index())
        }
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Intrinsic { index },
            ..
        } => (DecisionSourceKind::Triggered, Some(index)),
        StackKind::Triggered { .. } => {
            return recipient_description(txn, viewer, entry, DecisionSourceKind::Triggered);
        }
    };
    // CR 113.7a: an ability on the stack is described from its own face.
    let source = entry.source?;
    let face = match entry.kind.is_spell() {
        true => None,
        false => Some(txn.face_definition(entry.program_key().ok()?).ok()?),
    };
    Some(DecisionSource {
        oracle_id: (txn.kept_ability_oracle_id(source, entry.source_facts.as_ref())).ok()?,
        ..txn.described_face_source(viewer, source, face, kind, ability)?
    })
}

/// CR 113.7: a triggered or granted ability on the stack is described by
/// the object that has it, with the line it shows; a granted one shows its
/// granting line.
fn recipient_description(
    txn: &RulesTxn,
    viewer: PlayerId,
    entry: &StackInstance,
    kind: DecisionSourceKind,
) -> Option<DecisionSource> {
    Some(DecisionSource {
        kind,
        oracle_id: (txn.kept_ability_oracle_id(entry.source?, entry.source_facts.as_ref())).ok()?,
        object: txn.handle_for(viewer, entry.source?).ok(),
        ability: None,
        text: stack_ability_line(txn, entry)?.into_owned(),
    })
}

pub(super) fn effect_source_handle(
    txn: &RulesTxn,
    viewer: PlayerId,
    effect: &EffectKey,
) -> Option<ObjectHandle> {
    effect_candidate_source(txn, viewer, effect)?.object
}

/// The line that says the static ability `key`: its holder's, or that of
/// what gave it.
fn static_line(txn: &RulesTxn, key: ability_layers::StaticKey) -> Option<String> {
    match (key.at, key.source) {
        (StaticAt::Given { grant }, source) => {
            let own = ability_layers::grant_source(txn, grant) == source.object();
            txn.granted_line(grant, None, own)
        }
        (StaticAt::Printed { .. }, StaticSource::Object(id)) => {
            let labels = (txn.copiable_definition(id).ok()?.source_labels).as_ref()?;
            labels.blocks.get(txn.static_block(key)? as usize).cloned()
        }
        (StaticAt::Printed { index }, StaticSource::Emblem(timestamp)) => Some(
            txn.emblem_line(txn.emblem(timestamp).ok()?, index)
                .ok()?
                .into(),
        ),
        (StaticAt::Step { .. }, _) => None,
    }
}

/// The line of its source that makes the rule or effect `effect`: a static
/// ability's, or the instruction's or grant's that created a resolved one.
pub(super) fn effect_line(txn: &RulesTxn, effect: &EffectKey) -> Option<String> {
    match *effect {
        EffectKey::StaticAbility { ability } => static_line(txn, ability),
        EffectKey::Emblem { timestamp } => {
            Some(txn.emblem_line(txn.emblem(timestamp).ok()?, 0).ok()?.into())
        }
        EffectKey::Resolved { id } => {
            let origin = &txn.effect_row(id)?.0.origin;
            if let Some(granted) = origin.granted {
                let own = ability_layers::grant_source(txn, granted.grant) == origin.source;
                return txn.granted_line(granted.grant, Some(granted.key), own);
            }
            let labels = (txn.face_definition(origin.face_key()?).ok()?.source_labels).as_ref()?;
            Some(block_line(labels, None, origin.source_block)?.to_owned())
        }
        _ => None,
    }
}

pub(super) fn effect_candidate_source(
    txn: &RulesTxn,
    viewer: PlayerId,
    effect: &EffectKey,
) -> Option<DecisionSource> {
    let (object, ability, text) = match *effect {
        EffectKey::StaticAbility { ability } => (
            ability.source.object()?,
            ability.at.index(),
            effect_line(txn, effect)?,
        ),
        EffectKey::Resolved { id } => {
            let origin = &txn
                .state
                .rules
                .effects
                .iter()
                .find(|effect| effect.id == id)?
                .origin;
            if origin.granted.is_some() {
                (origin.source?, None, effect_line(txn, effect)?)
            } else {
                identified_candidate_object(txn, viewer, origin.source?)?;
                return txn.effect_decision_context(viewer, effect)?.source;
            }
        }
        EffectKey::IntrinsicProtectionFromEverything { .. }
        | EffectKey::IntrinsicProtectionFromColor { .. }
        | EffectKey::IntrinsicProtectionFromQuality { .. }
        | EffectKey::IntrinsicProtectionFromPlayer { .. }
        | EffectKey::ShieldCounter { .. }
        | EffectKey::Emblem { .. }
        | EffectKey::Delayed { .. } => return None,
    };
    identified_candidate_object(txn, viewer, object)?;
    Some(DecisionSource {
        kind: DecisionSourceKind::Effect,
        oracle_id: txn.visible_ability_oracle_id(object).ok()?.into(),
        object: Some(txn.handle_for(viewer, object).ok()?),
        ability,
        text,
    })
}

/// The title a sourceless trigger shows on the stack, including after a copy.
pub(super) fn stack_trigger_name(
    txn: &RulesTxn,
    viewer: PlayerId,
    entry: &StackInstance,
) -> Option<String> {
    let StackKind::Triggered { ability, .. } = entry.kind else {
        return None;
    };
    if entry.source.is_some() {
        return None;
    }
    txn.visible_trigger_ability::<ObjectHandle, crate::engine::EffectHandle>(ability, None, viewer)
        .ok()?
        .trigger_name()
}

/// The context of a decision `entry` asks for, named at first by its token
/// source (CR 111.4) as its stack row names it; `wording::describe` keeps
/// that name only when the decision has no subject of its own.
pub(super) fn entry_context(
    txn: &RulesTxn,
    viewer: PlayerId,
    entry: &StackInstance,
) -> DecisionContext {
    let named = publish::visibility::stack_ability_source(txn, entry);
    let face_down = entry.kind.is_spell() && entry.source.is_some_and(|id| txn.is_face_down(id));
    DecisionContext {
        name: if face_down {
            face_down::SPELL_LABEL.into()
        } else {
            named
                .ok()
                .and_then(|source| source.name)
                .or_else(|| stack_trigger_name(txn, viewer, entry))
                .unwrap_or_default()
        },
        source: txn.stack_description(viewer, entry),
        ..Default::default()
    }
}

/// The line of `entry` that asks, a trigger's as its source shows it. CR
/// 700.2: of a line that prints modes, only the chosen ones.
fn instruction_line(
    txn: &RulesTxn,
    entry: &StackInstance,
    source_block: u32,
    text: &str,
) -> DecisionInstruction {
    let modal = txn.modal_declaration(entry).ok().flatten();
    let chosen = (modal.filter(|modal| modal.source_block == source_block))
        .and_then(|_| txn.announced_modes(entry).ok()?)
        .map(|(_, mut lines)| {
            lines.dedup();
            lines.join(" ")
        });
    let text = chosen.as_deref().unwrap_or(text);
    let text = match entry.kind {
        StackKind::Triggered { .. } => reminders::with_reminder(text.into()).into_owned(),
        _ => text.to_owned(),
    };
    DecisionInstruction { source_block, text }
}

/// CR 109.5: "you" on a card is its controller, who another player asked to
/// act on the line is not.
fn says_who_you_is(
    mut line: DecisionInstruction,
    controller: PlayerId,
    viewer: PlayerId,
) -> DecisionInstruction {
    let says_you = (line.text.split(|c: char| !c.is_alphabetic()))
        .any(|word| word.eq_ignore_ascii_case("you") || word.eq_ignore_ascii_case("your"));
    if controller != viewer && says_you {
        let name = player_name(controller);
        line.text.push_str(&format!(" (“You” is {name}.)"));
    }
    line
}

fn kernel_provenance(
    txn: &RulesTxn,
    viewer: PlayerId,
    task: &kir::Task,
    reason: &Reason<Viewer>,
) -> Option<DecisionContext> {
    if task.has_library_choice() && matches!(reason, Reason::CommanderReturn { .. }) {
        return None;
    }
    let entry = txn.entry(txn.kernel_root().ok()?.stack_id).ok()?;
    let (source_block, candidate) = txn.kernel_choice_context(task).ok()?;
    let labels = txn.program_labels(entry);
    if task.has_library_choice() && labels.is_none() {
        return Some(DecisionContext {
            source: None,
            ..entry_context(txn, viewer, entry)
        });
    }
    let instruction = if let (Reason::ChooseValue { .. }, Some(object)) = (reason, candidate) {
        let handle = txn.handle_for(viewer, object).ok()?;
        let name = object_candidate_text(txn, viewer, &handle, false);
        Some(DecisionInstruction {
            source_block,
            text: format!("Choose an option for {name}."),
        })
    } else {
        labels
            .and_then(|labels| {
                block_line(labels, entry_clause_at(entry, source_block), source_block)
            })
            .map(|text| instruction_line(txn, entry, source_block, text))
            .map(|line| says_who_you_is(line, entry.controller, viewer))
    };
    Some(DecisionContext {
        instruction,
        ..entry_context(txn, viewer, entry)
    })
}

fn direct_frame_provenance(
    txn: &RulesTxn,
    viewer: PlayerId,
    reason: &Reason<Viewer>,
) -> Option<Option<DecisionContext>> {
    match (&txn.state.rules.frame, reason) {
        (Frame::BattlefieldEntry { entry }, Reason::OptionalEffect) => Some(
            txn.battlefield_entry_payment_source(viewer, entry)
                .map(|source| DecisionContext {
                    source: Some(source),
                    ..Default::default()
                }),
        ),
        // CR 702.94a: only the drawing player sees the card it offers.
        (Frame::RevealAsDrawn { player, object, .. }, _) if *player == viewer => Some(
            txn.described_source(viewer, *object, DecisionSourceKind::Effect, None)
                .map(|source| DecisionContext {
                    source: Some(source),
                    ..Default::default()
                }),
        ),
        (Frame::UntapStep { choice }, _) if choice.player == viewer => Some(
            untap_step::question_source(txn, choice)
                .filter(|&source| identified_candidate_object(txn, viewer, source).is_some())
                .and_then(|source| {
                    txn.described_source(viewer, source, DecisionSourceKind::Effect, None)
                })
                .map(|source| DecisionContext {
                    source: Some(source),
                    ..Default::default()
                }),
        ),
        (Frame::ManaSourceChoice { player, source, .. }, _) if *player == viewer => Some(
            txn.described_source(viewer, *source, DecisionSourceKind::ManaAbility, None)
                .map(|source| DecisionContext {
                    source: Some(source),
                    ..Default::default()
                }),
        ),
        (Frame::ManaTrigger { mana }, Reason::ManaColor { .. }) => {
            let source = txn
                .mana_child_request(mana)
                .ok()
                .flatten()
                .filter(|decision| decision.player == viewer)
                .and_then(|decision| match decision.reason {
                    Reason::ManaColor {
                        source: Some(source),
                        ..
                    } => Some(source),
                    _ => None,
                })
                .and_then(|source| {
                    txn.described_source(viewer, source, DecisionSourceKind::Triggered, None)
                });
            Some(source.map(|source| DecisionContext {
                source: Some(source),
                ..Default::default()
            }))
        }
        (Frame::ManaAbility { activation }, _) if activation.player == viewer => {
            // CR 113.7a, 608.2h: a source that left to pay the cost is
            // described as its paid receipt kept it.
            let kept = match activation.paid_source() {
                Some(before) if txn.current(activation.source).is_err() => {
                    match txn.fact_definition(before).ok() {
                        Some(def) => Some(def),
                        None => return Some(None),
                    }
                }
                _ => None,
            };
            // CR 113.7a: use the same face the mana ability resolves from.
            let (kept, index) = match activation.printed_origin(txn) {
                Ok(Some((key, index))) => (Some(txn.face_definition(key).ok()?), Some(index)),
                Ok(None) => (kept, None),
                Err(_) => return Some(None),
            };
            Some(
                txn.described_face_source(
                    viewer,
                    activation.source,
                    kept,
                    DecisionSourceKind::ManaAbility,
                    index,
                )
                .map(|source| DecisionContext {
                    source: Some(source),
                    ..Default::default()
                }),
            )
        }
        // CR 116.2b: a special action uses no stack, so no spell on it is
        // its source.
        (Frame::Paying { payment }, _) if payment.action().is_some() => Some(None),
        _ => None,
    }
}

pub(super) fn provenance(
    txn: &RulesTxn,
    viewer: PlayerId,
    reason: &Reason<Viewer>,
) -> Option<DecisionContext> {
    match &txn.state.rules.frame {
        Frame::Kernel { task } => return kernel_provenance(txn, viewer, task, reason),
        Frame::Paying { payment } if payment.for_.resume().is_some() => {
            return kernel_provenance(txn, viewer, payment.task(txn).ok()?, reason);
        }
        _ => {}
    }
    if let Some(direct) = direct_frame_provenance(txn, viewer, reason) {
        return direct;
    }

    // No stack fallback for setup, combat, cleanup, rule choices or observers.
    // Otherwise a different player's pending source could leak through context.
    let entry = match (&txn.state.rules.frame, reason) {
        (Frame::ResolutionChoice { frame, .. }, _) => txn.entry(frame.stack_id).ok()?,
        // CR 903.9b: the resolving spell or ability moves the commander.
        (Frame::ReplacementOrder { .. }, Reason::CommanderReturn { .. }) => {
            txn.entry(txn.kernel_root().ok()?.stack_id).ok()?
        }
        // CR 601.2h, 602.2b: a choice made while paying a chosen-object cost
        // belongs to the spell or ability being cast or activated.
        (Frame::ChosenObjectCost { cast, .. }, _) => txn.entry(cast.stack_id).ok()?,
        (
            _,
            Reason::AdditionalCosts
            | Reason::ManaCostChoices
            | Reason::ChooseModes
            | Reason::AnnounceX
            | Reason::Divide
            | Reason::CounterRemovalCost { .. }
            | Reason::Targets { .. }
            | Reason::Mana { .. }
            | Reason::SpendMana { .. }
            | Reason::OrderCosts
            | Reason::ChosenObjectCost { .. }
            | Reason::SacrificeCost,
        ) => txn.top().ok()?,
        _ => return None,
    };
    let mut context = entry_context(txn, viewer, entry);
    let Some(labels) = txn.program_labels(entry) else {
        return Some(context);
    };
    let block = match &txn.state.rules.frame {
        Frame::ResolutionChoice { frame, .. } => {
            // source_block is a typed instruction provenance index, not text parsing.
            txn.program_for(txn.entry(frame.stack_id).ok()?)
                .ok()?
                .instructions
                .get(frame.cursor as usize)
                .map(Instruction::source_block)
        }
        _ => None,
    };
    context.instruction = block.and_then(|source_block| {
        block_line(labels, entry_clause_at(entry, source_block), source_block)
            .map(|text| instruction_line(txn, entry, source_block, text))
    });
    Some(context)
}

pub(super) fn effect_decision_context(
    txn: &RulesTxn,
    viewer: PlayerId,
    effect: &EffectKey,
) -> Option<DecisionContext> {
    let (object, key, source_block, grant) = match effect {
        // SourceLabels maps indexed static abilities but has no block
        // mapping for intrinsic keywords. The candidate names its source.
        EffectKey::IntrinsicProtectionFromEverything { .. }
        | EffectKey::IntrinsicProtectionFromColor { .. }
        | EffectKey::IntrinsicProtectionFromQuality { .. }
        | EffectKey::IntrinsicProtectionFromPlayer { .. }
        | EffectKey::ShieldCounter { .. }
        | EffectKey::StaticAbility { .. }
        | EffectKey::Emblem { .. }
        | EffectKey::Delayed { .. } => return None,
        EffectKey::Resolved { id } => {
            let effect = txn.state.rules.effects.iter().find(|e| e.id == *id)?;
            (
                effect.origin.source?,
                effect.origin.face_key()?,
                effect.origin.source_block,
                effect
                    .origin
                    .granted
                    .and_then(|granted| grant_clause_at(granted.grant)),
            )
        }
    };
    // CR 113.7a: label the effect from the face whose program created it.
    let definition = txn.face_definition(key).ok()?;
    let labels = definition.source_labels.as_ref()?;
    let text = block_line(labels, grant, source_block)?.to_owned();
    let origin = (txn.effect_origin_view::<ObjectHandle>(viewer, effect)).ok()?;
    Some(DecisionContext {
        source: Some(DecisionSource {
            kind: DecisionSourceKind::Effect,
            // CR 113.7a: the source, not the card that lent it the ability.
            oracle_id: match origin.source_name {
                Some(_) => String::new(),
                None => origin.source_oracle_id.unwrap_or(origin.oracle_id),
            },
            object: txn.handle_for(viewer, object).ok(),
            ability: None,
            text: text.clone(),
        }),
        instruction: Some(DecisionInstruction { source_block, text }),
        name: origin.source_name.unwrap_or_default(),
        ..Default::default()
    })
}
