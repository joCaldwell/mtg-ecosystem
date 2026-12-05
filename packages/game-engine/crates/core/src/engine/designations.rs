//! CR 725: the monarch and its inherent, source-independent triggered abilities.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{
    Amount, Context, EventObjectRole, Node, PlayerDesignation, PlayerExpr, Ref, Verb,
};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleTriggeredAbility {
    DrawAtDesignatedEndStep,
    TransferDesignationOnCombatDamage,
}

impl RuleTriggeredAbility {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::DrawAtDesignatedEndStep => "The monarch draws a card",
            Self::TransferDesignationOnCombatDamage => {
                "The creature's controller becomes the monarch"
            }
        }
    }

    pub(super) fn program(self) -> &'static SpellProgram {
        static DRAW: LazyLock<SpellProgram> = LazyLock::new(|| {
            program(Verb::Draw {
                player: PlayerExpr::you(Context::Triggered),
                amount: Amount::fixed(1),
            })
        });
        static TRANSFER: LazyLock<SpellProgram> = LazyLock::new(|| {
            program(Verb::SetDesignation {
                designation: PlayerDesignation::Monarch,
                holder: PlayerExpr::ControllerOf {
                    object: Ref::EventObject {
                        role: EventObjectRole::DealtDamage,
                    },
                },
            })
        });
        match self {
            Self::DrawAtDesignatedEndStep => &DRAW,
            Self::TransferDesignationOnCombatDamage => &TRANSFER,
        }
    }
}

fn program(verb: Verb) -> SpellProgram {
    SpellProgram {
        optional_additional_costs: vec![],
        additional_costs: vec![],
        timing: SpellTiming::Instant,
        resolution: SpellResolution::Instructions,
        functioning_zone: FunctioningZone::Stack,
        variable_target_count: None,
        targets: vec![],
        instructions: vec![Instruction::Kernel {
            node: Node::Do(verb),
            source_block: 0,
        }],
    }
}

impl RulesTxn {
    /// CR 725.1, 725.4: the player holding `designation`, if any. A player
    /// who leaves the game passes it on first, so a holder is always live.
    #[inline]
    pub(super) fn designation_holder(&self, designation: PlayerDesignation) -> Option<PlayerId> {
        designation_holder(self, designation)
    }

    #[inline]
    fn set_designated_player(
        &mut self,
        designation: PlayerDesignation,
        next: Option<PlayerId>,
    ) -> Result<(), String> {
        set_designated_player(self, designation, next)
    }

    #[inline]
    pub(super) fn designate_player(
        &mut self,
        frame: &Resolving,
        designation: PlayerDesignation,
        holder: &PlayerExpr,
    ) -> Result<(), String> {
        designate_player(self, frame, designation, holder)
    }

    #[inline]
    pub(super) fn transfer_departing_designation(
        &mut self,
        player: PlayerId,
    ) -> Result<(), String> {
        transfer_departing_designation(self, player)
    }

    #[inline]
    fn monarch_trigger(
        witness: &TriggerEventWitness,
        monarch: PlayerId,
    ) -> Option<RuleTriggeredAbility> {
        monarch_trigger(witness, monarch)
    }

    #[inline]
    pub(super) fn validate_rule_trigger(
        &self,
        ability: RuleTriggeredAbility,
        controller: PlayerId,
        witness: &TriggerEventWitness,
    ) -> Result<(), String> {
        validate_rule_trigger(self, ability, controller, witness)
    }

    #[inline]
    pub(super) fn collect_designation_trigger(
        &mut self,
        occurrence: &OccurrenceId,
        witness: &TriggerEventWitness,
    ) -> Result<(), String> {
        collect_designation_trigger(self, occurrence, witness)
    }
}

