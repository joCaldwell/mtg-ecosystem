use super::*;
use std::collections::BTreeMap;

/// CR 122.6: one counter clause, `amount` counters of `counter` on each
/// object `on` names.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CounterPart {
    pub on: SetExpr,
    /// One kind: a named one, or the one an enclosing choice named.
    pub counter: CounterPick,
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
    /// CR 122.1a: any other printed pair.
    PowerToughness {
        power: i32,
        toughness: i32,
    },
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

/// How many counters of each kind already there a placement adds.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "number", rename_all = "snake_case", deny_unknown_fields)]
pub enum OfEachKind {
    /// CR 701.34a: this many more of every kind the holder has.
    Fixed { count: Quantity },
    /// CR 701.10e: as many as the holder has of it.
    AsHeld,
    /// CR 122.8: as many as `object` has, or last had, of every kind there.
    HeldBy { object: Ref },
}

/// CR 122.1: which kinds of counter an instruction, a cost or a watch means.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CounterPick {
    Named(CounterKind),
    /// CR 608.2d: the kind an enclosing choice named.
    Chosen {
        of: Ref,
    },
    /// Whatever kinds make up the number together.
    Any,
    /// Every kind there, each on its own.
    Each,
}

/// CR 122.1: a kind a card names, or all of them together.
impl From<Option<CounterKind>> for CounterPick {
    fn from(kind: Option<CounterKind>) -> Self {
        kind.map_or(Self::Any, Self::Named)
    }
}

impl CounterPick {
    pub fn named(&self) -> Option<&CounterKind> {
        match self {
            Self::Named(kind) => Some(kind),
            _ => None,
        }
    }

    /// CR 122.1: whether one number says how many of these there are.
    pub fn counts(&self) -> bool {
        matches!(self, Self::Any) || self.named().is_some_and(CounterKind::valid)
    }

    pub fn valid(&self) -> bool {
        self.named().is_none_or(CounterKind::valid)
    }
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
    /// CR 122.1: the permanent counter printed as `name`, the inverse of
    /// [`Self::name`]; `None` for one whose rules don't execute.
    pub fn printed(name: &str) -> Option<Self> {
        if let Some((power, toughness)) = name.split_once('/') {
            let signed = |n: &str| {
                let n = n.strip_prefix('+').or(n.starts_with('-').then_some(n))?;
                n.parse().ok()
            };
            return Self::power_toughness(signed(power)?, signed(toughness)?);
        }
        let kind = match name {
            "loyalty" => Self::Loyalty,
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
        kind.valid().then_some(kind)
    }
    /// CR 122.1a: the one kind that adds this much; none adds nothing.
    pub fn power_toughness(power: i32, toughness: i32) -> Option<Self> {
        match (power, toughness) {
            (0, 0) => None,
            (1, 1) => Some(Self::PlusOnePlusOne),
            (-1, -1) => Some(Self::MinusOneMinusOne),
            _ => Some(Self::PowerToughness { power, toughness }),
        }
    }
    /// CR 122.1a, 613.4c: what each of these counters adds in layer 7c.
    pub fn adds(&self) -> Option<(i32, i32)> {
        match self {
            Self::PlusOnePlusOne => Some((1, 1)),
            Self::MinusOneMinusOne => Some((-1, -1)),
            Self::PowerToughness { power, toughness } => Some((*power, *toughness)),
            _ => None,
        }
    }
    /// The words before "counter".
    pub fn name(&self) -> String {
        // CR 107.3k, 122.1a: a zero has the sign its pair is printed with.
        if let Some((power, toughness)) = self.adds() {
            let minus = power < 0 || toughness < 0;
            let signed = |n: i32| match n {
                0 if minus => "-0".into(),
                n => format!("{n:+}"),
            };
            return format!("{}/{}", signed(power), signed(toughness));
        }
        match self {
            Self::Keyword { keyword } => keyword.name().replace('_', " "),
            Self::Named { name } => name.clone(),
            Self::Loyalty => "loyalty".into(),
            Self::Stun => "stun".into(),
            Self::Lore => "lore".into(),
            Self::Level => "level".into(),
            Self::Time => "time".into(),
            Self::Shield => "shield".into(),
            Self::Finality => "finality".into(),
            Self::PlusOnePlusOne | Self::MinusOneMinusOne | Self::PowerToughness { .. } => {
                unreachable!("named by what it adds")
            }
        }
    }
    /// Whether the operands are a kind's own: no reserved name, no keyword
    /// without a counter, and no second way to write another kind. Every
    /// program and restored state holds only these.
    pub fn valid(&self) -> bool {
        match self {
            Self::Keyword { keyword } => keyword.facts().counter,
            Self::PowerToughness { power, toughness } => {
                Self::power_toughness(*power, *toughness).as_ref() == Some(self)
            }
            Self::Named { name } => plain_counter_name(name),
            _ => true,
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
