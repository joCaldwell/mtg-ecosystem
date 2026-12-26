use super::*;
use std::borrow::Cow;
mod batch;

/// Address of a single execution, including any surrounding repetition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct StepInstance {
    pub stack: StackId,
    pub instruction: u32,
    pub path: Vec<u32>,
    pub iterations: Vec<u32>,
}

/// CR 608.2h, 701.44c, 701.50b: the actor and participant are fixed
/// together before the action begins, even if the object has left.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionBinding {
    pub origin: StepInstance,
    pub action: mtg_contracts::kir::EventAct,
    pub role: mtg_contracts::kir::Ref,
    pub participant: ObjectBefore,
}

/// The permanent whose keyword action an event was part of, just before it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionDone {
    pub action: mtg_contracts::kir::EventAct,
    pub by: ObjectBefore,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(tag = "participant", rename_all = "snake_case")]
pub enum CompletedAction {
    Object {
        binding: ActionBinding,
        placements: Vec<EventId>,
    },
    /// CR 701.54d: record the choice independently of any designation change.
    Player {
        origin: StepInstance,
        player: PlayerId,
        action: mtg_contracts::kir::EventAct,
        chosen: Option<ObjectId>,
    },
    /// CR 118.8, 701.43c-d: an action done to a permanent to pay a cost,
    /// with the static ability that offered it, if one did (CR 607.2h).
    Paid {
        object: ObjectBefore,
        action: mtg_contracts::kir::EventAct,
        ability: Option<u32>,
    },
}

impl CompletedAction {
    pub(super) fn player(&self) -> PlayerId {
        match self {
            Self::Object { binding, .. } => binding.participant.controller,
            Self::Paid { object, .. } => object.controller,
            Self::Player { player, .. } => *player,
        }
    }

    pub(super) fn chosen(&self) -> Option<ObjectId> {
        match self {
            Self::Object { .. } | Self::Paid { .. } => None,
            Self::Player { chosen, .. } => *chosen,
        }
    }

    pub(super) fn object(&self) -> Option<&ObjectBefore> {
        match self {
            Self::Object { binding, .. } => Some(&binding.participant),
            Self::Paid { object, .. } => Some(object),
            Self::Player { .. } => None,
        }
    }
}

pub(super) mod entry_gift;
mod move_draft;
mod movement;
mod occurrence;

/// CR 400.6, 616.1: the same member and prior state are used in validation
/// and commit. A library operation can put more than one member in one leaf.
#[derive(Clone, Copy, Default)]
pub(super) struct MoveContext<'a> {
    pub(super) prior: Option<&'a RulesTxn>,
    pub(super) occurrence: Option<(u64, &'a [u32])>,
    pub(super) member: u32,
    /// One timing boundary for library members, independent of replacement authority.
    pub(super) member_time: Option<u64>,
    pub(super) completing_spell: Option<StackId>,
    /// The completion proposal was settled before constructing an ordered shuffle.
    pub(super) settled: Option<&'a ZoneRedirect>,
    /// CR 702.143a: the player whose exile-from-hand special action this
    /// move is.
    pub(super) hand_exile: Option<PlayerId>,
    /// CR 702.37b, 701.40b: the permission a turn-face-up special action
    /// paid.
    pub(super) face_up: Option<mtg_view::FaceUpRoute>,
    /// CR 701.9a, 702.35a: this move is a discard.
    pub(super) discard: bool,
    /// CR 122.6: the player who puts the counters this event puts.
    pub(super) placer: Option<PlayerId>,
    /// CR 731.3b: the player whose instruction, cost or action moves it.
    pub(super) player: Option<PlayerId>,
    /// CR 609.1: whose spell or ability moves it as an effect.
    pub(super) effect_of: Option<PlayerId>,
}

