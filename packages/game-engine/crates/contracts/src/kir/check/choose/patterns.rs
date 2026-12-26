//! Choice-shape queries on [`Node`] (one chosen player and pile partitions).
use crate::TokenRecipe;
use crate::kir::{
    Amount, ChoiceBy, ChoiceDomain, Node, PlayerExpr, Ref, SetExpr, TokenPart, TokenSpec, Verb,
};

impl Node {
    /// CR 118.12a, 608.2h: the single payer decides whether the fixed
    /// recipes are created. No recipe needs the binding after resolution.
    pub(in crate::kir) fn creates_after_controller_declines(&self) -> bool {
        matches!(self, Self::ForEach { var, over, body } if over.event_controller()
            && matches!(body.as_ref(), Self::Seq(steps) if matches!(steps.as_slice(),
                [pay, next] if matches!(pay.bought(next), Some((pay, false, made))
                    if pay.who == PlayerExpr::Is { who: Ref::BoundVar { id: *var } }
                        && made.creates_fixed_tokens()))))
    }

    /// CR 608.2d: the variable of a choice of exactly one player, which names
    /// that player.
    pub fn chosen_player(&self) -> Option<u32> {
        match self {
            Node::Choose {
                var,
                chooser: ChoiceBy::Decision { .. } | ChoiceBy::Random { .. },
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
                enchant: None,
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
                loyalty: _,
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
                attached: None,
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

    /// CR 700.3a: the set this choice separates into two piles, of which its
    /// body has a player choose one, also when an opponent chosen first is
    /// the one who separates or chooses.
    pub fn separated(&self) -> Option<&SetExpr> {
        let Node::Choose {
            var,
            domain: ChoiceDomain::Objects { set, .. },
            body,
            ..
        } = self.for_chosen_player()
        else {
            return None;
        };
        (body.for_chosen_player().pile_first()? == *var).then_some(set)
    }

    /// Whether this choice separates objects into two piles.
    pub fn separates(&self) -> bool {
        self.separated().is_some()
    }

    /// CR 700.3: the choice whose objects are the first pile, when this is a
    /// choice between two piles.
    pub fn pile_first(&self) -> Option<u32> {
        match self {
            Node::Choose {
                domain: ChoiceDomain::Pile { first, .. },
                ..
            } => Some(*first),
            _ => None,
        }
    }
}
