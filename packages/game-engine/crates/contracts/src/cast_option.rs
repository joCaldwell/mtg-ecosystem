//! CR 118.8-9, 601.2b: the ways to cast a card besides its printed mana
//! cost, and the costs its cast may or must add, as one list.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::kir::{Act, Cost, CostTerm, LockedCost, Price, Terms, Things};
use crate::{CardFace, Quantity, SpellProgram, kir};
use schemars::JsonSchema;
use serde::Serialize;

/// CR 702: the keyword that prints a [`CastOption`]. Only a condition about
/// another spell ("if that spell was kicked", [`PaidOptions::Keyword`])
/// reads it as a rule; a card's own rules name [`CastOptionKey`]s.
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CastKeyword {
    /// CR 702.33a, c: kicker, and multikicker as its repeatable form.
    Kicker,
    Buyback,
    Squad,
    Replicate,
    Casualty,
    Offspring,
    Evoke,
    Dash,
    Overload,
    Mutate,
    Spectacle,
    Disturb,
    Flashback,
    JumpStart,
    Retrace,
    Escape,
    Foretell,
    Conspire,
    Prowl,
    Surge,
    Freerunning,
    Blitz,
    WebSlinging,
    Sneak,
    Mayhem,
    Gift,
    Emerge,
    Harmonize,
    Warp,
    Bestow,
    Impending,
    Awaken,
    Cleave,
    Bargain,
    Teamwork,
    CollectEvidence,
    Behold,
}

impl CastKeyword {
    /// The name the wire and target selections use, and the printed word.
    const fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Kicker => ("kicker", "Kicker"),
            Self::Buyback => ("buyback", "Buyback"),
            Self::Squad => ("squad", "Squad"),
            Self::Replicate => ("replicate", "Replicate"),
            Self::Casualty => ("casualty", "Casualty"),
            Self::Offspring => ("offspring", "Offspring"),
            Self::Evoke => ("evoke", "Evoke"),
            Self::Dash => ("dash", "Dash"),
            Self::Overload => ("overload", "Overload"),
            Self::Mutate => ("mutate", "Mutate"),
            Self::Spectacle => ("spectacle", "Spectacle"),
            Self::Disturb => ("disturb", "Disturb"),
            Self::Flashback => ("flashback", "Flashback"),
            Self::JumpStart => ("jump_start", "Jump-start"),
            Self::Retrace => ("retrace", "Retrace"),
            Self::Escape => ("escape", "Escape"),
            Self::Foretell => ("foretell", "Foretell"),
            Self::Conspire => ("conspire", "Conspire"),
            Self::Prowl => ("prowl", "Prowl"),
            Self::Surge => ("surge", "Surge"),
            Self::Freerunning => ("freerunning", "Freerunning"),
            Self::Blitz => ("blitz", "Blitz"),
            Self::WebSlinging => ("web_slinging", "Web-slinging"),
            Self::Sneak => ("sneak", "Sneak"),
            Self::Mayhem => ("mayhem", "Mayhem"),
            Self::Gift => ("gift", "Gift"),
            Self::Emerge => ("emerge", "Emerge"),
            Self::Harmonize => ("harmonize", "Harmonize"),
            Self::Warp => ("warp", "Warp"),
            Self::Bestow => ("bestow", "Bestow"),
            Self::Impending => ("impending", "Impending"),
            Self::Awaken => ("awaken", "Awaken"),
            Self::Cleave => ("cleave", "Cleave"),
            Self::Bargain => ("bargain", "Bargain"),
            Self::Teamwork => ("teamwork", "Teamwork"),
            Self::CollectEvidence => ("collect_evidence", "Collect evidence"),
            Self::Behold => ("behold", "Behold"),
        }
    }

    pub const fn wire_name(self) -> &'static str {
        self.names().0
    }

    /// CR 702.33c: multikicker is the repeatable kicker.
    pub const fn label(self, repeat: bool) -> &'static str {
        match self {
            Self::Kicker if repeat => "Multikicker",
            _ => self.names().1,
        }
    }
}

/// Which of a face's [`CastOption`]s: a stored choice, and a card's own
/// condition on it (CR 607.2i, 702.33f).
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CastOptionKey {
    /// The index in the face's finished `cast_options` list. The list holds
    /// the optional extras, the required extras, the required choices, the alternatives to announce and the options that open a zone,
    /// in that order and each group in printed order, so an index is not a printed line number.
    Printed(u8),
    /// CR 118.8, 601.2b: one of the costs of the option at `option`, which
    /// chooses between them ([`CastOption::choice`]).
    OneOf { option: u8, cost: u8 },
    /// The option the same gift gave the spell; only the trigger given with
    /// it names it ([`kir::SpellOptionGift`]).
    Given,
}

