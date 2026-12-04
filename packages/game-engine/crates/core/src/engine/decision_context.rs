//! Permitted descriptions copied from offline compiler labels and the current frame.
//! Descriptions grant no legality, numeric bound, payment plan or rules permission.
use super::*;

impl RulesTxn {
    /// `face`: the face the trigger came from (CR 113.7a, 712.18).
    #[inline]
    pub(crate) fn trigger_source_label(
        &self,
        source: ObjectId,
        face: CardFace,
        ability: EffectiveTriggerAbility,
    ) -> Option<std::borrow::Cow<'_, str>> {
        trigger_source_label(self, source, face, ability)
    }

    #[inline]
    pub(super) fn described_source(
        &self,
        viewer: PlayerId,
        object: ObjectId,
        kind: DecisionSourceKind,
        ability: Option<u32>,
    ) -> Option<DecisionSource> {
        described_source(self, viewer, object, kind, ability)
    }

    /// `face` overrides the object's current face for an ability that was
    /// activated or triggered from another face.
    #[inline]
    fn described_face_source(
        &self,
        viewer: PlayerId,
        object: ObjectId,
        face: Option<CardFace>,
        kind: DecisionSourceKind,
        ability: Option<u32>,
    ) -> Option<DecisionSource> {
        described_face_source(self, viewer, object, face, kind, ability)
    }

    /// The granting static's printed line, named by its source.
    #[inline]
    fn granted_line(
        &self,
        grant: ability_layers::GrantKey,
        face: Option<CardFace>,
    ) -> Option<String> {
        granted_line(self, grant, face)
    }

    #[inline]
    fn stack_description(&self, viewer: PlayerId, entry: &StackInstance) -> Option<DecisionSource> {
        stack_description(self, viewer, entry)
    }

    #[inline]
    pub(crate) fn permitted_decision_context(
        &self,
        viewer: PlayerId,
        request: Option<&Decision<Viewer>>,
    ) -> Option<DecisionContext> {
        permitted_decision_context(self, viewer, request)
    }

    #[inline]
    fn candidate_label(&self, viewer: PlayerId, candidate: &Candidate<Viewer>) -> CandidateLabel {
        candidate_label(self, viewer, candidate)
    }

    #[inline]
    fn frame_context(&self, viewer: PlayerId, reason: &Reason<Viewer>) -> Option<DecisionContext> {
        frame_context(self, viewer, reason)
    }
}

