use super::*;
use crate::engine::*;

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn viewer_decision(
        &self,
        viewer: PlayerId,
    ) -> Result<Option<Decision<Viewer>>, String> {
        viewer_decision(self, viewer)
    }

    #[inline]
    pub(in crate::engine) fn viewer_decision_without_hints(
        &self,
        viewer: PlayerId,
    ) -> Result<Option<Decision<Viewer>>, String> {
        viewer_decision_without_hints(self, viewer)
    }

    #[inline]
    fn viewer_reason(
        &self,
        viewer: PlayerId,
        reason: Reason<Rules>,
    ) -> Result<Reason<Viewer>, String> {
        viewer_reason(self, viewer, reason)
    }

    #[inline]
    pub(in crate::engine) fn viewer_candidate(
        &self,
        viewer: PlayerId,
        candidate: Candidate<Rules>,
    ) -> Result<Candidate<Viewer>, String> {
        viewer_candidate(self, viewer, candidate)
    }
}

fn viewer_decision(txn: &RulesTxn, viewer: PlayerId) -> Result<Option<Decision<Viewer>>, String> {
    viewer_decision_inner(txn, viewer, true)
}
fn viewer_decision_without_hints(
    txn: &RulesTxn,
    viewer: PlayerId,
) -> Result<Option<Decision<Viewer>>, String> {
    viewer_decision_inner(txn, viewer, false)
}
fn viewer_decision_inner(
    txn: &RulesTxn,
    viewer: PlayerId,
    include_hints: bool,
) -> Result<Option<Decision<Viewer>>, String> {
    let knowledge = txn
        .state
        .knowledge
        .visibility
        .get(viewer.0 as usize)
        .ok_or("invalid viewer")?;
    let Some(token) = knowledge.decision_token.clone() else {
        return Ok(None);
    };
    let Some(decision) = txn.decision_for(viewer)? else {
        return Ok(None);
    };
    let mana_hint = if include_hints {
        super::hints::mana_hint(txn, &decision)
    } else {
        None
    };
    let reason = txn.viewer_reason(viewer, decision.reason)?;
    let candidates = decision
        .candidates
        .into_iter()
        .map(|candidate| txn.viewer_candidate(viewer, candidate))
        .collect::<Result<_, _>>()?;
    Ok(Some(Decision {
        id: token,
        player: viewer,
        reason,
        candidates,
        shape: decision.shape.map_anchor(|anchor| {
            Ok::<_, String>(match anchor {
                PaymentAnchor::Stack { stack } => PaymentAnchor::Stack {
                    stack: txn.stack_handle_for(viewer, stack)?,
                },
                PaymentAnchor::Object { object } => PaymentAnchor::Object {
                    object: txn.handle_for(viewer, object)?,
                },
                PaymentAnchor::Declaration => PaymentAnchor::Declaration,
            })
        })?,
        cancel: decision.cancel,
        back: decision.back,
        mana_hint,
    }))
}
fn viewer_reason(
    txn: &RulesTxn,
    viewer: PlayerId,
    reason: Reason<Rules>,
) -> Result<Reason<Viewer>, String> {
    let object = |o| txn.handle_for(viewer, o);
    let current = |o: Option<ObjectId>| {
        o.filter(|o| txn.current(*o).is_ok())
            .map(object)
            .transpose()
    };
    Ok(match reason {
        Reason::Priority => Reason::Priority,
        Reason::Divide => Reason::Divide,
        Reason::Targets { specs } => Reason::Targets {
            specs: specs
                .into_iter()
                .map(|s| mtg_view::VisibleTargetSpec {
                    slot: s.slot,
                    mode: s.mode,
                })
                .collect(),
        },
        Reason::Mana { source } => Reason::Mana {
            source: current(source)?,
        },
        Reason::Attackers => Reason::Attackers,
        Reason::Blockers => Reason::Blockers,
        Reason::CombatDamage { source, power } => Reason::CombatDamage {
            source: object(source)?,
            power,
        },
        Reason::Discard => Reason::Discard,
        Reason::CommanderReturn {
            object: id,
            designation,
            destination,
            ..
        } => Reason::CommanderReturn {
            object: id.and_then(|o| object(o).ok()),
            designation: txn.commander_designation(viewer, designation)?,
            destination,
            previous: txn.visible_commander_choices(viewer)?,
        },
        Reason::OptionalEffect => Reason::OptionalEffect,
        Reason::OptionalResolution { previous } => Reason::OptionalResolution { previous },
        Reason::Replacement { affected } => Reason::Replacement {
            affected: affected.and_then(|entity| txn.player_entity(viewer, entity).ok()),
        },
        Reason::AttackDestination { token, previous } => Reason::AttackDestination {
            token,
            previous: (previous.into_iter())
                .filter_map(|defender| txn.player_entity(viewer, defender).ok())
                .collect(),
        },
        Reason::OrderTriggers => Reason::OrderTriggers,
        Reason::OrderCosts => Reason::OrderCosts,
        Reason::OpeningHand {
            mulligans_taken,
            bottom_if_mulligan,
        } => Reason::OpeningHand {
            mulligans_taken,
            bottom_if_mulligan,
        },
        Reason::BottomOpening => Reason::BottomOpening,
        Reason::OpeningHandAction => Reason::OpeningHandAction,
        Reason::Sacrifice => Reason::Sacrifice,
        Reason::SacrificeCost => Reason::SacrificeCost,
        Reason::ChosenObjectCost { action } => Reason::ChosenObjectCost {
            action: action.map_counter(|c| c.name()),
        },
        Reason::ForcedSacrifice => Reason::ForcedSacrifice,
        Reason::ChooseForEach { member, types } => Reason::ChooseForEach {
            member,
            types: (types.into_iter())
                .map(mtg_view::card_type_name_label)
                .collect(),
        },
        Reason::AnnounceX => Reason::AnnounceX,
        Reason::CounterRemovalCost { source, counter } => Reason::CounterRemovalCost {
            source: object(source)?,
            counter: counter.name(),
        },
        Reason::LegendRule { previous } => Reason::LegendRule {
            previous: previous.into_iter().map(object).collect::<Result<_, _>>()?,
        },
        Reason::UntapStep { previous } => Reason::UntapStep {
            previous: previous.into_iter().map(object).collect::<Result<_, _>>()?,
        },
        Reason::StayTapped => Reason::StayTapped,
        Reason::AdditionalCosts => Reason::AdditionalCosts,
        Reason::OptionalAttackCosts => Reason::OptionalAttackCosts,
        Reason::ChooseModes => Reason::ChooseModes,
        Reason::ManaCostChoices => Reason::ManaCostChoices,
        Reason::ManaAbility { source } => Reason::ManaAbility {
            source: object(source)?,
        },
        Reason::ManaColor { source, amount } => Reason::ManaColor {
            source: current(source)?,
            amount,
        },
        Reason::SpendMana { source } => Reason::SpendMana {
            source: current(source)?,
        },
        Reason::ResolveDiscard => Reason::ResolveDiscard,
        Reason::SearchLibrary => Reason::SearchLibrary,
        Reason::ChooseInspected => Reason::ChooseInspected,
        Reason::SeparatePiles => Reason::SeparatePiles,
        Reason::ResolveCardChoice => Reason::ResolveCardChoice,
        Reason::LibraryPartition { destination } => Reason::LibraryPartition { destination },
        Reason::OrderLibraryTop => Reason::OrderLibraryTop,
        Reason::OrderLibraryBottom => Reason::OrderLibraryBottom,
        Reason::EntryAttachment => Reason::EntryAttachment,
        Reason::ResolveObjectChoice => Reason::ResolveObjectChoice,
        Reason::ResolveEntityChoice => Reason::ResolveEntityChoice,
        Reason::ChooseValue { kind } => Reason::ChooseValue { kind },
    })
}
fn viewer_candidate(
    txn: &RulesTxn,
    viewer: PlayerId,
    candidate: Candidate<Rules>,
) -> Result<Candidate<Viewer>, String> {
    let handle = |o| txn.handle_for(viewer, o);
    let named = |under: Option<mtg_view::Under<ObjectId>>| {
        let mapped = under.map(|under| under.try_map(|id| handle(*id)));
        mapped.transpose()
    };
    Ok(match candidate {
        Candidate::Object { object } => Candidate::Object {
            object: handle(object)?,
        },
        Candidate::Stack { stack } => Candidate::Stack {
            stack: txn.stack_handle_for(viewer, stack)?,
        },
        Candidate::Player { player } => Candidate::Player { player },
        Candidate::Trigger { trigger } => Candidate::Trigger {
            trigger: txn
                .trigger_handle(viewer, trigger)
                .ok_or("missing offered trigger handle")?
                .clone(),
        },
        Candidate::Replacement { choice } => Candidate::Replacement {
            choice: match choice {
                ReplacementOption::Effect { effect, source } => ReplacementOption::Effect {
                    effect: txn.effect_handle(viewer, &effect)?,
                    source: source.and_then(|source| handle(source).ok()),
                },
                ReplacementOption::Damage { effect, damage } => {
                    let pair = txn.visible_damage_effect_candidate(
                        viewer,
                        &DamageEffectCandidate { effect, damage },
                    )?;
                    ReplacementOption::Damage {
                        effect: pair.effect,
                        damage: pair.damage,
                    }
                }
                ReplacementOption::Move {
                    destination,
                    grants_play,
                    shuffles,
                    effect,
                } => ReplacementOption::Move {
                    destination,
                    grants_play,
                    shuffles,
                    effect: (effect.map(|effect| txn.effect_handle(viewer, &effect)))
                        .transpose()?,
                },
                ReplacementOption::Destroy { effect } => ReplacementOption::Destroy {
                    effect: txn.effect_handle(viewer, &effect)?,
                },
            },
        },
        Candidate::CreatureType { kind } => Candidate::CreatureType {
            kind: kind.name().to_owned(),
        },
        Candidate::LandType { kind } => Candidate::LandType { kind },
        Candidate::Parity { odd } => Candidate::Parity { odd },
        Candidate::CounterKind { counter } => Candidate::CounterKind {
            counter: counter.name(),
        },
        Candidate::CardType { kind } => Candidate::CardType {
            kind: mtg_view::card_type_name_label(kind),
        },
        Candidate::Instruction { index } => Candidate::Instruction { index },
        Candidate::Color { color } => Candidate::Color { color },
        Candidate::CostTerm { order } => Candidate::CostTerm { order },
        Candidate::ManaBundle { symbols } => Candidate::ManaBundle { symbols },
        Candidate::ManaAbility { ability } => Candidate::ManaAbility {
            ability: match ability {
                ManaAbilityIdentity::Intrinsic { color } => {
                    ManaAbilityIdentity::Intrinsic { color }
                }
                ManaAbilityIdentity::Printed { index } => ManaAbilityIdentity::Printed { index },
                ManaAbilityIdentity::Granted { grant } => ManaAbilityIdentity::Granted {
                    grant: grant
                        .try_map_handles(handle, |e| txn.effect_handle(viewer, &e.into()))?,
                },
            },
        },
        Candidate::CastOption {
            option,
            label,
            mana,
            instead,
            player,
            source,
        } => Candidate::CastOption {
            option,
            label,
            mana,
            instead,
            player,
            source: source.map(handle).transpose()?,
        },
        Candidate::CostOutcome { cost, life } => Candidate::CostOutcome { cost, life },
        Candidate::Modes { chosen_modes } => Candidate::Modes { chosen_modes },
        Candidate::Flag { flag } => Candidate::Flag { flag },
        Candidate::Action { action } => Candidate::Action {
            action: match action {
                Action::Pass => Action::Pass,
                Action::Cast { card } => Action::Cast {
                    card: handle(card)?,
                },
                Action::PlayLand { object, under } => Action::PlayLand {
                    object: handle(object)?,
                    under: named(under)?,
                },
                Action::CastBackFace { card } => Action::CastBackFace {
                    card: handle(card)?,
                },
                Action::CastFused { card } => Action::CastFused {
                    card: handle(card)?,
                },
                Action::CastGranted { card, face, under } => Action::CastGranted {
                    card: handle(card)?,
                    face,
                    under: named(under)?,
                },
                Action::CastFaceDown { card, under } => Action::CastFaceDown {
                    card: handle(card)?,
                    under: named(under)?,
                },
                Action::TurnFaceUp { object, route } => Action::TurnFaceUp {
                    object: handle(object)?,
                    route,
                },
                Action::ExileFromHand { card } => Action::ExileFromHand {
                    card: handle(card)?,
                },
                Action::UnlockDoor { permanent, half } => Action::UnlockDoor {
                    permanent: handle(permanent)?,
                    half,
                },
                Action::PlayLandBackFace { object, under } => Action::PlayLandBackFace {
                    object: handle(object)?,
                    under: named(under)?,
                },
                Action::ActivateMana { object } => Action::ActivateMana {
                    object: handle(object)?,
                },
                Action::ActivateAbility { object, ability } => Action::ActivateAbility {
                    object: handle(object)?,
                    ability: ability
                        .try_map_handles(handle, |e| txn.effect_handle(viewer, &e.into()))?,
                },
            },
        },
    })
}
