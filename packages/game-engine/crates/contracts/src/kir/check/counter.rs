//! Stack verbs: counter, copy or retarget a spell or ability (CR 701.6,
//! 707.10, 115.7); counter payments; and regeneration (CR 701.19), which
//! protects a battlefield incarnation from destruction.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) struct Stack;

impl VerbDesc for Stack {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::CopyStackObject {
                what,
                copier,
                count,
                ..
            } => {
                walk.stack_operand(what)?;
                walk.control_player(copier, true)?;
                walk.amount(count)
            }
            Verb::RetargetStackObject { what, .. } | Verb::Counter { what } => {
                walk.stack_operand(what)
            }
            _ => foreign(verb),
        }
    }

    fn audit(
        &self,
        walk: &Walk<'_, '_>,
        verb: &Verb,
        evaluated: Option<(&'static VerbSignature, Evaluated<'_>)>,
    ) -> Result<Tiers, KirError> {
        if let Some((_, operands)) = evaluated {
            let Evaluated::Counter { what } = operands else {
                foreign(verb)
            };
            walk.audit_counter(what)?;
            return Ok(Tiers::EXECUTES);
        }
        match verb {
            Verb::CopyStackObject { what, count, .. } => {
                // CR 707.10: a spell or an ability on the stack.
                if !matches!(
                    walk.stack_operand_domain(what)?,
                    Some(TargetDomain::Stack { .. })
                ) {
                    return unaudited("stack object copy requires a bound stack object");
                }
                walk.audit_copy_count(count)
            }
            // CR 115.7: a spell's or ability's effect changes the targets of
            // a spell or ability on the stack; "with a single target" names
            // ChangeAll.
            Verb::RetargetStackObject { what, mode } => {
                if matches!(what, Ref::Target { .. })
                    && matches!(
                        walk.stack_operand_domain(what)?,
                        Some(TargetDomain::Stack { target_count, .. })
                            if target_count == match mode {
                                    RetargetMode::ChooseNew => None,
                                    RetargetMode::ChangeAll => Some(1),
                                }
                    )
                {
                    Ok(())
                } else {
                    unaudited("retarget:operand")
                }
            }
            _ => foreign(verb),
        }?;
        Ok(Tiers::EXECUTES)
    }

    fn nested(&self, _walk: &Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::CopyStackObject { .. } => Ok(()),
            _ => nested_default(verb),
        }
    }

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>) {
        match verb {
            Verb::Counter { .. } => {
                out.insert(Capability::CounterStackObjectV1);
            }
            Verb::RetargetStackObject { .. } => {
                out.insert(Capability::RetargetStackObjectV1);
            }
            Verb::CopyStackObject { .. } => {}
            _ => foreign(verb),
        }
    }
}

impl Walk<'_, '_> {
    /// CR 201.5, 112.1: the source in a spell's stack operand names
    /// that invocation. Other source references remain ordinary objects.
    fn stack_operand_domain(&self, what: &Ref) -> Result<Option<TargetDomain>, KirError> {
        Ok(match what {
            Ref::Source if self.env.context == Context::Spell => Some(TargetDomain::stack_spells()),
            Ref::Target { slot } => match self.domain(*slot)? {
                domain @ TargetDomain::Stack { .. } => Some(domain.clone()),
                _ => None,
            },
            Ref::EventStackObject if self.cast_stack_event() => Some(TargetDomain::stack_spells()),
            Ref::EventStackObject if self.targeting_event() => Some(TargetDomain::Stack {
                classes: vec![
                    crate::StackTargetClass::Spell,
                    crate::StackTargetClass::ActivatedAbility,
                    crate::StackTargetClass::TriggeredAbility,
                ],
                predicate: None,
                target_count: None,
            }),
            _ => None,
        })
    }

    fn stack_operand(&mut self, what: &Ref) -> Result<(), KirError> {
        if !self.scan && *what == Ref::Source && self.env.context == Context::Spell {
            return Ok(());
        }
        self.expect(what, &[RefKind::StackObject], "stack object")
            .map(drop)
    }

    /// Copy counts read numeric values without requiring a running
    /// instruction continuation.
    fn audit_copy_count(&self, amount: &Amount) -> Result<(), KirError> {
        match amount {
            Amount::History { .. } => Ok(()),
            // CR 702.56a: the spell's own cast, as `amount` proves.
            Amount::CostPayments { .. }
                if self.env.event.is_some_and(EventPattern::casts_source) =>
            {
                Ok(())
            }
            // CR 107.3i: only the spell's own cast trigger uses its X
            // here. Operand checking proves the cost announces it.
            value
                if value.is_announced_x()
                    && self.env.event.is_some_and(|event| event.casts_source()) =>
            {
                Ok(())
            }
            Amount::Difference {
                minuend,
                subtrahend,
            } => {
                self.audit_copy_count(minuend)?;
                self.audit_copy_count(subtrahend)
            }
            Amount::Fixed { .. } => Ok(()),
            _ => unaudited("spell copy count"),
        }
    }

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
        // controller pays [cost]".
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
                    ResolutionCost::Object { cost } => {
                        self.object_payment(payer, cost)?;
                        true
                    }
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
            || !cost.parts.is_empty()
            || !cost.hybrid_mana.is_empty()
            || !self
                .domain(*slot)?
                .stack_allows(crate::StackTargetClass::Spell)
        {
            return Ok(false);
        }
        self.amount(&cost.generic)?;
        self.audit_board_price(&cost.generic)?;
        Ok(true)
    }

    /// CR 118.3, 608.2h: a generic price may use nonnegative arithmetic
    /// over public counts: permanents, graveyards and a hand's size
    /// (CR 400.2). Use the common control-set audit.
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
            Amount::Count {
                set: set @ SetExpr::Matching { .. },
            } => self.audit_verb_count(set),
            Amount::Times { factor, of } if !factor.is_negative() => self.audit_board_price(of),
            Amount::Sum { terms } if terms.len() >= 2 => terms
                .iter()
                .try_for_each(|term| self.audit_board_price(term)),
            _ => unaudited("resolution mana price"),
        }
    }

    pub(super) fn audit_regenerate(&self, what: &Ref) -> Result<(), KirError> {
        let named = match what {
            Ref::Source => self.env.context != Context::Spell,
            // CR 301.5f, 303.4m, 701.19: "regenerate enchanted creature".
            Ref::AttachedTo => true,
            Ref::Target { slot } => matches!(
                self.domain(*slot)?,
                TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
            ),
            // CR 400.7: the permanent the trigger's event names.
            Ref::EventObject { role } => self
                .env
                .event
                .is_some_and(|event| event.supplies_battlefield_object(*role)),
            _ => false,
        };
        if named {
            Ok(())
        } else {
            unaudited("regeneration recipient")
        }
    }
}
