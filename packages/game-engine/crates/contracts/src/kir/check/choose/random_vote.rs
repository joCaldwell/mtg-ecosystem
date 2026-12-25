//! Random outcomes (coin flips, die rolls, random picks) and voting choices.

use crate::Quantity;
use crate::kir::check::{CardPool, KirError, RefKind, Walk, kind, unaudited};
use crate::kir::{
    Amount, ChoiceDomain, Node, Past, PlayerExpr, Ref, SetExpr, ValueDomain, ZoneExpr,
};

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
                together: None,
            } => {
                self.set(set)?;
                self.nonnegative_question_amount(minimum)?;
                self.nonnegative_question_amount(maximum)?;
                if !self.scan {
                    self.audit_random_pick(set, minimum, maximum)?;
                }
                RefKind::Pool
            }
            _ => return unaudited("random choice domain"),
        };
        if !player.is_you() {
            return unaudited("random outcome is not for you");
        }
        let cards = match domain {
            ChoiceDomain::Objects {
                set: SetExpr::Matching { zone, .. },
                ..
            } => match zone {
                ZoneExpr::Graveyard { of } => Some((of, false)),
                ZoneExpr::Hand { of } => Some((of, true)),
                _ => None,
            },
            _ => None,
        };
        self.bind(var, bound)?;
        if let ChoiceDomain::Objects { maximum, .. } = domain {
            self.pick(var, maximum.as_fixed() == Some(&Quantity::from(1)), false);
        }
        if let Some((owner, hand)) = cards {
            self.card_pools.push(CardPool {
                exiled: false,
                var,
                hand,
                command: false,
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
        if cards.is_some() {
            self.card_pools.pop();
        }
        self.bound.pop();
        result
    }

    pub(super) fn choose_vote(
        &mut self,
        var: u32,
        member: u32,
        players: &PlayerExpr,
        starting: &PlayerExpr,
        words: &[String],
        body: &Node,
    ) -> Result<(), KirError> {
        self.control_player(starting, true)?;
        self.control_player(players, false)?;
        self.bind(member, RefKind::Player)?;
        self.bound.pop();
        if !self.scan {
            if *players != PlayerExpr::EachPlayer {
                return unaudited("every player votes");
            }
            if !starting.is_you() {
                return unaudited("a vote starts with its controller");
            }
            if !crate::kir::distinct_words(words) {
                return kind("a vote is between distinct named words");
            }
        }
        self.bind(var, RefKind::Votes { words: words.len() })?;
        let outer = std::mem::replace(&mut self.random_value, true);
        let result = self.nested_with(body, true, false);
        self.random_value = outer;
        self.bound.pop();
        result
    }

    /// CR 608.2d, 400.2: a random pick takes a fixed number of objects, as
    /// many as possible, from the battlefield, the controller's graveyard or
    /// a player's whole hand. Nobody, that hand's owner included, learns
    /// which cards it took until they are shown or moved (CR 701.9b).
    fn audit_random_pick(
        &self,
        set: &SetExpr,
        minimum: &Amount,
        maximum: &Amount,
    ) -> Result<(), KirError> {
        match set {
            SetExpr::Matching {
                zone: zone @ ZoneExpr::Battlefield,
                filter,
            } => self.reads(zone, filter)?,
            SetExpr::Matching {
                zone: zone @ ZoneExpr::Graveyard { of },
                filter,
            } if of.names_one() => {
                self.names(of)?;
                self.reads(zone, filter)?;
            }
            SetExpr::Matching {
                zone: zone @ ZoneExpr::Graveyards,
                filter,
            } => self.reads(zone, filter)?,
            SetExpr::Past {
                of: Past::Step { .. } | Past::Linked { .. },
                ..
            } if self.earlier_cards(set) => {}
            // CR 701.20a: cards every player sees hide nothing.
            SetExpr::Past {
                of: Past::Shown { .. },
                ..
            } => {}
            // A description would tell that the hand holds such a card.
            SetExpr::Matching {
                zone: ZoneExpr::Hand { of },
                filter,
            } if filter.is_empty() && of.names_one() => {
                self.names(of)?;
            }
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
