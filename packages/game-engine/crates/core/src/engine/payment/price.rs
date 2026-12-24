//! CR 118, 601.2f, 608.2h: what a price comes to for one payer, locked as it
//! is offered, and whether they can pay it.
use super::*;
use crate::engine::kir::Task;
use mtg_contracts::kir::{
    Act, Amount, Cost, CostN, CostTerm as PriceTerm, CostX, ManaPrice, Node, PaidX, PaidXValue,
    Part, PlayerCounterKind, PlayerExpr, Price, Ref, ResolutionCost, What,
};
use mtg_contracts::{CostCardZone, CostQuantity};

/// CR 118.12: the payment a resolving instruction asks for.
#[derive(Clone, Debug)]
pub(in crate::engine) struct PayStep {
    pub who: PlayerExpr,
    pub price: Price,
    /// A player who can pay must start to.
    pub must: bool,
    /// CR 702.24a, 107.3f: how often it is paid, all or none; `X` is the
    /// payer's number.
    pub times: Option<CostN>,
    /// The name the instruction it buys has for the price's X.
    pub var: Option<u32>,
}

impl PayStep {
    pub fn of(node: &Node) -> Option<Self> {
        let (who, payment, must, x, times) = match node.unnamed() {
            Node::UnlessPays {
                payer,
                payment,
                times,
                ..
            } => (payer, payment, false, None, times.as_ref()),
            Node::IfPays {
                payer,
                payment,
                required,
                x,
                times,
                ..
            } => {
                // "Sacrifice it. If you do": nothing is asked.
                let source = matches!(
                    payment,
                    ResolutionCost::Object {
                        cost: ObjectCost::Source { .. }
                    }
                );
                (
                    payer,
                    payment,
                    *required || source,
                    x.as_ref(),
                    times.as_ref(),
                )
            }
            _ => return None,
        };
        let var = x.map(|x| x.var);
        let is_x = |amount: &Amount| matches!(amount, Amount::Var { of: Ref::BoundVar { id } } if var == Some(*id));
        let number = |amount: &Amount| match is_x(amount) {
            true => CostN::X,
            false => CostN::Is(amount.clone()),
        };
        let mut cost = Cost {
            x: x.map(|PaidX { value, .. }| match value {
                PaidXValue::Chosen { maximum } => CostX::Chosen {
                    most: maximum.clone(),
                },
                PaidXValue::Defined { amount } => CostX::Is(amount.clone()),
            }),
            ..Cost::default()
        };
        match payment {
            ResolutionCost::Mana { cost: asked } => {
                let mut mana = ManaPrice {
                    base: asked.of(Quantity::zero()),
                    hybrid: asked.hybrid_mana.clone(),
                    ..ManaPrice::default()
                };
                let generic = match &asked.generic {
                    Amount::Sum { terms } if terms.last().is_some_and(is_x) => {
                        mana.xs = 1;
                        &terms[0]
                    }
                    amount if is_x(amount) => {
                        mana.xs = 1;
                        &Amount::Fixed {
                            value: Quantity::zero(),
                        }
                    }
                    amount => amount,
                };
                match generic.as_fixed() {
                    _ if asked.contains_x && var.is_none() => {
                        mana.xs = 1;
                        cost.x = Some(CostX::Is(generic.clone()));
                    }
                    Some(value) => mana.base.generic = value.clone(),
                    None => mana.plus = Some(generic.clone()),
                }
                cost.mana = Some(mana);
            }
            ResolutionCost::PayLife { amount } => cost.terms.push(PriceTerm::Life(number(amount))),
            ResolutionCost::RemovePlayerCounters { counter, amount } => {
                cost.terms.push(PriceTerm::Player {
                    kind: *counter,
                    n: CostN::Is(Amount::Fixed {
                        value: amount.clone(),
                    }),
                });
            }
            ResolutionCost::Object { cost: object } => {
                let act = |action: ChosenCostAction| match action {
                    ChosenCostAction::Discard => (Act::Discard, CostCardZone::Hand),
                    ChosenCostAction::Exile { from } => (Act::Exile, from),
                    ChosenCostAction::Reveal => (Act::Reveal, CostCardZone::Hand),
                    ChosenCostAction::ReturnToHand => (Act::Return, CostCardZone::Battlefield),
                    ChosenCostAction::Sacrifice => (Act::Sacrifice, CostCardZone::Battlefield),
                    ChosenCostAction::Tap => (Act::Tap, CostCardZone::Battlefield),
                };
                cost.terms.push(match object {
                    ObjectCost::Source { action } => PriceTerm::Things {
                        act: act(*action).0,
                        what: What::The(Ref::Source),
                    },
                    ObjectCost::Chosen(chosen) => {
                        let (act, zone) = act(chosen.action);
                        PriceTerm::Things {
                            act,
                            what: What::Chosen {
                                n: CostN::Is(Amount::Fixed {
                                    value: Quantity::from(i64::from(chosen.fixed_count()?)),
                                }),
                                random: chosen.random,
                                any_of: vec![Part {
                                    filter: chosen.filter.clone(),
                                    zone,
                                    another: chosen.another,
                                }],
                            },
                        }
                    }
                });
            }
            _ => return None,
        }
        Some(Self {
            who: who.clone(),
            price: Price(vec![cost]),
            must,
            times: times.map(number),
            var,
        })
    }

