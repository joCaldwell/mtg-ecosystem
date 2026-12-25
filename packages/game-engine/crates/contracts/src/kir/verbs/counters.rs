use super::*;
use std::collections::BTreeMap;

/// CR 122.6: one counter clause, `amount` counters of `counter` on each
/// object `on` names.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CounterPart {
    pub on: SetExpr,
    pub counter: CounterKind,
    pub amount: Amount,
}

/// CR 122.6: `amount` counters of `counter` an entering object is given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EntryCounter {
    pub counter: CounterKind,
    pub amount: Amount,
    /// CR 614.12: only if the object is one of these as it enters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<Pred>,
}

#[mtg_de::via_value(crate)]
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "counter", rename_all = "snake_case", deny_unknown_fields)]
pub enum CounterKind {
    /// CR 122.1a.
    #[serde(deserialize_with = "no_operands")]
    PlusOnePlusOne,
    /// CR 122.1e: intrinsic entry, loyalty payment, damage and proliferate.
    #[serde(deserialize_with = "no_operands")]
    Loyalty,
    #[serde(deserialize_with = "no_operands")]
    MinusOneMinusOne,
    /// CR 122.1b: the permanent has this keyword.
    Keyword {
        keyword: crate::KeywordAbility,
    },
    /// CR 122.1d: untapping removes one instead.
    #[serde(deserialize_with = "no_operands")]
    Stun,
    /// CR 715.2b and 715.4.
    #[serde(deserialize_with = "no_operands")]
    Lore,
    /// CR 702.87a, 711.2: level symbols read these counters.
    #[serde(deserialize_with = "no_operands")]
    Level,
    /// CR 702.62a, 701.56a: suspend and time travel read and change them.
    #[serde(deserialize_with = "no_operands")]
    Time,
    /// CR 122.1c: a destroy by an effect removes one instead, and damage
    /// to the permanent is prevented and removes one.
    #[serde(deserialize_with = "no_operands")]
    Shield,
    /// CR 122.1h: the permanent goes to exile instead of a graveyard.
    #[serde(deserialize_with = "no_operands")]
    Finality,
    Named {
        name: String,
    },
}

/// Counter names the pinned rules give meaning on objects or players: CR
/// 107.17 ticket, 122.1b keywords, 122.1c shield, 122.1d stun, 122.1e
/// loyalty, 122.1f poison, 122.1g defense, 122.1h finality, 122.1i rad,
/// 122.1j hone, 702.62/702.63 time, 711 level,
/// 715 lore, 107.14 energy, and experience. A [`CounterKind::Named`] is a
/// counter with none of these meanings (CR 122.1).
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
const RULES_COUNTER_NAMES: &[&str] = &[
    "decayed",
    "deathtouch",
    "defense",
    "double strike",
    "energy",
    "exalted",
    "experience",
    "finality",
    "first strike",
    "flying",
    "haste",
    "hexproof",
    "hone",
    "indestructible",
    "level",
    "lifelink",
    "lore",
    "loyalty",
    "menace",
    "poison",
    "rad",
    "reach",
    "shadow",
    "shield",
    "stun",
    "ticket",
    "time",
    "trample",
    "vigilance",
];

/// CR 122.1: a lowercase counter name with no rules meaning.
pub fn plain_counter_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b == b' ' || b == b'-')
        && !name.starts_with(' ')
        && !name.ends_with(' ')
        && !RULES_COUNTER_NAMES.contains(&name)
}

/// CR 122.5: the kind printed on a transfer or chosen at resolution.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CounterSelection {
    Named(CounterKind),
    Chosen { of: Ref },
}

/// CR 701.15b, 701.37b, 702.170c: public facts of one incarnation, never abilities.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ObjectDesignation {
    /// CR 723.3a: a marker on a permanent with a prepare spell.
    Prepared,
    Monstrous,
    Goaded,
    /// CR 701.54a: held only while control lasts.
    RingBearer,
    /// CR 709.5c: an unlocked door of a Room.
    Unlocked {
        half: SplitHalf,
    },
    /// CR 702.170c, 702.185b: an exiled card gets this designation, and with
    /// it the permission it stands for.
    Exiled {
        designation: crate::ExileDesignation,
    },
}

/// CR 709.5: one half of a split card (a Room's door).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SplitHalf {
    Left,
    Right,
}

impl CounterKind {
    /// CR 122.1: the permanent counter printed as `name`, when its rules
    /// execute. Loyalty has its own readers.
    pub fn printed(name: &str) -> Option<Self> {
        let kind = match name {
            "+1/+1" => Self::PlusOnePlusOne,
            "-1/-1" => Self::MinusOneMinusOne,
            "stun" => Self::Stun,
            "lore" => Self::Lore,
            "level" => Self::Level,
            "time" => Self::Time,
            "shield" => Self::Shield,
            "finality" => Self::Finality,
            // CR 122.1b: only some keywords; a "fuse counter" is just a name.
            name => match crate::KeywordAbility::named(name).filter(|k| k.facts().counter) {
                Some(keyword) => Self::Keyword { keyword },
                None => Self::Named { name: name.into() },
            },
        };
        kind.admitted().then_some(kind)
    }
    /// CR 122.1: a kind whose complete rules the engine executes. The
    /// kernel check and every validated state admit exactly these.
    pub fn admitted(&self) -> bool {
        match self {
            Self::PlusOnePlusOne
            | Self::MinusOneMinusOne
            | Self::Stun
            | Self::Lore
            | Self::Level
            | Self::Time
            | Self::Shield
            | Self::Finality => true,
            Self::Keyword { keyword } => keyword.facts().counter,
            // CR 306.5b: intrinsic loyalty and additional loyalty on
            // entering planeswalkers (entry_counter_kind) are entry-only.
            Self::Loyalty => false,
            Self::Named { name } => plain_counter_name(name),
        }
    }
}

/// The counters a player can have (CR 107.14, 122.1, 122.1f, 122.1i, 704.5c).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PlayerCounterKind {
    Poison,
    Energy,
    Experience,
    Rad,
}

/// CR 122.1: the counters a player has, a positive number of each kind held.
pub type PlayerCounters = BTreeMap<PlayerCounterKind, Quantity>;

impl PlayerCounterKind {
    pub const ALL: [Self; 4] = [Self::Poison, Self::Energy, Self::Experience, Self::Rad];

    /// The printed name of the counter.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Poison => "poison",
            Self::Energy => "energy",
            Self::Experience => "experience",
            Self::Rad => "rad",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    pub fn counter(self) -> CounterKind {
        CounterKind::Named {
            name: self.name().into(),
        }
    }
}

impl CounterKind {
    /// CR 122.1: the kind as one a player gets.
    pub fn of_player(&self) -> Option<PlayerCounterKind> {
        match self {
            Self::Named { name } => PlayerCounterKind::named(name),
            _ => None,
        }
    }
}
