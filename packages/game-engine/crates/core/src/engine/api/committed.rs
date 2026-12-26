//! Native facts returned by the atomic rules commit. The proposal identifies
//! the operation. Its settlement records movements and their causes, new
//! objects, library order, balance changes, replacement proofs, declarations,
//! and procedure facts. History and triggers use the published members. The
//! native trace and bounded instruction results retain the settlement for
//! verification. Player observations project only permitted information.

use super::super::*;

#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EventFacts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) contribution: Option<Box<chosen_cost::contribution::Contribution>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub movement: Option<MoveOutcome>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub movements: Vec<MoveOutcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<ZoneAction>,
    /// CR 701.25c-d: the keyword action `player` completed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyword_action: Option<mtg_contracts::kir::KeywordAction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion: Option<Box<CompletedAction>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placement_action: Option<Box<ActionBinding>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creation: Option<TokenCreation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<PlayerId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<ObjectId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<ObjectId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub phased: Vec<(ObjectId, PhaseReturn)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library: Option<LibraryChange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment: Option<AttachmentChange>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub prevented: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replacement: Option<EffectId>,
    /// What kept `object` on the battlefield when it would have been
    /// destroyed; set with `prevented`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undestroyed: Option<Undestroyed>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defender: Option<AttackDefender>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tapped: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup: Option<SetupOutcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effect: Option<Box<ResolvedEffect>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub expired_effects: Vec<EffectId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cleared_damage: Vec<(ObjectId, Quantity)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damage: Option<DamageSettlement>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub life: Option<LifeChange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack: Option<StackChange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mana: Option<ManaChange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loss: Option<PlayerLossReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creature_loss: Option<CreatureLossReason>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub attacks: Vec<(ObjectId, PlayerId, Option<ObjectId>)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<(ObjectId, ObjectId)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub land_plays: Option<LandPlayChange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<TurnChange>,
}

impl EventFacts {
    pub(in crate::engine) fn moved(movement: MoveOutcome) -> Self {
        Self {
            movement: Some(movement),
            ..Default::default()
        }
    }

    pub fn moves(&self) -> impl Iterator<Item = &MoveOutcome> {
        self.movement.iter().chain(&self.movements)
    }
}

/// CR 701.19a-b, 122.1c, 702.12b, 702.89a: what replaced or forbade a
/// permanent's destruction. A regeneration shield's id stays in
/// `EventFacts::replacement`.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Undestroyed {
    Regenerated,
    ShieldCounter,
    Indestructible,
    /// CR 614.6: another effect, of this object.
    Effect {
        source: ObjectId,
    },
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenCreation {
    pub objects: Vec<ObjectId>,
    pub controller: PlayerId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<ObjectId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attacking: Vec<Option<AttackDefender>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predefined: Option<mtg_contracts::PredefinedToken>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<Box<mtg_contracts::TokenRecipe>>,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LibraryChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placed: Option<LibraryPlacement>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub top: Vec<ObjectId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bottom: Vec<ObjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_top: Option<CardId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shuffles: Option<u64>,
}

/// CR 401.4, 400.7: cards already in a library put on one end of it, top
/// first, in the order chosen or drawn at random. Not a zone change.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryPlacement {
    pub end: LibraryEnd,
    pub cards: Vec<ObjectId>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub random: bool,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttachmentChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<AttachmentHost>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<AttachmentHost>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<u64>,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageSettlement {
    pub transaction: DamageTransactionId,
    pub hits: Vec<ActualDamage>,
    pub results: Vec<DamageResult>,
    pub commander_damage: Vec<CommanderDamageResult>,
    pub cancelled: Vec<DamageId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub life_gains: Vec<LifelinkGain>,
    pub placements: Vec<DamagePlacement>,
}

/// CR 120.3b,d,g: the counters of one source's positive final hits to one
/// recipient: as many as the damage, or the source's total toxic value.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamagePlacement {
    pub hits: Vec<DamageId>,
    pub placer: PlayerId,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub toxic: bool,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StackChange {
    pub target: StackId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ObjectId>,
    pub spell: bool,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ManaChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub production: Option<ManaProductionFacts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<ManaCost>,
    #[serde(skip_serializing_if = "ManaUnits::is_empty")]
    pub spending: ManaUnits,
    /// CR 106.4: what a pool lost.
    #[serde(skip_serializing_if = "ManaUnits::is_empty")]
    pub lost: ManaUnits,
    /// CR 614.1a: what mana that would have been lost became instead.
    #[serde(skip_serializing_if = "ManaUnits::is_empty")]
    pub became: ManaUnits,
}

/// CR 106.12a: the activated ability and its own paid tap, when it had one.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManaActivationEvidence {
    pub ability: ManaAbilityIdentity<ObjectId, crate::GrantEffect>,
    pub source: ObjectId,
    pub activator: PlayerId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tap: Option<EventId>,
}

/// CR 106.3, 106.12: a single committed production, even with several types.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManaProductionFacts {
    pub source: ObjectId,
    pub units: ManaUnits,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation: Option<ManaActivationEvidence>,
    /// The permanent whose activated ability made it, as it was when its own
    /// tap was paid, or else before its costs were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub producer: Option<Box<ObjectBefore>>,
}

impl ManaProductionFacts {
    /// CR 106.12: whether its source was tapped for this mana.
    pub fn tapped(&self) -> bool {
        (self.activation.as_ref()).is_some_and(|evidence| evidence.tap.is_some())
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LandPlayChange {
    pub previous: u32,
    pub current: u32,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnChange {
    pub phased_in: Vec<ObjectId>,
    pub previous: TurnState,
    pub current: TurnState,
    pub previous_owner: PlayerId,
    pub owner: PlayerId,
}