    pub fn cost(&self) -> Result<&Cost, String> {
        match self.price.0.as_slice() {
            [cost] => Ok(cost),
            _ => Err("a price of several costs".into()),
        }
    }

    pub fn chooses_x(&self) -> bool {
        self.cost()
            .is_ok_and(|cost| matches!(cost.x, Some(CostX::Chosen { .. })))
    }
}

/// CR 601.2f, 608.2h: a cost with its amounts read, as today's terms.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockedCost {
    /// Without the hybrid symbols still to be announced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) mana: Option<ManaCost>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) terms: Vec<CostTerm>,
}

impl LockedCost {
    /// CR 118.3: which objects each action takes that the payer chooses.
    pub(in crate::engine) fn picks(
        &self,
    ) -> impl Iterator<Item = &mtg_contracts::ChosenObjectCost> {
        self.terms.iter().filter_map(CostTerm::chosen_object)
    }

    pub(in crate::engine) fn asks_mana(&self) -> bool {
        self.mana.is_some()
    }

    pub(in crate::engine) fn terms(&self) -> &[CostTerm] {
        &self.terms
    }
}

/// CR 107.3f, 702.24a: the price of `step` with `x` for its X (0 until it is
/// known), paid `times` over. `None`: no one can pay so much (CR 118.3).
pub(super) fn lock(
    txn: &RulesTxn,
    task: &Task,
    step: &PayStep,
    x: Option<&Quantity>,
    times: Option<&Quantity>,
) -> Result<Option<LockedCost>, String> {
    let zero = Quantity::zero();
    let x = x.unwrap_or(&zero);
    let times = match step.times {
        Some(CostN::X) => Some(x),
        _ => times,
    };
    let cost = step.cost()?;
    let mut locked = LockedCost::default();
    if let Some(price) = &cost.mana {
        let symbols = price.base.colored.len() + price.hybrid.len();
        let most = ManaCost::MAX_REPEATED_COLORED.checked_div(symbols);
        if let (Some(times), Some(most)) = (times, most)
            && times.to_usize().is_none_or(|n| n > most)
        {
            return Ok(None);
        }
        let mut mana = price.base.clone();
        (0..price.xs).for_each(|_| mana.generic.add(x));
        if let Some(plus) = &price.plus {
            mana.generic.add(&txn.control_amount(task, plus)?);
        }
        locked.mana = Some(match times {
            Some(times) => mana.times(times)?,
            None => mana,
        });
    }
    let number = |n: &CostN| -> Result<Quantity, String> {
        let mut value = match n {
            CostN::X => x.clone(),
            CostN::Is(amount) => txn.control_amount(task, amount)?,
        };
        if let Some(times) = times {
            value.multiply(times);
        }
        Ok(value)
    };
    for term in &cost.terms {
        locked.terms.push(match term {
            PriceTerm::Life(n) => CostTerm::PayLife { amount: number(n)? },
            PriceTerm::Player { kind, n } => CostTerm::RemovePlayerCounters {
                counter: *kind,
                amount: number(n)?,
            },
            PriceTerm::Things {
                act,
                what: What::The(Ref::Source),
            } => CostTerm::Object {
                cost: ObjectCost::Source {
                    action: action(*act, CostCardZone::Battlefield),
                },
            },
            PriceTerm::Things {
                act,
                what: What::Chosen { n, random, any_of },
            } if let [part] = any_of.as_slice() => CostTerm::Object {
                cost: ObjectCost::Chosen(ChosenObjectCost {
                    action: action(*act, part.zone),
                    filter: part.filter.clone(),
                    count: CostQuantity::Fixed(number(n)?),
                    random: *random,
                    minimum_power: None,
                    another: part.another,
                }),
            },
            PriceTerm::Things { .. } => return Err("unsupported things in a price".into()),
        });
    }
    Ok(Some(locked))
}

