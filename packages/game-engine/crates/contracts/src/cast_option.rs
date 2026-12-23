//! CR 118.8-9, 601.2b: the ways to cast a card besides its printed mana
//! cost, and the costs its cast may or must add, as one list.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::{
    CardFace, ChosenCostAction, ChosenObjectCost, ColorHybridSymbol, CostQuantity, CostTerm,
    ManaCost, SpellCostTerm, SpellProgram, kir,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// CR 702: the keyword that prints a [`CastOption`]. Only a condition about
/// another spell ("if that spell was kicked", [`PaidOptions::Keyword`])
/// reads it as a rule; a card's own rules name [`CastOptionKey`]s.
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
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CastOptionKey {
    /// The index in the face's finished `cast_options` list. The list holds
    /// the optional extras, the required extras, the branches of a required
    /// choice, the alternatives to announce and the options that open a zone,
    /// in that order and each group in printed order, so an index is not a printed line number.
    Printed(u8),
    /// The option the same gift gave the spell; only the trigger given with
    /// it names it ([`kir::SpellOptionGift`]).
    Given,
}

impl CastOptionKey {
    /// The option this names among a face's `own`.
    pub fn of(self, own: &[CastOption]) -> Option<&CastOption> {
        match self {
            Self::Printed(index) => own.get(usize::from(index)),
            Self::Given => None,
        }
    }
}

/// The paid options a condition asks about.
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
    /// CR 118.8, 601.2b: one of the costs a required "[cost] or [cost]"
    /// chooses from. Every cast of the face pays exactly one of its branches.
    Branch,
}

/// A zone a card can be cast from.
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CastDeparture {
    /// CR 702.34a, 702.133a: exiled any time it would leave the stack.
    Exile,
    /// CR 702.27a: to its owner's hand as it resolves.
    OwnerHand,
}

/// CR 603.7c, 608.3: effects on the battlefield incarnation produced by the spell.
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PaidReduction {
    /// This much for each of them.
    Each(u32),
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
    /// at [`kir::CondSite::SpellAnnouncement`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<kir::Cond>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<CastTiming>,
    /// CR 118.5: absent for an option that pays no mana, present for {0}.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana: Option<ManaCost>,
    /// CR 107.3a: the `{X}` symbols beside `mana`.
    #[serde(default, skip_serializing_if = "crate::is_zero_u8")]
    pub x: u8,
    /// CR 107.4e-f: the hybrid and Phyrexian symbols beside `mana`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid: Vec<ColorHybridSymbol>,
    /// CR 701.67a-b: untapped artifacts and creatures may tap for the
    /// generic mana of this option, and for no other generic mana.
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub tap_generic: bool,
    /// CR 601.2h: what it pays beside `mana`; never a mana term.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terms: Vec<SpellCostTerm>,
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
            mana: None,
            x: 0,
            hybrid: vec![],
            tap_generic: false,
            terms: vec![],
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

    /// [`CastRole::Branch`].
    pub fn branch(&self) -> bool {
        self.role == CastRole::Branch
    }

    /// CR 118.8, 601.2f: it adds to the total cost when it is announced.
    pub fn announced_extra(&self) -> bool {
        self.optional() || self.branch()
    }

    /// CR 601.2f-h: an additional cost of every cast of the card.
    pub fn required(&self) -> bool {
        matches!(self.role, CastRole::Extra { required: true, .. }) && self.opens.is_empty()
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

    /// The mana this option pays: {0} when it names none, to which a cost
    /// increase still adds (CR 118.7, 118.9d).
    pub fn mana_paid(&self) -> ManaCost {
        self.mana.clone().unwrap_or_else(|| ManaCost {
            generic: 0.into(),
            colored: vec![],
        })
    }

    /// The mana cost, when the option pays nothing else.
    pub fn mana_only(&self) -> Option<&ManaCost> {
        self.mana.as_ref().filter(|_| self.terms.is_empty())
    }

    /// CR 601.2b: the cohort one payment of this cost chooses.
    pub fn chosen_object(&self) -> Option<&ChosenObjectCost> {
        self.terms.iter().find_map(CostTerm::chosen_object)
    }

    /// CR 601.2b: its objects are picked while the spell is announced, since
    /// how many or which they are sets the price.
    pub fn picks_early(&self) -> bool {
        (self.chosen_object()).is_some_and(|cost| cost.picked_count() || self.less.is_some())
    }

    /// CR 601.2b: its mana has a symbol the caster chooses a value for.
    pub fn announces_mana(&self) -> bool {
        self.x > 0 || !self.hybrid.is_empty()
    }

    /// The nonmana terms of an option that announces no X. An "any number"
    /// stays open until its objects are picked.
    pub fn fixed_terms(&self) -> Vec<CostTerm> {
        self.terms
            .iter()
            .filter_map(|term| term.locked(None).ok().flatten())
            .collect()
    }

    /// Every fixed term, the mana first.
    pub fn cost_terms(&self) -> Vec<CostTerm> {
        self.mana
            .iter()
            .map(|cost| CostTerm::Mana { cost: cost.clone() })
            .chain(self.fixed_terms())
            .collect()
    }

    /// CR 702.133a: this route discards one card of any kind.
    pub(crate) fn discards_any_card(&self) -> bool {
        matches!(self.terms.as_slice(), [term] if term.chosen_object().is_some_and(|cost| {
            cost.action == ChosenCostAction::Discard && cost.filter.is_empty()
        }))
    }
}

impl SpellCostTerm {
    /// The same fixed term as a spell's own cost states it.
    pub fn from_fixed(term: &CostTerm) -> Self {
        term.map_life(|amount| CostQuantity::Fixed(amount.clone()))
    }
}