fn trigger_source_label(
    txn: &RulesTxn,
    source: ObjectId,
    face: CardFace,
    ability: EffectiveTriggerAbility,
) -> Option<std::borrow::Cow<'_, str>> {
    use std::borrow::Cow;
    let (source, index, is_static) = match ability {
        EffectiveTriggerAbility::Rule { ability } => return Some(Cow::Borrowed(ability.label())),
        EffectiveTriggerAbility::Intrinsic { index } => (source, index, false),
        // CR 113.7a: a granted trigger is labelled by its granting line,
        // read from the grantor face its identity names.
        EffectiveTriggerAbility::Granted { grant, face } => {
            return txn.granted_line(grant, Some(face)).map(Cow::Owned);
        }
        EffectiveTriggerAbility::Followup { creator } => {
            let block = txn
                .resolution_trigger_program(creator)
                .ok()?
                .instructions
                .first()?
                .source_block();
            return txn
                .face_definition(source.card, txn.resolution_trigger_face(creator).ok()?)
                .ok()?
                .source_labels
                .as_ref()?
                .blocks
                .get(block as usize)
                .map(|line| Cow::Borrowed(line.as_str()));
        }
    };
    let labels = txn
        .face_definition(source.card, face)
        .ok()?
        .source_labels
        .as_ref()?;
    let blocks = if is_static {
        &labels.statics
    } else {
        &labels.triggered
    };
    labels
        .blocks
        .get(*blocks.get(index as usize)? as usize)
        .map(|line| Cow::Borrowed(line.as_str()))
}
fn described_source(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: ObjectId,
    kind: DecisionSourceKind,
    ability: Option<u32>,
) -> Option<DecisionSource> {
    txn.described_face_source(viewer, object, None, kind, ability)
}
fn described_face_source(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: ObjectId,
    face: Option<CardFace>,
    kind: DecisionSourceKind,
    ability: Option<u32>,
) -> Option<DecisionSource> {
    if txn.current(object).is_ok_and(|o| o.hideaway.is_some()) {
        return None;
    }
    let definition = match face {
        Some(face) => txn.face_definition(object.card, face).ok()?,
        None => txn.copiable_definition(object).ok()?,
    };
    let granted = txn.granted_mana_abilities(object).ok()?;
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
        let lines = granted
            .iter()
            .map(|(grant, _)| txn.granted_line(*grant, None))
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
            text: format!("Tap: Add {symbols}. (Intrinsic basic land mana ability.)"),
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
fn granted_line(
    txn: &RulesTxn,
    grant: ability_layers::GrantKey,
    face: Option<CardFace>,
) -> Option<String> {
    let definition = match face {
        Some(face) => txn.face_definition(grant.grantor.card, face).ok()?,
        None => txn.copiable_definition(grant.grantor).ok()?,
    };
    let labels = definition.source_labels.as_ref()?;
    let index = grant.static_ability as usize;
    let line = labels.blocks.get(*labels.statics.get(index)? as usize)?;
    Some(format!("Granted by {}: {line}", definition.name))
}
fn stack_description(
    txn: &RulesTxn,
    viewer: PlayerId,
    entry: &StackInstance,
) -> Option<DecisionSource> {
    let (kind, ability) = match entry.kind {
        StackKind::Spell => (DecisionSourceKind::Spell, None),
        // CR 113.7a: a granted ability is described by its granting line.
        StackKind::Activated {
            ability: ActivatedAbilityIdentity::Granted { grant },
            ref grantor,
            ..
        } => {
            let face = grantor.as_deref()?.face;
            return Some(DecisionSource {
                kind: DecisionSourceKind::Activated,
                oracle_id: txn.visible_ability_oracle_id(grant.grantor).ok()?.into(),
                // CR 113.7a: the grantor as announced; it may have left.
                object: entry
                    .kind
                    .grantor()
                    .and_then(|record| record.handles.get(viewer.0 as usize))
                    .map(Into::into),
                ability: None,
                text: txn.granted_line(grant, Some(face))?,
            });
        }
        StackKind::Activated { ability, .. } => {
            (DecisionSourceKind::Activated, ability.printed_index())
        }
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Intrinsic { index },
            ..
        } => (DecisionSourceKind::Triggered, Some(index)),
        // CR 113.7a: as a granted activation, a granted trigger is
        // described by its grantor and granting line.
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Granted { grant, face },
            ..
        } => {
            return Some(DecisionSource {
                kind: DecisionSourceKind::Triggered,
                oracle_id: txn.visible_ability_oracle_id(grant.grantor).ok()?.into(),
                // CR 113.7a: the grantor as announced; it may have left.
                object: entry
                    .kind
                    .grantor()
                    .and_then(|record| record.handles.get(viewer.0 as usize))
                    .map(Into::into),
                ability: None,
                text: txn.granted_line(grant, Some(face))?,
            });
        }
        StackKind::Triggered { ability, .. } => {
            return Some(DecisionSource {
                kind: DecisionSourceKind::Triggered,
                oracle_id: txn.visible_ability_oracle_id(entry.source?).ok()?.into(),
                object: txn.handle_for(viewer, entry.source?).ok(),
                ability: None,
                text: txn
                    .trigger_source_label(entry.source?, entry.source_face, ability)?
                    .into(),
            });
        }
    };
    // CR 113.7a: an ability on the stack is described from its own face.
    let face = (!entry.kind.is_spell()).then_some(entry.source_face);
    txn.described_face_source(viewer, entry.source?, face, kind, ability)
}
fn permitted_decision_context(
    txn: &RulesTxn,
    viewer: PlayerId,
    request: Option<&Decision<Viewer>>,
) -> Option<DecisionContext> {
    let decision = request?;
    let mut context = txn
        .frame_context(viewer, &decision.reason)
        .unwrap_or_default();
    context.candidates = decision
        .candidates
        .iter()
        .map(|c| txn.candidate_label(viewer, c))
        .collect();
    Some(context)
}
fn candidate_label(
    txn: &RulesTxn,
    viewer: PlayerId,
    candidate: &Candidate<Viewer>,
) -> CandidateLabel {
    let describe = |handle, kind, ability| {
        txn.resolve_handle(viewer, handle)
            .ok()
            .and_then(|id| txn.described_source(viewer, id, kind, ability))
    };
    let mut source = None;
    let text = match candidate {
        Candidate::CostTerm { order } => txn
            .payment_order_label(order)
            .unwrap_or_else(|| "Choose payment order".into()),
        Candidate::Action { action } => match action {
            Action::Pass => "Pass priority".into(),
            Action::PlayLand { .. } => "Play land".into(),
            Action::CastGranted { .. } => "Cast using graveyard permission".into(),
            Action::Cast { card } => {
                source = describe(card, DecisionSourceKind::Spell, None);
                "Cast spell".into()
            }
            Action::PlayLandBackFace { object } | Action::CastBackFace { card: object } => {
                let cast = matches!(action, Action::CastBackFace { .. });
                let definition = txn
                    .resolve_handle(viewer, object)
                    .ok()
                    .and_then(|id| txn.face_definition(id.card, CardFace::Back).ok());
                if cast {
                    source = definition.and_then(|d| {
                        Some(DecisionSource {
                            kind: DecisionSourceKind::Spell,
                            oracle_id: d.oracle_id.clone(),
                            object: Some(object.clone()),
                            ability: None,
                            text: d.source_labels.as_ref()?.text.clone(),
                        })
                    });
                }
                let verb = if cast { "Cast" } else { "Play" };
                definition.map_or_else(
                    || format!("{verb} back face"),
                    |d| format!("{verb} {}", d.name),
                )
            }
            Action::ActivateAbility {
                ability: ActivatedAbilityIdentity::Granted { grant },
                ..
            } => {
                let key = txn
                    .resolve_handle(viewer, &grant.grantor)
                    .ok()
                    .map(|grantor| ability_layers::GrantKey {
                        grantor,
                        static_ability: grant.static_ability,
                        change: grant.change,
                    });
                source = key.and_then(|key| {
                    Some(DecisionSource {
                        kind: DecisionSourceKind::Activated,
                        oracle_id: txn.visible_ability_oracle_id(key.grantor).ok()?.into(),
                        object: Some(grant.grantor.clone()),
                        ability: None,
                        text: txn.granted_line(key, None)?,
                    })
                });
                key.and_then(|key| txn.copiable_definition(key.grantor).ok())
                    .map_or_else(
                        || "Activate granted ability".into(),
                        |d| format!("Activate ability granted by {}", d.name),
                    )
            }
            Action::ActivateAbility { object, ability } => {
                source = describe(
                    object,
                    DecisionSourceKind::Activated,
                    ability.printed_index(),
                );
                "Activate ability".into()
            }
            // CR 708.5: the controller may look at the card it casts or
            // turns face up; the label shows only its own viewer.
            Action::CastFaceDown { card } => {
                source = describe(card, DecisionSourceKind::Spell, None);
                "Cast face down".into()
            }
            Action::TurnFaceUp { object } => {
                source = describe(object, DecisionSourceKind::Spell, None);
                "Turn face up".into()
            }
            Action::ActivateMana { object } => {
                // A source with granted abilities is described whole.
                let granted = txn
                    .resolve_handle(viewer, object)
                    .and_then(|id| txn.granted_mana_abilities(id))
                    .is_ok_and(|abilities| !abilities.is_empty());
                source = describe(
                    object,
                    DecisionSourceKind::ManaAbility,
                    (!granted).then_some(0),
                );
                "Activate mana ability".into()
            }
        },
        Candidate::Object { object }
        | Candidate::Replacement {
            choice: ReplacementOption::Source { object },
        } => object.0.clone(),
        Candidate::Stack { stack } => txn
            .state
            .rules
            .stack
            .iter()
            .find(|entry| txn.stack_handle_for(viewer, entry.id).as_ref() == Ok(stack))
            .and_then(|entry| {
                txn.stack_definition(entry).ok().map(|definition| {
                    if entry.kind.is_spell() {
                        definition.name.clone()
                    } else {
                        format!("Ability of {}", definition.name)
                    }
                })
            })
            .unwrap_or_else(|| stack.0.clone()),
        Candidate::Player { player } => format!("Player {}", player.0 + 1),
        Candidate::Trigger { trigger } => txn
            .resolve_trigger_handle(viewer, trigger)
            .ok()
            .and_then(|id| txn.visible_pending_trigger(viewer, id).ok())
            .and_then(|row| row.label)
            .unwrap_or_else(|| trigger.0.clone()),
        Candidate::Replacement {
            choice: ReplacementOption::Damage { effect, damage },
        } => txn
            .resolve_damage_effect_pair(viewer, effect, damage)
            .ok()
            .and_then(|(effect, damage)| {
                txn.visible_damage_effect_candidate(
                    viewer,
                    &DamageEffectCandidate { effect, damage },
                )
                .ok()
            })
            .and_then(|row| row.label)
            .unwrap_or_else(|| effect.0.clone()),
        Candidate::Replacement {
            choice:
                ReplacementOption::Move {
                    destination,
                    grants_play,
                },
        } => match (destination, grants_play) {
            (Zone::Exile, true) => "Exile with permission to play".into(),
            (Zone::Exile, false) => "Exile".into(),
            (Zone::Hand { .. }, _) => "Return to hand".into(),
            (Zone::Command { .. }, _) => "Put in the command zone".into(),
            (Zone::Library { .. }, _) => "Put in the library".into(),
            (Zone::Graveyard { .. }, _) => "Put in the graveyard".into(),
            (Zone::Battlefield, _) => "Put onto the battlefield".into(),
            (Zone::Stack, _) => "Put on the stack".into(),
        },
        Candidate::CreatureType { kind } => kind.name().into(),
        Candidate::CardType { kind } => kind.name().into(),
        Candidate::Instruction { index } => txn
            .instruction_option_label(*index)
            .unwrap_or_else(|| format!("Option {}", u32::from(*index) + 1)),
        Candidate::Color { color } => format!("{color:?}"),
        Candidate::ManaBundle { symbols } => symbols
            .iter()
            .map(|color| format!("{{{color:?}}}"))
            .collect(),
        Candidate::ManaAbility { ability } => match ability {
            ManaAbilityIdentity::Intrinsic { color } => format!("Add {{{color:?}}}"),
            ManaAbilityIdentity::Printed { index } => format!("Mana ability {}", index + 1),
            ManaAbilityIdentity::Granted { grant } => {
                // Grants from two same-named grantors differ by their
                // source: the grantor's handle and its granting line.
                let key = txn
                    .resolve_handle(viewer, &grant.grantor)
                    .ok()
                    .map(|grantor| ability_layers::GrantKey {
                        grantor,
                        static_ability: grant.static_ability,
                        change: grant.change,
                    });
                source = key.and_then(|key| {
                    Some(DecisionSource {
                        kind: DecisionSourceKind::ManaAbility,
                        oracle_id: txn.visible_ability_oracle_id(key.grantor).ok()?.into(),
                        object: Some(grant.grantor.clone()),
                        ability: None,
                        text: txn.granted_line(key, None)?,
                    })
                });
                key.and_then(|key| txn.copiable_definition(key.grantor).ok())
                    .map_or_else(
                        || "Granted mana ability".into(),
                        |d| format!("Mana ability granted by {}", d.name),
                    )
            }
        },
        Candidate::AdditionalCost { id, .. } => id.clone(),
        Candidate::Modes { labels, .. } => labels.join(" / "),
        Candidate::HybridPayment { payment } => match payment {
            HybridPayment::Mana(color) => format!("{{{color:?}}}"),
            HybridPayment::PayTwoLife => "Pay 2 life".into(),
            HybridPayment::PayTwoGeneric => "{2}".into(),
        },
        Candidate::Flag { flag } => match flag {
            Flag::Accept => "Accept",
            Flag::Decline => "Decline",
            Flag::Keep => "Keep",
            Flag::Mulligan => "Mulligan",
            Flag::CommandZone => "Command zone",
            Flag::Destination => "Original destination",
        }
        .into(),
    };
    CandidateLabel { text, source }
}
fn frame_context(
    txn: &RulesTxn,
    viewer: PlayerId,
    reason: &Reason<Viewer>,
) -> Option<DecisionContext> {
    if let Frame::Kernel { task } = &txn.state.rules.frame {
        if task.has_library_choice() && matches!(reason, Reason::CommanderReturn { .. }) {
            return None;
        }
        let entry = txn.entry(txn.kernel_root().ok()?.stack_id).ok()?;
        let (source_block, candidate) = txn.kernel_choice_context(task).ok()?;
        let labels = txn.stack_definition(entry).ok()?.source_labels.as_ref();
        if task.has_library_choice() && labels.is_none() {
            return None;
        }
        let instruction = if let Some(object) = candidate {
            let name = if task.publicly_reveals(object) {
                txn.definition(object.card).ok()?.name.clone()
            } else {
                txn.handle_for(viewer, object).ok()?.0
            };
            Some(DecisionInstruction {
                source_block,
                text: format!("Include {name} among the chosen objects?"),
            })
        } else {
            labels
                .and_then(|labels| labels.blocks.get(source_block as usize))
                .map(|text| DecisionInstruction {
                    source_block,
                    text: text.clone(),
                })
        };
        return Some(DecisionContext {
            source: txn.stack_description(viewer, entry),
            instruction,
            candidates: vec![],
        });
    }

    // No stack fallback for setup, combat, cleanup, rule choices or observers.
    // Otherwise a different player's pending source could leak through context.
    let entry = match (&txn.state.rules.frame, reason) {
        (Frame::BattlefieldEntry { entry }, Reason::OptionalEffect) => {
            return txn
                .battlefield_entry_payment_source(viewer, entry)
                .map(|source| DecisionContext {
                    source: Some(source),
                    ..Default::default()
                });
        }
        (Frame::ManaSourceChoice { player, source, .. }, _) if *player == viewer => {
            return txn
                .described_source(viewer, *source, DecisionSourceKind::ManaAbility, None)
                .map(|source| DecisionContext {
                    source: Some(source),
                    ..Default::default()
                });
        }
        (Frame::ManaTrigger { mana }, Reason::ManaColor { .. }) => {
            let decision = txn.mana_child_request(mana).ok()?;
            if decision.player != viewer {
                return None;
            }
            let Reason::ManaColor {
                source: Some(source),
            } = decision.reason
            else {
                return None;
            };
            return txn
                .described_source(viewer, source, DecisionSourceKind::Triggered, None)
                .map(|source| DecisionContext {
                    source: Some(source),
                    ..Default::default()
                });
        }
        (Frame::ManaAbility { activation }, _) if activation.player == viewer => {
            return txn
                .described_source(
                    viewer,
                    activation.source,
                    DecisionSourceKind::ManaAbility,
                    activation.printed_index(),
                )
                .map(|source| DecisionContext {
                    source: Some(source),
                    ..Default::default()
                });
        }
        (Frame::ResolutionPayment { frame, .. } | Frame::ResolutionChoice { frame, .. }, _) => {
            txn.entry(frame.stack_id).ok()?
        }
        (
            _,
            Reason::ManaCostChoices
            | Reason::ChooseModes
            | Reason::AnnounceX
            | Reason::Targets { .. }
            | Reason::Mana { .. }
            | Reason::SpendMana { .. }
            | Reason::OrderCosts
            | Reason::ChosenObjectCost { .. }
            | Reason::SacrificeCost,
        ) => txn.top().ok()?,
        _ => return None,
    };
    let mut context = DecisionContext {
        source: txn.stack_description(viewer, entry),
        ..Default::default()
    };
    let labels = txn.stack_definition(entry).ok()?.source_labels.as_ref()?;
    let block = match &txn.state.rules.frame {
        Frame::ResolutionPayment { frame, .. } | Frame::ResolutionChoice { frame, .. } => {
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
        labels
            .blocks
            .get(source_block as usize)
            .map(|text| DecisionInstruction {
                source_block,
                text: text.clone(),
            })
    });
    Some(context)
}

