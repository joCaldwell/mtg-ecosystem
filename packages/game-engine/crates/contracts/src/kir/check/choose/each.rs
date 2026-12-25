//! Per-player resolution choices (`ChoiceBy::Each`): yes/no opt-ins and per-player object picks.
use std::collections::BTreeSet;

use crate::Capability;
use crate::Quantity;
use crate::kir::check::{CardPool, KirError, RefKind, Walk, kind, unaudited};
use crate::kir::{
    Atom, CardTypeName, ChoiceDomain, Node, Past, PlayerExpr, Ref, SetExpr, ValueDomain, Verb,
    ZoneExpr,
};

impl Walk<'_, '_> {
    pub(super) fn choose_each_may(
        &mut self,
        var: u32,
        players: &PlayerExpr,
        body: &Node,
    ) -> Result<(), KirError> {
        // CR 608.2d: core asks only a member who can act, so each
        // step's possibility must be readable for one member.
        let steps = match body {
            Node::Seq(steps) => steps.as_slice(),
            step => std::slice::from_ref(step),
        };
        if !self.scan
            && !steps.iter().all(|step| {
                matches!(step.verb(), Some(Verb::CreateTokens { .. }))
                    || crate::kir::optional_feasible(step)
            })
        {
            return unaudited("optional action feasibility");
        }
        self.control_player(players, !players.is_group())?;
        self.bind(var, RefKind::Players)?;
        // The body is performed once (`Node::performed_once_at`).
        let result = self.nested_with(body, true, false);
        self.bound.pop();
        result
    }

    pub(super) fn choose_each_value(
        &mut self,
        var: u32,
        players: &PlayerExpr,
        value: &ValueDomain,
        body: &Node,
    ) -> Result<(), KirError> {
        self.control_player(players, false)?;
        if !value.offers() {
            return kind("a value choice offers distinct values");
        }
        if matches!(value, ValueDomain::CounterKind) {
            return unaudited("counter kind for each player");
        }
        let Some(named) = value.kind() else {
            return kind("no player names a coin or a die");
        };
        self.each_answer(var, RefKind::Value(named), body)
    }

    /// CR 608.2d: "for each player, choose friend or foe".
    pub(super) fn choose_each_word(
        &mut self,
        var: u32,
        players: &PlayerExpr,
        decider: Option<&PlayerExpr>,
        words: &[String],
        body: &Node,
    ) -> Result<(), KirError> {
        self.control_player(players, false)?;
        if let Some(decider) = decider {
            self.control_player(decider, true)?;
        }
        if !crate::kir::distinct_words(words) {
            return kind("a choice is between distinct named words");
        }
        self.each_answer(var, RefKind::Word, body)
    }

