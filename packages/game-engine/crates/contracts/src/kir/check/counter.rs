//! CR 701.6 and 701.19: counter an announced stack object or protect
//! a battlefield incarnation from destruction.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

impl Walk<'_, '_> {
    pub(super) fn audit_counter(&self, what: &Ref) -> Result<(), KirError> {
        // This action needs a stack identity of any class (CR 701.6).
        // CR 702.21a: the targeting event need not announce a target.
        if self.stack_operand_domain(what)?.is_some() {
            Ok(())
        } else {
            unaudited("counter target domain")
        }
    }

    pub(super) fn counter_payment(
        &mut self,
        payer: &PlayerExpr,
        payment: &ResolutionCost,
        node: &Node,
    ) -> Result<bool, KirError> {
        // CR 702.21a, 118.12a: "counter that spell or ability unless its
        // controller pays [a fixed mana or life cost]".
        if let (
            PlayerExpr::ControllerOf {
                object: Ref::EventStackObject,
            },
            Node::Do(Verb::Counter {
                what: Ref::EventStackObject,
            }),
        ) = (payer, node)
        {
            return Ok(self.targeting_event()
                && match payment {
                    ResolutionCost::PayLife { amount } => {
                        amount.as_fixed().is_some_and(|v| !v.is_negative())
                    }
                    ResolutionCost::Mana { cost } => cost.fixed_cost().is_some_and(|mana| {
                        !mana.generic.is_negative() && !mana.colored.contains(&crate::Color::C)
                    }),
                    _ => false,
                });
        }
        let (
            PlayerExpr::ControllerOf { object },
            ResolutionCost::Mana { cost },
            Node::Do(Verb::Counter {
                what: what @ Ref::Target { slot },
            }),
        ) = (payer, payment, node)
        else {
            return Ok(false);
        };
        if object != what
            || !cost.colored.is_empty()
            || !cost.hybrid_mana.is_empty()
            || (!self.scan
                && !self
                    .domain(*slot)?
                    .stack_allows(crate::StackTargetClass::Spell))
        {
            return Ok(false);
        }
        self.amount(&cost.generic)?;
        self.audit_board_price(&cost.generic)?;
        Ok(true)
    }

    /// CR 118.3, 608.2h: a generic price may use nonnegative arithmetic
    /// over public battlefield counts. Use the common control-set audit.
    fn audit_board_price(&self, amount: &Amount) -> Result<(), KirError> {
        match amount {
            Amount::Fixed { value } if !value.is_negative() => Ok(()),
            Amount::Count {
                set:
                    set @ SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    },
            } => self.audit_control_set(set),
            Amount::Times { factor, of } if !factor.is_negative() => self.audit_board_price(of),
            Amount::Sum { terms } if terms.len() >= 2 => terms
                .iter()
                .try_for_each(|term| self.audit_board_price(term)),
            _ => unaudited("resolution mana price"),
        }
    }

    pub(super) fn audit_regenerate(&self, what: &SetExpr) -> Result<(), KirError> {
        match what {
            SetExpr::One {
                object: Ref::Source,
            } if self.env.context != Context::Spell => Ok(()),
            // CR 301.5f, 303.4m, 701.19: "regenerate enchanted creature".
            SetExpr::One {
                object: Ref::AttachedTo,
            } => Ok(()),
            SetExpr::One {
                object: Ref::Target { slot },
            } if matches!(
                self.domain(*slot)?,
                TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
            ) =>
            {
                Ok(())
            }
            _ => unaudited("regeneration recipient"),
        }
    }
}
