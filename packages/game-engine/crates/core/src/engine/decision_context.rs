//! Permitted descriptions copied from offline compiler labels and the current frame.
//! Descriptions grant no legality, numeric bound, payment plan or rules permission.
use super::*;
use mtg_contracts::{
    ClauseAt,
    kir::{Node, Ref, ReplacedEvent, SetExpr, Verb},
};
mod wording;
#[cfg(feature = "testkit")]
pub use wording::PickRoute;
pub use wording::refusal_reason;
pub(in crate::engine) use wording::{
    answer_words, cost_name, option_offer, option_words, plain_mana,
};

impl RulesTxn {
    /// A replacement effect's source object, when this viewer can see it.
    #[inline]
    pub(in crate::engine) fn effect_source_handle(
        &self,
        viewer: PlayerId,
        effect: &EffectKey,
    ) -> Option<ObjectHandle> {
        effect_source_handle(self, viewer, effect)
    }

    /// `key`: the values the trigger came from (CR 113.7a, 712.15);
    /// `own`: a granted trigger was granted by the object that has it.
    #[inline]
    pub(crate) fn trigger_source_label(
        &self,
        key: Option<copiable_identity::ValuesKey>,
        ability: EffectiveTriggerAbility,
        own: bool,
    ) -> Option<std::borrow::Cow<'_, str>> {
        trigger_source_label(self, key, ability, own)
    }

    #[inline]
    pub(in crate::engine) fn trigger_order_source_label(
        &self,
        viewer: PlayerId,
        trigger: &PendingTrigger,
    ) -> CandidateLabel {
        trigger_order_source_label(self, viewer, trigger)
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

    /// `definition` overrides the object's live copiable values with the
    /// moment the caller names: the face an ability was activated or
    /// triggered from, or a departed source as it was.
    #[inline]
    fn described_face_source(
        &self,
        viewer: PlayerId,
        object: ObjectId,
        definition: Option<&Definition>,
        kind: DecisionSourceKind,
        ability: Option<u32>,
    ) -> Option<DecisionSource> {
        described_face_source(self, viewer, object, definition, kind, ability)
    }

    /// The granting static's printed line, named by its source unless
    /// `own` (the object that has it granted it).
    #[inline]
    pub(in crate::engine) fn granted_line(
        &self,
        grant: ability_layers::GrantKey,
        key: Option<copiable_identity::ValuesKey>,
        own: bool,
    ) -> Option<String> {
        granted_line(self, grant, key, own)
    }

    /// The line an ability on the stack shows, read only from the values it
    /// saved as it was put there, so it never changes while it waits (CR
    /// 113.7a). None for a spell or a gained ability.
    #[inline]
    pub(in crate::engine) fn stack_ability_line(
        &self,
        entry: &StackInstance,
    ) -> Option<std::borrow::Cow<'_, str>> {
        stack_ability_line(self, entry)
    }

    #[inline]
    pub(in crate::engine) fn stack_description(
        &self,
        viewer: PlayerId,
        entry: &StackInstance,
    ) -> Option<DecisionSource> {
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
    pub(crate) fn policy_decision_context(
        &self,
        viewer: PlayerId,
        request: Option<&Decision<Viewer>>,
    ) -> Option<DecisionContext> {
        policy_decision_context(self, viewer, request)
    }

    #[inline]
    fn candidate_label(
        &self,
        viewer: PlayerId,
        candidate: &Candidate<Viewer>,
        rules_candidate: Option<&Candidate<Rules>>,
    ) -> CandidateLabel {
        candidate_label(self, viewer, candidate, rules_candidate)
    }
}

fn trigger_order_source_label(
    txn: &RulesTxn,
    viewer: PlayerId,
    trigger: &PendingTrigger,
) -> CandidateLabel {
    let source = trigger_candidate_source(txn, viewer, trigger);
    let unnamed = std::borrow::Cow::Borrowed("Triggered ability");
    let fallback = match trigger.ability {
        EffectiveTriggerAbility::Rule { ability } => ability.label().into(),
        EffectiveTriggerAbility::Emblem { emblem, index } => {
            txn.emblem_line(&emblem, index).unwrap_or("Emblem").into()
        }
        // CR 113.7a: another object's grant names its grantor, never the
        // source this seat can't identify. Its own lines would name it.
        ability @ EffectiveTriggerAbility::Granted { .. } if !trigger.own_grant() => {
            trigger_source_label(txn, trigger.source_key, ability, false).unwrap_or(unnamed)
        }
        _ => unnamed,
    };
    CandidateLabel {
        text: source_text(&source, &fallback),
        source,
        ..CandidateLabel::default()
    }
}

