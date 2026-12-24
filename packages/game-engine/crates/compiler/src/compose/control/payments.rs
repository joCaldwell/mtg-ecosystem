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
                return printed_price(costs, x.map(kir::CostX::Is));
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
    /// If they don't, [B]". `A` when no cost says it: a random discard, or
    /// one permanent returned whoever controls it.
    pub(super) fn condition_action(
        &self,
        condition: &ast::ConditionPays,
        payer: &PlayerExpr,
    ) -> Option<Node> {
        let ([cost], None, PlayerExpr::Is { .. }) =
            (condition.cost.as_slice(), &condition.multiplier, payer)
        else {
            return None;
        };
        match cost {
            ast::Cost::Discard(discard) if discard.random == Some(true) => {
                let ast::CostDiscardWhat::ObjectRef(what) = &*discard.what else {
                    return None;
                };
                let (filter, count) = crate::compose::costs::chosen_quantity(what)?;
                let mtg_contracts::CostQuantity::Fixed(value) = count else {
                    return None;
                };
                let any = filter.cls == Some(ast::ObjectFilterCls::Card)
                    && present_fields(filter) == ["cls"];
                any.then(|| {
                    Node::Do(Verb::Discard {
                        player: payer.clone(),
                        amount: Some(kir::Amount::Fixed { value }),
                        up_to: false,
                        random: true,
                        what: None,
                    })
                })
            }
            ast::Cost::Return(back) => {
                let mut back = back.clone();
                let ast::ObjectRef::Filter(what) = &mut *back.what else {
                    return None;
                };
                if what.filter.control.is_some() {
                    return None;
                }
                what.filter.control = Some(ast::ObjectFilterControl::You);
                let cost = crate::compose::costs::chosen::lower(&ast::Cost::Return(back)).ok()?;
                let count = kir::Amount::fixed(i64::from(cost.fixed_count()?));
                if cost.another {
                    return None;
                }
                let picked = self.vars.bind();
                Some(Node::Choose {
                    chooser: kir::ChoiceBy::Decision {
                        player: payer.clone(),
                    },
                    var: picked.id(),
                    domain: kir::ChoiceDomain::Objects {
                        set: SetExpr::battlefield(cost.filter),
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
        }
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

/// CR 107.3f: the one payment of a block whose X its "If you do" sentence
/// reads: its sentence and step, and what fixes that X, there or in the
/// block's own "X can't be greater than ..." sentence (`constraints`).
pub(in super::super) fn priced_x<'e>(
    effects: &'e [ast::Sentence],
    constraints: Option<&'e [ast::VariableConstraint]>,
) -> Option<((usize, usize), PrintedX<&'e ast::Amount>)> {
    let mut paying = effects.iter().enumerate().filter_map(|(i, sentence)| {
        let (step, x) = pays_x(sentence, effects.get(i + 1))?;
        Some(((i, step), x))
    });
    let (at, x) = paying.next().filter(|_| paying.next().is_none())?;
    let Some(constraints) = constraints else {
        return Some((at, x));
    };
    let most = maximum(constraints)?;
    let once = matches!(&effects[at.0].steps[at.1],
        ast::Effect::PayCost(pay) if pay.times.is_none());
    (once && matches!(x, PrintedX::Chosen(None))).then_some((at, PrintedX::Chosen(Some(most))))
}

fn generic_mana(symbols: &[String]) -> Result<Quantity, Failure> {
    let mana = crate::ingest::activation_mana(symbols, "compose.control")?;
    if mana.x > 0 || !mana.hybrid.is_empty() || mana.base.total() != mana.base.generic {
        return reject("payment:mana_symbol");
    }
    Ok(mana.base.generic)
}

/// CR 118.12, 118.12b: the price a text prints: `costs` together, or one of
/// the alternatives they name. `x` is its {X} (CR 107.3).
pub(crate) fn printed_price(
    costs: &[ast::Cost],
    x: Option<kir::CostX>,
) -> Result<kir::Price, Failure> {
    if let [ast::Cost::Choice(any)] = costs
        && x.is_none()
    {
        let costs = any.options.iter().map(|costs| printed_cost(costs, None));
        return Ok(kir::Price(costs.collect::<Result<_, _>>()?));
    }
    Ok(kir::Price(vec![printed_cost(costs, x)?]))
}

fn printed_cost(costs: &[ast::Cost], x: Option<kir::CostX>) -> Result<kir::Cost, Failure> {
    let is = |value| kir::CostN::Is(kir::Amount::Fixed { value });
    let mut price = kir::Cost {
        x,
        ..kir::Cost::default()
    };
    let mut reads_x = false;
    for cost in costs {
        let term = match cost {
            ast::Cost::Mana(mana) if mana.multiplier.is_none() && price.mana.is_none() => {
                if mana.symbols.is_empty() {
                    return reject("payment_shape");
                }
                let mana = crate::ingest::activation_mana(&mana.symbols, "compose.control")
                    .map_err(|_| unsupported("compose.control", "payment:mana_symbol"))?;
                if mana.x > 0 && price.x.is_none() {
                    return reject("payment:x_unread");
                }
                reads_x |= mana.x > 0;
                price.mana = Some(kir::ManaPrice {
                    xs: mana.x,
                    hybrid: mana.hybrid,
                    ..mana.base.into()
                });
                continue;
            }
            // CR 107.3c: "pay X life" pays exactly the X the payment defines.
            ast::Cost::PayLife(life)
                if life.multiplier.is_none() && matches!(*life.amount, ast::Amount::X(_)) =>
            {
                if price.x.is_none() {
                    return reject("payment:x_unread");
                }
                reads_x = true;
                kir::CostTerm::Life(kir::CostN::X)
            }
            ast::Cost::PayLife(life) if life.multiplier.is_none() => {
                kir::CostTerm::Life(is(fixed_positive_amount(&life.amount)?))
            }
            ast::Cost::Energy(pay) => {
                let CostTerm::<(), ()>::RemovePlayerCounters { counter, amount } =
                    crate::compose::costs::energy(pay)?
                else {
                    return reject("payment_shape");
                };
                kir::CostTerm::Player {
                    kind: counter,
                    n: is(amount),
                }
            }
            _ => {
                let cost = crate::compose::costs::chosen::lower(cost)
                    .map_err(|_| unsupported("compose.control", "payment_shape"))?;
                let Some(n) = cost.fixed_count() else {
                    return reject("payment_shape");
                };
                let (act, zone) = kir::Act::of(cost.action);
                kir::CostTerm::Things {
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
                }
            }
        };
        price.terms.push(term);
    }
    if reads_x != price.x.is_some() || price.mana.is_none() && price.terms.is_empty() {
        return reject("payment_shape");
    }
    Ok(price)
}

/// CR 118.12: "any player may", "unless an opponent pays": the players asked
/// in turn (CR 101.4). Everyone is asked, even after one of them did it.
/// Release notes: https://scryfall.com/card/eld/84/clackbridge-troll
pub(crate) fn any_player(who: &ast::PlayerRef, context: kir::Context) -> Option<PlayerExpr> {
    use ast::PlayerRef as P;
    match who {
        P::APlayer(_) => Some(PlayerExpr::EachPlayer),
        P::AnOpponent(_) => Some(PlayerExpr::opponents(context)),
        P::AnyOneOf(any) => match &*any.among {
            P::EachPlayer(_) => Some(PlayerExpr::EachPlayer),
            P::EachOpponent(_) => Some(PlayerExpr::opponents(context)),
            _ => None,
        },
        _ => None,
    }
}
