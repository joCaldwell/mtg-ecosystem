//! Typed step facts for lowering.
use super::*;

/// CR 107.3: whether a typed step reads X, in a nested amount or an
/// ability parameter.
pub(crate) fn reads_x(step: &ast::Effect) -> bool {
    use ast::AbilityNode::*;
    // "Costs {X} less" prints its X as a mana symbol.
    let mut reads = matches!(step, ast::Effect::CostModification(e)
        if e.change.symbols.iter().any(|symbol| symbol == "X"));
    step.visit_operands(|_, node| {
        reads |= matches!(
            node,
            Amount(ast::Amount::X(_))
                | KeywordAmount(ast::KeywordInstanceAmount::X)
                | LoyaltyCostAmount(ast::AbilityLoyaltyCostAmount::X)
        );
    });
    reads
}