fn designation_holder(txn: &RulesTxn, designation: PlayerDesignation) -> Option<PlayerId> {
    match designation {
        PlayerDesignation::Monarch => txn.state.rules.monarch,
    }
}
fn set_designated_player(
    txn: &mut RulesTxn,
    designation: PlayerDesignation,
    next: Option<PlayerId>,
) -> Result<(), String> {
    let previous = txn.designation_holder(designation);
    if previous == next {
        return Ok(());
    }
    match designation {
        PlayerDesignation::Monarch => txn.rules_mut().monarch = next,
    }
    txn.record_event(Event::DesignationChanged {
        designation,
        previous,
        next,
    })
}
fn designate_player(
    txn: &mut RulesTxn,
    frame: &Resolving,
    designation: PlayerDesignation,
    holder: &PlayerExpr,
) -> Result<(), String> {
    match txn.kernel_players(frame, holder)?.as_slice() {
        [player] if txn.is_live(*player) => txn.set_designated_player(designation, Some(*player)),
        [_] | [] => Ok(()),
        _ => Err("designation requires one player".into()),
    }
}
fn transfer_departing_designation(txn: &mut RulesTxn, player: PlayerId) -> Result<(), String> {
    if txn.state.rules.monarch != Some(player) {
        return Ok(());
    }
    let next = txn
        .state
        .rules
        .active
        .filter(|p| txn.is_live(*p))
        .or_else(|| txn.next_live(txn.state.rules.turn_owner));
    txn.set_designated_player(PlayerDesignation::Monarch, next)
}
fn monarch_trigger(
    witness: &TriggerEventWitness,
    monarch: PlayerId,
) -> Option<RuleTriggeredAbility> {
    match witness {
        TriggerEventWitness::StepBegan {
            turn,
            active: Some(active),
            owner,
        } if turn.step == TurnStep::End && *active == monarch && *owner == monarch => {
            Some(RuleTriggeredAbility::DrawAtDesignatedEndStep)
        }
        // CR 725.2: "Whenever a creature deals combat damage to the monarch, ..."
        TriggerEventWitness::DamageDealt {
            kind: DamageKind::Combat,
            damage,
            match_source,
            ..
        } if damage.recipient == (DamageRecipient::Player { player: monarch })
            && damage.amount > Quantity::zero()
            && match_source
                .as_deref()
                .unwrap_or(&damage.source)
                .characteristics
                .has_type(CardKind::Creature) =>
        {
            Some(RuleTriggeredAbility::TransferDesignationOnCombatDamage)
        }
        _ => None,
    }
}
fn validate_rule_trigger(
    txn: &RulesTxn,
    ability: RuleTriggeredAbility,
    controller: PlayerId,
    witness: &TriggerEventWitness,
) -> Result<(), String> {
    if !txn.state.rules.original_seating.contains(&controller)
        || RulesTxn::monarch_trigger(witness, controller) != Some(ability)
    {
        return Err("rule trigger does not match its occurrence".into());
    }
    match witness {
        TriggerEventWitness::StepBegan { turn, .. }
            if turn.number <= txn.state.rules.turn.number =>
        {
            Ok(())
        }
        TriggerEventWitness::DamageDealt {
            damage,
            match_source,
            ..
        } if match_source
            .as_ref()
            .is_none_or(|facts| facts.object == damage.source.object) =>
        {
            txn.validate_fact_identity(&damage.source)
        }
        _ => Err("rule trigger has an invalid event witness".into()),
    }
}
fn collect_designation_trigger(
    txn: &mut RulesTxn,
    occurrence: &OccurrenceId,
    witness: &TriggerEventWitness,
) -> Result<(), String> {
    let Some(monarch) = txn.state.rules.monarch else {
        return Ok(());
    };
    let mut witness = witness.clone();
    if let TriggerEventWitness::DamageDealt {
        damage,
        match_source,
        ..
    } = &mut witness
        && txn
            .current(damage.source.object)
            .is_ok_and(|object| object.present_on_battlefield())
    {
        *match_source = Some(Box::new(txn.object_before(damage.source.object)?));
    }
    let Some(ability) = RulesTxn::monarch_trigger(&witness, monarch) else {
        return Ok(());
    };
    let binding = txn.followup_event_binding(&witness)?;
    txn.enqueue_trigger(
        EffectiveTriggerAbility::Rule { ability },
        monarch,
        None,
        None,
        None,
        None,
        (
            TriggerOccurrenceId::Batch(occurrence.clone()),
            witness,
            binding,
        ),
    )?;
    Ok(())
}

#[cfg(test)]
#[test]
fn rule_triggers_do_not_observe_mana_production() {
    let player = PlayerId(0);
    let witness = TriggerEventWitness::ManaProduced {
        member: actuals::EventId {
            occurrence: OccurrenceId {
                batch: 1,
                path: vec![],
            },
            member: 0,
        },
        recipient: player,
        production: Box::new(api::ManaProductionFacts {
            source: ObjectId {
                card: CardId(0),
                incarnation: 0,
                face: CardFace::Front,
            },
            buckets: vec![api::ManaBucket {
                color: Color::G,
                amount: 1.into(),
                restriction: None,
            }],
            activation: None,
            producer_at_tap: None,
        }),
    };
    assert_eq!(monarch_trigger(&witness, player), None);
}