impl RulesTxn {
    #[inline]
    pub(crate) fn effect_decision_context(
        &self,
        viewer: PlayerId,
        effect: &EffectKey,
    ) -> Option<DecisionContext> {
        effect_decision_context(self, viewer, effect)
    }
}

fn effect_decision_context(
    txn: &RulesTxn,
    viewer: PlayerId,
    effect: &EffectKey,
) -> Option<DecisionContext> {
    let (object, face, source_block) = match effect {
        // SourceLabels maps indexed static abilities but has no block
        // mapping for intrinsic keywords. The candidate names its source.
        EffectKey::IntrinsicProtectionFromEverything { .. }
        | EffectKey::IntrinsicProtectionFromColor { .. }
        | EffectKey::StaticAbility { .. } => return None,
        EffectKey::Resolved { id } => {
            let effect = txn.state.rules.effects.iter().find(|e| e.id == *id)?;
            (
                effect.origin.source,
                effect.origin.source_face,
                effect.origin.source_block,
            )
        }
    };
    // CR 113.7a: label the effect from the face whose program created it.
    let definition = txn.face_definition(object.card, face).ok()?;
    let labels = definition.source_labels.as_ref()?;
    let text = labels.blocks.get(source_block as usize)?.clone();
    Some(DecisionContext {
        source: Some(DecisionSource {
            kind: DecisionSourceKind::Effect,
            oracle_id: txn.visible_ability_oracle_id(object).ok()?.into(),
            object: txn.handle_for(viewer, object).ok(),
            ability: None,
            text: text.clone(),
        }),
        instruction: Some(DecisionInstruction { source_block, text }),
        candidates: vec![],
    })
}