fn trigger_source_label(
    txn: &RulesTxn,
    key: Option<copiable_identity::ValuesKey>,
    ability: EffectiveTriggerAbility,
    own: bool,
) -> Option<std::borrow::Cow<'_, str>> {
    use std::borrow::Cow;
    if let Some((grant, index)) = ability.emblem_origin(txn) {
        return txn.emblem_line(&grant, index).ok().map(Cow::Borrowed);
    }
    let (key, index, is_static) = match ability {
        EffectiveTriggerAbility::FaceDown { .. } => {
            return Some(Cow::Borrowed(face_down::WARD_LABEL));
        }
        EffectiveTriggerAbility::Rule { ability } => return Some(Cow::Borrowed(ability.label())),
        EffectiveTriggerAbility::Emblem { .. } => return None,
        EffectiveTriggerAbility::Gained { gained: origin } => {
            return origin.text(txn).map(Cow::Borrowed);
        }
        EffectiveTriggerAbility::Intrinsic { index } => (key?, index, false),
        // CR 113.7a: a granted trigger is labelled by its granting line,
        // read from the grantor values its identity names.
        EffectiveTriggerAbility::Granted { grant, key } => {
            return txn.granted_line(grant, Some(key), own).map(Cow::Owned);
        }
        EffectiveTriggerAbility::Followup { creator, cursor } => {
            let block = txn
                .resolution_trigger_program(ResolutionTriggerKey { creator, cursor })
                .ok()?
                .instructions
                .first()?
                .source_block();
            let labels = txn
                .face_definition(
                    txn.resolution_trigger_key(ResolutionTriggerKey { creator, cursor })
                        .ok()?,
                )
                .ok()?
                .source_labels
                .as_ref()?;
            return block_line(labels, Some(ClauseAt::Followup { block }), block)
                .map(Cow::Borrowed);
        }
    };
    let labels = txn.face_definition(key).ok()?.source_labels.as_ref()?;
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
    key: Option<copiable_identity::ValuesKey>,
    own: bool,
) -> Option<String> {
    if let ability_layers::GrantKey::Borrowed { position, .. } = grant {
        let definition = live_grant_definition(txn, grant)?;
        let line = borrowed_line(definition, position)?;
        return Some(format!("From {}: {line}", definition.name));
    }
    let definition = match key {
        Some(key) => txn.face_definition(key).ok()?,
        None => live_grant_definition(txn, grant)?,
    };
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
/// The permanent and the line that give a spell being cast one of its options.
fn given_option_source(txn: &RulesTxn, viewer: PlayerId, option: u32) -> Option<DecisionSource> {
    let offered = txn.optional_cost_declarations(txn.top().ok()?).ok()?;
    let given = offered.get(option as usize)?.0.given()?;
    let object = given.source()?;
    Some(DecisionSource {
        kind: DecisionSourceKind::Effect,
        oracle_id: txn.visible_ability_oracle_id(object).ok()?.into(),
        object: txn.handle_for(viewer, object).ok(),
        ability: None,
        text: txn.granted_line(given.grant, Some(given.key), false)?,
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
        BorrowedPosition::Intrinsic { color } => {
            return Some(format!("{{T}}: Add {{{color:?}}}.").into());
        }
        BorrowedPosition::Activated { index } => labels?.activated.get(index as usize)?,
        BorrowedPosition::Mana { index } => labels?.mana.get(index as usize)?,
    };
    labels?
        .blocks
        .get(*block as usize)
        .map(|line| line.as_str().into())
}
/// CR 603.7, 113.10: the text a label shows for `block`: the clause at
/// `at` the face recorded, else the block's line.
pub(super) fn block_line(
    labels: &mtg_contracts::SourceLabels,
    at: Option<ClauseAt>,
    block: u32,
) -> Option<&str> {
    at.and_then(|at| labels.clause(at))
        .or_else(|| labels.blocks.get(block as usize).map(String::as_str))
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
            ability:
                ActivatedAbilityIdentity::Exception {
                    static_index,
                    exception_index,
                },
            ..
        }
        | StackKind::Triggered {
            ability:
                EffectiveTriggerAbility::Gained {
                    gained:
                        AbilityKey {
                            location:
                                GainedAbilityLocation::Exception {
                                    static_index,
                                    exception_index,
                                },
                            ..
                        },
                },
            ..
        } => Some(ClauseAt::Static {
            static_ability: static_index,
            change: exception_index,
        }),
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
fn live_grant_definition(txn: &RulesTxn, grant: ability_layers::GrantKey) -> Option<&Definition> {
    match grant {
        ability_layers::GrantKey::Static { grantor, .. } => txn.copiable_definition(grantor).ok(),
        ability_layers::GrantKey::Effect { .. } | ability_layers::GrantKey::Borrowed { .. } => txn
            .face_definition(ability_layers::grant_origin(txn, grant).ok()?.0)
            .ok(),
    }
}
/// CR 113.10: the card that lends `object` its only mana ability. With
/// several, the choice between them names each.
fn lone_mana_lender<'txn>(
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
fn stack_ability_line<'txn>(
    txn: &'txn RulesTxn,
    entry: &StackInstance,
) -> Option<std::borrow::Cow<'txn, str>> {
    use std::borrow::Cow;
    match entry.kind {
        StackKind::Spell => None,
        StackKind::Replacement { ref program, .. } => {
            let Instruction::Kernel { source_block, .. } = program.instructions.first()?;
            let labels = txn.face_definition(entry.source_key?).ok()?;
            let labels = labels.source_labels.as_ref()?;
            (labels.blocks.get(*source_block as usize)).map(|line| Cow::Borrowed(line.as_str()))
        }
        StackKind::Triggered { ability, .. } => trigger_source_label(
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
            ability:
                ActivatedAbilityIdentity::Exception {
                    static_index,
                    exception_index,
                },
            ..
        } => AbilityKey {
            key: entry.program_key().ok()?,
            location: GainedAbilityLocation::Exception {
                static_index,
                exception_index,
            },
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
fn emblem_description(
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

fn stack_description(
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
        StackKind::Replacement { .. } => {
            return recipient_description(txn, viewer, entry, DecisionSourceKind::Effect);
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
fn policy_decision_context(
    txn: &RulesTxn,
    viewer: PlayerId,
    request: Option<&Decision<Viewer>>,
) -> Option<DecisionContext> {
    let decision = request.filter(|d| d.player == viewer)?;
    if matches!(decision.reason, Reason::Priority) {
        return None;
    }
    provenance(txn, viewer, &decision.reason)
}
fn permitted_decision_context(
    txn: &RulesTxn,
    viewer: PlayerId,
    request: Option<&Decision<Viewer>>,
) -> Option<DecisionContext> {
    let decision = request.filter(|d| d.player == viewer)?;
    let rules = txn.decision_for(viewer).ok().flatten();
    let mut context = provenance(txn, viewer, &decision.reason).unwrap_or_default();
    context.candidates = decision
        .candidates
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let rc = rules.as_ref().and_then(|r| r.candidates.get(i));
            txn.candidate_label(viewer, c, rc)
        })
        .collect();
    wording::describe(txn, decision, rules.as_ref(), &mut context);
    context.among = play_pool(txn, viewer);
    context.progress = match &txn.state.rules.frame {
        Frame::Kernel { task } => task.repeat_progress(txn),
        _ => None,
    };
    Some(context)
}

/// CR 608.2g, 701.20e: the cards the chooser's open play offer is over, as far
/// as the chooser may identify them.
fn play_pool(txn: &RulesTxn, chooser: PlayerId) -> Vec<ObjectHandle> {
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return vec![];
    };
    if task.play_chooser() != Some(chooser) {
        return vec![];
    }
    let mut pool: Vec<_> = (task.play_pool().iter())
        .filter(|&&id| identified_candidate_object(txn, chooser, id).is_some())
        .filter_map(|&id| txn.handle_for(chooser, id).ok())
        .collect();
    // The step keeps its cards by internal id, which this seat must not learn.
    pool.sort();
    pool
}

fn identified_candidate_object(txn: &RulesTxn, viewer: PlayerId, id: ObjectId) -> Option<&Object> {
    // An old source may have a handle even after departure. A new incarnation
    // of the same card supplies neither the old source nor its visibility.
    let object = txn.current(id).ok()?;
    (txn.visible_to(viewer, object) && txn.object_identity_visible(viewer, object))
        .then_some(object)
}

/// The one name core text gives a player: the seat it sits in.
fn player_name(player: PlayerId) -> String {
    format!("Seat {}", player.0 + 1)
}

fn source_text(source: &Option<DecisionSource>, fallback: &str) -> String {
    source
        .as_ref()
        .map_or_else(|| fallback.to_owned(), |s| s.text.clone())
}

/// CR 116.2a, 601.2a, 903.8: name a priority play's origin only for an
/// identified card. The only library offer is the viewer's top card (CR 401.2).
fn zone_words(txn: &RulesTxn, viewer: PlayerId, handle: &ObjectHandle) -> &'static str {
    if !matches!(txn.state.rules.frame, Frame::Priority) {
        return "";
    }
    let object = txn
        .resolve_handle(viewer, handle)
        .ok()
        .and_then(|id| identified_candidate_object(txn, viewer, id));
    match object.map(|o| o.zone) {
        Some(Zone::Graveyard { .. }) => " from your graveyard",
        Some(Zone::Library { .. }) => " from the top of your library",
        Some(Zone::Exile) => " from exile",
        Some(Zone::Command { .. }) => " from the command zone",
        _ => "",
    }
}

/// The token a departed appearance was, unless it is a copy of a card.
fn departed_token<'t>(
    txn: &'t RulesTxn,
    facts: &ObjectBefore,
) -> Option<&'t tokens::TokenIdentity> {
    txn.state.rules.tokens.get(&facts.object.card).filter(|t| {
        !matches!(
            t.form(),
            tokens::IdentityForm::CardCopy | tokens::IdentityForm::PrepareCopy
        )
    })
}

