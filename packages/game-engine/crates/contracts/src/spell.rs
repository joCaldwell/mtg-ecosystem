use crate::kir::{Act, Cost, CostTerm, LockedCost};
use crate::{
    CastOptionKey, Color, FunctioningZone, Instruction, ManaCost, Quantity, TargetSpec, kir,
};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::BTreeMap;

/// Supported announcement timing; permissions are checked by the runtime.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpellTiming {
    Instant,
    MainPhase,
}

/// Permanent resolution is distinct from an empty instruction program.
#[mtg_de::via_value(crate)]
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
    /// CR 601.2i: tests answered once after the last cost is paid.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub as_cast: Vec<kir::Cond>,
    pub timing: SpellTiming,
    pub resolution: SpellResolution,
    pub functioning_zone: FunctioningZone,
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
            as_cast: vec![],
            division: None,
            targets: vec![],
            instructions: vec![Instruction::Kernel { node, source_block }],
        }
    }

    /// Whether it asks how often its own ability was used this turn.
    pub fn counts_its_uses(&self) -> bool {
        (self.instructions.iter())
            .any(|Instruction::Kernel { node, .. }| kir::counts_its_uses(node))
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
    #[serde(default, skip_serializing_if = "ModeChooser::is_you")]
    pub chooser: ModeChooser,
    /// "Choose one that hasn't been chosen."
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unchosen: Option<Unchosen>,
    pub selections: BTreeMap<u8, SpellProgram>,
}

/// CR 700.2a-b, 700.2e: who chooses the modes.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModeChooser {
    /// The controller of the spell or ability.
    #[default]
    You,
    /// An opponent the controller decides on.
    Opponent,
    /// "Choose one at random."
    Random,
}

impl ModeChooser {
    fn is_you(&self) -> bool {
        *self == Self::You
    }
}

/// CR 607.2d: the modes this ability of the permanent already chose are out,
/// even if the ability was countered. The permanent keeps them by `link`.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Unchosen {
    pub link: u32,
    /// "This turn": only what was chosen since the turn began counts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub this_turn: bool,
}

/// CR 601.2b, 700.2a: the inclusive range to use if the condition holds
/// while the spell's modes are announced.
#[mtg_de::via_value(crate)]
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
    All {
        cost: Cost,
    },
    EachBeyondFirst {
        cost: Cost,
    },
    /// CR 700.2h, 702.172a, 702.183a: what each printed mode costs.
    PerMode {
        costs: Vec<ManaCost>,
    },
}

impl ModeCost {
    pub fn validate(cost: &Cost) -> Result<(), String> {
        let refuse = |kind| Err(format!("cell:modal:mode_cost_term:{kind}"));
        match (&cost.mana, cost.terms.as_slice()) {
            (None, []) => refuse("empty"),
            (Some(mana), []) => {
                let base = &mana.base;
                if base.generic.is_negative()
                    || base.colored.contains(&Color::C)
                    || *mana != kir::ManaPrice::from(base.clone())
                {
                    return refuse("mana");
                }
                Ok(())
            }
            (None, [CostTerm::Things(cost)]) => {
                match cost.act {
                    Act::Tap | Act::Sacrifice => {}
                    Act::Discard => return refuse("discard"),
                    Act::Exile => return refuse("exile"),
                    Act::Return => return refuse("return_to_hand"),
                    Act::Reveal => return refuse("reveal"),
                    Act::Behold | Act::Exert | Act::Unattach | Act::Untap => {
                        return refuse("action");
                    }
                }
                if cost.together.is_some() {
                    return refuse("minimum_power");
                }
                if cost.excludes_source() {
                    return refuse("another");
                }
                if !matches!(cost.count(), Some(1..)) {
                    return refuse("count");
                }
                if !cost.valid() {
                    return refuse("filter");
                }
                Ok(())
            }
            (None, [CostTerm::Tap]) => refuse("tap_source"),
            (None, [CostTerm::The { .. }]) => refuse("object_source"),
            (None, [CostTerm::Life(_)]) => refuse("pay_life"),
            (None, [CostTerm::Player { .. }]) => refuse("remove_player_counters"),
            (None, [CostTerm::Counters { .. }]) => refuse("counters"),
            (None, [CostTerm::Loyalty { .. }]) => refuse("loyalty"),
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

    /// The mode that adds the least mana, where each one has a cost.
    pub fn cheapest_mode(&self) -> Option<u8> {
        let Some(ModeCost::PerMode { costs }) = &self.mode_cost else {
            return None;
        };
        let (index, _) = (costs.iter().enumerate()).min_by_key(|(_, cost)| cost.total())?;
        Some(1 << index)
    }

    /// CR 601.2f–h, 700.2g, 707.10: the selected modes fix the price on the
    /// original cast. A copy inherits the announcement and pays nothing.
    pub fn selected_cost(&self, mask: u8, is_copy: bool) -> Result<LockedCost, String> {
        let count = mask.count_ones();
        let (cost, copies) = match self.mode_cost.as_ref() {
            _ if is_copy => return Ok(LockedCost::default()),
            Some(ModeCost::All { cost }) if count as usize == self.labels.len() => (cost, 1),
            Some(ModeCost::EachBeyondFirst { cost }) if count > 1 => (cost, count - 1),
            Some(ModeCost::PerMode { costs }) => {
                let mut mana = ManaCost::default();
                for (index, each) in costs.iter().enumerate() {
                    if mask & (1 << index) != 0 {
                        mana.add(each);
                    }
                }
                return Ok(LockedCost {
                    mana: Some(mana),
                    ..LockedCost::default()
                });
            }
            _ => return Ok(LockedCost::default()),
        };
        let refused = || "cell:modal:mode_cost_term:count".to_string();
        let mut locked = LockedCost {
            mana: (cost.base())
                .map(|mana| mana.times(&Quantity::from(i64::from(copies))))
                .transpose()
                .map_err(|_| refused())?,
            ..LockedCost::default()
        };
        for term in cost.terms.locked(None, None)?.iter() {
            locked.terms.push(term.times(copies).ok_or_else(refused)?);
        }
        Ok(locked)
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
