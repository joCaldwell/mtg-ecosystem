//! CR 604.1, 611.3a: the numbers and sets a static ability reads. What each
//! place can read of them is the table's (`kir::Amount::row`).
use super::*;

/// A number a static ability reads.
pub(in crate::rules) fn number(value: &ast::Amount) -> Result<Amount, Failure> {
    let vars = crate::compose::vars::VarIds::default();
    crate::operands::lower_number(&mut Printed::rule().naming(&vars), value)
}
