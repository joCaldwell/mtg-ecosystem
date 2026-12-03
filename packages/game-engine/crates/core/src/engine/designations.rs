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
    pub(super) fn designation_holder(&self, designation: PlayerDesignation) -> Option<PlayerId> {
        match designation {
            PlayerDesignation::Monarch => self.state.rules.monarch,
        }
    }

    fn set_designated_player(
        &mut self,
        designation: PlayerDesignation,
        next: Option<PlayerId>,
    ) -> Result<(), String> {
        let previous = self.designation_holder(designation);
        if previous == next {
            return Ok(());
        }
        match designation {
            PlayerDesignation::Monarch => self.rules_mut().monarch = next,
        }
        self.record_event(Event::DesignationChanged {
            designation,
            previous,
            next,
        })
    }

    pub(super) fn designate_player(
        &mut self,
        frame: &Resolving,
        designation: PlayerDesignation,
        holder: &PlayerExpr,
    ) -> Result<(), String> {
        match self.kernel_players(frame, holder)? {
            kir::Players::One(player) if self.is_live(player) => {
                self.set_designated_player(designation, Some(player))
            }
            kir::Players::One(_) | kir::Players::Nobody => Ok(()),
            kir::Players::EachOpponent => Err("designation requires one player".into()),
        }
    }

    pub(super) fn transfer_departing_designation(
        &mut self,
        player: PlayerId,
    ) -> Result<(), String> {
        if self.state.rules.monarch != Some(player) {
            return Ok(());
        }
        let next = self
            .state
            .rules
            .active
            .filter(|p| self.is_live(*p))
            .or_else(|| self.next_live(self.state.rules.turn_owner));
        self.set_designated_player(PlayerDesignation::Monarch, next)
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

    pub(super) fn validate_rule_trigger(
        &self,
        ability: RuleTriggeredAbility,
        controller: PlayerId,
        witness: &TriggerEventWitness,
    ) -> Result<(), String> {
        if !self.state.rules.original_seating.contains(&controller)
            || Self::monarch_trigger(witness, controller) != Some(ability)
        {
            return Err("rule trigger does not match its occurrence".into());
        }
        match witness {
            TriggerEventWitness::StepBegan { turn, .. }
                if turn.number <= self.state.rules.turn.number =>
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
                self.validate_fact_identity(&damage.source)
            }
            _ => Err("rule trigger has an invalid event witness".into()),
        }
    }

    pub(super) fn collect_designation_trigger(
        &mut self,
        occurrence: &OccurrenceId,
        witness: &TriggerEventWitness,
    ) -> Result<(), String> {
        let Some(monarch) = self.state.rules.monarch else {
            return Ok(());
        };
        let mut witness = witness.clone();
        if let TriggerEventWitness::DamageDealt {
            damage,
            match_source,
            ..
        } = &mut witness
            && self
                .current(damage.source.object)
                .is_ok_and(|object| object.present_on_battlefield())
        {
            *match_source = Some(Box::new(self.object_before(damage.source.object)?));
        }
        let Some(ability) = Self::monarch_trigger(&witness, monarch) else {
            return Ok(());
        };
        let binding = self.followup_event_binding(&witness)?;
        self.enqueue_trigger(
            EffectiveTriggerAbility::Rule { ability },
            monarch,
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
}
