use super::*;

#[mtg_de::via_value]
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DecisionSourceKind {
    Spell,
    Activated,
    Triggered,
    ManaAbility,
    Effect,
}

#[mtg_de::via_value]
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct DecisionSource {
    pub kind: DecisionSourceKind,
    pub oracle_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<ObjectHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ability: Option<u32>,
    pub text: String,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionInstruction {
    pub source_block: u32,
    pub text: String,
}

/// The exact object publicly bound to a granted trigger.
#[mtg_de::via_value]
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct TriggerSourceRef {
    pub object: ObjectHandle,
    /// Present exactly when the former handle has no row in this view.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[schemars(schema_with = "true_only_schema")]
    pub gone: bool,
}

/// CR 608.2h: an object that has left its zone, as every seat last knew it.
#[mtg_de::via_value]
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct DepartedObject {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oracle_id: Option<String>,
    /// Present with `toughness` for a creature last on the battlefield.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<Quantity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toughness: Option<Quantity>,
}

/// An event operand read by a trigger, as permitted for the chooser.
#[mtg_de::via_value]
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[serde(bound(deserialize = "H: Deserialize<'de>, O: Deserialize<'de>"))]
#[schemars(rename = "TriggerEventRead")]
pub enum TriggerEventRead<H = StackHandle, O = ObjectHandle> {
    Object {
        role: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        saw: Option<String>,
        object: O,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[schemars(schema_with = "true_only_schema")]
        gone: bool,
        /// Only once the object has left, never for one merely out of view.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        was: Option<DepartedObject>,
    },
    Player {
        role: String,
        label: String,
        player: PlayerId,
    },
    Amount {
        amount: Quantity,
    },
    Stack {
        stack: H,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[schemars(schema_with = "true_only_schema")]
        gone: bool,
    },
}

impl<H, O> TriggerEventRead<H, O> {
    pub fn map_handles<T, P: for<'a> From<&'a O>>(
        self,
        convert: impl FnOnce(H) -> T,
    ) -> TriggerEventRead<T, P> {
        match self {
            Self::Object {
                role,
                label,
                saw,
                object,
                gone,
                was,
            } => TriggerEventRead::Object {
                role,
                label,
                saw,
                object: P::from(&object),
                gone,
                was,
            },
            Self::Player {
                role,
                label,
                player,
            } => TriggerEventRead::Player {
                role,
                label,
                player,
            },
            Self::Amount { amount } => TriggerEventRead::Amount { amount },
            Self::Stack { stack, gone } => TriggerEventRead::Stack {
                stack: convert(stack),
                gone,
            },
        }
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChoiceGroup {
    /// Candidate index of the first copy, never a substitute for a member's answer.
    pub first: u32,
    pub count: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CandidateLabel {
    /// Printed card as last known, or its revealed front face if it left the battlefield face down (CR 701.50b, 708.9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub departed_oracle_id: Option<String>,
    /// Creator of a departed token, as shown on the live token. Prefer departed_oracle_id for copies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub departed_creator_oracle_id: Option<String>,
    /// None for no card list or if the decider cannot identify every card.
    /// An empty pile is Some([]) (CR 700.3d).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objects: Option<Vec<ObjectHandle>>,
    /// Nonmana terms of the graveyard route or permission, excluding the
    /// spell's own additional costs (CR 601.2f, 118.8).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terms: Vec<String>,
    /// Card supplying the static cast permission, including a card's own permission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_oracle_id: Option<String>,
    /// The exact offered effect and damage occurrence, in the deciding seat's space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit: Option<Box<VisibleDamageEffectCandidate>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verb: Option<String>,
    /// CR 118.12, 608.2d: accepting this optional offer pays a cost or
    /// gives something up. The player must decide each time.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub priced: bool,
    /// The mana this option costs now. A cast from hand or the command zone
    /// carries it only when it differs from the face's printed cost (CR 601.2f,
    /// 903.8), or is face down. Where the price waits on one target, each
    /// target carries the whole total it makes. Not sent while `price_open`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana: Option<ManaCost>,
    /// CR 601.2b-c, 601.2f: this cast's cost isn't the printed one, or has no
    /// printed one, and is known only once hybrid symbols, targets or X are
    /// announced.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub price_open: bool,
    /// CR 107.3a: how many {X} that cost has besides `mana`.
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub x: u8,
    /// CR 601.2f: how much generic mana picking this object takes off the
    /// spell's cost, or how much reductions still take off the {X} of `x`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub less: Option<Quantity>,
    /// On a mana source or mana ability: it adds no mana now, any that a
    /// trigger would add aside.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub adds_nothing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ordinal: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<ChoiceGroup>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<DecisionSource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub event_reads: Vec<TriggerEventRead>,
    /// A created trigger's `about`, as its stack row will show it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub about: Vec<ObjectHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "TriggerSourceRef")]
    pub trigger_source: Option<TriggerSourceRef>,
}

/// Orientation of the submitted order, including complete cost permutations.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrderDirection {
    TopFirst,
    BottomGroupTopFirst,
    ResolvesLastFirst,
    PaidFirst,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OriginalTarget {
    /// Absent for another player. Use that seat's displayed name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// A keep choice only when this index is offered in this slot (CR 115.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<ObjectHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<PlayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<StackHandle>,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SlotLabel {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<OriginalTarget>,
    /// CR 700.2, 707.10: the printed line of the chosen mode `original` is a
    /// target of; absent when nothing modal is being retargeted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// CR 508.1d: the attack requirements on this slot's creature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirement: Option<String>,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeclarationProduction {
    pub activate: String,
    pub finish: String,
    /// Finish abandons this declaration instead of advancing to spending.
    pub exit: bool,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionContext {
    /// This seat’s current handle for the object the question concerns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<ObjectHandle>,
    /// CR 701.38a: the vote this answer is a ballot of, by its id in the view's
    /// `votes`. Absent for any other choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vote: Option<u64>,
    pub name: String,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<SlotLabel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<OrderDirection>,
    /// CR 401.7: the place from the top of the library where the first card
    /// in the order goes; absent when it is the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submit: Option<String>,
    /// Label of the checked answer with every selection empty, distinct from Decline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// CR 608.2c-d: what this choice's own action does to the picks; absent
    /// when not known. A later instruction may still read the picks, so a
    /// client may highlight and order by it, never forbid a pick. It is what
    /// the card instructs, before replacements and "can't" effects (stun
    /// counters, indestructible).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fate: Option<VisiblePickFate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel: Option<String>,
    /// CR 601.2h, 602.2b: while the mana of a spell or ability is paid, the rest
    /// of its cost that takes objects not chosen yet: "Sacrifice a creature".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<String>,
    /// Only for producing mana during an attack or block declaration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub production: Option<DeclarationProduction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<DecisionSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instruction: Option<DecisionInstruction>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<CandidateLabel>,
    /// CR 608.2g: the cards an offer to cast or play during a resolution is
    /// still over, in handle order, whether or not each can be cast now. A
    /// card this seat may not identify is left out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub among: Vec<ObjectHandle>,
    /// At priority: what forbids casting cards and activating abilities, a row
    /// for each rule. Empty also when they only cost too much or aren't in time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stopped: Vec<StoppedCasts>,
    /// CR 603.3b: on a triggered ability's question, how many more triggers of
    /// the same ability under the same controller still follow it.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub waiting: u32,
    /// Progress through an unconditional repeat (CR 608.2c).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<DecisionProgress>,
}

/// CR 101.2, 205.4e, 601.3, 602.5, 702.61a: one rule that forbids casting or
/// activating.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StoppedCasts {
    /// The cards in this seat's hand and command zone, or that it could cast
    /// from a graveyard or exile, it forbids every way to cast. A card several
    /// rules forbid is in each row.
    pub cards: Vec<ObjectHandle>,
    /// This seat's permanents, and its cards in hand and graveyard, whose
    /// activated abilities it forbids; none with only mana abilities. A rule
    /// about the permanents themselves is in their `activation_bans` instead.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub abilities: Vec<ObjectHandle>,
    /// The spell or permanent whose rule it is, or the source of the effect;
    /// absent when a rule of the game forbids it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<DecisionSource>,
    pub text: String,
}

/// Passes completed before this decision, out of the fixed total.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionProgress {
    pub chosen: u32,
    pub total: u32,
}
