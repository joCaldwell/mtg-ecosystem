use crate::{
    ChosenCostAction, ChosenObjectCost, Color, CostTerm, FunctioningZone, Instruction, ManaCost,
    ObjectCost, SpellCostTerm, TargetSpec, kir,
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

/// CR 702.27a: the optional mana cost that changes successful spell completion.
pub const BUYBACK_COST: &str = "buyback";
/// CR 702.33a/c: the one linked kicker declaration of an admitted spell.
pub const KICKER_COST: &str = "kicker";
/// CR 702.157b: only one printed squad declaration is admitted per face.
pub const SQUAD_COST: &str = "squad";
/// CR 702.56a: the cost whose every payment copies the spell as it is cast.
pub const REPLICATE_COST: &str = "replicate";
/// CR 702.153a: the sacrifice whose payment copies the spell as it is cast.
pub const CASUALTY_COST: &str = "casualty";
/// CR 702.175a: the cost whose payment makes a 1/1 token copy on entry.
pub const OFFSPRING_COST: &str = "offspring";
/// CR 702.74a: the alternative cost whose payment makes the entering
/// permanent's controller sacrifice it.
pub const EVOKE_COST: &str = "evoke";
/// CR 702.109a: the alternative cost whose payment gives the permanent
/// haste and returns it to its owner's hand at the next end step.
pub const DASH_COST: &str = "dash";
/// CR 702.96a: the alternative cost that changes "target" to "each".
pub const OVERLOAD_COST: &str = "overload";
/// CR 702.140a: the alternative cost that makes a creature spell a mutating
/// creature spell, targeting a non-Human creature with the spell's owner.
pub const MUTATE_COST: &str = "mutate";
/// CR 702.137a: the alternative cost offered after an opponent lost life.
pub const SPECTACLE_COST: &str = "spectacle";
/// CR 702.146a: the cost to cast a transforming card's back face from its owner's graveyard.
pub const DISTURB_COST: &str = "disturb";
/// CR 118.9: a spell's own alternative cost printed as rules text ("you may
/// cast this spell without paying its mana cost", "you may [cost] rather
/// than pay this spell's mana cost") rather than as a keyword.
pub const PRINTED_ALTERNATIVE_COST: &str = "printed";
/// CR 702.138b: a cast from a graveyard with an escape ability.
pub const ESCAPE_COST: &str = "escape";

/// CR 702.138a: "Escape—[mana], Exile [N] other cards from your graveyard":
/// an alternative cost of a cast from its owner's graveyard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EscapeCost {
    pub mana: ManaCost,
    #[schemars(range(min = 1))]
    pub exile_other: u32,
}

/// CR 702.33a/e: one source-bound optional cost declaration. The
/// identity names the exact archived keyword; conditions cannot link by position.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OptionalCostDeclaration {
    pub identity: String,
    pub source_block: u32,
    pub terms: Vec<CostTerm>,
    /// CR 601.2b, 702.33c: the caster may announce this cost more than once.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeatable: bool,
    /// An effect of resolving a permanent spell whose alternative cost was paid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permanent_completion: Option<PermanentCompletion>,
    /// CR 601.2b: an alternative cost is offered only if this holds as the
    /// caster announces it, read once at [`kir::CondSite::SpellAnnouncement`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<kir::Cond>,
}

impl OptionalCostDeclaration {
    pub fn mana_only(&self) -> Option<&ManaCost> {
        match self.terms.as_slice() {
            [CostTerm::Mana { cost }] => Some(cost),
            _ => None,
        }
    }

    /// CR 118.9: the mana this declaration pays, beside any other terms.
    pub fn mana_term(&self) -> Option<&ManaCost> {
        self.terms.iter().find_map(|term| match term {
            CostTerm::Mana { cost } => Some(cost),
            _ => None,
        })
    }

    /// CR 601.2b: the cohort one payment of this cost chooses.
    pub fn chosen_object(&self) -> Option<&ChosenObjectCost> {
        self.terms.iter().find_map(CostTerm::chosen_object)
    }
}

/// CR 603.7c, 608.3: effects on the battlefield incarnation produced by the spell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PermanentCompletion {
    pub grant_haste: bool,
    pub delayed: kir::Node,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpellProgram {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub optional_additional_costs: Vec<OptionalCostDeclaration>,
    /// CR 601.2f–h: required printed additional costs on every cast.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_costs: Vec<SpellCostTerm>,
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
            optional_additional_costs: vec![],
            additional_costs: vec![],
            timing: SpellTiming::Instant,
            resolution: SpellResolution::Instructions,
            functioning_zone: FunctioningZone::Stack,
            variable_target_count: None,
            division: None,
            targets: vec![],
            instructions: vec![Instruction::Kernel { node, source_block }],
        }
    }

    /// CR 601.2b, 601.2h: the printed additional cost's chosen objects.
    pub fn printed_cost_object(&self) -> Option<&ChosenObjectCost> {
        self.additional_costs
            .iter()
            .find_map(CostTerm::chosen_object)
    }

    pub fn printed_sacrifice(&self) -> Option<&ChosenObjectCost> {
        self.printed_cost_object()
            .filter(|cost| cost.action == ChosenCostAction::Sacrifice)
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
    SelectedOptionalCost { optional_cost: String },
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
