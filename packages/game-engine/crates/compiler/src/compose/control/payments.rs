use super::*;

impl Site<'_> {
    pub(super) fn player(&self, path: &str) -> Result<PlayerExpr, Failure> {
        self.resolution
            .control_player(self.index, self.typed, path, self.context)?
            .ok_or_else(|| unsupported("compose.control", "unbound_player"))
    }

    /// CR 118.12a, 608.2h: a printed base and its per-member surcharge
    /// form one generic price. The board count is relative to this effect,
    /// even when the instruction asks another player to pay it.
    pub(super) fn condition_payment(
        &self,
        condition: &ast::ConditionPays,
        x: Option<kir::Amount>,
    ) -> Result<kir::Price, Failure> {
        let (base, scaled, multiplier) = match condition.cost.as_slice() {
            [ast::Cost::Mana(mana)]
                if condition.multiplier.is_some() && mana.multiplier.is_none() =>
            {
                (None, mana, condition.multiplier.as_deref())
            }
            [ast::Cost::Mana(base), ast::Cost::Mana(scaled)]
                if condition.multiplier.is_none() && base.multiplier.is_none() =>
            {
                (Some(base), scaled, scaled.multiplier.as_deref())
            }
            costs if condition.multiplier.is_none() => {
                return sentence_payment(costs, x.map(kir::CostX::Is));
            }
            _ => return reject("payment_shape"),
        };
        let Some(ast::Amount::Count(count)) = multiplier else {
            return reject("payment_shape");
        };
        let count = crate::operands::lower_count(count, self.context)?;
        if x.is_some()
            || !matches!(
                &count,
                kir::Amount::Count {
                    set: SetExpr::Matching { .. }
                }
            )
        {
            return reject("payment_shape");
        }
        let factor = generic_mana(&scaled.symbols)?;
        let scaled = if factor == Quantity::from(1) {
            count
        } else {
            kir::Amount::Times {
                factor,
                of: Box::new(count),
            }
        };
        let base = match base {
            Some(base) => generic_mana(&base.symbols)?,
            None => Quantity::zero(),
        };
        Ok(kir::Price::from(kir::ManaPrice {
            plus: Some(scaled),
            ..mtg_contracts::ManaCost {
                generic: base,
                ..Default::default()
            }
            .into()
        }))
    }

    /// CR 118.12a: "[B] unless [player] [does A]" is "[player] may [do A].
    /// If they don't, [B]". `A` when it is no single payment: several
    /// permanents or cards, a random discard, or a permanent returned
    /// whoever controls it. It is done whole or not at all (CR 118.3).
    pub(super) fn condition_action(
        &self,
        condition: &ast::ConditionPays,
        payer: &PlayerExpr,
    ) -> Result<Option<Node>, Failure> {
        let ([cost], None, PlayerExpr::Is { .. }) =
            (condition.cost.as_slice(), &condition.multiplier, payer)
        else {
            return Ok(None);
        };
        if let ast::Cost::Discard(discard) = cost {
            let ast::CostDiscardWhat::ObjectRef(what) = &*discard.what else {
                return Ok(None);
            };
            let Some((filter, count)) = crate::compose::costs::chosen_quantity(what) else {
                return Ok(None);
            };
            let random = discard.random == Some(true);
            let mtg_contracts::CostQuantity::Fixed(count) = count else {
                return Ok(None);
            };
            if !random && count == Quantity::from(1) {
                return Ok(None);
            }
            if filter.cls != Some(ast::ObjectFilterCls::Card) || present_fields(filter) != ["cls"] {
                return Ok(None);
            }
            return Ok(Some(Node::Do(Verb::Discard {
                player: payer.clone(),
                amount: Some(kir::Amount::Fixed { value: count }),
                up_to: false,
                random,
                what: None,
            })));
        }
        let anyones = matches!(cost, ast::Cost::Return(back)
            if matches!(&*back.what, ast::ObjectRef::Filter(what) if what.filter.control.is_none()));
        let mut cost = cost.clone();
        if let (true, ast::Cost::Return(back)) = (anyones, &mut cost)
            && let ast::ObjectRef::Filter(what) = &mut *back.what
        {
            what.filter.control = Some(ast::ObjectFilterControl::You);
        }
        let Ok(cost) = crate::compose::costs::chosen::lower(&cost) else {
            return Ok(None);
        };
        let Some(count) = cost.fixed_count().filter(|n| anyones || *n > 1) else {
            return Ok(None);
        };
        if cost.another {
            return Ok(None);
        }
        let count = kir::Amount::fixed(i64::from(count));
        Ok(match cost.action {
            mtg_contracts::ChosenCostAction::Sacrifice => Some(Node::Do(Verb::Sacrifice {
                player: payer.clone(),
                count: Some(count),
                up_to: false,
                what: SetExpr::battlefield(cost.filter),
            })),
            mtg_contracts::ChosenCostAction::ReturnToHand => {
                let mut filter = cost.filter;
                if !anyones {
                    filter.0.push(kir::Atom::ControlledBy {
                        player: payer.clone(),
                    });
                }
                let picked = self.vars.bind();
                Some(Node::Choose {
                    chooser: kir::ChoiceBy::Decision {
                        player: payer.clone(),
                    },
                    var: picked.id(),
                    domain: kir::ChoiceDomain::Objects {
                        set: SetExpr::battlefield(filter),
                        minimum: count.clone(),
                        maximum: count,
                    },
                    body: Box::new(Node::Do(Verb::Move {
                        what: SetExpr::Pool {
                            pool: Ref::BoundVar { id: picked.id() },
                        },
                        to: kir::Destination::OwnerHand,
                    })),
                })
            }
            _ => None,
        })
    }

    /// The payer the condition names; the cost's implicit payer, when the
    /// resolution records one, is the same player.
    pub(super) fn payer(
        &self,
        path: &str,
        player: &ast::PlayerRef,
        node: &Node,
        targets: &[TargetSpec],
    ) -> Result<PlayerExpr, Failure> {
        let who = format!("{path}/who");
        let implicit = format!("{path}/cost/0/payer");
        let payer = self.player(&who)?;
        self.implicit_payer(&who, &implicit, &payer)?;
        // CR 700.2d: the account numbers a mode's target past earlier
        // occurrences. Translate only the counter's own target.
        if let PlayerExpr::ControllerOf {
            object: Ref::Target { slot: account, .. },
        } = payer
            && matches!(player, ast::PlayerRef::Controller(_))
            && let Node::Do(Verb::Counter {
                what: object @ Ref::Target { slot, .. },
            }) = node
        {
            if targets
                .get(*slot as usize)
                .and_then(|target| crate::references::slot_of_selection(&target.selection_id))
                != Some(i64::from(account))
            {
                return reject("payer_disagrees");
            }
            return Ok(PlayerExpr::ControllerOf { object: *object });
        }
        Ok(payer)
    }

    /// A cost's implicit payer, when the resolution binds one, is exactly
    /// the explicit payer at `who`: the same reference repeated (CR
    /// 118.12a), or a binding that resolves to that player; any other
    /// binding contradicts it.
    pub(super) fn implicit_payer(
        &self,
        who: &str,
        path: &str,
        payer: &PlayerExpr,
    ) -> Result<(), Failure> {
        if self.resolution.binds(self.index, path)?
            && !self.resolution.repeats_ref(self.index, who, path)?
            && self
                .resolution
                .control_player(self.index, self.typed, path, self.context)?
                .as_ref()
                != Some(payer)
        {
            return reject("payer_disagrees");
        }
        Ok(())
    }
}