    /// The body is performed once and reads each answer by its player.
    fn each_answer(&mut self, var: u32, answer: RefKind, body: &Node) -> Result<(), KirError> {
        self.bind(var, answer)?;
        self.each_values.push(var);
        let result = self.nested_with(body, true, false);
        self.each_values.pop();
        self.bound.pop();
        result
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn choose_each_objects(
        &mut self,
        var: u32,
        member: u32,
        players: &PlayerExpr,
        decider: Option<&PlayerExpr>,
        domain: &ChoiceDomain,
        vote: bool,
        body: &Node,
    ) -> Result<(), KirError> {
        self.control_player(players, false)?;
        if let Some(decider) = decider {
            self.control_player(decider, true)?;
        }
        self.bind(member, RefKind::Player)?;
        let set = match domain {
            ChoiceDomain::Objects {
                set,
                minimum,
                maximum,
                together: None,
            } => {
                let result = self
                    .nonnegative_question_amount(minimum)
                    .and_then(|()| self.nonnegative_question_amount(maximum));
                if let Err(error) = result {
                    self.bound.pop();
                    return Err(error);
                }
                set
            }
            // CR 110.4: each listed type once, each a permanent type.
            ChoiceDomain::PerType { set, types } => {
                if types.is_empty()
                    || types.iter().collect::<BTreeSet<_>>().len() != types.len()
                    || types.iter().any(|t| !CardTypeName::PERMANENT.contains(t))
                {
                    self.bound.pop();
                    return kind("a per-type choice needs distinct permanent types");
                }
                set
            }
            _ => {
                self.bound.pop();
                return unaudited("choice for each player domain");
            }
        };
        let mut cards = None;
        let result = match set {
            // CR 701.38a: every voter picks among the same public objects.
            SetExpr::Matching {
                zone: zone @ (ZoneExpr::Battlefield | ZoneExpr::Graveyard { .. }),
                filter,
            } if vote => {
                cards = (*zone != ZoneExpr::Battlefield).then_some(false);
                (self.set(set)).and_then(|()| match self.scan {
                    true => Ok(()),
                    false => self.reads(zone, filter),
                })
            }
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } if filter.0.iter().any(|atom| {
                matches!(
                    atom,
                    Atom::ControlledBy {
                        player: PlayerExpr::Is {
                            who: Ref::BoundVar { id }
                        }
                    } if *id == member
                )
            }) =>
            {
                // CR 608.2d: each member's choice is among the
                // permanents that member controls, read as it is made.
                self.set(set).and_then(|()| {
                    if self.scan {
                        Ok(())
                    } else {
                        self.reads(&ZoneExpr::Battlefield, filter)
                    }
                })
            }
            // CR 404.1, 608.2d: or among the cards in that member's
            // graveyard, one public set for each.
            SetExpr::Matching {
                zone: ZoneExpr::Graveyards,
                filter,
            } if matches!(domain, ChoiceDomain::Objects { .. })
                && filter.0.iter().any(|atom| {
                    matches!(
                        atom,
                        Atom::OwnedBy {
                            player: PlayerExpr::Is {
                                who: Ref::BoundVar { id }
                            }
                        } if *id == member
                    )
                }) =>
            {
                cards = Some(false);
                self.set(set)
                    .and_then(|()| self.reads(&ZoneExpr::Graveyards, filter))
            }
            // CR 101.4a, 402.3: or among the cards in that member's own hand,
            // which no other player sees them pick from.
            SetExpr::Matching {
                zone:
                    ZoneExpr::Hand {
                        of:
                            PlayerExpr::Is {
                                who: Ref::BoundVar { id },
                            },
                    },
                filter,
            } if matches!(domain, ChoiceDomain::Objects { .. })
                && *id == member
                && decider.is_none() =>
            {
                cards = Some(true);
                self.set(set).and_then(|()| self.reads_cards(filter))
            }
            // CR 701.23i: or among the cards of that member's zones, which
            // only they see while each searches.
            SetExpr::Past {
                of: Past::Shown { var },
                reached: None,
                filter,
            } if decider.is_none()
                && self
                    .inspected_zone(*var)
                    .is_some_and(|zone| zone.searched && zone.viewer.as_ref() == Some(players))
                && filter.0.last()
                    == Some(&Atom::OwnedBy {
                        player: PlayerExpr::Is {
                            who: Ref::BoundVar { id: member },
                        },
                    }) =>
            {
                cards = Some(true);
                self.set(set)
            }
            _ => Err(KirError::Unaudited(
                "a choice for each player is among that player's own objects".into(),
            )),
        };
        self.bound.pop();
        result?;
        if !self.scan {
            self.out
                .capabilities
                .insert(Capability::ResolutionObjectChoiceV1);
        }
        self.bind(var, RefKind::Pool)?;
        let one = matches!(domain, ChoiceDomain::Objects { maximum, .. }
            if maximum.as_fixed() == Some(&Quantity::from(1)));
        self.pick(var, one && players.names_one(), false);
        if let Some(hand) = cards {
            self.card_pools.push(CardPool {
                exiled: false,
                var,
                hand,
                command: false,
                taker: None,
                owner: None,
                creature: false,
            });
        } else {
            self.permanent_choices.push((var, set.clone(), false));
        }
        // The body is performed once (`Node::performed_once_at`),
        // but an effect in it may read the choice.
        let outer = std::mem::replace(&mut self.random_value, true);
        let result = self.nested_with(body, true, false);
        self.random_value = outer;
        if cards.is_some() {
            self.card_pools.pop();
        } else {
            self.permanent_choices.pop();
        }
        self.bound.pop();
        result
    }
}