/// CR 701.50b, 707.2: the last known name of a departed object and the
/// printed card that gives it; none for one that left with no name to give.
fn departed_name(txn: &RulesTxn, facts: &ObjectBefore) -> Option<(String, Option<String>)> {
    let card = facts.object.card;
    // CR 708.9, 712.12a: only a permanent leaving face down reveals its
    // actual front here. A face-down token has no printing (CR 708.2).
    let key = if facts.face_down.is_some() {
        (facts.zone == Zone::Battlefield && departed_token(txn, facts).is_none())
            .then(|| copiable_identity::ValuesKey::printed(card, CardFace::Front))
    } else if facts.exiled_face_down.is_some() {
        None
    } else {
        txn.fact_key(facts).ok().flatten()
    };
    // CR 731.2a: a merged permanent had its topmost component's name.
    let top = facts.components()[0];
    let merged = (facts.face_down.is_none() && !facts.merged.is_empty())
        .then(|| txn.fact_definition(facts).ok())
        .flatten();
    let name = &(key.and_then(|key| txn.face_definition(key).ok()))
        .or(merged)?
        .name;
    let oracle_id = match merged {
        Some(d) => (!d.oracle_id.starts_with("token:")).then(|| d.oracle_id.clone()),
        None => key.and_then(|key| txn.key_oracle_id(key).ok().flatten()),
    };
    Some((rooms::label(txn, top, name), oracle_id))
}

/// What every seat may read of an object that has left (CR 608.2h, 708.9);
/// none for a card last in a hidden zone.
pub(super) fn departed_object(txn: &RulesTxn, facts: &ObjectBefore) -> Option<DepartedObject> {
    if matches!(facts.zone, Zone::Hand { .. } | Zone::Library { .. }) {
        return None;
    }
    let (name, oracle_id) = departed_name(txn, facts)?;
    let values = &facts.characteristics;
    let creature = facts.zone == Zone::Battlefield && values.has_type(CardKind::Creature);
    let size = |value: &Option<Quantity>| value.clone().filter(|_| creature);
    Some(DepartedObject {
        name,
        oracle_id,
        power: size(&values.power),
        toughness: size(&values.toughness),
    })
}

/// The label of a departed candidate.
fn departed_label(txn: &RulesTxn, facts: &ObjectBefore) -> CandidateLabel {
    let (text, departed_oracle_id) =
        departed_name(txn, facts).unwrap_or_else(|| ("Face-down permanent".into(), None));
    CandidateLabel {
        departed_creator_oracle_id: departed_token(txn, facts)
            .filter(|_| facts.zone == Zone::Battlefield && facts.face_down.is_none())
            .and_then(|t| txn.token_creator_oracle_id(t).ok().flatten()),
        text,
        departed_oracle_id,
        ..Default::default()
    }
}

fn object_candidate_text(
    txn: &RulesTxn,
    viewer: PlayerId,
    handle: &ObjectHandle,
    back: bool,
) -> String {
    let Ok(id) = txn.resolve_handle(viewer, handle) else {
        return "Card".into();
    };
    let definition = identified_candidate_object(txn, viewer, id).and_then(|object| {
        if back {
            txn.card_definition(id.card).ok()?.face(CardFace::Back)
        } else if object.face_down.is_some() || object.exiled_face_down.is_some() {
            txn.physical_definition(id.card)
                .ok()
                .and_then(|card| card.face(object.face()))
        } else {
            txn.copiable_definition(id).ok()
        }
    });
    if let Some(definition) = definition {
        return rooms::label(txn, id, &definition.name);
    }
    match txn.current(id).ok().map(|object| object.zone) {
        Some(Zone::Battlefield) => "Face-down permanent",
        Some(Zone::Stack) => face_down::SPELL_LABEL,
        Some(Zone::Exile) => "the face-down card",
        _ => "Card",
    }
    .into()
}

/// CR 207.2c, 702.138a: a keyword route or ability word names the card it
/// works from as the viewer's zone shows it, on the face the action casts
/// (CR 702.127a: Aftermath names its half).
fn keyword_text(
    txn: &RulesTxn,
    viewer: PlayerId,
    word: &str,
    handle: &ObjectHandle,
    back: bool,
) -> String {
    format!(
        "{word} {}",
        object_candidate_text(txn, viewer, handle, back)
    )
}

fn effect_source_handle(
    txn: &RulesTxn,
    viewer: PlayerId,
    effect: &EffectKey,
) -> Option<ObjectHandle> {
    effect_candidate_source(txn, viewer, effect)?.object
}

