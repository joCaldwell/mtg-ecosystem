use crate::{Definition, ManaCost, Quantity, SpellProgram, kir};
use schemars::JsonSchema;
use serde::Serialize;

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceProvenance {
    pub printing_id: String,
    pub source_index: u32,
    pub source_sha256: String,
    pub ast_sha256: String,
    pub archive_manifest_sha256: String,
    pub parser_sha256: String,
    /// Exact compact archive subvalues, not executable text.
    pub source_json: String,
    pub abilities_json: String,
}

/// Exact printed source blocks and compiler index bindings, never executable text.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceLabels {
    pub text: String,
    pub blocks: Vec<String>,
    pub activated: Vec<u32>,
    pub triggered: Vec<u32>,
    pub mana: Vec<u32>,
    #[serde(default)]
    pub statics: Vec<u32>,
    /// CR 603.7, 603.12, 113.10: a block's own printed clause for a
    /// follow-up trigger or a quoted grant, sorted by `at`; a block with
    /// none shows its line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clauses: Vec<SourceClause>,
}

/// The printed text of one ability within its block.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceClause {
    pub at: ClauseAt,
    pub text: String,
}

/// Where a clause belongs on its face: a block's delayed or reflexive
/// trigger, or one grant change of a static ability or of a grant step
/// (`Definition::grant_steps`).
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClauseAt {
    Followup { block: u32 },
    Static { static_ability: u32, change: u32 },
    Step { step: u32, change: u32 },
}

impl SourceLabels {
    /// The clause recorded at `at`.
    pub fn clause(&self, at: ClauseAt) -> Option<&str> {
        self.clauses
            .binary_search_by_key(&at, |clause| clause.at)
            .ok()
            .map(|i| self.clauses[i].text.as_str())
    }
}

/// CR 712.6a,c-e and 716.4: a two-part card has its front (or normal)
/// characteristics until its back face (or Adventure) is chosen for the
/// stack or battlefield, or the permanent transforms.
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CardFace {
    #[default]
    Front,
    Back,
    /// CR 702.102a-b: a split card with fuse cast from its owner's hand as
    /// both halves: one fused split spell with their combined characteristics.
    Fused,
}

impl CardFace {
    pub fn is_front(&self) -> bool {
        *self == Self::Front
    }

    /// CR 701.27a: the other face of a two-faced object.
    pub fn other(self) -> Self {
        match self {
            Self::Front => Self::Back,
            Self::Back => Self::Front,
            // CR 712.7: only a transforming permanent turns over; a fused
            // split spell has no other face.
            Self::Fused => Self::Fused,
        }
    }
}

/// CR 716, 719, 721, 723: a second set of characteristics on one face.
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Inset {
    Adventure,
    Omen,
    Prototype,
    Preparation,
}

/// CR 716.3d, 721.3d: the replacement a resolving inset spell supplies.
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Finish {
    ExileAndPlayFront,
    ShuffleOwner,
}

/// CR 719.2: the only values a printed prototype box supplies.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrototypeBox {
    pub block: u32,
    pub cost: ManaCost,
    pub power: i64,
    pub toughness: i64,
}

impl PrototypeBox {
    pub fn line(&self) -> String {
        format!(
            "Prototype {} — {}/{}",
            self.cost.symbols(),
            self.power,
            self.toughness
        )
    }
}

/// How the two printed parts of one physical card relate (CR 712, 716).
/// <https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt>
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FaceLayout {
    /// One printed face.
    #[default]
    Single,
    /// CR 712.3, 712.8b, 712.9: either face may be cast or played.
    ModalDoubleFaced,
    /// CR 712.2, 712.8, 712.11: cast and enters front face up; the
    /// permanent turns over only when it transforms (CR 701.27).
    Transforming,
    Inset(Inset),
    /// CR 709.3–4: two spell halves on one card.
    Split,
}

impl FaceLayout {
    /// Scryfall groups Omens with Adventures. The inset type line
    /// distinguishes them (https://scryfall.com/docs/api/layouts).
    pub fn printed(source: &serde_json::Value) -> Option<Self> {
        Some(match source["layout"].as_str()? {
            "normal" | "saga" | "class" | "case" | "leveler" | "mutate" => Self::Single,
            "modal_dfc" => Self::ModalDoubleFaced,
            "transform" => Self::Transforming,
            "adventure" => Self::Inset(
                match source["card_faces"][1]["type_line"]
                    .as_str()?
                    .split_once(" — ")?
                    .1
                {
                    "Adventure" => Inset::Adventure,
                    "Omen" => Inset::Omen,
                    _ => return None,
                },
            ),
            "prototype" => Self::Inset(Inset::Prototype),
            "prepare" => Self::Inset(Inset::Preparation),
            "split" => Self::Split,
            _ => return None,
        })
    }

    pub fn raw_parts(self) -> usize {
        match self {
            Self::Single | Self::Inset(Inset::Prototype) => 1,
            _ => 2,
        }
    }

