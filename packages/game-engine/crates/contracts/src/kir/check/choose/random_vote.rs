//! Random outcomes (coin flips, die rolls, random picks) and voting choices.
use std::collections::BTreeSet;

use crate::Quantity;
use crate::kir::check::{CardPool, KirError, RefKind, VOTE_WORDS, Walk, kind, unaudited};
use crate::kir::{Amount, ChoiceDomain, Node, PlayerExpr, Ref, SetExpr, ValueDomain, ZoneExpr};

impl Walk<'_, '_> {
    pub(super) fn choose_random(
        &mut self,
        var: u32,
        player: &PlayerExpr,
        domain: &ChoiceDomain,
        body: &Node,
    ) -> Result<(), KirError> {
        self.control_player(player, true)?;
        let bound = match domain {
            ChoiceDomain::Value {
                kind: ValueDomain::Coin { .. },
            } => RefKind::Number,
            ChoiceDomain::Value {
                kind: ValueDomain::Die { sides, modifier },
            } => {
                if let Some(amount) = modifier {
                    if !matches!(amount, Amount::Count {set: SetExpr::Pool {pool: Ref::BoundVar { id }}} if Some(*id) == self.counted_pool)
                    {
                        return unaudited("die modifier must count its bound set");
                    }
                    self.amount(amount)?;
                }
                if *sides < 2 {
                    return kind("a die has two or more sides");
                }
                RefKind::Number
            }
            ChoiceDomain::Objects {
                set,
                minimum,
                maximum,
            } => {
                self.set(set)?;
                self.nonnegative_control_amount(minimum)?;
                self.nonnegative_control_amount(maximum)?;
                if !self.scan {
                    self.audit_random_pick(set, minimum, maximum)?;
                }
                RefKind::Pool
            }
            _ => return unaudited("random choice domain"),
        };
        if !player.is_you() {
            return unaudited("random outcome needs its controller");
        }
        let graveyard = match domain {
            ChoiceDomain::Objects {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Graveyard { of },
                        ..
                    },
                ..
            } => Some(of),
            _ => None,
        };
        self.bind(var, bound)?;
        if let Some(owner) = graveyard {
            self.card_pools.push(CardPool {
                var,
                hand: false,
                taker: Some(player.clone()),
                owner: Some(owner.clone()),
                creature: false,
            });
        }
        // CR 705.1, 706.1: one flip or roll performs its body once.
        let result = if matches!(domain, ChoiceDomain::Value { .. }) {
            let outer = std::mem::replace(&mut self.random_value, true);
            let result = self.nested_with(body, true, false);
            self.random_value = outer;
            result
        } else {
            self.nested(body, true)
        };
        if graveyard.is_some() {
            self.card_pools.pop();
        }
        self.bound.pop();
        result
    }

    pub(super) fn choose_vote(
        &mut self,
        var: u32,
        starting: &PlayerExpr,
        words: &[String],
        body: &Node,
    ) -> Result<(), KirError> {
        self.control_player(starting, true)?;
        if !self.scan {
            if !starting.is_you() {
                return unaudited("a vote starts with its controller");
            }
            let distinct: BTreeSet<_> = words.iter().collect();
            if words.len() != VOTE_WORDS as usize
                || distinct.len() != words.len()
                || words.iter().any(String::is_empty)
            {
                return kind("a vote is between two distinct named words");
            }
        }
        self.bind(var, RefKind::Votes)?;
        let outer = std::mem::replace(&mut self.random_value, true);
        let result = self.nested_with(body, true, false);
        self.random_value = outer;
        self.bound.pop();
        result
    }

    /// CR 608.2d, 400.2: a random pick takes a fixed number of objects,
    /// as many as possible, from a public set: the battlefield or the
    /// controller's graveyard. Nothing publishes which objects a pick
    /// took, so a pick from a hidden zone is rejected rather than left
    /// unpublished.
    fn audit_random_pick(
        &self,
        set: &SetExpr,
        minimum: &Amount,
        maximum: &Amount,
    ) -> Result<(), KirError> {
        match set {
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.bound_filter(
                &ZoneExpr::Battlefield,
                &self.without_source_exclusion(filter)?,
            )?,
            SetExpr::Matching {
                zone: zone @ ZoneExpr::Graveyard { of },
                filter,
            } if of.is_you() => self.bound_filter(zone, filter)?,
            SetExpr::Matching {
                zone: ZoneExpr::Hand { .. } | ZoneExpr::Library { .. } | ZoneExpr::Exile,
                ..
            } => return unaudited("random pick from a hidden zone"),
            _ => return unaudited("random pick set"),
        }
        if minimum != maximum
            || !minimum
                .as_fixed()
                .is_some_and(|count| *count >= Quantity::from(1))
        {
            return unaudited("random pick needs a fixed count");
        }
        Ok(())
    }
}
