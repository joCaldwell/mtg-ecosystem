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
mod compare;
mod defenders;
mod describe;
mod did;
mod extremum;
mod fields;
mod place;
mod players;
mod scope;
mod subjects;
mod targets;
mod things;
mod tokens;

use amounts::attribute_stat;
pub(crate) use amounts::{
    CounterHolder, count, counted_zone, fixed_positive_amount, fixed_product, held,
    lower_counter_amount, lower_number, matching, measured_attribute, object_counter_kind,
    per_count, printed_x, signed_fixed,
};
use compare::comparison;
pub(crate) use compare::{
    bound, characteristic, fixed_comparison, held_keyword, lower_counter_comparison,
};
pub(crate) use defenders::{attacked_planeswalker, attacked_player};
use describe::{Taken, aims, everywhere, one_of, terms};
pub(crate) use describe::{Thing, describe, exiled_with_this, printed_controller, with_source};
use did::did;
pub(crate) use extremum::names_extreme;
use extremum::{greatest_term, least_or_greatest};
use fields::only_field;
pub(crate) use fields::{ambiguous_nouns, cast_object, one_filter, present_fields};
pub(crate) use place::{Place, Printed, counted, excluded_object};
pub(crate) use players::{
    Who, event_player, named_player_counter, player, player_filter_fields, players, selector,
};
pub(crate) use scope::{
    ChoiceScope, ChosenObjects, EventRoles, Floor, Named, Scope, as_member, chosen_card_type,
    chosen_cards_of, chosen_color, chosen_from, chosen_number, chosen_objects, chosen_one,
    chosen_player, chosen_result, chosen_subtype, chosen_terms, counters_put_set, each_of,
    given_word, is_pile, is_set, kept_link, kept_links, kept_player_link, kept_rest, kept_word,
    names_chosen, next_link, open_choice, open_kept, open_value, picked_rest, read_die_result,
    read_vote_count, reads_chosen, the_chosen_player,
};
pub(crate) use subjects::{Subject, attached_host, lower_attack_subject};
pub(crate) use targets::{
    Occurrence, TargetRequirement, battlefield, bind_target, bind_target_group, distinct_slot,
    distinguish, share_graveyard, target_number, target_occurrence, target_together, target_zone,
    together,
};
pub(crate) use things::{
    described, group_filter, recipients, scopes, set, sources, things, your_graveyard_cards,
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
