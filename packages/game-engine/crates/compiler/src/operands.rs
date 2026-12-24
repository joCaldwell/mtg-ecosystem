//! Operand lowerers: total functions from one typed AST operand (object,
//! player, filter, amount, target) to its IR operand, or an explicit rejection.
//!
//! Each lowerer reads one operand kind as its complete generated AST type
//! (`crate::ast`) and either returns its IR operand or rejects under
//! `operand:<kind>:<shape>`: the AST field or variant it does not represent.
//! No printed field is skipped and no JSON literal is compared.
//! Pinned CR 115, 601.2c, 608.2b-h, 202.3a.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

mod amounts;
mod extremum;
mod filters;
mod players;
mod printed;
mod scope;
mod stack_objects;
mod subjects;
mod target_filter;
mod targets;
mod tokens;

use amounts::source_stat;
pub(crate) use amounts::{
    CounterHolder, attribute_stat, fixed_positive_amount, fixed_product, lower_count,
    lower_count_with, lower_counter_amount, lower_devotion, lower_for_each, lower_greatest,
    lower_history_amount, lower_other_casts_mana_value, lower_x_binding, lower_zone_destination,
    measured_attribute, object_counter_kind, signed_fixed, source_counter_amount,
};
pub(crate) use extremum::{GreatestAmong, greatest_among};
pub(crate) use filters::{
    FilterSite, attacked_planeswalker, attacked_player, board_filter, lower_board_set,
    lower_counter_comparison, lower_filter, lower_filter_for, lower_fixed_property,
    lower_object_filter, measured_property, one_filter, present_fields, relations, standing_object,
    take_relations, type_alternatives,
};
use filters::{
    excluded_object, filter_property, lower_color_cardinality, lower_control,
    lower_counter_constraints, name_atoms, only_field,
};
pub(crate) use players::{
    filtered_players, lower_player_count, lower_player_ref, named_player_counter,
    player_filter_fields, selector,
};
use printed::{excludes_this, lower_stack_spell_filter};
pub(crate) use printed::{
    lower_card_filter, lower_cast_filter, lower_cost_permanent_filter, lower_declaration_filter,
    lower_event_filter, lower_linked_card_filter, lower_linked_event_filter,
    lower_permanent_filter, lower_picked_card_filter, lower_search_filter, lower_static_filter,
};
use scope::chosen_type_atom;
pub(crate) use scope::{
    Chosen, ChosenObjects, EventRoles, Floor, Scope, bind_chosen, chosen_objects,
    chosen_value_bound, counters_put_set, each_of, is_set, kept_rest, names_chosen, picked_rest,
    read_chosen_color, read_chosen_value, read_die_result, read_vote_count, reads_chosen,
};
pub(crate) use stack_objects::stack_kinds;
use stack_objects::{aimed, aims};
use subjects::shared_with_one;
pub(crate) use subjects::{
    Shape, Subject, attached_host, cast_object, compared_object, implied_comparison,
    is_other_creature, lower_attack_subject, lower_damage_subject, shared_value,
};
use target_filter::{combat_history, described, one_of, target_properties};
pub(crate) use target_filter::{lower_target_filter, zone_change_history};
pub(crate) use targets::{
    ChosenCards, TargetReads, TargetRequirement, battlefield, bind_any_target,
    bind_graveyard_target, bind_printed_target, bind_target, chosen_cards, target_number,
    target_occurrence, target_zone,
};
pub(crate) use tokens::lower_token_recipe;

/// A fixed count within `u32`.
pub(crate) fn fixed_count(amount: &ast::Amount) -> Option<u32> {
    match amount {
        ast::Amount::Fixed(n) => u32::try_from(n.value).ok(),
        _ => None,
    }
}

/// The printed strings of an optional list field.
pub(crate) fn strings(field: &Option<Vec<String>>) -> &[String] {
    field.as_deref().unwrap_or_default()
}

pub(crate) fn source_block(block: usize) -> Result<u32, Failure> {
    u32::try_from(block).map_err(|_| invalid("abilities", "structural block limit"))
}

/// The field of the first `null` at any depth: an object member whose value
/// is `null`, or a `null` element of an array, named by the array's field
/// (`enclosing` for a top-level array, or for a root that is itself `null`).
pub(crate) fn null_field(value: &serde_json::Value, enclosing: &str) -> Option<String> {
    match value {
        serde_json::Value::Null => Some(enclosing.to_owned()),
        serde_json::Value::Object(members) => members.iter().find_map(|(key, member)| {
            if member.is_null() {
                Some(key.clone())
            } else {
                null_field(member, key)
            }
        }),
        serde_json::Value::Array(items) => items.iter().find_map(|item| {
            if item.is_null() {
                Some(enclosing.to_owned())
            } else {
                null_field(item, enclosing)
            }
        }),
        _ => None,
    }
}

/// The named rejection of one operand shape.
pub(crate) fn operand(kind: &str, shape: impl AsRef<str>) -> Failure {
    unsupported("operand", format!("operand:{kind}:{}", shape.as_ref()))
}

/// The snake-case name of a generated enum variant, for a rejection code.
pub(crate) fn variant<T: std::fmt::Debug>(value: &T) -> String {
    let debug = format!("{value:?}");
    let name: String = debug.chars().take_while(|c| c.is_alphanumeric()).collect();
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// CR 205.2a: a printed card type, by its AST spelling.
pub(crate) fn card_kind(kind: &str, name: &str) -> Result<CardKind, Failure> {
    spelled(kind).ok_or_else(|| operand(name, format!("type:{kind}")))
}

/// CR 702.147a: a grant of the marker alone would omit its attack trigger.
pub(crate) fn check_keyword_grant(name: &str) -> Result<(), Failure> {
    if name == "decayed" {
        return Err(operand("granted_keyword", name));
    }
    Ok(())
}

/// The unit variant whose serde spelling is `name`.
pub(crate) fn spelled<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    T::deserialize(serde::de::value::StrDeserializer::<serde::de::value::Error>::new(name)).ok()
}

/// CR 732.1: day or night as a printed effect or event names it.
pub(crate) fn day_night(to: ast::TriggerDayNightChangesTo) -> kir::DayNight {
    match to {
        ast::TriggerDayNightChangesTo::Day => kir::DayNight::Day,
        ast::TriggerDayNightChangesTo::Night => kir::DayNight::Night,
    }
}

/// CR 500.1, 505.1: the kind of phase a printed "combat phase" or "main
/// phase" names.
pub(crate) fn phase_kind(phase: ast::ConditionCurrentPhasePhase) -> kir::PhaseKind {
    match phase {
        ast::ConditionCurrentPhasePhase::Main => kir::PhaseKind::Main,
        ast::ConditionCurrentPhasePhase::Combat => kir::PhaseKind::Combat,
    }
}

/// CR 105.1: the five colors.
pub(crate) fn color(color: &ast::Color) -> Color {
    match color {
        ast::Color::White => Color::W,
        ast::Color::Blue => Color::U,
        ast::Color::Black => Color::B,
        ast::Color::Red => Color::R,
        ast::Color::Green => Color::G,
    }
}

/// A printed list term: present lists are never empty.
pub(crate) fn listed<'a, T>(list: &'a Option<Vec<T>>, field: &str) -> Result<&'a [T], Failure> {
    match list {
        None => Ok(&[]),
        Some(items) if items.is_empty() => Err(operand("filter", format!("{field}:empty"))),
        Some(items) => Ok(items),
    }
}