    pub fn spell_subtype(self) -> Option<&'static str> {
        match self {
            Self::Inset(Inset::Adventure) => Some("Adventure"),
            Self::Inset(Inset::Omen) => Some("Omen"),
            _ => None,
        }
    }

    pub fn finish(self) -> Option<Finish> {
        match self {
            Self::Inset(Inset::Adventure) => Some(Finish::ExileAndPlayFront),
            Self::Inset(Inset::Omen) => Some(Finish::ShuffleOwner),
            _ => None,
        }
    }

    /// CR 723.3: preparation permits only a copy of the inset.
    pub fn selectable_back(self) -> bool {
        matches!(
            self,
            Self::ModalDoubleFaced
                | Self::Split
                | Self::Inset(Inset::Adventure | Inset::Omen | Inset::Prototype)
        )
    }

    pub fn prototype(self) -> bool {
        self == Self::Inset(Inset::Prototype)
    }

    pub fn is_single(&self) -> bool {
        *self == Self::Single
    }
}

/// The printed keyword that lets a card be cast face down (CR 702.37a-b, 702.168a).
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FaceDownKind {
    /// CR 702.37a: "Morph [cost]".
    Morph,
    /// CR 702.37b: "Megamorph [cost]"; a +1/+1 counter as it is turned face
    /// up for that cost.
    Megamorph,
    /// CR 702.168a: the face-down values include ward {2}.
    Disguise,
}

/// CR 702.143c, 716.3d: the designation of a card exiled with a permission
/// to play it, which effects and players refer to. It names the permission's
/// origin; what the permission allows comes from the card's definition.
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ExileDesignation {
    /// CR 716.3d: on an adventure; its owner may cast the creature or play
    /// the card, never as the Adventure.
    Adventure,
    /// CR 702.143c-d: foretold; its owner may cast it for its foretell cost
    /// on a later turn.
    Foretold,
    /// CR 702.170c-d: plotted; its owner may cast it on a later turn, in a
    /// main phase of theirs with an empty stack, without paying its mana
    /// cost, whether or not it has plot.
    Plotted,
    /// CR 702.185a-b: exiled by its warp ability; its owner may cast it on a
    /// later turn.
    Warped,
}

/// CR 116.2f-h, k: a special action exiling this card from its owner's hand
/// for `cost`, taken any time they have priority and `timing` allows.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HandExileAction {
    pub cost: ManaCost,
    pub timing: HandExileTiming,
    pub exiled: HandExiled,
}

/// When the owner may take a [`HandExileAction`].
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HandExileTiming {
    /// CR 702.143a: during their own turn.
    OwnersTurn,
    /// CR 702.170a: during their own main phase while the stack is empty.
    OwnersMainPhase,
    /// CR 702.62a, c: only if they could begin to cast this card by
    /// putting it onto the stack from their hand.
    CouldBeginToCast,
}

/// How the card is exiled by a [`HandExileAction`].
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "exiled", rename_all = "snake_case", deny_unknown_fields)]
pub enum HandExiled {
    /// CR 702.143a, c-d, 406.3: face down and foretold; on a later turn its
    /// owner may cast it with the card's option that opens exile.
    Foretold {},
    /// CR 702.170a, d: face up and plotted.
    Plotted {},
    /// CR 702.62a: face up, with `amount` counters of `counter` on it.
    WithCounters {
        counter: kir::CounterKind,
        amount: u32,
    },
}

impl HandExileAction {
    /// The designation the exiled card carries, if any.
    pub fn designation(&self) -> Option<ExileDesignation> {
        match self.exiled {
            HandExiled::Foretold {} => Some(ExileDesignation::Foretold),
            HandExiled::Plotted {} => Some(ExileDesignation::Plotted),
            HandExiled::WithCounters { .. } => None,
        }
    }
}

/// CR 702.37a-b, e: "[Morph] [cost]": the card may be cast as a 2/2
/// face-down creature for {3} (CR 708.2a), and its controller may turn the
/// face-down permanent face up any time they have priority by paying `cost`.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FaceDownCast {
    pub kind: FaceDownKind,
    pub cost: kir::Cost,
}

impl FaceDownCast {
    /// CR 702.37a: the alternative cost of a face-down cast.
    pub fn cast_cost() -> ManaCost {
        ManaCost::new(Quantity::from(3), vec![])
    }
}

/// CR 103.6: an action a card lets its owner take with it from their
/// opening hand after the mulligans, before the first turn.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum OpeningHandAction {
    /// CR 103.6a: the owner puts the card onto the battlefield.
    BeginOnBattlefield,
    /// CR 103.6b, 701.20a: the owner reveals the card from their hand, and
    /// `program` creates the printed delayed trigger, which they control.
    Reveal { program: SpellProgram },
}

#[mtg_de::via_value(crate)]
/// CR 709.5: the two synthesized lock states of a Room on the battlefield.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoomStates {
    /// Neither half unlocked: the shared type line only; no name, mana cost,
    /// colour or rules text (CR 201.2a, 202.3a).
    pub locked: Definition,
    /// Both halves unlocked: the combined characteristics, the left half's
    /// abilities before the right half's (CR 709.4).
    pub unlocked: Definition,
}