/// CR 107.3: a mana payment whose first symbol is {X}.
pub(super) fn reads_x(costs: &[ast::Cost]) -> bool {
    matches!(costs, [ast::Cost::Mana(mana)] if mana.symbols.first().is_some_and(|symbol| symbol == "X"))
}

/// CR 107.3: the only constraint a payment prints on X, a maximum ("X
/// can't be greater than ...").
fn maximum(constraints: &[ast::VariableConstraint]) -> Option<&ast::Amount> {
    match constraints {
        [ast::VariableConstraint::Maximum(constraint)] => Some(&constraint.maximum),
        _ => None,
    }
}

/// What fixes the X of the optional payment `pay`, printed in `sentence`:
/// "pay {X}[, where X is less than or equal to ...]" (CR 107.3f) or "pay X
/// life, where X is ..." (CR 107.3c). `Ok(None)` when it prints no X, an
/// error when it prints any other definition or constraint.
pub(super) fn printed_x<'e>(
    sentence: &'e ast::Sentence,
    pay: &'e ast::EffectPayCost,
) -> Result<Option<PrintedX<&'e ast::Amount>>, ()> {
    let bindings = sentence.bindings.as_deref().unwrap_or_default();
    let constraints = pay.variable_constraints.as_deref().unwrap_or_default();
    if let Some(times) = pay.times.as_deref() {
        return match (pay.costs.as_slice(), bindings, constraints) {
            (costs @ [ast::Cost::Mana(_)], [], []) if !reads_x(costs) => {
                Ok(Some(PrintedX::Chosen(match times {
                    ast::EffectPayCostTimes::AnyNumber => None,
                    ast::EffectPayCostTimes::UpTo(most) => Some(&most.up_to),
                })))
            }
            _ => Err(()),
        };
    }
    match (pay.costs.as_slice(), bindings, constraints) {
        (costs, [], []) if !reads_x(costs) => Ok(None),
        (costs, [], constraints) if reads_x(costs) => match (constraints, maximum(constraints)) {
            ([], _) => Ok(Some(PrintedX::Chosen(None))),
            (_, maximum @ Some(_)) => Ok(Some(PrintedX::Chosen(maximum))),
            _ => Err(()),
        },
        ([ast::Cost::PayLife(life)], [binding], [])
            if life.multiplier.is_none()
                && matches!(*life.amount, ast::Amount::X(_))
                && binding.as_of.is_none() =>
        {
            Ok(Some(PrintedX::Is(&binding.value)))
        }
        _ => Err(()),
    }
}