impl MoveContext<'_> {
    fn for_leaf<'a>(
        batch: u64,
        path: &'a [u32],
        cause: &BatchCause,
        prior: Option<&'a RulesTxn>,
    ) -> MoveContext<'a> {
        let completing_spell = match cause {
            BatchCause::SpellCompletion {
                stack_id,
                resolved: true,
                ..
            } => Some(*stack_id),
            _ => None,
        };
        let hand_exile = match cause {
            BatchCause::SpecialAction {
                player,
                kind: face_down::SpecialActionKind::ExileFromHand,
                ..
            } => Some(*player),
            _ => None,
        };
        let face_up = match cause {
            BatchCause::SpecialAction {
                kind: face_down::SpecialActionKind::TurnFaceUp { route },
                ..
            } => Some(*route),
            _ => None,
        };
        MoveContext {
            prior,
            occurrence: Some((batch, path)),
            member: 0,
            member_time: None,
            completing_spell,
            settled: None,
            hand_exile,
            face_up,
            discard: false,
            placer: None,
            player: cause.player(),
            effect_of: match cause {
                BatchCause::Instruction { player, .. } => Some(*player),
                _ => None,
            },
        }
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cause", rename_all = "snake_case", deny_unknown_fields)]
pub enum BatchCause {
    Setup,
    AbilityActivation {
        stack_id: StackId,
        player: PlayerId,
        source: ObjectId,
        decision_id: u64,
        ability: ability_layers::ActivatedKey,
    },
    CommanderReturn,
    LinkedReturn,
    Combat,
    Cleanup,
    StateBased,
    DeathtouchCheck,
    LandPlay {
        player: PlayerId,
        decision_id: u64,
        source: ObjectId,
        #[serde(default, skip_serializing_if = "CardFace::is_front")]
        face: CardFace,
        /// See [`casting::recorded_land_permission`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        permission: Option<casting::PlayPermissionId>,
    },
    TurnProgression,
    UntapStep,
    PrecombatMainLore,
    /// CR 502.2, 702.145c-g: the untap step's check, daybound and nightbound.
    DayNight,
    DrawStep {
        player: PlayerId,
    },
    InstructionDraw {
        stack_id: StackId,
        player: PlayerId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<ObjectId>,
        cursor: u32,
        source_block: u32,
    },
    ManaActivation {
        decision_id: u64,
        player: PlayerId,
        source: ObjectId,
    },
    TriggeredMana {
        trigger: TriggerId,
        parent: OccurrenceId,
        source: ObjectId,
        controller: PlayerId,
        recipient: PlayerId,
    },
    Casting {
        stack_id: StackId,
        player: PlayerId,
        source: ObjectId,
        #[serde(default, skip_serializing_if = "CardFace::is_front")]
        face: CardFace,
        /// CR 702.37c, 708.4: turned face down before it is put on the stack.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        face_down: bool,
    },
    Payment {
        stack_id: StackId,
        player: PlayerId,
    },
    CastReversal {
        stack_id: StackId,
        player: PlayerId,
    },
    Instruction {
        stack_id: StackId,
        player: PlayerId,
        /// CR 109.1, 114.5: an emblem is a source without a card or permanent ID.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<ObjectId>,
        cursor: u32,
        source_block: u32,
    },
    SpellCompletion {
        stack_id: StackId,
        player: PlayerId,
        source: ObjectId,
        resolved: bool,
    },
    Departure {
        player: PlayerId,
    },
    /// CR 116.2b, 702.37e, 702.143a: turning a face-down permanent face up,
    /// or exiling a card from hand face down.
    SpecialAction {
        player: PlayerId,
        object: ObjectId,
        kind: face_down::SpecialActionKind,
    },
    ControlReconciliation,
    /// CR 702.94a, 701.20a: `player` revealed `object`, the card just drawn,
    /// as its static `ability` allows.
    RevealAsDrawn {
        player: PlayerId,
        object: ObjectId,
        ability: u32,
    },
    Fixture,
}
impl BatchCause {
    /// The player who takes the action, if one does.
    fn player(&self) -> Option<PlayerId> {
        match self {
            Self::AbilityActivation { player, .. }
            | Self::LandPlay { player, .. }
            | Self::DrawStep { player }
            | Self::InstructionDraw { player, .. }
            | Self::ManaActivation { player, .. }
            | Self::Casting { player, .. }
            | Self::Payment { player, .. }
            | Self::CastReversal { player, .. }
            | Self::Instruction { player, .. }
            | Self::SpellCompletion { player, .. }
            | Self::SpecialAction { player, .. }
            | Self::RevealAsDrawn { player, .. } => Some(*player),
            Self::TriggeredMana { controller, .. } => Some(*controller),
            Self::Setup
            | Self::CommanderReturn
            | Self::LinkedReturn
            | Self::Combat
            | Self::Cleanup
            | Self::StateBased
            | Self::DeathtouchCheck
            | Self::TurnProgression
            | Self::UntapStep
            | Self::PrecombatMainLore
            | Self::DayNight
            | Self::Departure { .. }
            | Self::ControlReconciliation
            | Self::Fixture => None,
        }
    }
    fn rules(&self) -> Vec<String> {
        let rules: &[&str] = match self {
            Self::Setup => &[
                "103.5", "103.5c", "103.6", "103.6a", "103.8c", "903.6", "903.7",
            ],
            Self::AbilityActivation { .. } => &["602.2", "701.17", "113.7a"],
            Self::CommanderReturn => &["903.9a", "903.9b"],
            Self::LinkedReturn => &["303.4f", "400.7", "610.3c", "610.3d"],
            Self::Combat => &["508", "509", "510"],
            Self::Cleanup => &["514.1", "514.2"],
            Self::DeathtouchCheck => &["702.2b", "704.3", "704.5h"],
            Self::StateBased => &["704.3", "704.5a", "704.5b", "704.5f", "704.5g"],
            Self::LandPlay { .. } => &["305.1", "305.2", "305.3", "400.7"],
            Self::TurnProgression => &["106.4", "500.5", "800.4j"],
            Self::UntapStep => &["502.3", "502.4"],
            Self::PrecombatMainLore => &["505.4", "715.3c"],
            Self::DayNight => &["502.2", "702.145", "732.1"],
            Self::DrawStep { .. } => &["504.1", "400.7"],
            Self::InstructionDraw { .. } => &["121.1", "121.2", "400.7", "608.2"],
            Self::ManaActivation { .. } => &["106.3", "305.6", "605.3b"],
            Self::TriggeredMana { .. } => &["106.3", "605.1b", "605.4a"],
            Self::Casting { .. } | Self::Payment { .. } => &["601.2"],
            Self::CastReversal { .. } => &["734.1", "734.2"],
            Self::Instruction { .. } => &["400.7", "608.2"],
            Self::SpellCompletion { .. } => &["400.7", "608.2", "608.3a"],
            Self::Departure { .. } => &["800.4a"],
            Self::SpecialAction { .. } => &["116.2b", "701.40b", "702.37e", "702.143a", "708.8"],
            Self::ControlReconciliation => &["110.2", "613.1b", "800.4a", "800.4c"],
            Self::RevealAsDrawn { .. } => &["702.94a", "701.20a"],
            Self::Fixture => &["700.1"],
        };
        rules.iter().map(|r| (*r).into()).collect()
    }
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "group", rename_all = "snake_case", deny_unknown_fields)]
pub enum EventGroup {
    Occurrence { proposed: ProposedEvent },
    Ordered { children: Vec<EventGroup> },
    Simultaneous { occurrences: Vec<ProposedEvent> },
}
/// CR 506.4, 509.1h: whether an object attacked or blocked, and whom.
#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CombatBefore {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attacked: Option<crate::query::Attacked>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unblocked: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blocked: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blocking: bool,
    /// The creatures it blocked, or that blocked it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub opposed: Vec<ObjectId>,
}
/// CR 208.4b: base power and toughness.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BaseStats {
    pub power: Option<Quantity>,
    pub toughness: Option<Quantity>,
}
impl BaseStats {
    pub(super) fn of(c: &Characteristics) -> Self {
        Self {
            power: c.power.clone(),
            toughness: c.toughness.clone(),
        }
    }
    /// `c` with these in place of its own.
    pub(super) fn within(&self, c: &Characteristics) -> Characteristics {
        Characteristics {
            power: self.power.clone(),
            toughness: self.toughness.clone(),
            ..c.clone()
        }
    }
}
impl CombatBefore {
    fn is_out(&self) -> bool {
        *self == Self::default()
    }
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectBefore {
    /// CR 603.10a: a leaves trigger reads the link group before departure.
    #[serde(
        default,
        skip_serializing_if = "crate::engine::linked_returns::LinkOrigin::printed"
    )]
    pub(in crate::engine) link_origin: linked_returns::LinkOrigin,
    /// CR 506.4, 509.1h: its part in combat at that moment.
    #[serde(default, skip_serializing_if = "CombatBefore::is_out")]
    pub combat: CombatBefore,
    /// CR 301.5a, 303.4b: what was attached to it, each as it was then. What
    /// was attached to those isn't kept: Auras can enchant each other.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bearing: Vec<ObjectBefore>,
    /// CR 208.4b: its base power and toughness, unless they were the ones in
    /// `characteristics`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<BaseStats>,
    /// CR 506.4c, 608.2h: the destination immediately before departure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attacked: Option<DamageRecipient>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(in crate::engine) choices: Vec<KeptChoice>,
    /// CR 400.7d, 607.2i: choices of the spell that became this permanent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion_costs: Option<Box<history_query::CompletionCosts>>,
    /// CR 701.27a: the object's transform count (`Object::transforms`).
    #[serde(default, skip_serializing_if = "state::is_zero_count")]
    pub transforms: u32,
    /// CR 708.2: how the object was face down (`Object::face_down`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_down: Option<FaceDown>,
    /// CR 707.2, 603.10a: `Object::copy` as last known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<CopiedValues>,
    /// CR 734.1: `Object::copy_ends` as last known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_ends: Option<CopyEnd>,
    /// CR 731.2: `Object::merged` as last known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged: Vec<ObjectId>,
    /// CR 702.103b: `Object::bestowed` as last known.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bestowed: bool,
    /// CR 702.151b: `Object::reconfigured` as last known.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reconfigured: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword_timestamp: Option<u64>,
    /// `Object::keyword_rank` as last known.
    #[serde(default, skip_serializing_if = "state::is_zero_rank")]
    pub keyword_rank: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battlefield_entry_turn: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battlefield_entry_timestamp: Option<u64>,
    /// CR 702.30a: `Object::control_upkeeps` as last known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control_upkeeps: Option<u64>,
    /// CR 614.1c: `Object::entered_with` as last known.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub entered_with: BTreeSet<KeywordAbility>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<Keyword>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deathtouch_damage: bool,
    /// CR 400.7: not cleared at cleanup, only on a new incarnation.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dealt_damage: bool,
    /// CR 122.1, 608.2h: the counters as last known.
    #[serde(default, skip_serializing_if = "tokens::quantity_is_zero")]
    pub plus_one_counters: Quantity,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub counters: Vec<CounterStack>,
    /// CR 122.1, 606.4: `Object::loyalty_counters` as last known.
    #[serde(default, skip_serializing_if = "tokens::quantity_is_zero")]
    pub loyalty_counters: Quantity,
    /// CR 606.3: `Object::loyalty_used_turn` as last known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loyalty_used_turn: Option<u64>,
    /// CR 301.5, 303.4: `Object::attached_to` and its attachment timestamp
    /// (CR 613.7e) as last known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached_to: Option<AttachmentHost>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_timestamp: Option<u64>,
    /// CR 702.26: `Object::phased_out` as last known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phased_out: Option<PhaseReturn>,
    /// CR 406.3: `Object::exiled_face_down` as last known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exiled_face_down: Option<FaceDownExile>,
    /// CR 716.3d, 702.143a: `Object::exile_permission` as last known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exile_permission: Option<ExilePermission>,
    pub object: ObjectId,
    pub owner: PlayerId,
    pub controller: PlayerId,
    pub default_controller: PlayerId,
    pub zone: Zone,
    /// `Object::suspected_at` as last known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suspected_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Marks::is_empty")]
    pub marks: Marks,
    /// Also those a static ability gives.
    #[serde(default, skip_serializing_if = "Marks::is_empty")]
    pub effective_marks: Marks,
    pub tapped: bool,
    pub marked_damage: Quantity,
    pub attack_ready: bool,
    pub characteristics: Characteristics,
}
impl ObjectBefore {
    /// The names of its keywords, as an effect's filter reads them.
    pub(crate) fn keyword_names(&self) -> Vec<KeywordAbility> {
        self.keywords.iter().map(|k| k.name).collect()
    }
    /// CR 608.2h, 709.5: the copiable values these facts last had, a
    /// battlefield Room's lock state included.
    pub(crate) fn view(&self) -> CopiableView<'_> {
        CopiableView::Fact {
            source: self.object,
            transforms: self.transforms,
            face_down: self.face_down,
            copy: self.copy.as_ref(),
            lock: (self.zone == Zone::Battlefield).then(|| rooms::LockState::of(&self.marks)),
        }
    }
    /// CR 208.4b: these facts with base power and toughness.
    pub(super) fn base_characteristics(&self) -> Cow<'_, Characteristics> {
        match &self.base {
            Some(base) => Cow::Owned(base.within(&self.characteristics)),
            None => Cow::Borrowed(&self.characteristics),
        }
    }
    pub(super) fn bore(&self, attachment: &str) -> bool {
        (self.bearing.iter())
            .flat_map(|attached| &attached.characteristics.subtypes)
            .any(|kind| kind == attachment)
    }
    /// CR 700.9: an Aura modifies it only under its controller.
    pub(super) fn modified(&self) -> bool {
        self.counter_balance(None) > Quantity::zero()
            || self.bore("Equipment")
            || (self.bearing.iter()).any(|attached| {
                attached.controller == self.controller
                    && attached.characteristics.has_subtype("Aura")
            })
    }
    pub(super) fn counter_kinds(&self) -> Vec<mtg_contracts::kir::CounterKind> {
        use mtg_contracts::kir::CounterKind;
        [CounterKind::PlusOnePlusOne, CounterKind::Loyalty]
            .into_iter()
            .chain(self.counters.iter().map(|stack| stack.kind.clone()))
            .collect()
    }
    pub(super) fn counter_balance(
        &self,
        kind: Option<&mtg_contracts::kir::CounterKind>,
    ) -> Quantity {
        crate::query::counter_balance(
            kind,
            &self.plus_one_counters,
            &self.loyalty_counters,
            self.counters
                .iter()
                .map(|stack| (&stack.kind, &stack.count)),
        )
    }

    /// CR 734.1: the exact object row these facts were captured from, for a
    /// reversal that puts it back. Both rows are destructured in full, so a
    /// new `Object` or `ObjectBefore` field fails to compile until it is
    /// captured and restored here.
    pub(crate) fn restored_object(&self) -> Object {
        let ObjectBefore {
            // Read off the rest of the game.
            link_origin: _,
            combat: _,
            bearing: _,
            base: _,
            attacked: _,
            marks,
            effective_marks: _,
            suspected_at,
            choices,
            completion_costs,
            transforms,
            face_down,
            copy,
            copy_ends,
            merged,
            bestowed,
            reconfigured,
            keyword_timestamp,
            keyword_rank,
            battlefield_entry_turn,
            battlefield_entry_timestamp,
            control_upkeeps,
            entered_with,
            // Derived from the definition and layers, not stored on `Object`.
            keywords: _,
            dealt_damage,
            deathtouch_damage,
            plus_one_counters,
            counters,
            loyalty_counters,
            loyalty_used_turn,
            attached_to,
            attachment_timestamp,
            phased_out,
            exiled_face_down,
            exile_permission,
            object,
            // The physical card's owner, stored on `Card`.
            owner: _,
            controller,
            default_controller,
            zone,
            tapped,
            marked_damage,
            attack_ready,
            characteristics: _,
        } = self.clone();
        Object {
            marks,
            suspected_at,
            choices,
            completion_costs,
            exiled_face_down,
            phased_out,
            attached_to,
            attachment_timestamp,
            keyword_timestamp,
            keyword_rank,
            battlefield_entry_turn,
            battlefield_entry_timestamp,
            control_upkeeps,
            plus_one_counters,
            loyalty_counters,
            loyalty_used_turn,
            counters,
            transforms,
            exile_permission,
            face_down,
            copy,
            copy_ends,
            merged,
            bestowed,
            reconfigured,
            marked_damage,
            dealt_damage,
            deathtouch_damage,
            entered_with,
            attack_ready,
            id: object,
            controller,
            default_controller,
            zone,
            tapped,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerBefore {
    pub failed_draw: bool,
    pub player: PlayerId,
    pub life: Quantity,
    #[serde(default, skip_serializing_if = "ManaUnits::is_empty")]
    pub mana: ManaUnits,
    pub status: PlayerStatus,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttachmentBefore {
    pub object: ObjectId,
    pub target: Option<AttachmentHost>,
    pub timestamp: Option<u64>,
}
testkit_fields! {
    #[mtg_de::via_value]
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct PreEventFacts {
        /// CR 406.3a: these exile objects have no characteristics to capture.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub face_down_exile: Vec<(ObjectId, PlayerId)>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub(super) control: Option<Box<ControlBefore>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub next_timestamp: Option<u64>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub attachments: Vec<AttachmentBefore>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub match_state: Option<MatchState>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub effects: Vec<ResolvedEffect>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub damage_sources: Vec<ObjectBefore>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub stack: Vec<StackBefore>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub commander_damage: Vec<CommanderDamageBefore>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub libraries: Vec<LibraryBefore>,
        pub turn: Option<TurnBefore>,
        pub objects: Vec<ObjectBefore>,
        pub players: Vec<PlayerBefore>,
    }
}
/// Consumed layer-2 authority, separate from the leaf's ordinary object facts
/// (whose narrow shape is part of destruction and damage validation).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlBefore {
    pub objects: Vec<ObjectBefore>,
    pub attachments: Vec<AttachmentBefore>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) resolved_grants: Vec<ResolvedEffect>,
    pub live_players: Vec<PlayerId>,
    pub next_timestamp: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StackBefore {
    pub id: StackId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ObjectId>,
    pub controller: PlayerId,
    pub spell: bool,
    pub paid: Option<ManaCost>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommanderDamageBefore {
    pub commander: CardId,
    pub recipient: PlayerId,
    pub previous: Quantity,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryBefore {
    pub owner: PlayerId,
    pub cards: Vec<CardId>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnBefore {
    pub turn: TurnState,
    pub owner: PlayerId,
    pub active: Option<PlayerId>,
    pub priority: Option<PlayerId>,
    pub live_turn_order: Vec<PlayerId>,
    pub stack_empty: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OccurrenceId {
    pub batch: u64,
    pub path: Vec<u32>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OccurrenceResult {
    pub id: OccurrenceId,
    pub before: Shared<PreEventFacts>,
    pub proposed: ProposedEvent,
    pub actual: EventFacts,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub counter_changes: Vec<CounterChange>,
    /// CR 614.5, 614.16: replacement evidence, including all damage
    /// counter applications so their results can be joined to placements.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quantities: Vec<replacement::QuantityApplication>,
}

impl OccurrenceResult {
    /// CR 509.1, 509.4: blocking by effect or on entry is not a declaration.
    pub(super) fn declared_blocks(&self) -> &[(ObjectId, ObjectId)] {
        match &self.proposed {
            ProposedEvent::DeclareBlockers { blocks, .. } if *blocks == self.actual.blocks => {
                &self.actual.blocks
            }
            _ => &[],
        }
    }

    pub(super) fn counter_applications(
        &self,
    ) -> impl Iterator<Item = &replacement::QuantityApplication> {
        self.quantities.iter().filter(|row| row.counter.is_some())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommittedBatch {
    pub batch_id: u64,
    pub cause: BatchCause,
    pub rules: Vec<String>,
    pub group: EventGroup,
    pub before: Shared<PreEventFacts>,
    pub occurrences: Vec<OccurrenceResult>,
}
impl CommittedBatch {
    /// The players and reasons in one simultaneous loss wave (CR 704.3, 704.5).
    pub fn player_losses(&self) -> impl Iterator<Item = (PlayerId, PlayerLossReason)> + Clone + '_ {
        self.occurrences
            .iter()
            .filter_map(|row| Some((row.actual.player?, row.actual.loss?)))
    }

    pub fn result(&self, path: &[u32]) -> Option<&EventFacts> {
        self.occurrences
            .iter()
            .find(|r| r.id.path == path)
            .map(|r| &r.actual)
    }
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FactKey {
    ActivationUse(CardId),
    TokenAllocation,
    Stack(StackId),
    Turn,
    Object(CardId),
    Mana(PlayerId),
    Life(PlayerId),
    PlayerCounters(PlayerId),
    PlayerDesignation(MarkName),
    CompletedActions(PlayerId),
    CommanderDamage(PlayerId),
    Libraries,
    Library(PlayerId),
    AllDamage,
    Effects,
    PendingTriggers,
}
// Ephemeral proof from validating a complete root group against the prior
// state. Raw occurrence application receives no authority.
#[derive(Clone, Copy, Default)]
pub(super) struct EntryOverride<'a> {
    pub(super) tapped: bool,
    pub(super) controller: Option<PlayerId>,
    pub(super) attached_to: Option<AttachmentHost>,
    /// CR 614.12: the entry choice was made (life paid or card revealed)
    /// or declined.
    pub(super) accepted: Option<bool>,
    /// CR 122.6: counters the effect gives the entrant.
    pub(super) counters: &'a [(mtg_contracts::kir::CounterKind, Quantity)],
    /// CR 614.12: what the entrant must be as it enters to get them.
    pub(super) counted: Option<&'a mtg_contracts::kir::Pred>,
    /// CR 508.4: the entrant enters attacking.
    pub(super) attacking: Option<EntryAttack>,
    pub(super) face: faces::EnteringFace,
    /// CR 611.2e: the changes of the move being performed apply to it.
    pub(super) changed: bool,
    /// CR 406.3: a card exiled face down, and who may look at it.
    pub(super) exiled_face_down: Option<FaceDownExile>,
    /// CR 702.103b: it enters as a bestowed Aura.
    pub(super) bestowed: bool,
}

type EntryOverrides<'a> = &'a [(ObjectId, EntryOverride<'a>)];

fn entry_override<'a>(entries: EntryOverrides<'a>, entrant: ObjectId) -> EntryOverride<'a> {
    entries
        .iter()
        .find_map(|(object, entry)| (*object == entrant).then_some(*entry))
        .unwrap_or_default()
}

fn attachment_event(
    event: &ProposedEvent,
    entries: EntryOverrides<'_>,
) -> Option<(ObjectId, Option<AttachmentHost>)> {
    match event {
        ProposedEvent::Attach { object, target } => {
            Some((*object, target.map(AttachmentHost::Object)))
        }
        ProposedEvent::Move {
            object,
            destination: Zone::Battlefield,
        } => entry_override(entries, *object)
            .attached_to
            .map(|target| (*object, Some(target))),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum BoundBatch<'a> {
    None,
    Payment(&'a [Option<payment::BoundCostTerm>]),
    /// Intrinsic mana proves its own tap in the batch. Other activations
    /// carry their exact settled costs from the private activation routine.
    Mana(Option<&'a ManaActivationReceipt>),
    /// The performing step, whose bindings its operands read.
    Step(&'a kir::Task),
}

#[derive(Clone, Copy)]
pub(in crate::engine) enum BatchAuthority<'a> {
    Ordinary,
    Inset(&'a ZoneRedirect),
    SpellToStack {
        player: PlayerId,
        face: CardFace,
        face_down: bool,
    },
    Settlement(batch_settlement::SettlementAuthority),
    CounterStackObject,
    ResolveManaProduction,
    ActivateMana(Option<&'a ManaActivationReceipt>),
    TransferCounters,
    PlaceCounters,
    PlaceMainPhaseLore,
    BoundPayment(&'a [Option<payment::BoundCostTerm>]),
    RemoveCounters,
    /// CR 729.1: an instruction removes a player's own counters; no cost.
    RemovePlayerCounters,
    /// CR 614.1c, 614.12: the entry replacements chosen for each entrant
    /// of one entry batch, all read against the same prior state.
    BattlefieldEntry {
        entries: EntryOverrides<'a>,
        land: Option<(ObjectId, PlayerId, CardFace)>,
        resolving_spell: Option<(ObjectId, StackId)>,
    },
}
impl<'a> BatchAuthority<'a> {
    fn resolving_spell(self, entrant: ObjectId) -> Option<StackId> {
        match self {
            Self::BattlefieldEntry {
                resolving_spell: Some((source, stack)),
                ..
            } if source == entrant => Some(stack),
            _ => None,
        }
    }

    fn entry_overrides(self) -> EntryOverrides<'a> {
        match self {
            Self::BattlefieldEntry { entries, .. } => entries,
            _ => &[],
        }
    }
}

pub fn independent_footprints(
    footprints: impl IntoIterator<Item = (BTreeSet<FactKey>, BTreeSet<FactKey>)>,
) -> bool {
    let mut prior_reads = BTreeSet::new();
    let mut prior_writes = BTreeSet::new();
    for (reads, writes) in footprints {
        // This is exactly the pairwise dependency rule: a new write must not
        // intersect any earlier read, nor a new read any earlier write. Shared
        // reads remain allowed; an occurrence's own accesses are not compared.
        if !writes.is_disjoint(&prior_reads) || !reads.is_disjoint(&prior_writes) {
            return false;
        }
        prior_reads.extend(reads);
        prior_writes.extend(writes);
    }
    true
}

fn changes_control_inputs(event: &ProposedEvent) -> bool {
    matches!(
        event,
        ProposedEvent::Move { .. }
            | ProposedEvent::PartitionLibraryTop {
                destination: mtg_contracts::kir::LibraryPartitionDestination::Graveyard,
                ..
            }
            | ProposedEvent::DestroyPermanent { .. }
            | ProposedEvent::StateBasedGraveyard { .. }
            | ProposedEvent::Sacrifice { .. }
            | ProposedEvent::DiscardCard { .. }
            | ProposedEvent::PutInOwnerLibrary { .. }
            | ProposedEvent::Attach { .. }
            | ProposedEvent::ChangeFace { .. }
            | ProposedEvent::Mutate { .. }
            | ProposedEvent::ReverseManaActivation { .. }
            | ProposedEvent::CleanupEffects
            | ProposedEvent::PhaseOut { .. }
            | ProposedEvent::RemoveFromCombat { .. }
    ) || matches!(event, ProposedEvent::CreateEffect { effect }
            if effect.kind.control_change().is_some())
}

fn access(
    event: &ProposedEvent,
    game: &RulesTxn,
    entries: EntryOverrides<'_>,
) -> (BTreeSet<FactKey>, BTreeSet<FactKey>) {
    let (mut reads, mut writes) = match event {
        ProposedEvent::Mill {
            player,
            cards: looked,
            ..
        } => {
            let mut read = BTreeSet::from([FactKey::Libraries, FactKey::Life(*player)]);
            let objects = looked.iter().map(|o| FactKey::Object(o.card));
            read.extend(objects.clone());
            let mut write = BTreeSet::from([FactKey::Libraries]);
            write.extend(objects);
            (read, write)
        }

        ProposedEvent::CreateTokens { spec, attached, .. } => {
            let mut reads = BTreeSet::from([FactKey::TokenAllocation]);
            // CR 707.2, 608.2h: a present original's row; a departed one
            // is read from its stack entry's kept facts, not a card row.
            if let TokenCreationSpec::Copy { original, .. } = spec
                && game.current(*original).is_ok()
            {
                reads.insert(FactKey::Object(original.card));
            }
            reads.extend(attached.map(|host| FactKey::Object(host.card)));
            (reads, BTreeSet::from([FactKey::TokenAllocation]))
        }
        ProposedEvent::GivePlayerCounters { player, .. }
        | ProposedEvent::RemovePlayerCounters { player, .. } => {
            let keys = BTreeSet::from([FactKey::PlayerCounters(*player)]);
            (keys.clone(), keys)
        }
        ProposedEvent::CompleteAction { completion } => match completion.object() {
            Some(o) if matches!(**completion, CompletedAction::Paid { .. }) => {
                let keys = BTreeSet::from([FactKey::Object(o.object.card)]);
                (keys.clone(), keys)
            }
            Some(o) => (
                BTreeSet::from([FactKey::Object(o.object.card)]),
                BTreeSet::new(),
            ),
            None => {
                let keys = BTreeSet::from([FactKey::CompletedActions(completion.player())]);
                (keys.clone(), keys)
            }
        },
        ProposedEvent::Venture { player, .. }
        | ProposedEvent::CompleteDungeon { player, .. }
        | ProposedEvent::PlayerActed { player, .. } => {
            let keys = BTreeSet::from([FactKey::CompletedActions(*player)]);
            (keys.clone(), keys)
        }
        ProposedEvent::PutCounters { object, .. }
        | ProposedEvent::PayCounterCost { object, .. }
        | ProposedEvent::RemoveCounters { object, .. } => {
            // The complete, pure placement group is authorized once against
            // the common prior. Each final leaf writes only its incarnation.
            let keys = BTreeSet::from([FactKey::Object(object.card)]);
            (keys.clone(), keys)
        }
        ProposedEvent::CeaseToken { object } | ProposedEvent::CeaseCopy { object } => {
            // A token put on a library (Time Ebb) ceases from that library.
            // Several leave in any order, but not while cards are placed.
            let writes = BTreeSet::from([FactKey::Object(object.card)]);
            let mut reads = writes.clone();
            if matches!(
                game.current(*object).map(|o| o.zone),
                Ok(Zone::Library { .. })
            ) {
                reads.insert(FactKey::Libraries);
            }
            (reads, writes)
        }
        ProposedEvent::PlaceInLibrary {
            owner: player,
            cards: looked,
            ..
        }
        | ProposedEvent::PartitionLibraryTop { player, looked, .. } => {
            let mut read = BTreeSet::from([FactKey::Libraries, FactKey::Life(*player)]);
            read.extend(looked.iter().map(|o| FactKey::Object(o.card)));
            let mut write = BTreeSet::from([FactKey::Libraries]);
            if let ProposedEvent::PartitionLibraryTop {
                destination: mtg_contracts::kir::LibraryPartitionDestination::Graveyard,
                selected,
                ..
            } = event
            {
                write.extend(selected.iter().map(|o| FactKey::Object(o.card)));
            }
            (read, write)
        }
        ProposedEvent::RevealFromHand { objects, .. } => {
            let keys: BTreeSet<_> = objects.iter().map(|o| FactKey::Object(o.card)).collect();
            (keys, BTreeSet::new())
        }
        ProposedEvent::ShuffleLibrary { .. } | ProposedEvent::Setup { .. } => {
            let keys = BTreeSet::from([FactKey::Libraries, FactKey::Turn]);
            (keys.clone(), keys)
        }
        ProposedEvent::CreateEffect { .. }
        | ProposedEvent::Damage { .. }
        | ProposedEvent::CleanupEffects => {
            let keys = BTreeSet::from([
                FactKey::Effects,
                FactKey::AllDamage,
                FactKey::Turn,
                FactKey::Libraries,
            ]);
            (keys.clone(), keys)
        }
        ProposedEvent::GainLife { player, .. } | ProposedEvent::LoseLife { player, .. } => {
            let keys = BTreeSet::from([FactKey::Life(*player)]);
            (keys.clone(), keys)
        }
        ProposedEvent::CounterStackObject { target, .. } => {
            let keys = BTreeSet::from([FactKey::Stack(*target)]);
            (keys.clone(), keys)
        }
        ProposedEvent::Lose { player, reason } => {
            let mut keys = BTreeSet::from([FactKey::Life(*player)]);
            if *reason == PlayerLossReason::CommanderDamage {
                keys.insert(FactKey::CommanderDamage(*player));
            }
            (keys.clone(), keys)
        }
        ProposedEvent::DeclareAttackers { attacks } => {
            let mut keys = BTreeSet::from([FactKey::Turn]);
            keys.extend(attacks.iter().map(|(o, _, _)| FactKey::Object(o.card)));
            (keys.clone(), keys)
        }
        ProposedEvent::DeclareBlockers { blocks, .. } => {
            let mut keys = BTreeSet::from([FactKey::Turn]);
            for (b, a) in blocks {
                keys.insert(FactKey::Object(b.card));
                keys.insert(FactKey::Object(a.card));
            }
            (keys.clone(), keys)
        }
        ProposedEvent::DrawInstruction { player, .. } => {
            (BTreeSet::from([FactKey::Life(*player)]), BTreeSet::new())
        }
        ProposedEvent::DrawAttempt { player, .. } => {
            let mut keys = BTreeSet::from([FactKey::Life(*player), FactKey::Libraries]);
            keys.extend(game.top_library_card(*player).map(FactKey::Object));
            (keys.clone(), keys)
        }
        ProposedEvent::ClearDamage { objects, .. } => {
            let mut keys = BTreeSet::from([FactKey::AllDamage]);
            keys.extend(objects.iter().map(|o| FactKey::Object(o.card)));
            (keys.clone(), keys)
        }
        // CR 506.4: an "as long as it's attacking" effect ends.
        ProposedEvent::RemoveFromCombat { objects } => {
            let mut keys = BTreeSet::from([FactKey::Turn, FactKey::Effects]);
            keys.extend(objects.iter().map(|o| FactKey::Object(o.card)));
            (keys.clone(), keys)
        }
        ProposedEvent::Attach { object, target } => {
            let writes = BTreeSet::from([FactKey::Object(object.card)]);
            let mut reads = writes.clone();
            if let Some(target) = target {
                reads.insert(FactKey::Object(target.card));
            }
            (reads, writes)
        }
        ProposedEvent::DestroyPermanent { object }
        | ProposedEvent::StateBasedGraveyard { object, .. } => {
            let keys = BTreeSet::from([FactKey::Object(object.card)]);
            (keys.clone(), keys)
        }
        ProposedEvent::DiscardCard { object, player } => {
            let reads = BTreeSet::from([FactKey::Object(object.card), FactKey::Life(*player)]);
            (reads, BTreeSet::from([FactKey::Object(object.card)]))
        }
        ProposedEvent::Sacrifice { object, player } => {
            // Sacrifice checks the payer is live but writes only the object.
            // Distinct permanents of the same payer may move simultaneously.
            let reads = BTreeSet::from([FactKey::Object(object.card), FactKey::Life(*player)]);
            (reads, BTreeSet::from([FactKey::Object(object.card)]))
        }
        ProposedEvent::PutInOwnerLibrary { object, .. } => {
            let keys = BTreeSet::from([FactKey::Object(object.card), FactKey::Libraries]);
            (keys.clone(), keys)
        }

        ProposedEvent::Move {
            object,
            destination: Zone::Library { .. },
        } => {
            let keys = BTreeSet::from([FactKey::Object(object.card), FactKey::Libraries]);
            (keys.clone(), keys)
        }
        ProposedEvent::Move { object, .. } | ProposedEvent::LeaveGame { object, .. } => {
            let keys = BTreeSet::from([FactKey::Object(object.card)]);
            let mut reads = keys.clone();
            if let Some((_, Some(AttachmentHost::Object(target)))) =
                attachment_event(event, entries)
            {
                reads.insert(FactKey::Object(target.card));
            }
            // Zone membership is authoritative (CR 400.7). A battlefield Aura
            // moving to graveyard neither consumes nor changes library order.
            // Its SBA may coincide with a tucked token ceasing (704.5d/m).
            // Distinct identity removals commute (including departure cleanup).
            // They still read library order, rejecting composition with tuck.
            if game
                .current(*object)
                .is_ok_and(|o| matches!(o.zone, Zone::Library { .. }))
            {
                reads.insert(FactKey::Libraries);
            }
            (reads, keys)
        }
        ProposedEvent::Untap { object }
        | ProposedEvent::Tap { object }
        | ProposedEvent::RevealChoice { object, .. }
        | ProposedEvent::MarkExiled { object, .. }
        | ProposedEvent::ChangeFace { object, .. } => {
            let keys = BTreeSet::from([FactKey::Object(object.card)]);
            (keys.clone(), keys)
        }
        ProposedEvent::Mutate { object, spell, .. } => {
            let keys = BTreeSet::from([
                FactKey::Object(object.card),
                FactKey::Object(spell.card),
                FactKey::Effects,
            ]);
            (keys.clone(), keys)
        }
        // CR 702.26d, f, g: every member of the closure changes status, and
        // an "as long as" effect that reads one ends.
        ProposedEvent::PhaseOut { objects } => {
            let mut keys = BTreeSet::from([FactKey::Effects]);
            keys.extend(objects.iter().map(|object| FactKey::Object(object.card)));
            keys.extend(
                game.phase_out_members(objects)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(object, _)| FactKey::Object(object.card)),
            );
            (keys.clone(), keys)
        }
        ProposedEvent::AddMana { player, source, .. } => (
            BTreeSet::from([FactKey::Object(source.card), FactKey::Mana(*player)]),
            BTreeSet::from([FactKey::Mana(*player)]),
        ),
        ProposedEvent::Mark { holder, .. } | ProposedEvent::Unmark { holder, .. } => {
            let keys = BTreeSet::from([match holder {
                AttachmentHost::Object(object) => FactKey::Object(object.card),
                // CR 726.3: another player can lose it.
                AttachmentHost::Player { .. } => FactKey::Turn,
            }]);
            (keys.clone(), keys)
        }
        ProposedEvent::SetDayNight { .. } => {
            let keys = BTreeSet::from([FactKey::Turn]);
            (keys.clone(), keys)
        }
        ProposedEvent::ClearMana { player, .. } => {
            let keys = BTreeSet::from([FactKey::Mana(*player)]);
            (keys.clone(), keys)
        }
        ProposedEvent::PayManaSelected {
            player, spending, ..
        } => {
            let writes = BTreeSet::from([FactKey::Mana(*player)]);
            let mut reads = writes.clone();
            if spending.iter().any(|unit| unit.kind.rule.is_some())
                && let Ok(stack) = game.top()
            {
                reads.insert(FactKey::Stack(stack.id));
                if let Some(source) = stack.source {
                    reads.insert(FactKey::Object(source.card));
                }
            }
            (reads, writes)
        }
        ProposedEvent::LandPlayed { .. } => (
            BTreeSet::from([FactKey::Turn, FactKey::Effects]),
            BTreeSet::from([FactKey::Turn]),
        ),
        ProposedEvent::TurnTransition { .. } => {
            let keys = BTreeSet::from([FactKey::Turn]);
            (keys.clone(), keys)
        }
        ProposedEvent::ReverseManaActivation { receipt } => {
            let mut keys = BTreeSet::from([
                FactKey::Mana(receipt.player),
                FactKey::Object(receipt.source.object.card),
            ]);
            keys.extend(
                receipt
                    .credits
                    .iter()
                    .map(|credit| FactKey::Mana(credit.player)),
            );
            keys.extend(
                receipt
                    .written_taps
                    .iter()
                    .map(|tap| FactKey::Object(tap.object.card)),
            );
            if let Some(paid) = &receipt.chosen_sacrifice {
                keys.insert(FactKey::Object(paid.object.card));
            }
            keys.insert(FactKey::PendingTriggers);
            (keys.clone(), keys)
        }
    };
    // Use history is another incarnation-bound fact. Movement/reversal writes
    // are independent for distinct sources; turn entry clears the current set.
    let keys: Vec<_> = match event {
        ProposedEvent::Move { object, .. } | ProposedEvent::LeaveGame { object, .. } => {
            vec![FactKey::ActivationUse(object.card)]
        }
        ProposedEvent::ReverseManaActivation { receipt } => {
            let mut keys = vec![FactKey::ActivationUse(receipt.source.object.card)];
            if let Some(paid) = &receipt.chosen_sacrifice {
                keys.push(FactKey::ActivationUse(paid.object.card));
            }
            keys
        }
        ProposedEvent::TurnTransition { .. } => game
            .state
            .rules
            .activation_uses
            .iter()
            .map(|k| FactKey::ActivationUse(k.source.card))
            .collect(),
        _ => vec![],
    };
    reads.extend(keys.iter().copied());
    writes.extend(keys);
    (reads, writes)
}
/// CR 400.3, 701.24a,c: append order is immaterial only when each
/// destination is the object's own library and is immediately shuffled.
/// All replacements read the common prior.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
fn shuffle_append(game: &RulesTxn, children: &[EventGroup]) -> bool {
    let [EventGroup::Simultaneous { occurrences }, rest @ ..] = children else {
        return false;
    };
    let mut owners = BTreeSet::new();
    for child in rest {
        let EventGroup::Occurrence {
            proposed: ProposedEvent::ShuffleLibrary { player, .. },
        } = child
        else {
            return false;
        };
        if !owners.insert(*player) {
            return false;
        }
    }
    occurrences.iter().all(|event| {
        let ProposedEvent::Move {
            object,
            destination: Zone::Library { owner },
        } = event
        else {
            return false;
        };
        owners.contains(owner)
            && game
                .state
                .rules
                .cards
                .get(&object.card)
                .is_some_and(|card| card.owner == *owner)
            && game.current(*object).is_ok_and(|current| {
                current.present_on_battlefield()
                    || current.zone == Zone::Graveyard { owner: *owner }
            })
    })
}

fn collect<'a>(
    group: &'a EventGroup,
    game: &RulesTxn,
    depth: u32,
    limit: usize,
    out: &mut Vec<&'a ProposedEvent>,
    library_append: bool,
    (cause, entries): (&BatchCause, EntryOverrides<'_>),
) -> Result<(), String> {
    if depth > capacities::EVENT_GROUP_DEPTH {
        return Err("event group depth resource limit".into());
    }
    match group {
        EventGroup::Occurrence { proposed } => out.push(proposed),
        EventGroup::Ordered { children } => {
            if children.is_empty() || children.len() > limit {
                return Err("empty or oversized ordered group".into());
            }
            let shuffle_append = depth == 0
                && matches!(cause, BatchCause::Instruction { .. })
                && shuffle_append(game, children);
            for (index, child) in children.iter().enumerate() {
                collect(
                    child,
                    game,
                    depth + 1,
                    limit,
                    out,
                    shuffle_append && index == 0,
                    (cause, entries),
                )?;
            }
        }
        EventGroup::Simultaneous { occurrences } => {
            if occurrences.is_empty() || occurrences.len() > limit {
                return Err("empty or oversized simultaneous group".into());
            }
            // A departure removal wave is owned by multiplayer's existing
            // refresh boundary, after every losing owner's objects are absent.
            if occurrences
                .iter()
                .any(|e| matches!(e, ProposedEvent::LeaveGame { .. }))
                && occurrences
                    .iter()
                    .any(|e| !matches!(e, ProposedEvent::LeaveGame { .. }))
            {
                return Err("unsupported simultaneous departure/control dependency".into());
            }
            // CR 111.2, 608.2f: each member has its own occurrence. The
            // allocation cursor is internal. Every replacement and entrant
            // reads the common prior battlefield.
            let creation_wave = occurrences
                .iter()
                .all(|event| matches!(event, ProposedEvent::CreateTokens { .. }));
            if occurrences.len() > 1
                && occurrences.iter().any(|e| {
                    matches!(
                        e,
                        ProposedEvent::Setup { .. }
                            | ProposedEvent::CreateEffect { .. }
                            | ProposedEvent::Damage { .. }
                            | ProposedEvent::CleanupEffects
                            | ProposedEvent::ReverseManaActivation { .. }
                            | ProposedEvent::CounterStackObject { .. }
                            | ProposedEvent::ClearDamage { .. }
                            | ProposedEvent::RemoveFromCombat { .. }
                            | ProposedEvent::TurnTransition { .. }
                            | ProposedEvent::DeclareAttackers { .. }
                            | ProposedEvent::DeclareBlockers { .. }
                    ) || (!creation_wave && matches!(e, ProposedEvent::CreateTokens { .. }))
                })
            {
                return Err("global aggregate cannot compose simultaneously".into());
            }
            out.extend(occurrences);
            let mill_wave = occurrences
                .iter()
                .all(|event| matches!(event, ProposedEvent::Mill { .. }));
            // CR 401.4, 401.7: a single instruction may place several cards
            // at one depth, or on the bottom, at once. The occurrence order
            // fixes the result for each library. Mixed operations still
            // conflict.
            let place = |event: &ProposedEvent| match event {
                ProposedEvent::PutInOwnerLibrary { depth, .. } => Some(Some(*depth)),
                ProposedEvent::Move {
                    destination: Zone::Library { .. },
                    ..
                } => Some(None),
                _ => None,
            };
            let library_run = matches!(cause, BatchCause::Instruction { .. })
                && occurrences.iter().any(|e| place(e).is_some())
                && occurrences.iter().all(|e| match place(e) {
                    // CR 903.9b: a commander among them goes elsewhere.
                    None => matches!(e, ProposedEvent::Move { .. }),
                    at => at == occurrences.iter().find_map(place),
                });
            if !independent_footprints(occurrences.iter().map(|event| {
                let (mut reads, mut writes) = access(event, game, entries);
                // CR 726.4, 727.4: the same departure passes all unique
                // designations at once. Each changes only its own holder.
                if matches!(cause, BatchCause::Departure { .. })
                    && let ProposedEvent::Mark {
                        holder: AttachmentHost::Player { .. },
                        mark,
                        ..
                    } = event
                {
                    let key = FactKey::PlayerDesignation(mark.name);
                    reads.insert(key);
                    writes.remove(&FactKey::Turn);
                    writes.insert(key);
                }
                // CR 111.1: batch validation proves every part in order.
                // Only this pure wave may share the allocation cursor.
                if creation_wave {
                    reads.remove(&FactKey::TokenAllocation);
                    writes.remove(&FactKey::TokenAllocation);
                }
                // CR 701.17a: in a pure mill group, a member changes only its
                // own prefix. Any other kind of library operation retains the
                // global order dependency.
                if mill_wave && let ProposedEvent::Mill { player, .. } = event {
                    reads.remove(&FactKey::Libraries);
                    writes.remove(&FactKey::Libraries);
                    reads.insert(FactKey::Library(*player));
                    writes.insert(FactKey::Library(*player));
                }
                // CR 704.3: Saga sacrifice and player loss share the SBA
                // sweep. Sacrifice reads liveness from the common prior state.
                if *cause == BatchCause::StateBased
                    && let ProposedEvent::Sacrifice { player, .. } = event
                {
                    reads.remove(&FactKey::Life(*player));
                }
                if library_append || library_run {
                    // Only the shared library placement can overlap. Object
                    // writes remain distinct and commander choices still apply.
                    reads.remove(&FactKey::Libraries);
                    writes.remove(&FactKey::Libraries);
                }
                (reads, writes)
            })) {
                return Err("unsupported simultaneous read/write dependency".into());
            }
        }
    }
    if out.len() > limit {
        return Err("event occurrence resource limit".into());
    }
    Ok(())
}
