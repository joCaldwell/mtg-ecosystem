//! Optional deciders and object payments (CR 608.2d, 118.12a, 702.21a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

impl Walk<'_, '_> {
    /// CR 608.2d, 118.12: the one named player who decides an optional
    /// action or a payment, checked by [`Self::control_player`] or the
    /// targeting event audit in [`Self::counter_payment`].
    /// CR 608.2b: a target player decides only as the program's one
    /// required target, so an illegal one leaves nothing to resolve; core
    /// records a departed decider as unable (CR 800.4a).
    pub(super) fn decider(&self, player: &PlayerExpr, payment: bool) -> Result<(), KirError> {
        match player {
            PlayerExpr::Is {
                who: Ref::Target { .. },
            } if !matches!(self.env.targets, [only] if !only.announcement.optional) => {
                unaudited("target decider beside other targets")
            }
            PlayerExpr::Is { .. } => Ok(()),
            // CR 702.21a: the targeting spell or ability has one controller.
            PlayerExpr::ControllerOf {
                object: Ref::EventStackObject,
            } if payment && self.targeting_event() => Ok(()),
            _ => unaudited("optional choice on behalf of another player"),
        }
    }

    pub(super) fn object_payment(
        &self,
        payer: &PlayerExpr,
        cost: &ObjectCost,
    ) -> Result<(), KirError> {
        let ObjectCost::Chosen(
            cost @ ChosenObjectCost {
                action,
                filter,
                minimum_power: None,
                another,
                ..
            },
        ) = cost
        else {
            return unaudited("unsupported resolution object payment");
        };
        // CR 118.12a: the payer pays with one object the
        // activation cost names. "Another" excludes the
        // source of a permanent action only.
        let permanents = action.takes_permanents();
        if cost.fixed_count() != Some(1)
            || cost.random
            || !cost_characteristic_predicate(filter, permanents)
            || *another && !permanents
            || matches!(
                *action,
                ChosenCostAction::EXILE_FROM_BATTLEFIELD | ChosenCostAction::EXILE_FROM_EITHER
            )
        {
            return unaudited("unsupported resolution object payment");
        }
        // CR 400.2: a hand payment offers the payer's own
        // hand, privately, to them.
        self.decider(payer, true)
    }

    /// CR 107.3c, 107.3f, 608.2h: a payment X's definition or maximum, read
    /// outside the X's own scope. A maximum is read again while the payer
    /// pays, so only one that cannot fall meanwhile is admitted: a number,
    /// the triggering event's amount, or the life the payer lost this turn.
    fn paid_x_value(&mut self, value: &PaidXValue) -> Result<(), KirError> {
        let amount = match value {
            PaidXValue::Chosen { maximum: None } => return Ok(()),
            PaidXValue::Chosen {
                maximum: Some(maximum),
            } => {
                let lost =
                    HistoryQuery::life(HistoryWindow::Turn, HistoryPlayer::Controller, false);
                if !matches!(
                    maximum,
                    Amount::Fixed { .. }
                        | Amount::Var {
                            of: Ref::EventAmount
                        }
                ) && !matches!(maximum, Amount::History { query } if **query == lost)
                {
                    return unaudited("resolution payment X maximum");
                }
                maximum
            }
            PaidXValue::Defined { amount } => amount,
        };
        self.amount(amount)?;
        if self.scan {
            return Ok(());
        }
        self.audit_quantity(amount)
    }

