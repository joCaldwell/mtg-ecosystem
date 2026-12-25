//! Typed step facts and exact operand shapes for lowering.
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

/// CR 400.3: a move with only the operands the shared routes read.
pub(crate) fn plain_move(step: &ast::Effect) -> Option<PlainMove<'_>> {
    let ast::Effect::MoveZone(movement) = step else {
        return None;
    };
    let ast::EffectMoveZone {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        what,
        to,
        from: None,
        tapped,
        controller,
        order,
        who,
        entry: None,
    } = movement.as_ref()
    else {
        return None;
    };
    Some(PlainMove {
        what,
        to,
        order: *order,
        tapped: *tapped,
        controller: *controller,
        who: who.as_deref(),
    })
}

/// The operands of a [`plain_move`].
pub(crate) struct PlainMove<'a> {
    pub(crate) what: &'a ast::ObjectRef,
    pub(crate) to: &'a ast::ZoneRef,
    pub(crate) order: Option<ast::EffectMoveZoneOrder>,
    pub(crate) tapped: Option<bool>,
    pub(crate) controller: Option<ast::EffectMoveZoneController>,
    pub(crate) who: Option<&'a ast::PlayerRef>,
}