fn effect_candidate_source(
    txn: &RulesTxn,
    viewer: PlayerId,
    effect: &EffectKey,
) -> Option<DecisionSource> {
    let (object, ability, text) = match *effect {
        EffectKey::StaticAbility { source, ability } => {
            let labels = txn
                .copiable_definition(source)
                .ok()?
                .source_labels
                .as_ref()?;
            let block = *labels.statics.get(ability as usize)?;
            (
                source,
                Some(ability),
                labels.blocks.get(block as usize)?.clone(),
            )
        }
        EffectKey::Resolved { id } => {
            let origin = &txn
                .state
                .rules
                .effects
                .iter()
                .find(|effect| effect.id == id)?
                .origin;
            if let Some(granted) = origin.granted {
                let own = ability_layers::grant_source(txn, granted.grant) == Some(origin.source);
                (
                    origin.source,
                    None,
                    txn.granted_line(granted.grant, Some(granted.key), own)?,
                )
            } else {
                identified_candidate_object(txn, viewer, origin.source)?;
                return txn.effect_decision_context(viewer, effect)?.source;
            }
        }
        EffectKey::IntrinsicProtectionFromEverything { .. }
        | EffectKey::IntrinsicProtectionFromColor { .. }
        | EffectKey::IntrinsicProtectionFromQuality { .. }
        | EffectKey::ShieldCounter { .. }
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

fn trigger_candidate_source(
    txn: &RulesTxn,
    viewer: PlayerId,
    trigger: &PendingTrigger,
) -> Option<DecisionSource> {
    // CR 113.7a, 603.10a: a departed permanent's trigger can still name
    // the public occurrence that produced it.
    let public_permanent = |facts: &ObjectBefore| {
        facts.zone == Zone::Battlefield
            && facts.face_down.is_none()
            && facts.exiled_face_down.is_none()
    };
    if let Some((grant, index)) = trigger.ability.emblem_origin(txn) {
        return emblem_description(txn, grant, index);
    }
    let source = trigger.source?;
    let (oracle_id, object, ability) = match trigger.ability {
        EffectiveTriggerAbility::FaceDown { index, .. } => (
            String::new(),
            trigger.source_handles.get(usize::from(viewer.0))?.into(),
            Some(index),
        ),
        EffectiveTriggerAbility::Rule { .. } => return None,
        ability => {
            // CR 603.7d: a spell's followup names that spell, which
            // resolved face up on the stack.
            let public_spell = |facts: &ObjectBefore| {
                matches!(ability, EffectiveTriggerAbility::Followup { .. })
                    && facts.zone == Zone::Stack
                    && facts.face_down.is_none()
                    && facts.exiled_face_down.is_none()
            };
            if !trigger
                .source_facts
                .as_ref()
                .is_some_and(|facts| public_permanent(facts) || public_spell(facts))
            {
                identified_candidate_object(txn, viewer, source)?;
            }
            let object = trigger.source_handles.get(usize::from(viewer.0))?.into();
            let index = match ability {
                EffectiveTriggerAbility::Intrinsic { index } => Some(index),
                _ => None,
            };
            let d = txn.face_definition(trigger.source_key().ok()?).ok()?;
            // CR 113.7: a granted trigger names the object that has it.
            let granted = matches!(
                ability,
                EffectiveTriggerAbility::Granted { .. } | EffectiveTriggerAbility::Gained { .. }
            );
            let oracle_id = if granted || d.oracle_id.starts_with("token:") {
                (txn.kept_ability_oracle_id(source, trigger.source_facts.as_ref())).ok()?
            } else {
                d.oracle_id.clone()
            };
            (oracle_id, object, index)
        }
    };
    Some(DecisionSource {
        kind: DecisionSourceKind::Triggered,
        oracle_id,
        object: Some(object),
        ability,
        text: txn
            .trigger_source_label(trigger.source_key, trigger.ability, trigger.own_grant())?
            .into_owned(),
    })
}

fn stack_candidate_label(
    txn: &RulesTxn,
    viewer: PlayerId,
    entry: &StackInstance,
) -> CandidateLabel {
    let kind = &entry.kind;
    // CR 113.7: a granted ability's source is the object that has it.
    let object = entry
        .source
        .and_then(|id| identified_candidate_object(txn, viewer, id));
    let source = object.and_then(|_| txn.stack_description(viewer, entry));
    let text = match kind {
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::FaceDown { .. },
            ..
        } => face_down::WARD_LABEL.into(),
        StackKind::Spell if entry.source.is_some_and(|id| txn.is_face_down(id)) => {
            face_down::SPELL_LABEL.into()
        }
        StackKind::Spell => object
            .and_then(|_| txn.stack_definition(entry).ok())
            .map_or_else(|| "Spell".into(), |definition| definition.name.clone()),
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Rule { ability },
            ..
        } => {
            return CandidateLabel {
                text: ability.label().into(),
                source: None,
                ..CandidateLabel::default()
            };
        }
        _ => source.as_ref().and_then(|s| s.object.as_ref()).map_or_else(
            || "Ability on the stack".into(),
            |handle| {
                format!(
                    "{} · ability",
                    object_candidate_text(txn, viewer, handle, false)
                )
            },
        ),
    };
    CandidateLabel {
        text,
        source,
        ..CandidateLabel::default()
    }
}

