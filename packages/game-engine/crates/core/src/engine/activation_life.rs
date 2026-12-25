//! CR 119.4, 601.2f, 602.2b: the life a stack ability's cost pays.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::Amount;
use mtg_contracts::kir::{CostNumber, Resolved};
use payment::check_terms_beside_life;

/// The life a cost term pays now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ActivationLife {
    Pay(Quantity),
    /// CR 903.4f: the amount is undefined, so the cost can't be paid.
    Unpayable,
}

/// A printed life amount the payer can quote before the cost locks.
pub(super) trait LifeQuote: CostNumber {
    fn quote(&self, txn: &RulesTxn, player: PlayerId) -> Result<ActivationLife, String>;
}

/// A cost's life, where an X still to be announced can be 0 (CR 107.3a).
pub(super) trait LifeNumber {
    fn quote(&self, txn: &RulesTxn, player: PlayerId) -> Result<ActivationLife, String>;
}

impl<A: LifeQuote> LifeNumber for CostN<A> {
    fn quote(&self, txn: &RulesTxn, player: PlayerId) -> Result<ActivationLife, String> {
        match self {
            CostN::Is(amount) => amount.quote(txn, player),
            _ => Ok(ActivationLife::Pay(Quantity::zero())),
        }
    }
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
/// life amount (`life_price`). Half your life uses its printed
/// rounding (CR 107.1a) and is never below 0 (CR 107.1b). Commander colors
/// count each color once across partners (CR 702.124c) and are undefined
/// without a commander (CR 903.4f).
fn activation_life(
    txn: &RulesTxn,
    player: PlayerId,
    amount: &Amount,
) -> Result<ActivationLife, String> {
    // CR 107.1b: never below 0. CR 903.4f: undefined without a commander.
    Ok(match Binder::you(player).number(txn, amount)? {
        Resolved::Present(life) => ActivationLife::Pay(life.max(Quantity::zero())),
        Resolved::Absent(_) => ActivationLife::Unpayable,
    })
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
    ) -> Result<Terms<Quantity>, String> {
        locked_activation_terms(self, entry)
    }

    /// CR 601.2f, 602.2b: whether `player` can still meet `entry`'s terms
    /// beside its life. The outer error is a broken lock.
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
    let Some(amount) = txn.entry_activated(entry)?.cost().terms.computed_life() else {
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
) -> Result<Terms<Quantity>, String> {
    let life = entry.payment.lock.as_ref().and_then(|lock| lock.life());
    txn.stack_cost_terms(entry)
        .ok_or("missing activation terms")?
        .locked(life, entry.declaration.x.as_ref())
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
    let grantor = match &entry.kind {
        StackKind::Activated { ability, .. } => payment::grantor_of(ability),
        _ => None,
    };
    Ok(if entry.payment.lock.is_some() {
        let locked = txn.locked_activation_terms(entry)?;
        check_terms_beside_life(txn, player, source, grantor, &locked)
    } else {
        check_terms_beside_life(txn, player, source, grantor, printed)
    })
}
/// CR 119.4, 601.2g-h, 602.2b: whether `player` could meet the terms of
/// `ability` once the mana abilities its cost gives time for have been used.
pub(super) fn check_offered_terms(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    grantor: Option<ObjectId>,
    ability: &mtg_contracts::ActivatedAbility,
) -> Result<(), String> {
    check_terms_beside_life(txn, player, source, grantor, &ability.cost().terms)?;
    if let Some(n) = ability.cost().terms.life() {
        let quote = txn.activation_quote(source, player, ability)?;
        let asks_mana = quote.is_none_or(|cost| cost != zero_mana_cost());
        let payable = match n.quote(txn, player)? {
            ActivationLife::Pay(life) => chosen_cost::life_in_reach(txn, player, &life, asks_mana)?,
            ActivationLife::Unpayable => false,
        };
        if !payable {
            return Err("the life in this cost cannot be paid".into());
        }
    }
    Ok(())
}
