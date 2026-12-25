//! "With the greatest [stat] among [population]" (CR 208.1, 202.3, 608.2h).
use super::*;

/// Whether a description or one of its conjuncts says "with the greatest".
pub(crate) fn names_extreme(filter: &ast::ObjectFilter) -> bool {
    least_or_greatest(filter).is_some()
}

/// The population and end of such a term.
pub(super) fn least_or_greatest(
    filter: &ast::ObjectFilter,
) -> Option<(kir::Extremum, &ast::ObjectFilter)> {
    let parts = filter.all_of.iter().flatten();
    (std::iter::once(filter).chain(parts).find_map(greatest_term))
        .map(|(_, _, end, among)| (end, among))
}

pub(super) fn greatest_term(
    filter: &ast::ObjectFilter,
) -> Option<(
    &ast::PropertyConstraint,
    kir::Stat,
    kir::Extremum,
    &ast::ObjectFilter,
)> {
    use ast::ObjectFilterImplicitComparisonAttribute as Stat;
    use ast::PropertyConstraintProperty as Property;
    let [property] = filter.properties.as_deref()? else {
        return None;
    };
    let ast::Amount::AttributeExtremum(extremum) = property.comparison.value.as_ref() else {
        return None;
    };
    let stat = match (&property.property, &extremum.attribute) {
        (Property::Power, Stat::Power) => kir::Stat::Power,
        (Property::Toughness, Stat::Toughness) => kir::Stat::Toughness,
        (Property::ManaValue, Stat::ManaValue) => kir::Stat::ManaValue,
        _ => return None,
    };
    let end = match extremum.extremum {
        ast::ConditionStrictAttributeExtremumExtremum::Maximum => kir::Extremum::Greatest,
        ast::ConditionStrictAttributeExtremumExtremum::Minimum => kir::Extremum::Least,
    };
    (property.comparison.op == ast::ComparisonOp::Eq).then_some((
        property,
        stat,
        end,
        extremum.among.as_ref(),
    ))
}
