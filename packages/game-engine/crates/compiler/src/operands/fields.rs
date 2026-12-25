//! Which fields a description has, whatever they say.
use super::*;
use crate::references::{Copied, copied};

/// "a [filter]": exactly one object, with no quantity qualifier.
pub(crate) fn one_filter(what: &ast::ObjectRef) -> Option<&ast::ObjectFilter> {
    let ast::ObjectRef::Filter(what) = what else {
        return None;
    };
    match what.as_ref() {
        ast::ObjectRefFilter {
            filter,
            count,
            up_to: None,
            group_constraints: None,
            random: None,
        } if matches!(count.as_ref(), ast::Amount::Fixed(n) if n.value == 1) => Some(filter),
        _ => None,
    }
}

/// The sole printed term of a filter, if it has exactly one.
pub(super) fn only_field(filter: &ast::ObjectFilter) -> Option<&'static str> {
    match present_fields(filter).as_slice() {
        [field] => Some(field),
        _ => None,
    }
}

/// Every printed term of a filter, by field name. Exhaustive over
/// `ast::ObjectFilter`: a field the parser adds fails to compile here until
/// it is named.
pub(crate) fn present_fields(filter: &ast::ObjectFilter) -> Vec<&'static str> {
    let ast::ObjectFilter {
        characteristic_relations,
        all_of,
        damage_history,
        zone_change_history,
        any_of,
        none_of,
        types,
        non_types,
        cls,
        ability_kind,
        mana_ability,
        tap_in_cost,
        loyalty_ability,
        tap_symbol_in_cost,
        ability_keyword,
        ability_source,
        attached_to,
        has_attached,
        blocking,
        blocked_by,
        attacking,
        permanent,
        commander,
        non_commander,
        ring_bearer,
        sticker,
        subtypes,
        non_subtypes,
        supertypes,
        non_supertypes,
        colors,
        non_colors,
        colorless,
        multicolored,
        monocolored,
        non_token,
        status,
        non_status,
        combat_history,
        other,
        other_than,
        kicked,
        mana_cost_contains,
        adventure,
        control,
        controlled_by,
        controller_matches,
        cast,
        cast_for_keyword_cost,
        not_cast_this_way,
        name,
        not_name,
        chosen_type,
        not_chosen_type,
        chosen_color,
        value_of_choice,
        chosen_name,
        own,
        parity,
        owned_by,
        zone,
        outside_game,
        drafted_not_in_deck,
        outside_zone,
        properties,
        implicit_comparison,
        implicit_same_controller,
        targets,
        targets_only,
        single_target,
        or_player,
        or_opponent,
        with_ability,
        without_ability,
        has_abilities,
        counter_constraints,
        relation,
        from_among,
    } = filter;
    let fields: [(&'static str, bool); 78] = [
        (
            "characteristic_relations",
            characteristic_relations.is_some(),
        ),
        ("all_of", all_of.is_some()),
        ("damage_history", damage_history.is_some()),
        ("zone_change_history", zone_change_history.is_some()),
        ("any_of", any_of.is_some()),
        ("none_of", none_of.is_some()),
        ("types", types.is_some()),
        ("non_types", non_types.is_some()),
        ("cls", cls.is_some()),
        ("ability_kind", ability_kind.is_some()),
        ("mana_ability", mana_ability.is_some()),
        ("tap_in_cost", tap_in_cost.is_some()),
        ("loyalty_ability", loyalty_ability.is_some()),
        ("tap_symbol_in_cost", tap_symbol_in_cost.is_some()),
        ("ability_keyword", ability_keyword.is_some()),
        ("ability_source", ability_source.is_some()),
        ("attached_to", attached_to.is_some()),
        ("has_attached", has_attached.is_some()),
        ("blocking", blocking.is_some()),
        ("blocked_by", blocked_by.is_some()),
        ("attacking", attacking.is_some()),
        ("permanent", permanent.is_some()),
        ("commander", commander.is_some()),
        ("non_commander", non_commander.is_some()),
        ("ring_bearer", ring_bearer.is_some()),
        ("sticker", sticker.is_some()),
        ("subtypes", subtypes.is_some()),
        ("non_subtypes", non_subtypes.is_some()),
        ("supertypes", supertypes.is_some()),
        ("non_supertypes", non_supertypes.is_some()),
        ("colors", colors.is_some()),
        ("non_colors", non_colors.is_some()),
        ("colorless", colorless.is_some()),
        ("multicolored", multicolored.is_some()),
        ("monocolored", monocolored.is_some()),
        ("non_token", non_token.is_some()),
        ("status", status.is_some()),
        ("non_status", non_status.is_some()),
        ("combat_history", combat_history.is_some()),
        ("other", other.is_some()),
        ("other_than", other_than.is_some()),
        ("kicked", kicked.is_some()),
        ("mana_cost_contains", mana_cost_contains.is_some()),
        ("adventure", adventure.is_some()),
        ("control", control.is_some()),
        ("controlled_by", controlled_by.is_some()),
        ("controller_matches", controller_matches.is_some()),
        ("cast", cast.is_some()),
        ("cast_for_keyword_cost", cast_for_keyword_cost.is_some()),
        ("not_cast_this_way", not_cast_this_way.is_some()),
        ("name", name.is_some()),
        ("not_name", not_name.is_some()),
        ("chosen_type", chosen_type.is_some()),
        ("not_chosen_type", not_chosen_type.is_some()),
        ("chosen_color", chosen_color.is_some()),
        ("value_of_choice", value_of_choice.is_some()),
        ("chosen_name", chosen_name.is_some()),
        ("own", own.is_some()),
        ("parity", parity.is_some()),
        ("owned_by", owned_by.is_some()),
        ("zone", zone.is_some()),
        ("outside_game", outside_game.is_some()),
        ("drafted_not_in_deck", drafted_not_in_deck.is_some()),
        ("outside_zone", outside_zone.is_some()),
        ("properties", properties.is_some()),
        ("implicit_comparison", implicit_comparison.is_some()),
        (
            "implicit_same_controller",
            implicit_same_controller.is_some(),
        ),
        ("targets", targets.is_some()),
        ("targets_only", targets_only.is_some()),
        ("single_target", single_target.is_some()),
        ("or_player", or_player.is_some()),
        ("or_opponent", or_opponent.is_some()),
        ("with_ability", with_ability.is_some()),
        ("without_ability", without_ability.is_some()),
        ("has_abilities", has_abilities.is_some()),
        ("counter_constraints", counter_constraints.is_some()),
        ("relation", relation.is_some()),
        ("from_among", from_among.is_some()),
    ];
    fields
        .into_iter()
        .filter_map(|(field, present)| present.then_some(field))
        .collect()
}