    /// Check `Node::UnlessPays` and `Node::IfPays`, including reflexive
    /// payment triggers (CR 603.12) and chosen X mana payments (CR 107.3f).
    pub(super) fn payment(
        &mut self,
        node: &Node,
        payer: &PlayerExpr,
        payment: &ResolutionCost,
        body: &Node,
        in_control: bool,
    ) -> Result<(), KirError> {
        self.control_player(payer, true)?;
        // CR 702.24a: the whole price is asked for at once, so each kind of
        // cost says how it is multiplied.
        if let Node::UnlessPays {
            times: Some(times), ..
        } = node
        {
            self.nonnegative_control_amount(times)?;
            if !matches!(
                payment,
                ResolutionCost::Mana { .. } | ResolutionCost::PayLife { .. }
            ) {
                return unaudited("repeated resolution payment");
            }
        }
        if let Node::IfPays {
            times: Some(times),
            x,
            ..
        } = node
        {
            let chosen = matches!((x, times),
                (Some(PaidX { var, value: PaidXValue::Chosen { .. } }), Amount::Var { of: Ref::BoundVar { id } })
                    if var == id);
            if !chosen
                || !matches!(payment, ResolutionCost::Mana { cost }
                    if cost.hybrid_mana.is_empty() && cost.generic.as_fixed().is_some())
            {
                return unaudited("repeated resolution payment");
            }
        }
        // A scan has no target list or event to judge the decider against.
        // Both ordinary and counter payments read the payer, any variable
        // price and the child. Reflexive children keep their own event scope.
        if self.scan {
            if let Node::IfPays {
                x: Some(PaidX { value, .. }),
                ..
            } = node
            {
                self.paid_x_value(value)?;
            }
            match payment {
                ResolutionCost::Mana { cost } => self.amount(&cost.generic)?,
                ResolutionCost::PayLife { amount } => self.amount(amount)?,
                _ => {}
            }
            return self.control_body(body, true);
        }
        // CR 603.12: "When you do" after this payment is its
        // reflexive trigger, created by the decision to pay.
        let reflexive = match node {
            Node::IfPays {
                node: child,
                required,
                x,
                ..
            } if node.reflexive_payment().is_some() => {
                if in_control {
                    return unaudited("reflexive trigger control scope");
                }
                if *required || !payer.is_you() {
                    return unaudited("reflexive trigger payer");
                }
                // CR 118.3a: a payment of nothing is no event. A chosen X
                // may be zero (CR 118.5).
                let nonzero = match payment {
                    ResolutionCost::Mana { .. } if x.is_some() => true,
                    ResolutionCost::Mana { cost } => {
                        cost.hybrid_mana.is_empty()
                            && cost.generic.as_fixed().is_some_and(|generic| {
                                !cost.colored.is_empty() || *generic > Quantity::zero()
                            })
                    }
                    ResolutionCost::PayLife { amount } => amount
                        .as_fixed()
                        .is_some_and(|amount| *amount > Quantity::zero()),
                    ResolutionCost::RemovePlayerCounters { amount, .. } => {
                        *amount > Quantity::zero()
                    }
                    ResolutionCost::Object { .. } => true,
                    _ => false,
                };
                if !nonzero {
                    return unaudited("reflexive trigger payment");
                }
                Some(child.as_ref())
            }
            _ => None,
        };
        // CR 107.3f: an X nothing else defines is chosen by the
        // controller as they start an optional mana payment, whose
        // price is a fixed amount plus that X. CR 107.3c: an X the text
        // defines is the whole of an optional life payment. Only the
        // payment and its body read either.
        if let Node::IfPays {
            x: Some(PaidX { var, value }),
            times,
            ..
        } = node
        {
            let reads_x = |amount: &Amount| matches!(amount, Amount::Var { of: Ref::BoundVar { id } } if id == var);
            let price = match (value, payment) {
                (PaidXValue::Chosen { .. }, ResolutionCost::Mana { cost }) if times.is_some() => {
                    Some(&cost.generic)
                }
                (PaidXValue::Chosen { .. }, ResolutionCost::Mana { cost })
                    if cost.hybrid_mana.is_empty() =>
                {
                    match &cost.generic {
                        Amount::Sum { terms } => matches!(terms.as_slice(),
                            [Amount::Fixed { .. }, x] if reads_x(x)),
                        generic => reads_x(generic),
                    }
                    .then_some(&cost.generic)
                }
                (PaidXValue::Defined { .. }, ResolutionCost::PayLife { amount }) => {
                    reads_x(amount).then_some(amount)
                }
                _ => None,
            };
            let Some(price) = price else {
                return unaudited("resolution payment X");
            };
            if !(payer.is_you() || node.pays_any())
                || reflexive.is_some() && matches!(value, PaidXValue::Defined { .. })
                || matches!(node, Node::IfPays { required: true, .. })
            {
                return unaudited("resolution payment X");
            }
            self.paid_x_value(value)?;
            self.bind(*var, RefKind::Number)?;
            let result = self
                .nonnegative_control_amount(price)
                .and_then(|()| match reflexive {
                    // CR 107.3, 603.12: its own ability reads the same X.
                    Some(_) => Ok(()),
                    None => self.control_body(body, true),
                });
            self.bound.pop();
            if let Some(trigger) = reflexive {
                result?;
                return self.reflexive_texts(trigger, None, None, true);
            }
            return result;
        }
        if let ResolutionCost::Object {
            cost: ObjectCost::Source { action },
        } = payment
        {
            // CR 400.7, 603.10a: a self-death trigger functions on the
            // battlefield but its "it" would name the graveyard successor.
            if self.env.source_zone != FunctioningZone::Battlefield
                || !matches!(self.env.context, Context::Triggered | Context::Activated)
                || self.env.event.is_some_and(|event| {
                    event.alternatives().any(|e| {
                        e.looks_back() && e.object().is_some_and(|p| p.is_ref(Ref::Source))
                    })
                })
            {
                return unaudited("payment:source_not_on_battlefield");
            }
            if !matches!(node, Node::IfPays { required: true, .. })
                || !payer.is_you()
                || !matches!(
                    *action,
                    ChosenCostAction::Sacrifice | ChosenCostAction::EXILE_FROM_BATTLEFIELD
                )
            {
                return unaudited("unsupported source payment");
            }
            return self.control_body(body, true);
        }
        if matches!(node, Node::IfPays { required: true, .. })
            && !matches!(
                payment,
                ResolutionCost::Object {
                    cost: ObjectCost::Chosen(ChosenObjectCost {
                        action: ChosenCostAction::Sacrifice,
                        ..
                    }),
                }
            )
        {
            return unaudited("unsupported required resolution payment");
        }
        match payment {
            ResolutionCost::RemovePlayerCounters {
                counter: crate::kir::PlayerCounterKind::Energy,
                amount,
            } if *amount > Quantity::zero()
                && payer.is_you()
                && matches!(
                    node,
                    Node::IfPays {
                        required: false,
                        x: None,
                        ..
                    }
                ) => {}
            ResolutionCost::PayLife { amount } => self.nonnegative_control_amount(amount)?,
            ResolutionCost::Mana { cost } if cost.hybrid_mana.is_empty() => {
                if !cost.colored.is_empty() && cost.generic.as_fixed().is_none() {
                    return unaudited("invalid fixed mana payment");
                }
                self.nonnegative_control_amount(&cost.generic)?;
            }
            ResolutionCost::Mana { cost }
                if cost.hybrid_choices().is_some()
                    && cost.colored.is_empty()
                    && cost
                        .generic
                        .as_fixed()
                        .is_some_and(|value| *value == Quantity::zero())
                    && payer.is_you() => {}
            ResolutionCost::Mana { .. } => {
                return unaudited("invalid hybrid resolution payment");
            }
            ResolutionCost::Object { cost } => self.object_payment(payer, cost)?,
            _ => return unaudited("unsupported resolution payment"),
        }
        match reflexive {
            Some(trigger) => {
                // CR 603.12, 608.2h: a sacrifice payment is the
                // body's event; its sacrificed permanent is that
                // event's object, read from last known information.
                let event = match payment {
                    ResolutionCost::Object {
                        cost:
                            ObjectCost::Chosen(ChosenObjectCost {
                                action: ChosenCostAction::Sacrifice,
                                filter,
                                ..
                            }),
                    } => Some(EventPattern::Sacrifices {
                        player: payer.clone(),
                        object: filter.clone(),
                    }),
                    _ => None,
                };
                self.reflexive_texts(trigger, None, event.as_ref(), false)
            }
            None => self.control_body(body, true),
        }
    }
}
