//! CR 118, 601.2f, 608.2h: what a price comes to for one payer, locked as it
//! is offered, and whether they can pay it.
use super::*;
use crate::engine::kir::Task;
use mtg_contracts::kir::{
    Act, Cost, CostN, CostTerm as PriceTerm, Pay, PlayerCounterKind, Ref, What,
};
use mtg_contracts::{CostCardZone, CostQuantity};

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

    pub(in crate::engine) fn mana(&self) -> Option<&ManaCost> {
        self.mana.as_ref()
    }

    pub(in crate::engine) fn terms(&self) -> &[CostTerm] {
        &self.terms
    }
}

/// CR 107.3f, 702.24a: `cost` of `pay` with `x` for its X (0 until it is
/// known), paid `times` over. `None`: no one can pay so much (CR 118.3).
pub(super) fn lock(
    txn: &RulesTxn,
    task: &Task,
    pay: &Pay,
    cost: &Cost,
    x: Option<&Quantity>,
    times: Option<&Quantity>,
) -> Result<Option<LockedCost>, String> {
    let zero = Quantity::zero();
    let x = x.unwrap_or(&zero);
    let times = match pay.times {
        Some(CostN::X) => Some(x),
        _ => times,
    };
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
            } if cost.action.takes_hand_cards() => {
                let held = (txn.state.rules.objects.values())
                    .filter(|object| object.zone == (Zone::Hand { owner: payer }));
                held.count() >= cost.least_count()
            }
            // CR 118.10: no thing pays for two of them.
            CostTerm::Object {
                cost: ObjectCost::Chosen(cost),
            } => {
                let mut groups = vec![];
                for rival in locked.picks() {
                    if rival == cost
                        || chosen_cost::rivals(cost, rival) && !rival.action.takes_hand_cards()
                    {
                        let eligible = txn.eligible_cost_objects(payer, source, rival, false)?;
                        groups.push((eligible, rival.least_count()));
                    }
                }
                chosen_cost::coverable(&groups)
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
