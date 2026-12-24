use crate::{
    CastOptionKey, ChosenCostAction, Color, CostTerm, FunctioningZone, Instruction, ObjectCost,
    TargetSpec, kir,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Supported announcement timing; permissions are checked by the runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpellTiming {
    Instant,
    MainPhase,
}

/// Permanent resolution is distinct from an empty instruction program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum SpellResolution {
    Instructions,
    Permanent,
    /// CR 702.140c, 731.2: the spell merges with its target. A mutating
    /// spell whose target became illegal resolves as [`Self::Permanent`]
    /// (CR 702.140b, 608.3b).
    Merge,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpellProgram {
    pub timing: SpellTiming,
    pub resolution: SpellResolution,
    pub functioning_zone: FunctioningZone,
    /// CR 115.3, 601.2b–c: cardinality of the sole announced occurrence.
    /// Its one target specification applies to every distinct chosen member.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variable_target_count: Option<kir::VariableTargetCount>,
    /// CR 601.2d: the amount the sole target occurrence divides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub division: Option<kir::Division>,
    pub targets: Vec<TargetSpec>,
    pub instructions: Vec<Instruction>,
}

impl SpellProgram {
    /// CR 608.2: one printed instruction that announces nothing.
    pub fn body(node: kir::Node, source_block: u32) -> Self {
        Self {
            timing: SpellTiming::Instant,
            resolution: SpellResolution::Instructions,
            functioning_zone: FunctioningZone::Stack,
            variable_target_count: None,
            division: None,
            targets: vec![],
            instructions: vec![Instruction::Kernel { node, source_block }],
        }
    }
}

/// CR 601.2b, 602.2b, 603.3c and 700.2a–d: one announcement or placement
/// chooses distinct modes. Each admitted selection is an ordinary program in
/// printed order with only its own target occurrences. Distinct selections
/// use a bitmask. Repeating selections use one-based ordinals of sorted
/// mode lists. Spells, activated and triggered abilities share the declaration.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModalSpell {
    pub source_block: u32,
    pub min: u32,
    pub max: u32,
    pub labels: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeat: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_cost: Option<ModeCost>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conditional_count: Option<ConditionalModeCount>,
    /// CR 107.3f, 700.2: "choose up to that many": no more modes than the X
    /// its controller paid.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub up_to_x: bool,
    pub selections: BTreeMap<u8, SpellProgram>,
}

/// CR 601.2b, 700.2a: the inclusive range to use if the condition holds
/// while the spell's modes are announced.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConditionalModeCount {
    pub condition: ModalCountCondition,
    pub min: u32,
    pub max: u32,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum ModalCountCondition {
    Board(kir::Cond),
    /// CR 607.2i: the caster announced any of these options of the card.
    ChosenOption {
        chosen_options: Vec<CastOptionKey>,
    },
}

/// Cost added to the spell's total for its mode announcement (CR 601.2b,
/// 601.2f, 702.42, 702.120).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "for", rename_all = "snake_case", deny_unknown_fields)]
pub enum ModeCost {
    All { terms: Vec<CostTerm> },
    EachBeyondFirst { terms: Vec<CostTerm> },
}

impl ModeCost {
    pub fn validate_terms(terms: &[CostTerm]) -> Result<(), String> {
        let refuse = |kind| Err(format!("cell:modal:mode_cost_term:{kind}"));
        match terms {
            [] => refuse("empty"),
            [CostTerm::Mana { cost }] => {
                if cost.generic.is_negative() || cost.colored.contains(&Color::C) {
                    return refuse("mana");
                }
                Ok(())
            }
            [
                CostTerm::Object {
                    cost: ObjectCost::Chosen(cost),
                },
            ] => {
                match cost.action {
                    ChosenCostAction::Tap | ChosenCostAction::Sacrifice => {}
                    ChosenCostAction::Discard => return refuse("discard"),
                    ChosenCostAction::Exile { .. } => return refuse("exile"),
                    ChosenCostAction::ReturnToHand => return refuse("return_to_hand"),
                    ChosenCostAction::Reveal => return refuse("reveal"),
                }
                if cost.minimum_power.is_some() {
                    return refuse("minimum_power");
                }
                if cost.another {
                    return refuse("another");
                }
                if !matches!(cost.fixed_count(), Some(1..)) {
                    return refuse("count");
                }
                if !cost.valid() {
                    return refuse("filter");
                }
                Ok(())
            }
            [CostTerm::TapSource] => refuse("tap_source"),
            [CostTerm::Object { .. }] => refuse("object_source"),
            [CostTerm::PayLife { .. }] => refuse("pay_life"),
            [CostTerm::RemovePlayerCounters { .. }] => refuse("remove_player_counters"),
            [CostTerm::RemoveSourceCounters { .. }] => refuse("remove_source_counters"),
            [CostTerm::RemoveChosenCounters { .. }] => refuse("remove_chosen_counters"),
            [CostTerm::Loyalty { .. }] => refuse("loyalty"),
            _ => refuse("multiple"),
        }
    }
}