impl CastOptionKey {
    /// The option this names among a face's `own`.
    pub fn of(self, own: &[CastOption]) -> Option<&CastOption> {
        match self {
            Self::Printed(index) | Self::OneOf { option: index, .. } => own.get(usize::from(index)),
            Self::Given => None,
        }
    }

    pub fn one_of(self) -> bool {
        matches!(self, Self::OneOf { .. })
    }
}

/// The paid options a condition asks about.
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PaidOptions {
    /// CR 607.2i, 702.33d-f: any of these options of the card itself.
    Own(Vec<CastOptionKey>),
    /// CR 702.33d: any option with this keyword, of another spell.
    Keyword(CastKeyword),
}

/// Whether an option replaces the mana cost or adds to the total.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CastRole {
    /// CR 118.9: an alternative cost.
    Instead,
    /// CR 118.8: an additional cost.
    Extra {
        #[serde(default, skip_serializing_if = "crate::is_false")]
        required: bool,
        /// CR 601.2b, 702.33c: the caster may announce it more than once.
        #[serde(default, skip_serializing_if = "crate::is_false")]
        repeat: bool,
    },
}

/// A zone a card can be cast from.
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CastZone {
    Hand,
    Command,
    /// The caster's own graveyard.
    Graveyard,
    /// CR 702.143c: exile, for a card its own special action put there.
    Exile,
}

/// What the spell is when it is cast with an option.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CastForm {
    /// CR 601.2c, 612, 702.96a, 702.140a: the same spell with this program.
    Program(Box<SpellProgram>),
    /// CR 702.103b: an Aura enchantment with this program, whose one target
    /// is its enchant ability, until nothing makes the permanent one.
    Aura(Box<SpellProgram>),
    /// CR 702.146a: another face of the card.
    Face(CardFace),
}

/// Where a spell cast with an option goes.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CastDeparture {
    /// CR 702.34a, 702.133a: exiled any time it would leave the stack.
    Exile,
    /// CR 702.27a: to its owner's hand as it resolves.
    OwnerHand,
}

/// CR 603.7c, 608.3: effects on the battlefield incarnation produced by the spell.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PermanentCompletion {
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub grant_haste: bool,
    /// CR 702.190b: it enters tapped and attacking what the creature returned
    /// for the option's cost attacked.
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub attacking: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delayed: Option<kir::Node>,
}

/// CR 601.3b, 702.8a: when an option lets a spell be cast that its card's own
/// timing doesn't.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CastTiming {
    /// As though the card had flash. The option is offered only to a cast
    /// that needs it.
    Flash,
    /// CR 702.190a: during the caster's own declare blockers step, the only
    /// time the option is offered.
    DeclareBlockers,
}

/// CR 601.2f: what the objects chosen for an option take off the generic
/// mana of the spell's cost.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PaidReduction {
    /// This much for each of them.
    Each(u32),
    /// This much, however many pay ("if it's bargained").
    Once(u32),
    /// CR 702.119a: the mana value of the one chosen.
    ManaValue,
    /// CR 702.180a: the power of the one chosen.
    Power,
}

/// CR 118.8-9, 601.2b: one way to cast the card, or one extra cost of it.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CastOption {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword: Option<CastKeyword>,
    /// The words shown for this option; no rule reads them. Empty when its
    /// terms alone describe it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    pub role: CastRole,
    /// CR 601.3b: the zones this option lets the card be cast from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub opens: Vec<CastZone>,
    /// The zones the option can be chosen in; empty for every zone the card
    /// is cast from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub usable_from: Vec<CastZone>,
    /// CR 601.2b: offered only if this holds as the cast begins, read once
    /// by [`kir::Asker::ANNOUNCED`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<kir::Cond>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<CastTiming>,
    /// CR 601.2h: what it pays.
    pub price: Price,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub less: Option<PaidReduction>,
    /// CR 702.174a: paying it is choosing an opponent of the caster, whom
    /// [`kir::Ref::ChosenOpponent`] names afterwards.
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub opponent: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub becomes: Option<CastForm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<CastDeparture>,
    /// CR 702.109a: an effect of resolving the permanent spell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion: Option<PermanentCompletion>,
}

impl CastRole {
    /// CR 118.8: an additional cost the caster may announce once.
    pub const EXTRA: Self = Self::Extra {
        required: false,
        repeat: false,
    };
}