/// A cast or sacrifice trigger's object filter, whose generated type
/// repeats `ast::ObjectFilter` field for field (CR 601.2i, 701.21a). Both
/// struct patterns are exhaustive, so a field either schema gains fails to
/// compile here until it is moved.
pub(crate) fn cast_object(what: &ast::TriggerCastWhatObjectFilter) -> Copied<ast::ObjectFilter> {
    macro_rules! twin {
        ($($field:ident),* $(,)?) => {{
            let ast::TriggerCastWhatObjectFilter { $($field),* } = what.clone();
            ast::ObjectFilter { $($field),* }
        }};
    }
    let copy = twin!(
        characteristic_relations,
        all_of,
        damage_history,
        zone_change_history,
        any_of,
        none_of,
        types,
        non_types,
        cls,
        ability_kind,
        mana_ability,
        tap_in_cost,
        loyalty_ability,
        tap_symbol_in_cost,
        ability_keyword,
        ability_source,
        attached_to,
        has_attached,
        blocking,
        blocked_by,
        attacking,
        permanent,
        commander,
        non_commander,
        ring_bearer,
        sticker,
        subtypes,
        non_subtypes,
        supertypes,
        non_supertypes,
        colors,
        non_colors,
        colorless,
        multicolored,
        monocolored,
        non_token,
        status,
        non_status,
        combat_history,
        other,
        other_than,
        kicked,
        mana_cost_contains,
        adventure,
        control,
        controlled_by,
        controller_matches,
        cast,
        cast_for_keyword_cost,
        not_cast_this_way,
        name,
        not_name,
        chosen_type,
        not_chosen_type,
        chosen_color,
        value_of_choice,
        chosen_name,
        own,
        parity,
        owned_by,
        zone,
        outside_game,
        drafted_not_in_deck,
        outside_zone,
        properties,
        implicit_comparison,
        implicit_same_controller,
        targets,
        targets_only,
        single_target,
        or_player,
        or_opponent,
        with_ability,
        without_ability,
        has_abilities,
        counter_constraints,
        relation,
        from_among,
    );
    copied(what, copy)
}

/// "Walls and/or creatures with flying": a postmodifier after noun
/// alternatives may be about the last noun only, so the words are ambiguous.
pub(crate) fn ambiguous_nouns(filter: &ast::ObjectFilter) -> bool {
    let nouns = |of: &ast::ObjectFilter| {
        (of.any_of.iter().flatten()).any(|arm| {
            (present_fields(arm).iter()).all(|field| matches!(*field, "types" | "subtypes"))
        })
    };
    let postmodified = filter.with_ability.is_some()
        || filter.without_ability.is_some()
        || filter.properties.is_some();
    postmodified && (nouns(filter) || filter.all_of.iter().flatten().any(nouns))
        || (filter.all_of.iter().chain(&filter.any_of).flatten()).any(ambiguous_nouns)
}