/// The one payment of a block whose X its "If you do" sentence reads, by
/// sentence, with what fixes that X there.
pub(in super::super) fn sole_x(
    effects: &[ast::Sentence],
) -> Option<(usize, PrintedX<&ast::Amount>)> {
    let mut paying = effects
        .iter()
        .enumerate()
        .filter_map(|(i, sentence)| Some((i, pays_x(sentence, effects.get(i + 1))?)));
    paying.next().filter(|_| paying.next().is_none())
}

/// CR 107.3f: the payment, by sentence, whose X the block's own "X can't be
/// greater than ..." sentence caps, and that maximum. `None` unless the
/// block prints exactly one such payment and no other constraint.
pub(in super::super) fn capped_payment(
    block: &ast::AbilityTriggered,
) -> Option<(usize, &ast::Amount)> {
    let maximum = maximum(block.variable_constraints.as_deref()?)?;
    let (index, x) = sole_x(&block.effects)?;
    let once = matches!(block.effects[index].steps.as_slice(),
        [ast::Effect::PayCost(pay)] if pay.times.is_none());
    (once && matches!(x, PrintedX::Chosen(None))).then_some((index, maximum))
}

fn generic_mana(symbols: &[String]) -> Result<Quantity, Failure> {
    let mana = crate::ingest::activation_mana(symbols, "compose.control")?;
    if mana.x > 0 || !mana.hybrid.is_empty() || mana.base.total() != mana.base.generic {
        return reject("payment:mana_symbol");
    }
    Ok(mana.base.generic)
}

/// CR 118.12a: the price of one resolution payment, whose {X} is `x`
/// (CR 107.3).
pub(in super::super) fn sentence_payment(
    costs: &[ast::Cost],
    x: Option<kir::CostX>,
) -> Result<kir::Price, Failure> {
    let [cost] = costs else {
        return reject("payment_shape");
    };
    let is = |value| kir::CostN::Is(kir::Amount::Fixed { value });
    let mut price = kir::Cost {
        x,
        ..kir::Cost::default()
    };
    match cost {
        ast::Cost::Mana(mana) if mana.multiplier.is_none() => {
            if mana.symbols.is_empty() {
                return reject("payment_shape");
            }
            let mana = crate::ingest::activation_mana(&mana.symbols, "compose.control")
                .map_err(|_| unsupported("compose.control", "payment:mana_symbol"))?;
            if !mana.hybrid.is_empty() || mana.x != u8::from(price.x.is_some()) {
                return reject("payment:mana_symbol");
            }
            price.mana = Some(kir::ManaPrice {
                xs: mana.x,
                ..mana.base.into()
            });
        }
        // CR 107.3c: "pay X life" pays exactly the X the payment defines.
        ast::Cost::PayLife(life)
            if life.multiplier.is_none() && matches!(*life.amount, ast::Amount::X(_)) =>
        {
            if price.x.is_none() {
                return reject("payment:x_unread");
            }
            price.terms.push(kir::CostTerm::Life(kir::CostN::X));
        }
        _ if price.x.is_some() => return reject("payment_shape"),
        ast::Cost::PayLife(life) if life.multiplier.is_none() => {
            let amount = fixed_positive_amount(&life.amount)?;
            price.terms.push(kir::CostTerm::Life(is(amount)));
        }
        ast::Cost::Energy(pay) => {
            let CostTerm::<(), ()>::RemovePlayerCounters { counter, amount } =
                crate::compose::costs::energy(pay)?
            else {
                return reject("payment_shape");
            };
            price.terms.push(kir::CostTerm::Player {
                kind: counter,
                n: is(amount),
            });
        }
        _ => {
            let cost = crate::compose::costs::chosen::lower(cost)
                .map_err(|_| unsupported("compose.control", "payment_shape"))?;
            let Some(n) = cost.fixed_count().filter(|n| *n == 1) else {
                return reject("payment_shape");
            };
            let (act, zone) = kir::Act::of(cost.action);
            price.terms.push(kir::CostTerm::Things {
                act,
                what: kir::What::Chosen {
                    n: is(i64::from(n).into()),
                    random: cost.random,
                    any_of: vec![kir::Part {
                        filter: cost.filter,
                        zone,
                        another: cost.another,
                    }],
                },
            });
        }
    }
    Ok(price.into())
}