impl CastOption {
    /// An option with this role and nothing else yet.
    pub fn new(keyword: Option<CastKeyword>, role: CastRole) -> Self {
        let repeat = matches!(role, CastRole::Extra { repeat: true, .. });
        Self {
            keyword,
            label: keyword.map_or_else(String::new, |k| k.label(repeat).into()),
            role,
            opens: vec![],
            usable_from: vec![],
            when: None,
            timing: None,
            price: Cost::default().into(),
            less: None,
            opponent: false,
            becomes: None,
            then: None,
            completion: None,
        }
    }

    /// CR 601.2b: an additional cost the caster may announce.
    pub fn optional(&self) -> bool {
        matches!(
            self.role,
            CastRole::Extra {
                required: false,
                ..
            }
        )
    }

    fn always(&self) -> bool {
        matches!(self.role, CastRole::Extra { required: true, .. }) && self.opens.is_empty()
    }

    /// CR 118.8, 601.2b: "[cost] or [cost]", of which every cast of the face
    /// pays exactly one.
    pub fn choice(&self) -> bool {
        self.always() && self.price.0.len() > 1
    }

    /// Its costs one by one, each as an option of its own.
    pub fn each_cost(&self) -> impl Iterator<Item = CastOption> + '_ {
        self.price.0.iter().map(|cost| Self {
            role: CastRole::EXTRA,
            price: cost.clone().into(),
            ..self.clone()
        })
    }

    /// CR 118.8, 601.2f: it adds to the total cost when it is announced.
    pub fn announced_extra(&self) -> bool {
        self.optional() || self.choice()
    }

    /// CR 601.2f-h: the one additional cost of every cast of the card.
    pub fn required(&self) -> bool {
        self.always() && !self.choice()
    }

    /// CR 118.9, 601.2b: an alternative cost the caster may announce where
    /// the card can already be cast.
    pub fn alternative(&self) -> bool {
        self.role == CastRole::Instead && self.opens.is_empty()
    }

    /// CR 601.2b: the caster says whether they pay this option.
    pub fn announced(&self) -> bool {
        self.announced_extra() || self.alternative()
    }

    /// CR 702.33c: this option can be announced more than once.
    pub fn repeats(&self) -> bool {
        matches!(self.role, CastRole::Extra { repeat: true, .. })
    }

    /// The program the spell has when it is cast with this option.
    pub fn program(&self) -> Option<&SpellProgram> {
        match &self.becomes {
            Some(CastForm::Program(program) | CastForm::Aura(program)) => Some(program),
            _ => None,
        }
    }

    /// [`CastOption::program`], to change.
    pub fn program_mut(&mut self) -> Option<&mut SpellProgram> {
        match &mut self.becomes {
            Some(CastForm::Program(program) | CastForm::Aura(program)) => Some(program),
            _ => None,
        }
    }

    /// CR 702.103b: whether the spell cast with this option is an Aura its
    /// card isn't.
    pub fn makes_aura(&self) -> bool {
        matches!(self.becomes, Some(CastForm::Aura(_)))
    }

    pub fn cost(&self) -> &Cost {
        self.price.first()
    }

    /// CR 601.2b: the cohort one payment of this cost chooses.
    pub fn things(&self) -> Option<&Things> {
        self.cost().terms.things()
    }

    /// CR 601.2b: its objects are picked while the spell is announced, since
    /// how many or which they are sets the price.
    pub fn picks_early(&self) -> bool {
        let priced = self.less.is_some() && self.taken_once().is_none();
        !self.choice() && (self.things()).is_some_and(|cost| cost.picked_count() || priced)
    }

    /// CR 601.2f: what announcing it takes off, whatever pays for it.
    pub fn taken_once(&self) -> Option<u32> {
        match self.less {
            Some(PaidReduction::Once(amount)) => Some(amount),
            _ => None,
        }
    }

    /// The nonmana terms of an option that announces no X. An "any number"
    /// stays open until its objects are picked.
    pub fn fixed_terms(&self) -> Terms<Quantity> {
        self.cost().terms.fixed()
    }

    /// Its fixed mana and terms.
    pub fn fixed_cost(&self) -> LockedCost {
        LockedCost {
            mana: self.cost().base().cloned(),
            terms: self.fixed_terms(),
        }
    }

    /// CR 702.133a: this route discards one card of any kind.
    pub(crate) fn discards_any_card(&self) -> bool {
        matches!(self.cost().terms.as_slice(), [CostTerm::Things(cost)]
            if cost.act == Act::Discard && cost.any_kind())
    }
}
