//! "With the greatest [stat] among [population]" (CR 208.1, 202.3, 608.2h).
use super::*;

/// A set whose members have the greatest or least power, toughness or mana value
/// among a population.
pub(crate) struct GreatestAmong<'a> {
    /// The set's other terms.
    pub(crate) rest: ast::ObjectFilter,
    pub(crate) property: &'a ast::PropertyConstraint,
    stat: kir::Stat,
    pub(crate) end: kir::Extremum,
    pub(crate) among: &'a ast::ObjectFilter,
    /// The archive's repeat of the population on the set itself.
    pub(crate) copy: Option<&'a ast::ObjectFilter>,
}

impl GreatestAmong<'_> {
    /// The population, its battlefield left unsaid.
    pub(crate) fn population(&self) -> ast::ObjectFilter {
        let mut population = self.among.clone();
        population.zone = population.zone.filter(|zone| {
            !crate::compose::condition::is_zone(zone, ast::Zone::Battlefield, false)
        });
        population
    }

    /// A repeated population limits the set too, so the set's other terms
    /// must already be the population's.
    pub(crate) fn check_population(&self) -> Result<(), Failure> {
        if self.copy.is_some() && self.population() != self.rest {
            return Err(operand("filter", "greatest:population"));
        }
        Ok(())
    }

    /// The comparison with the lowered population's greatest or least stat.
    pub(crate) fn compare(&self, var: u32, population: SetExpr) -> Result<Atom, Failure> {
        let measured = Amount::extremum_stat_of(self.end, var, population, self.stat);
        measured_property(self.property, measured)
    }
}

/// The set's one "has the greatest (or least) [stat] among [population]" term, which
/// the archive prints on the set or, after noun alternatives, on a member
/// of its conjunction. The archive may repeat the population beside it; any
/// other neighbour rejects.
pub(crate) fn greatest_among(
    printed: &ast::ObjectFilter,
) -> Result<Option<GreatestAmong<'_>>, Failure> {
    let mut rest = printed.clone();
    let (holder, (property, stat, end, among)) = if let Some(found) = greatest_term(printed) {
        rest.properties = None;
        rest.all_of = None;
        (printed, found)
    } else {
        let mut members = printed.all_of.iter().flatten().enumerate();
        let Some((index, member, found)) =
            members.find_map(|(index, member)| Some((index, member, greatest_term(member)?)))
        else {
            return Ok(None);
        };
        if !present_fields(member)
            .iter()
            .all(|field| matches!(*field, "properties" | "all_of"))
        {
            return Err(operand("filter", "greatest:term"));
        }
        if let Some(members) = rest.all_of.as_mut() {
            members.remove(index);
        }
        rest.all_of = rest.all_of.filter(|members| !members.is_empty());
        (member, found)
    };
    let copy = match holder.all_of.as_deref() {
        None => None,
        Some([copy]) if copy == among => Some(copy),
        Some(_) => return Err(operand("filter", "greatest:population")),
    };
    Ok(Some(GreatestAmong {
        rest,
        property,
        stat,
        end,
        among,
        copy,
    }))
}

fn greatest_term(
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
        ast::AmountAttributeExtremumExtremum::Maximum => kir::Extremum::Greatest,
        ast::AmountAttributeExtremumExtremum::Minimum => kir::Extremum::Least,
    };
    (property.comparison.op == ast::ComparisonOp::Eq).then_some((
        property,
        stat,
        end,
        extremum.among.as_ref(),
    ))
}