impl ModalSpell {
    pub const MAX_MODES: usize = 5;

    pub fn masks(len: usize, min: u32, max: u32) -> impl Iterator<Item = u8> {
        let limit = if len <= Self::MAX_MODES {
            1u8 << len
        } else {
            0
        };
        (0..limit).filter(move |mask| (min..=max).contains(&mask.count_ones()))
    }

    pub fn choices(len: usize, min: u32, max: u32, repeat: bool) -> BTreeMap<u8, Vec<usize>> {
        if !repeat {
            return Self::masks(len, min, max)
                .map(|mask| {
                    (
                        mask,
                        (0..len).filter(|index| mask & (1 << index) != 0).collect(),
                    )
                })
                .collect();
        }
        // The reviewed repeat declaration chooses exactly three modes.
        // Five printed modes yield at most 35 different ordered lists.
        if len > Self::MAX_MODES || (min, max) != (3, 3) {
            return BTreeMap::new();
        }
        let mut choices = BTreeMap::new();
        for first in 0..len {
            for second in first..len {
                for third in second..len {
                    choices.insert(choices.len() as u8 + 1, vec![first, second, third]);
                }
            }
        }
        choices
    }

    pub fn announced_choices(&self) -> BTreeMap<u8, Vec<usize>> {
        let count = self.labels.len();
        let mut choices = Self::choices(count, self.min, self.max, self.repeat);
        if let Some(range) = &self.conditional_count {
            choices.extend(Self::choices(count, range.min, range.max, false));
        }
        if matches!(self.mode_cost, Some(ModeCost::All { .. })) && count <= Self::MAX_MODES {
            choices.insert((1 << count) - 1, (0..count).collect());
        }
        choices
    }

    /// The caller has already checked that the key names a selection.
    pub fn allows_selection(&self, key: u8, condition_holds: bool) -> bool {
        let Some(range) = &self.conditional_count else {
            return true;
        };
        let (min, max) = if condition_holds {
            (range.min, range.max)
        } else {
            (self.min, self.max)
        };
        (min..=max).contains(&key.count_ones())
    }

    /// CR 601.2f–h, 700.2g, 707.10: the selected modes fix the terms on the
    /// original cast. A copy inherits the announcement and pays nothing.
    pub fn selected_cost_terms(&self, mask: u8, is_copy: bool) -> Result<Vec<CostTerm>, String> {
        if is_copy {
            return Ok(vec![]);
        }
        let count = mask.count_ones();
        let (terms, copies) = match self.mode_cost.as_ref() {
            Some(ModeCost::All { terms }) if count as usize == self.labels.len() => (terms, 1),
            Some(ModeCost::EachBeyondFirst { terms }) if count > 1 => (terms, count - 1),
            _ => return Ok(vec![]),
        };
        terms
            .iter()
            .map(|term| {
                term.times(copies)
                    .ok_or_else(|| "cell:modal:mode_cost_term:count".into())
            })
            .collect()
    }
}

pub(crate) fn modal_programs<'a>(
    base: &'a SpellProgram,
    modal: Option<&'a ModalSpell>,
) -> impl Iterator<Item = &'a SpellProgram> {
    std::iter::once(base)
        .filter(move |_| modal.is_none())
        .chain(modal.into_iter().flat_map(|m| m.selections.values()))
}
