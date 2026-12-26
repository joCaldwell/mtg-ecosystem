//! CR 118.12: what an effect asks a player to pay as it resolves.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::terms::Reader;
use super::*;
use crate::operands::Place;

/// `costs` together, or one of the alternatives they name (CR 118.12b), all
/// of it `for_each` of something. `x` is its {X} (CR 107.3).
pub(crate) fn price(
    at: &mut impl Place,
    costs: &[ast::Cost],
    for_each: Option<&ast::Amount>,
    x: Option<kir::CostX>,
) -> Result<kir::Price, Failure> {
    let mut one = |costs: &[ast::Cost], x| {
        let mut reader = Reader {
            at: &mut *at,
            x,
            announced: false,
        };
        let (mana, terms) = reader.whole(costs, for_each)?;
        let x = reader.x;
        // CR 107.3: an X that is given is one the cost asks for.
        let reads_x = mana.as_ref().is_some_and(|mana| mana.xs > 0)
            || terms.iter().any(|term| term.number() == Some(&CostN::X));
        match reads_x == x.is_some() {
            true => Ok(kir::Cost { mana, terms, x }),
            false => Err(unsupported("compose.cost", "payment:x_unread")),
        }
    };
    match costs {
        [ast::Cost::Choice(any)] if x.is_none() && for_each.is_none() => {
            let costs = (any.options.iter()).map(|costs| one(costs, None));
            Ok(kir::Price(costs.collect::<Result<_, _>>()?))
        }
        [ast::Cost::Forage(_)] if for_each.is_none() => Ok(kir::Price(forage().into())),
        costs => Ok(kir::Price(vec![one(costs, x)?])),
    }
}