fn action(act: Act, from: CostCardZone) -> ChosenCostAction {
    match act {
        Act::Discard => ChosenCostAction::Discard,
        Act::Exile => ChosenCostAction::Exile { from },
        Act::Return => ChosenCostAction::ReturnToHand,
        Act::Reveal => ChosenCostAction::Reveal,
        Act::Sacrifice => ChosenCostAction::Sacrifice,
        Act::Tap => ChosenCostAction::Tap,
    }
}

/// CR 118.3, 118.12: whether `payer` may be asked for `cost`. Mana says "no"
/// only when nothing could make it. A cost paid from a hand that holds a card
/// is always asked, since only its payer knows whether one fits (CR 402.3).
pub(super) fn can_pay(
    txn: &RulesTxn,
    payer: PlayerId,
    cost: &Cost,
    locked: &LockedCost,
) -> Result<bool, String> {
    if let (Some(price), Some(mana)) = (&cost.mana, &locked.mana)
        && !(price.base.colored.is_empty() && price.base.parts.is_empty())
        && !txn.can_pay_for(payer, mana, mana_use(txn, payer, mana, price.xs > 0)?)?
        && !(txn.state.rules.objects.values())
            .any(|object| txn.validate_mana_activation(payer, object.id).is_ok())
    {
        return Ok(false);
    }
    let source = txn.entry(txn.kernel_root()?.stack_id)?.source;
    for term in &locked.terms {
        let payable = match term {
            CostTerm::PayLife { amount } => txn.can_pay_life(payer, amount)?,
            CostTerm::RemovePlayerCounters {
                counter: PlayerCounterKind::Energy,
                amount,
            } => txn.can_pay_counters(payer, PlayerCounterKind::Energy, amount),
            CostTerm::Object {
                cost: ObjectCost::Source { action },
            } => source.is_some_and(|source| match *action {
                ChosenCostAction::Sacrifice => txn.sacrificeable(payer, source),
                ChosenCostAction::EXILE_FROM_BATTLEFIELD => txn.is_battlefield_object(source),
                _ => false,
            }),
            CostTerm::Object {
                cost: ObjectCost::Chosen(cost),
            } if cost.action.takes_hand_cards() => (txn.state.rules.objects.values())
                .any(|object| object.zone == (Zone::Hand { owner: payer })),
            CostTerm::Object {
                cost: ObjectCost::Chosen(cost),
            } => {
                let able = txn.eligible_cost_objects(payer, source, cost, false)?.len();
                u32::try_from(able).unwrap_or(u32::MAX) >= cost.locked_count()?
            }
            _ => return Err("unsupported term in a resolution price".into()),
        };
        if !payable {
            return Ok(false);
        }
    }
    Ok(true)
}

/// CR 106.6, 107.3: mana spent on something other than a spell or ability;
/// `x` when the printed cost has an {X}.
pub(super) fn mana_use(
    txn: &RulesTxn,
    payer: PlayerId,
    mana: &ManaCost,
    x: bool,
) -> Result<payments::ManaUse, String> {
    payments::ManaUse::other(txn, payer, payments::CostMarks::of(mana).with_x(x))
}