/// CR 601.2b, 707.10: what the spell announced, in order, on a copy too.
pub(super) fn declared_options(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<Vec<DeclaredOption>>, String> {
    let Some(selected) = &entry.declaration.options else {
        return Ok(None);
    };
    if txn.is_face_down(entry.source_id()?) {
        return Ok(None);
    }
    let definition = txn.stack_definition(entry)?;
    selected
        .iter()
        .map(|row| {
            let option = row.option.resolve(definition);
            let option = option.ok_or("missing announced option")?;
            Ok(DeclaredOption {
                label: cost_name(option).ok_or("missing announced option label")?,
                times: row.times,
                mana: plain_mana(option),
                instead: option.alternative(),
                becomes: option.program().is_some(),
                player: row.option.opponent(),
            })
        })
        .collect::<Result<_, _>>()
        .map(Some)
}

/// CR 601.2b, f: label a visible priority cast by the route it will take.
/// A target-dependent reduction makes the pre-target quote a ceiling. A cast
/// from hand or the command zone has only a cost that is not the printed one.
struct ZoneCastOffer {
    keyword: Option<String>,
    mana: Option<ManaCost>,
    terms: Vec<String>,
    permission_oracle_id: Option<String>,
}

fn zone_cast_offer(
    txn: &RulesTxn,
    viewer: PlayerId,
    action: &Action<Viewer>,
) -> Option<ZoneCastOffer> {
    let action = proposals::CastAction::of(action, |handle| txn.resolve_handle(viewer, handle));
    let action = action.ok()?.filter(|cast| !cast.face_down)?;
    let (cast, prices) = proposals::propose(txn, viewer, action, proposals::Prices::First).ok()?;
    let (id, face) = (cast.original_object, cast.face);
    let object = identified_candidate_object(txn, viewer, id)?;
    let card = &txn.handle_for(viewer, id).ok()?;
    let printed_route = matches!(object.zone, Zone::Hand { .. } | Zone::Command { .. });
    let offer = casting::cast_offer_route(txn, &cast).ok()?;
    let quote = || {
        // An alternative that alone has targets shows its price in its own
        // question.
        (prices.first() == Some(&None)).then_some(())?;
        let way = proposals::ways_of(txn, (cast.clone(), vec![None]));
        txn.quote(way.ok()?.first()?, &cast::Declaration::default())
            .ok()
    };
    // No selected X or hybrid payments are available at priority. The
    // ordinary quote may still return a total with these parts left out.
    let mana = quote().filter(|cost| {
        txn.proposal_definition(ObjectId { face, ..id }, false)
            .is_ok_and(|d| {
                !d.cost_announces_x()
                    && d.characteristics.hybrid_mana.is_empty()
                    && if printed_route {
                        !same_mana(cost, &d.characteristics.mana_cost)
                    } else {
                        !mana_symbols(cost).is_empty()
                    }
            })
            && txn.cast_cost_reduced_by_targets(viewer, card, face) == Ok(false)
    });
    if printed_route {
        return Some(ZoneCastOffer {
            keyword: None,
            mana: Some(mana?),
            terms: vec![],
            permission_oracle_id: None,
        });
    }
    Some(ZoneCastOffer {
        keyword: wording::cast_route(&offer)
            .map(|word| keyword_text(txn, viewer, word, card, face == CardFace::Back)),
        mana,
        terms: wording::offered_terms(&offer),
        permission_oracle_id: casting::permission_oracle_id(
            txn,
            cast.play_permission.as_ref(),
            None,
        ),
    })
}

/// CR 305.1: the card whose permission this land play uses up or takes
/// something from.
fn land_permission_oracle_id(
    txn: &RulesTxn,
    viewer: PlayerId,
    action: &Action<Viewer>,
) -> Option<String> {
    let (object, face) = match action {
        Action::PlayLand { object } => (object, CardFace::Front),
        Action::PlayLandBackFace { object } => (object, CardFace::Back),
        _ => return None,
    };
    let object = txn.current(txn.resolve_handle(viewer, object).ok()?).ok()?;
    let place = casting::land_permission(txn, viewer, object, face).ok()??;
    txn.key_oracle_id(place.key).ok()?
}

/// CR 108.3, 608.2g: name another player's card only for a chooser
/// who can identify it during resolution. Priority labels use the zone,
/// and a spell on the stack is its caster's.
fn offered_owner(txn: &RulesTxn, viewer: PlayerId, handle: &ObjectHandle) -> Option<PlayerId> {
    if matches!(txn.state.rules.frame, Frame::Priority) {
        return None;
    }
    let id = txn.resolve_handle(viewer, handle).ok()?;
    identified_candidate_object(txn, viewer, id).filter(|object| object.zone != Zone::Stack)?;
    let owner = txn.card_owner(id.card)?;
    (owner != viewer).then_some(owner)
}

fn candidate_label(
    txn: &RulesTxn,
    viewer: PlayerId,
    candidate: &Candidate<Viewer>,
    rules_candidate: Option<&Candidate<Rules>>,
) -> CandidateLabel {
    let describe = |handle, kind, ability| {
        let id = txn.resolve_handle(viewer, handle).ok()?;
        identified_candidate_object(txn, viewer, id)?;
        txn.described_source(viewer, id, kind, ability)
    };
    let chosen_face = |object: &ObjectHandle, face| {
        txn.resolve_handle(viewer, object)
            .ok()
            .filter(|&id| identified_candidate_object(txn, viewer, id).is_some())
            .and_then(|id| txn.card_definition(id.card).ok()?.face(face))
    };
    let play_text = |verb: &str, object: &ObjectHandle, face| {
        let name = match face {
            CardFace::Front => object_candidate_text(txn, viewer, object, false),
            CardFace::Back => object_candidate_text(txn, viewer, object, true),
            // CR 702.102b: a fused split spell has both halves' names.
            CardFace::Fused => format!(
                "{} fused",
                chosen_face(object, face).map_or("Card", |d| d.name.as_str())
            ),
        };
        if let Some(owner) = offered_owner(txn, viewer, object) {
            return format!("{verb} {}'s {name}", player_name(owner));
        }
        format!("{verb} {name}{}", zone_words(txn, viewer, object))
    };
    let mut source = None;
    let mut hit = None;
    let mut mana = None;
    let mut terms = Vec::new();
    let mut permission_oracle_id = None;
    let mut objects = None;
    let mut text = match candidate {
        Candidate::CostTerm { order } => wording::payment_order(txn, viewer, order)
            .unwrap_or_else(|| "Choose payment order".into()),
        Candidate::Action { action } => match action {
            Action::Pass => "Pass".into(),
            Action::PlayLand { object } => play_text("Play", object, CardFace::Front),
            Action::CastGranted { card, face, .. } => {
                play_text("Cast", card, CardFace::from(*face))
            }
            Action::Cast { card } => {
                source = describe(card, DecisionSourceKind::Spell, None);
                play_text("Cast", card, CardFace::Front)
            }
            Action::PlayLandBackFace { object }
            | Action::CastBackFace { card: object }
            | Action::CastFused { card: object } => {
                let cast = !matches!(action, Action::PlayLandBackFace { .. });
                let face = if matches!(action, Action::CastFused { .. }) {
                    CardFace::Fused
                } else {
                    CardFace::Back
                };
                let definition = chosen_face(object, face);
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
                play_text(if cast { "Cast" } else { "Play" }, object, face)
            }
            Action::ActivateAbility { object, ability } => {
                let id = txn
                    .resolve_handle(viewer, object)
                    .ok()
                    .filter(|&id| identified_candidate_object(txn, viewer, id).is_some());
                let key = ability
                    .clone()
                    .try_map_handles(
                        |grantor| txn.resolve_handle(viewer, &grantor),
                        |effect| txn.resolve_effect_handle(viewer, &effect),
                    )
                    .ok();
                source = id.zip(key).and_then(|(id, key)| match key {
                    // CR 113.7: a granted ability's source is the object
                    // that has it.
                    ActivatedAbilityIdentity::Granted { grant } => Some(DecisionSource {
                        kind: DecisionSourceKind::Activated,
                        oracle_id: txn.visible_ability_oracle_id(id).ok()?.into(),
                        object: txn.handle_for(viewer, id).ok(),
                        ability: None,
                        text: txn.granted_line(
                            grant,
                            None,
                            ability_layers::grant_source(txn, grant) == Some(id),
                        )?,
                    }),
                    // CR 707.9a: describe gained abilities from their printed face.
                    _ => {
                        let (face, printed) = txn.activated_origin(id, key).ok()?;
                        if let ActivatedAbilityIdentity::Exception {
                            static_index,
                            exception_index,
                        } = printed
                        {
                            let origin = AbilityKey {
                                key: face,
                                location: GainedAbilityLocation::Exception {
                                    static_index,
                                    exception_index,
                                },
                            };
                            return Some(DecisionSource {
                                kind: DecisionSourceKind::Activated,
                                oracle_id: txn.visible_ability_oracle_id(id).ok()?.into(),
                                object: txn.handle_for(viewer, id).ok(),
                                ability: None,
                                text: origin.text(txn)?.into(),
                            });
                        }
                        txn.described_face_source(
                            viewer,
                            id,
                            Some(txn.face_definition(face).ok()?),
                            DecisionSourceKind::Activated,
                            printed.printed_index(),
                        )
                    }
                });
                let ability = id
                    .zip(key)
                    .and_then(|(id, key)| Some((id, txn.object_activated(id, key).ok()?)));
                match ability {
                    None => "Activate ability".into(),
                    // CR 207.2c, 602.2b: an ability that works from hand or
                    // graveyard shows its ability word and the mana it would
                    // cost now.
                    Some((id, ability)) => {
                        if ability.name.is_some() {
                            mana = txn
                                .activation_quote(id, viewer, ability)
                                .ok()
                                .flatten()
                                .filter(|quote| !mana_symbols(quote).is_empty());
                        }
                        let holder = || Some(object_candidate_text(txn, viewer, object, false));
                        wording::activation(ability, holder, source.as_ref())
                    }
                }
            }
            // CR 708.5: the controller may look at the card it casts or
            // turns face up; the label shows only its own viewer.
            Action::CastFaceDown { card } => {
                source = describe(card, DecisionSourceKind::Spell, None);
                format!("Cast face down{}", zone_words(txn, viewer, card))
            }
            Action::TurnFaceUp { object, route } => {
                source = describe(object, DecisionSourceKind::Spell, None);
                match route {
                    FaceUpRoute::Morph => match txn
                        .resolve_handle(viewer, object)
                        .ok()
                        .and_then(|id| txn.physical_definition(id.card).ok())
                        .and_then(|d| d.face_down.as_ref())
                        .map(|ability| ability.kind)
                    {
                        Some(FaceDownKind::Morph) => "Turn up for morph",
                        Some(FaceDownKind::Megamorph) => "Turn up for megamorph",
                        Some(FaceDownKind::Disguise) => "Turn up for disguise",
                        None => "Turn face up",
                    },
                    FaceUpRoute::ManaCost => "Turn up for mana",
                }
                .into()
            }
            // CR 702.62a, 702.143a: only the acting seat sees the hand action.
            Action::ExileFromHand { card } => {
                source = describe(card, DecisionSourceKind::Spell, None);
                match txn
                    .resolve_handle(viewer, card)
                    .ok()
                    .and_then(|id| txn.physical_definition(id.card).ok())
                    .and_then(|definition| definition.hand_exile.as_ref())
                    .map(|action| &action.exiled)
                {
                    Some(HandExiled::Foretold { .. }) => {
                        keyword_text(txn, viewer, "Foretell", card, false)
                    }
                    Some(HandExiled::Plotted {}) => keyword_text(txn, viewer, "Plot", card, false),
                    Some(HandExiled::WithCounters { .. }) => {
                        keyword_text(txn, viewer, "Suspend", card, false)
                    }
                    None => "Exile from hand".into(),
                }
            }
            // CR 709.5e: the unlock names the door it opens.
            Action::UnlockDoor { permanent, half } => {
                source = describe(permanent, DecisionSourceKind::Spell, None);
                let door = txn
                    .resolve_handle(viewer, permanent)
                    .ok()
                    .filter(|&id| identified_candidate_object(txn, viewer, id).is_some())
                    .and_then(|id| rooms::door(txn, id, (*half).into()).ok())
                    .map_or("door", |d| d.name.as_str());
                format!("Unlock {door}")
            }
            Action::ActivateMana { object } => {
                // The source is described whole; its options name each ability.
                source = describe(object, DecisionSourceKind::ManaAbility, None);
                match lone_mana_lender(txn, viewer, object) {
                    Some(lender) => format!("Add mana ({lender})"),
                    None => "Add mana".into(),
                }
            }
        },
        Candidate::Object { object } => {
            if txn.resolve_handle(viewer, object).is_err()
                && let Some(facts) = txn
                    .departed_offers()
                    .unwrap_or_default()
                    .iter()
                    .find(|row| txn.handle_for(viewer, row.object).as_ref() == Ok(object))
                    .and_then(|row| last_known::departed(txn, row.object))
            {
                return departed_label(txn, facts);
            }
            object_candidate_text(txn, viewer, object, false)
        }
        Candidate::Replacement {
            choice:
                ReplacementOption::Effect {
                    effect,
                    source: object,
                },
        } => {
            source = (txn.resolve_effect_handle(viewer, effect).ok())
                .and_then(|effect| effect_candidate_source(txn, viewer, &effect));
            match object {
                Some(object) => object_candidate_text(txn, viewer, object, false),
                None => source_text(&source, "Replacement effect"),
            }
        }
        Candidate::Stack { stack } => {
            if let Some(entry) = txn
                .state
                .rules
                .stack
                .iter()
                .find(|entry| txn.stack_handle_for(viewer, entry.id).as_ref() == Ok(stack))
            {
                return stack_candidate_label(txn, viewer, entry);
            }
            "Stack item".into()
        }
        Candidate::Player { player } => player_name(*player),
        Candidate::Trigger { trigger } => {
            if let Some(row) = txn
                .resolve_trigger_handle(viewer, trigger)
                .ok()
                .and_then(|id| {
                    txn.state
                        .rules
                        .pending_triggers
                        .iter()
                        .find(|row| row.id == id)
                })
            {
                let mut label = txn.trigger_option_label(viewer, row);
                // Name the source only for display, after ordering fixed the indexes.
                if let Some(source) = &label.source {
                    if let Some(handle) = &source.object
                        && txn.resolve_handle(viewer, handle).is_ok()
                    {
                        label.text = object_candidate_text(txn, viewer, handle, false);
                    } else if let Some(object) = row.source
                        && let Ok(Some(name)) = txn.visible_ability_source_name(
                            &source.oracle_id,
                            object,
                            row.source_facts.as_ref(),
                        )
                    {
                        label.text = name.to_owned();
                    }
                }
                return label;
            }
            "Triggered ability".into()
        }
        Candidate::Replacement {
            choice: ReplacementOption::Damage { effect, damage },
        } => {
            let offered = txn
                .resolve_damage_effect_pair(viewer, effect, damage)
                .ok()
                .and_then(|(effect, damage)| {
                    let pair = DamageEffectCandidate { effect, damage };
                    let row = txn.visible_damage_effect_candidate(viewer, &pair).ok()?;
                    Some((pair.effect, row))
                });
            if let Some((effect, row)) = offered {
                source = effect_candidate_source(txn, viewer, &effect);
                let fallback = match row.kind {
                    DamageEffectKind::PreventDamage => "Prevent damage",
                    DamageEffectKind::ModifyDamage => "Modify damage",
                    DamageEffectKind::RedirectDamage => "Redirect damage",
                    DamageEffectKind::ProtectionFromEverything => "Protection from everything",
                    DamageEffectKind::ProtectionFromQuality => "Protection from a quality",
                    DamageEffectKind::ProtectionFromColor => "Protection from a color",
                    DamageEffectKind::ShieldCounter => "Shield counter",
                };
                hit = Some(Box::new(row));
                fallback.into()
            } else {
                "Damage replacement effect".into()
            }
        }
        Candidate::Replacement {
            choice: ReplacementOption::Destroy { effect },
        } => match txn.resolve_effect_handle(viewer, effect) {
            Ok(effect @ EffectKey::ShieldCounter { .. }) => {
                source = effect_candidate_source(txn, viewer, &effect);
                "Remove a shield counter".into()
            }
            Ok(effect @ EffectKey::StaticAbility { source: holder, .. }) => {
                source = effect_candidate_source(txn, viewer, &effect);
                let key = ReplacementKey::Effect { effect };
                let applied = replacement::applied_replacement(txn, &key).ok().flatten();
                let rule = applied.map(|applied| applied.replacement);
                let destroys_source = |node: &Node| {
                    matches!(
                        node,
                        Node::Do(Verb::Destroy {
                            what: SetExpr::One {
                                object: Ref::Source
                            },
                            ..
                        })
                    )
                };
                match rule.and_then(|rule| Some((&rule.event, rule.then.as_deref()?))) {
                    Some((
                        ReplacedEvent::Destroy {
                            regeneration: true, ..
                        },
                        _,
                    )) => "Regenerate".into(),
                    Some((_, then)) if then.any_node(&mut |node| destroys_source(node)) => {
                        let aura = identified_candidate_object(txn, viewer, holder)
                            .and_then(|o| txn.copiable_definition(o.id).ok())
                            .map_or("this Aura", |d| d.name.as_str());
                        format!("Destroy {aura} instead")
                    }
                    _ => "Destruction replacement effect".into(),
                }
            }
            Ok(effect) => {
                source = effect_candidate_source(txn, viewer, &effect);
                source_text(&source, "Regenerate")
            }
            Err(_) => "Destruction replacement effect".into(),
        },
        Candidate::Replacement {
            choice:
                ReplacementOption::Move {
                    destination,
                    grants_play,
                    effect,
                },
        } => {
            source = (effect.as_ref())
                .and_then(|effect| txn.resolve_effect_handle(viewer, effect).ok())
                .and_then(|effect| effect_candidate_source(txn, viewer, &effect));
            match (destination, grants_play) {
                (Zone::Exile, true) => "Exile and play",
                (Zone::Exile, false) => "Exile",
                (Zone::Hand { .. }, _) => "Put into hand",
                (Zone::Command { .. }, _) => "Put in the command zone",
                (Zone::Library { .. }, _) => "Put in the library",
                (Zone::Graveyard { .. }, _) => "Put in the graveyard",
                (Zone::Battlefield, _) => "Put onto the battlefield",
                (Zone::Stack, _) => "Put on the stack",
            }
            .into()
        }
        Candidate::CreatureType { kind } => kind.clone(),
        Candidate::BasicLandType { kind } => kind.subtype().into(),
        Candidate::CounterKind { counter } => {
            if let Some(Candidate::CounterKind { counter }) = rules_candidate {
                use mtg_contracts::kir::CounterKind;
                match counter {
                    CounterKind::PlusOnePlusOne => "+1/+1".into(),
                    CounterKind::MinusOneMinusOne => "-1/-1".into(),
                    CounterKind::Named { name } => name.clone(),
                    CounterKind::Keyword { keyword } => {
                        let mut name = wording::keyword_name(keyword);
                        name[..1].make_ascii_uppercase();
                        name
                    }
                    _ => format!("{counter:?}"),
                }
            } else {
                counter.clone()
            }
        }
        Candidate::CardType { kind } => kind.clone(),
        Candidate::Instruction { index } => wording::anchor_word(&txn.state.rules.frame, *index)
            .inspect(|_| source = wording::anchor_source(txn, viewer, *index))
            .or_else(|| wording::arranged_card(txn, viewer, *index))
            .or_else(|| {
                let cards = txn.instruction_option_objects(*index)?;
                let handles = cards
                    .iter()
                    .map(|&id| {
                        identified_candidate_object(txn, viewer, id)?;
                        txn.handle_for(viewer, id).ok()
                    })
                    .collect::<Option<Vec<_>>>()?;
                let names = cards
                    .iter()
                    .map(|id| Some(txn.card_definition(id.card).ok()?.name.as_str()))
                    .collect::<Option<Vec<_>>>()?;
                objects = Some(handles);
                Some(if names.is_empty() {
                    "Hand: empty pile".into()
                } else {
                    format!("Hand: {}", names.join(", "))
                })
            })
            .or_else(|| txn.instruction_option_label(*index))
            .unwrap_or_else(|| format!("Option {}", u32::from(*index) + 1)),
        Candidate::Color { color } => wording::colour(color).into(),
        Candidate::ManaBundle { symbols } => symbols
            .iter()
            .map(|color| format!("{{{color:?}}}"))
            .collect(),
        Candidate::ManaAbility { ability } => match ability {
            ManaAbilityIdentity::Intrinsic { color } => format!("Add {{{color:?}}}"),
            ManaAbilityIdentity::Printed { index } => {
                if let Frame::ManaSourceChoice { source: object, .. } = txn.state.rules.frame
                    && identified_candidate_object(txn, viewer, object).is_some()
                {
                    source = txn.described_source(
                        viewer,
                        object,
                        DecisionSourceKind::ManaAbility,
                        Some(*index),
                    );
                }
                format!("Mana ability {}", index + 1)
            }
            ManaAbilityIdentity::Granted { grant } => {
                // CR 113.7: the source is the object that has it; grants
                // from two same-named grantors differ by their lines.
                let key = grant
                    .clone()
                    .try_map_handles(
                        |grantor| txn.resolve_handle(viewer, &grantor),
                        |effect| txn.resolve_effect_handle(viewer, &effect),
                    )
                    .ok();
                let recipient = match txn.state.rules.frame {
                    Frame::ManaSourceChoice { source, .. } => Some(source),
                    _ => None,
                };
                let own = key.is_some_and(|key| {
                    recipient.is_some() && ability_layers::grant_source(txn, key) == recipient
                });
                source = key
                    .zip(
                        recipient
                            .filter(|&id| identified_candidate_object(txn, viewer, id).is_some()),
                    )
                    .and_then(|(key, recipient)| {
                        Some(DecisionSource {
                            kind: DecisionSourceKind::ManaAbility,
                            oracle_id: txn.visible_ability_oracle_id(recipient).ok()?.into(),
                            object: txn.handle_for(viewer, recipient).ok(),
                            ability: None,
                            text: txn.granted_line(key, None, own)?,
                        })
                    });
                match key.and_then(|key| live_grant_definition(txn, key)) {
                    _ if own => "Mana ability".into(),
                    Some(d) => format!("Mana ability granted by {}", d.name),
                    None => "Granted mana ability".into(),
                }
            }
        },
        Candidate::CastOption {
            option,
            label,
            mana,
            ..
        } => {
            return CandidateLabel {
                text: label.clone(),
                mana: mana.clone(),
                source: given_option_source(txn, viewer, *option),
                ..Default::default()
            };
        }
        Candidate::Modes { chosen_modes } => return wording::mode(txn, chosen_modes),
        Candidate::CostOutcome { cost, life } => {
            let symbols = mana_symbols(cost);
            match (symbols.is_empty(), *life == Quantity::zero()) {
                (_, true) => symbols,
                (true, false) => format!("Pay {life} life"),
                (false, false) => format!("{symbols}, pay {life} life"),
            }
        }
        Candidate::Flag { flag } => match flag {
            Flag::CommandZone => "Command zone",
            // The frame supplies the outcome for each of these flags.
            Flag::Accept | Flag::Decline | Flag::Destination | Flag::Keep | Flag::Mulligan => "",
        }
        .into(),
    };
    if let Candidate::Action { action } = candidate
        && matches!(txn.state.rules.frame, Frame::Priority)
        && let Some(offer) = zone_cast_offer(txn, viewer, action)
    {
        if let Some(keyword) = offer.keyword {
            text = keyword;
        }
        mana = offer.mana;
        terms = offer.terms;
        permission_oracle_id = offer.permission_oracle_id;
    }
    if let Candidate::Action { action } = candidate {
        permission_oracle_id =
            permission_oracle_id.or_else(|| land_permission_oracle_id(txn, viewer, action));
    }
    CandidateLabel {
        text,
        objects,
        source,
        hit,
        mana,
        less: picked_less(txn, viewer, candidate),
        terms,
        permission_oracle_id,
        ..CandidateLabel::default()
    }
}

/// CR 601.2f: what picking this object now takes off the spell's price, when
/// that differs from one object to another.
fn picked_less(
    txn: &RulesTxn,
    viewer: PlayerId,
    candidate: &Candidate<Viewer>,
) -> Option<Quantity> {
    use mtg_contracts::PaidReduction::{ManaValue, Power};
    let (Frame::AdditionalCosts { .. }, Candidate::Object { object }) =
        (&txn.state.rules.frame, candidate)
    else {
        return None;
    };
    let slot = optional_costs::open_pick(txn, txn.top().ok()?).ok()??;
    let object = txn.resolve_handle(viewer, object).ok()?;
    matches!(slot.option.less?, ManaValue | Power)
        .then(|| optional_costs::object_reduction(txn, slot.option, object).ok())?
}
/// The context of a decision `entry` asks for, named at first by its token
/// source (CR 111.4) as its stack row names it; `wording::describe` keeps
/// that name only when the decision has no subject of its own.
fn entry_context(txn: &RulesTxn, viewer: PlayerId, entry: &StackInstance) -> DecisionContext {
    let named = publish::visibility::stack_ability_source(txn, entry);
    let face_down = entry.kind.is_spell() && entry.source.is_some_and(|id| txn.is_face_down(id));
    DecisionContext {
        name: if face_down {
            face_down::SPELL_LABEL.into()
        } else {
            named
                .ok()
                .and_then(|source| source.name)
                .unwrap_or_default()
        },
        source: txn.stack_description(viewer, entry),
        ..Default::default()
    }
}
fn provenance(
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
        let labels = txn.program_labels(entry);
        if task.has_library_choice() && labels.is_none() {
            return Some(DecisionContext {
                source: None,
                ..entry_context(txn, viewer, entry)
            });
        }
        let instruction = if let (Reason::ChooseValue { .. }, Some(object)) = (reason, candidate) {
            let handle = txn.handle_for(viewer, object).ok()?;
            Some(DecisionInstruction {
                source_block,
                text: format!("Choose an option for {}.", handle.0),
            })
        } else {
            labels
                .and_then(|labels| {
                    block_line(labels, entry_clause_at(entry, source_block), source_block)
                })
                .map(|text| DecisionInstruction {
                    source_block,
                    text: text.to_owned(),
                })
        };
        return Some(DecisionContext {
            instruction,
            ..entry_context(txn, viewer, entry)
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
        // CR 702.94a: only the drawing player sees the card it offers.
        (Frame::RevealAsDrawn { player, object, .. }, _) if *player == viewer => {
            return txn
                .described_source(viewer, *object, DecisionSourceKind::Effect, None)
                .map(|source| DecisionContext {
                    source: Some(source),
                    ..Default::default()
                });
        }
        (Frame::UntapStep { choice }, _) if choice.player == viewer => {
            let source = untap_step::question_source(txn, choice)
                .filter(|&source| identified_candidate_object(txn, viewer, source).is_some())?;
            return txn
                .described_source(viewer, source, DecisionSourceKind::Effect, None)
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
                ..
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
            // CR 113.7a, 608.2h: a source that left to pay the cost is
            // described as its paid receipt kept it.
            let kept = match activation.paid_source() {
                Some(before) if txn.current(activation.source).is_err() => {
                    Some(txn.fact_definition(before).ok()?)
                }
                _ => None,
            };
            // CR 607.2a: a borrowed ability is described from its own card.
            let kept = match activation.borrowed_from().zip(activation.printed_index()) {
                Some((card, _)) => {
                    let key = copiable_identity::ValuesKey::of_card(card);
                    Some(txn.face_definition(key).ok()?)
                }
                None => kept,
            };
            return txn
                .described_face_source(
                    viewer,
                    activation.source,
                    kept,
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
        // CR 116.2b: a special action uses no stack, so no spell on it is
        // its source.
        (Frame::SpecialAction { .. }, _) => return None,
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
        block_line(labels, entry_clause_at(entry, source_block), source_block).map(|text| {
            DecisionInstruction {
                source_block,
                text: text.to_owned(),
            }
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
    let (object, key, source_block, grant) = match effect {
        // SourceLabels maps indexed static abilities but has no block
        // mapping for intrinsic keywords. The candidate names its source.
        EffectKey::IntrinsicProtectionFromEverything { .. }
        | EffectKey::IntrinsicProtectionFromColor { .. }
        | EffectKey::IntrinsicProtectionFromQuality { .. }
        | EffectKey::ShieldCounter { .. }
        | EffectKey::StaticAbility { .. }
        | EffectKey::Delayed { .. } => return None,
        EffectKey::Resolved { id } => {
            let effect = txn.state.rules.effects.iter().find(|e| e.id == *id)?;
            (
                effect.origin.source,
                effect.origin.face_key(),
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

/// Whether two costs ask for the same mana, in whatever order each lists it.
fn same_mana(a: &ManaCost, b: &ManaCost) -> bool {
    let colored = |cost: &ManaCost| {
        let mut colored = cost.colored.clone();
        colored.sort();
        colored
    };
    a.generic == b.generic && colored(a) == colored(b)
}
/// Printed symbol text for a mana cost, generic first; empty for no mana.
pub(super) fn mana_symbols(mana: &ManaCost) -> String {
    let generic = (mana.generic != Quantity::zero()).then(|| format!("{{{}}}", mana.generic));
    generic
        .into_iter()
        .chain(mana.colored.iter().map(|color| format!("{{{color:?}}}")))
        .collect()
}
