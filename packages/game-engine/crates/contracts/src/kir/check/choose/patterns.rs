//! Choice-shape queries on [`Node`] (chosen-opponent recipes and pile partitions).
use crate::TokenRecipe;
use crate::kir::{
    Amount, Change, ChoiceDomain, Destination, Domain, Node, PlayerExpr, Ref, SetExpr, TokenPart,
    TokenSpec, Verb,
};

impl Node {
    /// CR 118.12a, 608.2h: the single payer decides whether the fixed
    /// recipes are created. No recipe needs the binding after resolution.
    pub(in crate::kir) fn creates_after_controller_declines(&self) -> bool {
        matches!(self, Self::ForEach { var, over, body } if over.event_controller()
            && matches!(body.as_ref(), Self::Seq(steps) if matches!(steps.as_slice(),
                [pay, next] if matches!(pay.bought(next), Some((pay, false, made))
                    if pay.who == PlayerExpr::Is { who: Ref::BoundVar { id: *var } }
                        && made.creates_chosen_recipes()))))
    }

    /// CR 608.2d: the bound member and its action, for exactly one opponent.
    pub(super) fn chosen_opponent_action(&self) -> Option<(u32, &Node)> {
        let Node::Choose {
            var,
            domain:
                ChoiceDomain::Players {
                    players,
                    minimum,
                    maximum,
                },
            body,
            ..
        } = self
        else {
            return None;
        };
        let Node::ForEach {
            var: member,
            over:
                Domain::Players {
                    players:
                        PlayerExpr::Is {
                            who: Ref::BoundVar { id },
                        },
                    ..
                },
            body,
        } = body.as_ref()
        else {
            return None;
        };
        (var == id
            && players.is_opponents_of_you()
            && *minimum == Amount::fixed(1)
            && minimum == maximum)
            .then_some((*member, body))
    }

    /// The variables a choice of exactly one opponent binds: the chosen set, and
    /// that opponent as the action's one member.
    pub fn chosen_opponent_vars(&self) -> Option<(u32, u32)> {
        let Node::Choose { var, .. } = self else {
            return None;
        };
        self.chosen_opponent_action()
            .map(|(member, _)| (*var, member))
    }

    /// CR 608.2d, 104.2a: a choice of exactly one opponent performs its body
    /// once. A body that only creates tokens from recipes the choice doesn't
    /// change ([`Self::creates_chosen_recipes`]), or only gives that player
    /// control (CR 611.2c: the saved effect names the player), has one
    /// durable address ([`Self::performed_once_at`]).
    pub(in crate::kir) fn acts_once_for_chosen_opponent(&self) -> bool {
        self.chosen_opponent_action()
            .is_some_and(|(member, action)| action.durable_for(member))
    }

    /// [`Self::acts_once_for_chosen_opponent`]: what is done for `member`.
    pub(in crate::kir::check) fn durable_for(&self, member: u32) -> bool {
        self.creates_chosen_recipes()
            || matches!(self, Node::Do(Verb::Continuous(effect))
                if matches!(effect.changes.as_slice(),
                    [Change::Controller { player: PlayerExpr::Is { who: Ref::BoundVar { id } } }]
                        if *id == member))
    }

    /// CR 111.1, 608.2h: one token creation, or a sequence of only those,
    /// whose counts and characteristics read nothing but printed numbers and
    /// the announced X (CR 107.3). A player bound around it is read only as
    /// who creates the tokens. The fields are listed in full, so a new one
    /// that could read that player must be considered here.
    pub(in crate::kir::check) fn creates_chosen_recipes(&self) -> bool {
        let unbound = |amount: &Amount| amount.as_fixed().is_some() || amount.is_announced_x();
        let recipe = |part: &TokenPart| {
            let TokenPart { count, token } = part;
            let TokenSpec::Recipe(TokenRecipe {
                name: _,
                legendary: _,
                snow: _,
                kind: _,
                additional_types: _,
                subtypes: _,
                all_creature_types: _,
                colors: _,
                power,
                toughness,
                abilities: _,
                labels: _,
                // Its characteristics are fixed (`TokenRecipe::validate`).
                back: _,
            }) = token
            else {
                return false;
            };
            unbound(count) && [power, toughness].into_iter().flatten().all(unbound)
        };
        match self {
            Node::Do(Verb::CreateTokens {
                controller: _,
                parts,
                tapped: _,
                attacking: None,
                counters,
            }) => parts.iter().all(recipe) && counters.iter().all(|entry| unbound(&entry.amount)),
            Node::Seq(steps) => {
                !steps.is_empty()
                    && steps
                        .iter()
                        .all(|step| matches!(step, Node::Do(_)) && step.creates_chosen_recipes())
            }
            _ => false,
        }
    }

    /// The pool to be divided, including when its separator is a chosen opponent.
    pub fn pile_source(&self) -> Option<u32> {
        let action = self
            .chosen_opponent_action()
            .map_or(self, |(_, action)| action);
        action.pile_partition().map(|(pool, _)| pool)
    }

    /// CR 700.3a,c,d: the entire revealed set and the subset chosen in place.
    pub fn pile_partition(&self) -> Option<(u32, u32)> {
        let Node::Choose {
            var,
            domain:
                ChoiceDomain::Objects {
                    set:
                        SetExpr::Revealed {
                            var: pool,
                            filter,
                            except: None,
                        },
                    minimum,
                    ..
                },
            body,
            ..
        } = self
        else {
            return None;
        };
        let disposition = body
            .chosen_opponent_action()
            .map_or(&**body, |(_, action)| action);
        let pair = (*pool, *var);
        (filter.is_empty() && *minimum == Amount::fixed(0) && disposition.pile_pair() == Some(pair))
            .then_some(pair)
    }

    /// CR 700.3a: exchange which group goes to hand, always moving the
    /// complement to the graveyard second (CR 608.2c,f).
    pub fn pile_pair(&self) -> Option<(u32, u32)> {
        let Node::Choose {
            domain: ChoiceDomain::Instructions { options },
            ..
        } = self
        else {
            return None;
        };
        let [Node::Seq(first), Node::Seq(second)] = options.as_slice() else {
            return None;
        };
        let group = |node: &Node, destination| {
            let Verb::Move {
                what:
                    SetExpr::Revealed {
                        var,
                        filter,
                        except,
                    },
                to,
            } = node.verb()?
            else {
                return None;
            };
            (filter.is_empty() && *to == destination).then_some((*var, *except))
        };
        let moves = |steps: &[Node]| {
            let [hand, grave] = steps else { return None };
            Some((
                group(hand, Destination::OwnerHand)?,
                group(grave, Destination::OwnerGraveyard)?,
            ))
        };
        let (a @ (subset, None), b @ (pool, Some(except))) = moves(first)? else {
            return None;
        };
        (subset == except && moves(second)? == (b, a)).then_some((pool, subset))
    }
}
