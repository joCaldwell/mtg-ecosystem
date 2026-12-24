//! Choice-shape queries on [`Node`] (one chosen player and pile partitions).
use crate::TokenRecipe;
use crate::kir::{
    Amount, ChoiceBy, ChoiceDomain, Destination, Node, PlayerExpr, Ref, SetExpr, TokenPart,
    TokenSpec, Verb,
};

impl Node {
    /// CR 118.12a, 608.2h: the single payer decides whether the fixed
    /// recipes are created. No recipe needs the binding after resolution.
    pub(in crate::kir) fn creates_after_controller_declines(&self) -> bool {
        matches!(self, Self::ForEach { var, over, body } if over.event_controller()
            && matches!(body.as_ref(), Self::UnlessPays {
                payer: PlayerExpr::Is { who: Ref::BoundVar { id } }, node, ..
            } if id == var && node.creates_fixed_tokens()))
    }

    /// CR 608.2d: the variable of a choice of exactly one player, which names
    /// that player.
    pub fn chosen_player(&self) -> Option<u32> {
        match self {
            Node::Choose {
                var,
                chooser: ChoiceBy::Decision { .. },
                domain:
                    ChoiceDomain::Players {
                        minimum, maximum, ..
                    },
                ..
            } => (*minimum == Amount::fixed(1) && minimum == maximum).then_some(*var),
            _ => None,
        }
    }

    /// CR 111.1, 608.2h: one token creation, or a sequence of only those,
    /// whose counts and characteristics read nothing but printed numbers and
    /// the announced X (CR 107.3). A player bound around it is read only as
    /// who creates the tokens. The fields are listed in full, so a new one
    /// that could read that player must be considered here.
    fn creates_fixed_tokens(&self) -> bool {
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
                        .all(|step| matches!(step, Node::Do(_)) && step.creates_fixed_tokens())
            }
            _ => false,
        }
    }

    /// What a choice of one player is made for, or the node itself.
    fn for_chosen_player(&self) -> &Node {
        match self {
            Node::Choose { body, .. } if self.chosen_player().is_some() => body,
            _ => self,
        }
    }

    /// The pool to be divided, including when its separator is a chosen opponent.
    pub fn pile_source(&self) -> Option<u32> {
        self.for_chosen_player()
            .pile_partition()
            .map(|(pool, _)| pool)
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
        let disposition = body.for_chosen_player();
        let pair = (*pool, *var);
        (filter.is_empty() && *minimum == Amount::fixed(0) && disposition.pile_pair() == Some(pair))
            .then_some(pair)
    }

    /// CR 700.3a: exchange which group goes to hand, always moving the
    /// complement to the graveyard second (CR 608.2c,f).
    pub fn pile_pair(&self) -> Option<(u32, u32)> {
        let Node::Choose {
            domain: ChoiceDomain::Instructions { options, .. },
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
