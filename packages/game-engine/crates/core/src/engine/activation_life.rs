//! CR 119.4, 601.2f, 602.2b: the life a stack ability's cost pays.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::Amount;
use mtg_contracts::{Color, LifeAmount};

/// The life a cost term pays now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ActivationLife {
    Pay(Quantity),
    /// CR 903.4f: the amount is undefined, so the cost can't be paid.
    Unpayable,
}

/// A printed life amount the payer can quote before the cost locks.
pub(super) trait LifeQuote: LifeAmount {
    fn quote(&self, txn: &RulesTxn, player: PlayerId) -> Result<ActivationLife, String>;
}

impl LifeQuote for Quantity {
    fn quote(&self, _: &RulesTxn, _: PlayerId) -> Result<ActivationLife, String> {
        Ok(ActivationLife::Pay(self.clone()))
    }
}

impl LifeQuote for Amount {
    fn quote(&self, txn: &RulesTxn, player: PlayerId) -> Result<ActivationLife, String> {
        activation_life(txn, player, self)
    }
}

/// CR 601.2f, 602.2b: the life `player` pays for an activation's admitted
/// life amount (`computed_life_cost`). Half your life uses its printed
/// rounding (CR 107.1a) and is never below 0 (CR 107.1b). Commander colors
/// count each color once across partners (CR 702.124c) and are undefined
/// without a commander (CR 903.4f).
fn activation_life(
    txn: &RulesTxn,
    player: PlayerId,
    amount: &Amount,
) -> Result<ActivationLife, String> {
    let rules = &txn.state.rules;
    match amount {
        Amount::Fixed { value } => Ok(ActivationLife::Pay(value.clone())),
        Amount::Fraction {
            of,
            divisor: 2,
            round_up,
        } if matches!(&**of, Amount::LifeOf { player } if player.is_you()) => {
            let life = &rules
                .players
                .get(usize::from(player.0))
                .ok_or("missing life payer")?
                .life;
            let half = life.divided(2, *round_up);
            Ok(ActivationLife::Pay(half.max(Quantity::zero())))
        }
        Amount::CommanderIdentityColors { player: whose } if whose.is_you() => Ok(
            crate::query::commander_colors(rules.commanders.records.values(), player).map_or(
                ActivationLife::Unpayable,
                |colors| {
                    let count = colors.iter().filter(|color| **color != Color::C).count();
                    ActivationLife::Pay(Quantity::from(count as i64))
                },
            ),
        ),
        Amount::CommanderIdentityColors { .. } => {
            Err("another player's commander identity colors as a life cost".into())
        }
        _ => Err("activation life amount not admitted".into()),
    }
}

impl RulesTxn {
    /// CR 601.2f, 602.2b: the life `entry`'s computed life cost locks with
    /// its total; none for a printed number or no life cost. The ability
    /// was offered only while payable, and nothing changes whether a
    /// player has a commander (CR 903.4f).
    #[inline]
    pub(super) fn locked_activation_life(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<Quantity>, String> {
        locked_activation_life(self, entry)
    }

    /// CR 601.2f, 602.2b: the terms `entry` pays: the life its total
    /// locked and the announced X.
    #[inline]
    pub(super) fn locked_activation_terms(
        &self,
        entry: &StackInstance,
    ) -> Result<ActivationCost, String> {
        locked_activation_terms(self, entry)
    }

    /// CR 601.2f, 602.2b: whether `player` can still meet `entry`'s source
    /// terms. Once the total locks, the locked life is checked, never the
    /// printed amount again. The outer error is a broken lock.
    #[inline]
    pub(super) fn stack_source_terms_check(
        &self,
        entry: &StackInstance,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<Result<(), String>, String> {
        stack_source_terms_check(self, entry, player, source)
    }
}

fn locked_activation_life(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<Quantity>, String> {
    let Some(amount) = txn.entry_activated(entry)?.cost.computed_life() else {
        return Ok(None);
    };
    match activation_life(txn, entry.controller, amount)? {
        ActivationLife::Pay(life) => Ok(Some(life)),
        ActivationLife::Unpayable => Err("locked an unpayable activation life cost".into()),
    }
}
fn locked_activation_terms(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<ActivationCost, String> {
    let life = entry.payment.lock.as_ref().and_then(|lock| lock.life());
    txn.stack_cost_terms(entry)
        .ok_or("missing activation terms")?
        .resolved(life, entry.declaration.x.as_ref())
}
fn stack_source_terms_check(
    txn: &RulesTxn,
    entry: &StackInstance,
    player: PlayerId,
    source: ObjectId,
) -> Result<Result<(), String>, String> {
    let Some(printed) = txn.stack_cost_terms(entry) else {
        return Ok(Ok(()));
    };
    Ok(if entry.payment.lock.is_some() {
        let locked = txn.locked_activation_terms(entry)?;
        txn.check_activation_source_terms(player, source, &locked)
    } else {
        txn.check_activation_source_terms(player, source, printed)
    })
}
