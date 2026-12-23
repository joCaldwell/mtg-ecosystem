//! Checked slots for the verbs using the resolving evaluator.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvaluatedVerb {
    Draw,
    GainLife,
    LoseLife,
    /// CR 119.5: a gain or loss of the difference to the stated total.
    SetLife,
    Damage,
    PutCounters,
    /// CR 701.34a: another counter of each kind already there.
    AddExistingCounters,
    Sacrifice,
    Discard,
    Mill,
    /// CR 401.2, 406.3: the top cards of a library move to exile face up.
    ExileLibraryTop,
    /// CR 611.2a-b: a permission to play exact exiled cards.
    GrantPlay,
    /// CR 608.2g: cast or play exact cards during resolution.
    Play,
    CreateTokens,
    /// CR 707.12: copies of cards, made in each card's zone.
    CopyCard,
    /// CR 400.3, 400.7: a zone change.
    Move,
    AdditionalLandPlays,
    TapStatus,
    /// CR 702.26b, d, g, h.
    PhaseOut,
    /// CR 701.12a-b.
    ExchangeControl,
    ClearStatus,
    Counter,
    Destroy,
    ChangeFace,
    Search,
    Shuffle,
    PartitionLibrary,
    /// CR 611.2c: a resolved continuous effect. Its step result is the set
    /// it captured; the evaluator does not perform it.
    Continuous,
    /// CR 122.1, 609.3: counters taken off one object. Its step result is
    /// the number removed; the evaluator does not perform it.
    RemoveCounters,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperandClass {
    Source,
    /// CR 201.5a: the object whose static grants the ability.
    Grantor,
    /// CR 301.5f, 303.4m: the object the source is attached to.
    Attached,
    Controller,
    Target,
    TargetRelation,
    EventPlayer,
    EventObject,
    EventStackObject,
    /// CR 603.2, 608.2h: the number the triggering event carried ("that much").
    EventAmount,
    ObjectRelation,
    Bound,
    PlayerDomain,
    Fixed,
    AnnouncedX,
    /// CR 601.2d: a target slot's announced share of a divided amount.
    DividedShare,
    Measure,
    StepResult,
    CostResult,
}

impl OperandClass {
    pub fn reference(reference: &Ref) -> Option<Self> {
        Some(match reference {
            Ref::Source => Self::Source,
            Ref::Grantor => Self::Grantor,
            Ref::AttachedTo => Self::Attached,
            Ref::Captured => Self::StepResult,
            Ref::Controller { .. } => Self::Controller,
            Ref::AttachedPlayer | Ref::ActivePlayer | Ref::Recipient | Ref::PickPlayer => {
                return None;
            }
            Ref::Target { .. } => Self::Target,
            Ref::EventPlayer { .. } => Self::EventPlayer,
            // CR 400.7f: the source's successor is found through the
            // triggering event, like an event object.
            Ref::EventObject { .. } | Ref::SourceSuccessor => Self::EventObject,
            Ref::EventStackObject => Self::EventStackObject,
            Ref::EventAmount => Self::EventAmount,
            Ref::BoundVar { .. } => Self::Bound,
            Ref::AnnouncedX => Self::AnnouncedX,
            Ref::DividedShare { .. } => Self::DividedShare,
            Ref::StepResult { .. } => Self::StepResult,
            Ref::CostResult { .. } | Ref::ChosenOpponent => Self::CostResult,
        })
    }

    pub fn player(player: &PlayerExpr) -> Option<Self> {
        match player {
            player if player.is_group() => Some(Self::PlayerDomain),
            PlayerExpr::Is { who } => Self::reference(who),
            PlayerExpr::ControllerOf { object } | PlayerExpr::OwnerOf { object } => {
                Self::reference(object).map(|class| match class {
                    Self::Target => Self::TargetRelation,
                    _ => Self::ObjectRelation,
                })
            }
            PlayerExpr::Where { players, .. } => Self::player(players),
            PlayerExpr::Union { members } => match members.as_slice() {
                [player] => Self::player(player),
                _ => Some(Self::PlayerDomain),
            },
            PlayerExpr::EachPlayer | PlayerExpr::OpponentsOf { .. } => Some(Self::PlayerDomain),
        }
    }

    pub fn amount(amount: &Amount) -> Option<Self> {
        match amount {
            Amount::Fixed { .. } => Some(Self::Fixed),
            Amount::Var { of } => Self::reference(of),
            _ => Some(Self::Measure),
        }
    }

    /// A set of objects: one referenced object, or a set computed when the
    /// step is performed (CR 608.2h).
    pub fn set(set: &SetExpr) -> Option<Self> {
        match set {
            SetExpr::One { object } => Self::reference(object),
            SetExpr::Matching { .. } | SetExpr::DamageSources { .. } => Some(Self::Measure),
            SetExpr::Pool { pool } => Self::reference(pool),
            SetExpr::Targets { .. } => Some(Self::Target),
            SetExpr::EventMembers { .. } => Some(Self::EventObject),
            SetExpr::Result { .. }
            | SetExpr::LiveResult { .. }
            | SetExpr::Captured {}
            | SetExpr::LinkedExile { .. }
            | SetExpr::TappedFor { .. } => Some(Self::StepResult),
            SetExpr::Revealed { .. } => Some(Self::Bound),
            // Each part is classified on its own (`sets`).
            SetExpr::Union { .. } => None,
        }
    }

    /// Every part of a set operand (CR 608.2c, 700.1).
    pub fn sets(set: &SetExpr) -> Vec<Option<Self>> {
        set.parts().iter().map(Self::set).collect()
    }

    /// One recipient part of a damage step (CR 120.2).
    pub fn recipient(to: &DamageTo) -> Option<Self> {
        match to {
            DamageTo::Ref { who } | DamageTo::Attacked { attacker: who } => Self::reference(who),
            DamageTo::Players { players } => Self::player(players),
            DamageTo::Objects { set } => Self::set(set),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuantityDomain {
    NonNegative,
    Positive,
    /// CR 107.1b: a life total can be set to a negative number.
    Signed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectUse {
    ActOnLiveIncarnation,
    ReadCurrentOrLastKnown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Absent {
    SkipMember,
    SkipVerb,
    Reject,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbsentReason {
    IllegalTarget,
    NotChosen,
    DepartedPlayer,
    /// The expression is defined and its condition selected no player.
    NoMatchingPlayer,
    NoEventMember,
    NotPerformed,
    /// CR 301.5f, 303.4m: the source is attached to no object.
    Unattached,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved<T> {
    Present(T),
    Absent(AbsentReason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Distribution {
    Single,
    EachSequential,
    EachSimultaneous,
    CollectThenSimultaneous,
}

pub struct OperandSlot {
    pub field: &'static str,
    pub accepts: &'static [OperandClass],
    pub quantity: Option<QuantityDomain>,
    pub absent: Absent,
}

impl OperandSlot {
    pub(super) fn check_class(&self, class: Option<OperandClass>) -> Result<(), KirError> {
        if class.is_some_and(|class| self.accepts.contains(&class)) {
            Ok(())
        } else {
            Err(KirError::Unaudited(format!(
                "unsupported {} operand",
                self.field
            )))
        }
    }
}

/// CR 603.7c, 701.8, 701.26, 702.26: a destroy, tap, untap or phase-out
/// step can read a checked capture as well as a singleton, simultaneous
/// targets or a battlefield query; `check/tap.rs` narrows the last three.
const BATTLEFIELD_SUBJECTS: OperandSlot = OperandSlot {
    field: "what",
    accepts: &[
        OperandClass::Source,
        OperandClass::Attached,
        OperandClass::Bound,
        OperandClass::Target,
        OperandClass::EventObject,
        OperandClass::Measure,
        OperandClass::StepResult,
    ],
    quantity: None,
    absent: Absent::SkipMember,
};

pub struct VerbSignature {
    pub verb: EvaluatedVerb,
    pub slots: &'static [OperandSlot],
    pub distribution: Distribution,
    pub object_result_read: ObjectUse,
    pub projections: &'static [StepRole],
}

const PLAYER_CLASSES: &[OperandClass] = &[
    OperandClass::Controller,
    OperandClass::Target,
    OperandClass::TargetRelation,
    OperandClass::EventPlayer,
    OperandClass::ObjectRelation,
    OperandClass::Bound,
    OperandClass::PlayerDomain,
    OperandClass::StepResult,
    OperandClass::CostResult,
];

const QUANTITY_CLASSES: &[OperandClass] = &[
    OperandClass::Fixed,
    OperandClass::AnnouncedX,
    OperandClass::DividedShare,
    // CR 705.2, 706.2: a number an enclosing random choice bound.
    OperandClass::Bound,
    OperandClass::Measure,
    OperandClass::StepResult,
    OperandClass::CostResult,
    OperandClass::EventAmount,
];

const fn quantity(domain: QuantityDomain) -> OperandSlot {
    OperandSlot {
        field: "amount",
        accepts: QUANTITY_CLASSES,
        quantity: Some(domain),
        absent: Absent::SkipVerb,
    }
}

const PLAYER: OperandSlot = OperandSlot {
    field: "player",
    accepts: PLAYER_CLASSES,
    quantity: None,
    absent: Absent::SkipVerb,
};
const PLAYER_AMOUNT: &[OperandSlot] = &[PLAYER, quantity(QuantityDomain::NonNegative)];

/// CR 120.1-120.3, 608.2h: the object that deals the damage, its recipients
/// and the amount. A source that left reads last-known information.
const DAMAGE_SLOTS: &[OperandSlot] = &[
    OperandSlot {
        field: "source",
        accepts: &[
            OperandClass::Source,
            OperandClass::Target,
            OperandClass::EventObject,
            OperandClass::Bound,
        ],
        quantity: None,
        absent: Absent::SkipVerb,
    },
    OperandSlot {
        field: "to",
        accepts: &[
            OperandClass::Source,
            OperandClass::Attached,
            OperandClass::Controller,
            OperandClass::Target,
            OperandClass::TargetRelation,
            OperandClass::EventPlayer,
            OperandClass::EventObject,
            OperandClass::ObjectRelation,
            OperandClass::Bound,
            OperandClass::PlayerDomain,
            OperandClass::Measure,
            OperandClass::StepResult,
            OperandClass::CostResult,
        ],
        quantity: None,
        absent: Absent::SkipMember,
    },
    quantity(QuantityDomain::Positive),
];

/// CR 122.1, 122.6: the permanents that receive counters and how many each.
const COUNTER_SLOTS: &[OperandSlot] = &[
    OperandSlot {
        field: "on",
        accepts: &[
            OperandClass::Source,
            OperandClass::Attached,
            OperandClass::Target,
            OperandClass::EventObject,
            OperandClass::Bound,
            OperandClass::Measure,
            OperandClass::StepResult,
            OperandClass::CostResult,
        ],
        quantity: None,
        absent: Absent::SkipMember,
    },
    quantity(QuantityDomain::Positive),
];

/// CR 701.34a, 701.10e, 122.1: the permanents and the players that get another
/// counter of each kind they already have, and how many more of each.
const EXISTING_COUNTER_SLOTS: &[OperandSlot] = &[
    OperandSlot {
        field: "on",
        accepts: &[OperandClass::Bound, OperandClass::Target],
        quantity: None,
        absent: Absent::SkipMember,
    },
    OperandSlot {
        field: "players",
        accepts: &[OperandClass::Bound],
        quantity: None,
        absent: Absent::SkipMember,
    },
    quantity(QuantityDomain::Positive),
];

/// CR 701.21a, 609.3: who sacrifices, how many and which permanents: one
/// designated permanent ("sacrifice it") or a choice among the permanents
/// that player controls.
const SACRIFICE_SLOTS: &[OperandSlot] = &[
    OperandSlot {
        field: "player",
        accepts: PLAYER_CLASSES,
        quantity: None,
        absent: Absent::SkipVerb,
    },
    quantity(QuantityDomain::Positive),
    OperandSlot {
        field: "what",
        accepts: &[
            OperandClass::Source,
            OperandClass::Grantor,
            OperandClass::EventObject,
            OperandClass::Measure,
            OperandClass::StepResult,
        ],
        quantity: None,
        absent: Absent::SkipMember,
    },
];

/// CR 400.3, 400.7, 608.2b-c: the objects that change zones and, for
/// battlefield entry, the player under whose control they enter (CR 110.2a).
/// Each object goes to its owner's zone; a new incarnation is never moved.
const MOVE_SLOTS: &[OperandSlot] = &[
    OperandSlot {
        field: "what",
        accepts: &[
            OperandClass::Source,
            OperandClass::Attached,
            OperandClass::Target,
            OperandClass::EventObject,
            OperandClass::Measure,
            OperandClass::StepResult,
            OperandClass::Bound,
        ],
        quantity: None,
        absent: Absent::SkipMember,
    },
    // CR 701.62a: a bound player is a manifest dread's actor; `audit_move`
    // admits it only for that action's face-down entry.
    OperandSlot {
        field: "controller",
        accepts: &[
            OperandClass::Controller,
            OperandClass::TargetRelation,
            OperandClass::ObjectRelation,
            OperandClass::Bound,
        ],
        quantity: None,
        absent: Absent::SkipVerb,
    },
];

const DRAW: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Draw,
    slots: PLAYER_AMOUNT,
    distribution: Distribution::EachSequential,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[StepRole::Amount, StepRole::Objects, StepRole::Player],
};
const GAIN: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::GainLife,
    slots: PLAYER_AMOUNT,
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[StepRole::Amount, StepRole::Player],
};
const LOSS: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::LoseLife,
    ..GAIN
};
const SET_LIFE: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::SetLife,
    slots: &[PLAYER, quantity(QuantityDomain::Signed)],
    projections: &[],
    ..GAIN
};
const DAMAGE: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Damage,
    slots: DAMAGE_SLOTS,
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[StepRole::Amount, StepRole::Objects, StepRole::Player],
};
const COUNTERS: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::PutCounters,
    slots: COUNTER_SLOTS,
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[StepRole::Amount, StepRole::Objects],
};
/// CR 701.34a: one simultaneous placement over every chosen permanent and
/// player; a later step reads no result of it.
const EXISTING_COUNTERS: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::AddExistingCounters,
    slots: EXISTING_COUNTER_SLOTS,
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[],
};
const MILL: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Mill,
    slots: PLAYER_AMOUNT,
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ReadCurrentOrLastKnown,
    projections: &[StepRole::Amount, StepRole::Objects, StepRole::Player],
};
/// CR 401.2, 406.3, 400.7: the library prefix moves to exile together; the
/// public successors are the step's result.
const EXILE_LIBRARY_TOP: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::ExileLibraryTop,
    ..MILL
};
/// CR 608.2g, 400.7: the live cards the controller may cast or play now.
/// CR 702.62a: the source is the exiled card itself while it stays exiled.
const PLAY: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Play,
    slots: &[OperandSlot {
        field: "what",
        accepts: &[
            OperandClass::Source,
            OperandClass::StepResult,
            OperandClass::Target,
            OperandClass::Measure,
            OperandClass::ObjectRelation,
            OperandClass::Bound,
        ],
        quantity: None,
        absent: Absent::SkipVerb,
    }],
    distribution: Distribution::Single,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[StepRole::Objects],
};
/// CR 611.2a-b, 400.7: the exact live exiled successors a prior step of the
/// same instruction sequence produced. The controller is the permitted player.
const GRANT_PLAY: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::GrantPlay,
    slots: &[OperandSlot {
        field: "what",
        accepts: &[
            OperandClass::StepResult,
            OperandClass::Target,
            OperandClass::Measure,
        ],
        quantity: None,
        absent: Absent::SkipVerb,
    }],
    distribution: Distribution::Single,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[],
};
const DISCARD: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Discard,
    distribution: Distribution::CollectThenSimultaneous,
    ..MILL
};
/// CR 400.7, 608.2c: the moved objects and their number. Characteristics of
/// a moved card are its public successor's or its last-known ones.
const MOVE: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Move,
    slots: MOVE_SLOTS,
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ReadCurrentOrLastKnown,
    projections: &[StepRole::Amount, StepRole::Objects],
};
const TAP_STATUS: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::TapStatus,
    slots: &[BATTLEFIELD_SUBJECTS],
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[StepRole::Amount, StepRole::Objects],
};
/// CR 702.26b, d, g, h: the selected permanents phase out together.
const PHASE_OUT: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::PhaseOut,
    projections: &[],
    ..TAP_STATUS
};
/// CR 701.12a: both permanents change controller together, or neither.
const EXCHANGE_CONTROL: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::ExchangeControl,
    ..PHASE_OUT
};
const CLEAR_STATUS: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::ClearStatus,
    ..PHASE_OUT
};
/// CR 701.8a, 608.2h: the permanents the destruction moved off the
/// battlefield and their number, read by last-known information.
const DESTROY: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Destroy,
    slots: &[BATTLEFIELD_SUBJECTS],
    object_result_read: ObjectUse::ReadCurrentOrLastKnown,
    projections: &[StepRole::Amount, StepRole::Objects],
    ..TAP_STATUS
};
/// CR 608.2c, 611.2c: a continuous step's objects are the battlefield
/// incarnations its effect captured, phased-out permanents excluded
/// (CR 702.26e). It has no evaluated operands.
const CONTINUOUS: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Continuous,
    slots: &[],
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[StepRole::Objects],
};
/// CR 608.2c, 609.3: how many counters of one kind one object lost.
const REMOVE_COUNTERS: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::RemoveCounters,
    distribution: Distribution::Single,
    projections: &[StepRole::Amount],
    ..CONTINUOUS
};
const CHANGE_FACE: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::ChangeFace,
    projections: &[],
    slots: &[OperandSlot {
        accepts: &[OperandClass::Source],
        ..BATTLEFIELD_SUBJECTS
    }],
    distribution: Distribution::Single,
    ..TAP_STATUS
};
const COUNTER: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Counter,
    slots: &[OperandSlot {
        accepts: &[OperandClass::Target, OperandClass::EventStackObject],
        ..BATTLEFIELD_SUBJECTS
    }],
    ..CHANGE_FACE
};
const LIBRARY_ACTOR: OperandSlot = OperandSlot {
    accepts: &[
        OperandClass::Controller,
        OperandClass::Target,
        OperandClass::TargetRelation,
    ],
    ..PLAYER_AMOUNT[0]
};
const SHUFFLE: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Shuffle,
    slots: &[OperandSlot {
        accepts: &[
            OperandClass::Controller,
            OperandClass::Target,
            OperandClass::TargetRelation,
            OperandClass::ObjectRelation,
        ],
        ..LIBRARY_ACTOR
    }],
    ..CHANGE_FACE
};
const SEARCH: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Search,
    slots: &[LIBRARY_ACTOR, quantity(QuantityDomain::Positive)],
    distribution: Distribution::CollectThenSimultaneous,
    ..SHUFFLE
};
// CR 400.3, 608.2d: a player returns cards from their own graveyard.
// audit_selection proves the bound actor is the chosen opponent.
const GRAVEYARD_RETURN: VerbSignature = VerbSignature {
    slots: &[
        OperandSlot {
            accepts: &[OperandClass::Controller, OperandClass::Bound],
            ..LIBRARY_ACTOR
        },
        quantity(QuantityDomain::Positive),
    ],
    ..SEARCH
};
const SEARCH_ENTRY: VerbSignature = VerbSignature {
    projections: &[StepRole::Objects],
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    ..SEARCH
};
/// CR 101.4, 608.2f: each player, or each opponent, searches or shuffles
/// their own library, one after another in APNAP order.
const LIBRARY_GROUP: OperandSlot = OperandSlot {
    accepts: &[OperandClass::PlayerDomain],
    ..LIBRARY_ACTOR
};
const SHUFFLE_GROUP: VerbSignature = VerbSignature {
    slots: &[LIBRARY_GROUP],
    distribution: Distribution::EachSequential,
    ..SHUFFLE
};
const SEARCH_GROUP: VerbSignature = VerbSignature {
    slots: &[LIBRARY_GROUP, quantity(QuantityDomain::Positive)],
    ..SEARCH
};
const SEARCH_ENTRY_GROUP: VerbSignature = VerbSignature {
    slots: SEARCH_GROUP.slots,
    ..SEARCH_ENTRY
};

impl SearchSpec {
    /// CR 400.3: the chosen cards return to their owners' hands.
    pub(super) fn returns_from_graveyard(&self) -> bool {
        self.from == SelectionZone::Graveyard && self.to == Destination::OwnerHand
    }

    /// CR 400.7j, 701.23: where a later step finds the one card this puts in
    /// a public zone: found in a library and put onto the battlefield, or
    /// exiled face up from a hand. Grouped finds, split destinations and
    /// every other choice have no such result.
    pub fn result_zone(&self) -> Option<ResultZone> {
        if self.group.is_some() || self.maximum.as_fixed() != Some(&Quantity::from(1)) {
            return None;
        }
        match (&self.from, &self.to) {
            (SelectionZone::Library, Destination::Battlefield { .. }) => {
                Some(ResultZone::Battlefield)
            }
            (
                SelectionZone::Hand,
                Destination::Exile {
                    face_down: false, ..
                },
            ) => Some(ResultZone::Exile),
            _ => None,
        }
    }

    pub fn battlefield_result(&self) -> bool {
        self.result_zone() == Some(ResultZone::Battlefield)
    }
}

const PARTITION_LIBRARY: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::PartitionLibrary,
    slots: SEARCH.slots,
    ..SEARCH
};
const LAND_PLAYS: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::AdditionalLandPlays,
    slots: &[
        OperandSlot {
            accepts: &[OperandClass::Controller],
            ..PLAYER_AMOUNT[0]
        },
        OperandSlot {
            accepts: &[OperandClass::Fixed],
            ..quantity(QuantityDomain::Positive)
        },
    ],
    distribution: Distribution::Single,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[],
};
const SACRIFICE: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Sacrifice,
    slots: SACRIFICE_SLOTS,
    distribution: Distribution::CollectThenSimultaneous,
    // CR 608.2h: a sacrificed permanent is read as it last existed.
    object_result_read: ObjectUse::ReadCurrentOrLastKnown,
    projections: &[StepRole::Amount, StepRole::Objects, StepRole::Player],
};

/// CR 111.1-111.2, 608.2h: who creates the tokens and how many, read as the
/// step is performed. The creating player is the ability's controller, the
/// event's player, or the current or last-known controller of an announced
/// target or of the event's object.
const TOKEN_SLOTS: &[OperandSlot] = &[
    OperandSlot {
        field: "controller",
        accepts: &[
            OperandClass::Controller,
            OperandClass::Target,
            OperandClass::TargetRelation,
            OperandClass::EventPlayer,
            OperandClass::ObjectRelation,
            OperandClass::Bound,
            OperandClass::CostResult,
            OperandClass::PlayerDomain,
        ],
        quantity: None,
        absent: Absent::SkipVerb,
    },
    quantity(QuantityDomain::NonNegative),
];

/// CR 111.1, 614.1: the tokens the step created, however many a
/// replacement made.
const TOKENS: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::CreateTokens,
    slots: TOKEN_SLOTS,
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[StepRole::Objects],
};

/// CR 707.12, 608.2h: the cards an earlier step of the instruction (or the
/// source's linked exile) holds, and how many copies of each; the step's
/// objects are the copies.
const COPY_CARD: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::CopyCard,
    slots: &[
        OperandSlot {
            field: "what",
            accepts: &[OperandClass::StepResult],
            quantity: None,
            absent: Absent::SkipVerb,
        },
        quantity(QuantityDomain::Positive),
    ],
    distribution: Distribution::Single,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[StepRole::Objects],
};

/// The operands of an evaluated verb, in signature slot order.
#[derive(Clone, Copy, Debug)]
pub enum Evaluated<'a> {
    PlayerAmount {
        player: &'a PlayerExpr,
        amount: &'a Amount,
    },
    /// CR 120.2, 120.4: each hit has its own amount.
    Damage {
        source: &'a Ref,
        hits: &'a [DamageHit],
    },
    /// CR 122.6, 608.2c: each part has its own recipients, kind and
    /// amount; the parts are one simultaneous placement.
    Counters {
        parts: &'a [CounterPart],
    },
    ExistingCounters {
        on: &'a SetExpr,
        players: Option<&'a PlayerExpr>,
        amount: &'a Amount,
    },
    Discard {
        player: &'a PlayerExpr,
        amount: Option<&'a Amount>,
        random: bool,
        what: Option<&'a SetExpr>,
    },
    Sacrifice {
        player: &'a PlayerExpr,
        /// `None`: every qualifying permanent, without a choice.
        count: Option<&'a Amount>,
        what: &'a SetExpr,
    },
    Tokens {
        controller: &'a PlayerExpr,
        parts: &'a [TokenPart],
        tapped: bool,
        attacking: Option<&'a AttackEntry>,
    },
    Move {
        what: &'a SetExpr,
        to: &'a Destination,
    },
    TapStatus {
        what: &'a SetExpr,
        tap: bool,
    },
    PhaseOut {
        what: &'a SetExpr,
    },
    ExchangeControl {
        what: &'a SetExpr,
    },
    ClearStatus {
        what: &'a SetExpr,
        status: ClearedStatus,
    },
    Destroy {
        what: &'a SetExpr,
        regeneration_forbidden: bool,
    },
    ChangeFace {
        what: &'a Ref,
        change: FaceChange,
    },
    Counter {
        what: &'a Ref,
    },
    Shuffle {
        player: &'a PlayerExpr,
    },
    Search {
        player: &'a PlayerExpr,
        search: &'a SearchSpec,
    },
    PartitionLibrary {
        player: &'a PlayerExpr,
        amount: &'a Amount,
        destination: LibraryPartitionDestination,
    },
    GrantPlay {
        what: &'a SetExpr,
        action: PlayAction,
        cost: Option<&'a PermissionCost>,
        spend: Option<SpendAs>,
        until: &'a Until,
    },
    Play {
        what: &'a SetExpr,
        action: PlayAction,
        spell: &'a Pred,
        cost: &'a PlayCost,
        any_number: bool,
    },
    CopyCard {
        what: &'a SetExpr,
        count: &'a Amount,
    },
}

impl<'a> Evaluated<'a> {
    /// The quantity read at step start, when the verb names one. Damage
    /// names one per hit. Counters and tokens each name one per part
    /// and therefore have no single amount here.
    pub fn amount(&self) -> Option<&'a Amount> {
        match *self {
            Self::ExistingCounters { amount, .. } if amount.reads_held_kind() => None,
            Self::PlayerAmount { amount, .. }
            | Self::ExistingCounters { amount, .. }
            | Self::CopyCard { count: amount, .. }
            | Self::PartitionLibrary { amount, .. } => Some(amount),
            Self::Discard { amount, .. } | Self::Sacrifice { count: amount, .. } => amount,
            Self::Search { search, .. } => Some(&search.maximum),
            Self::Move { .. }
            | Self::TapStatus { .. }
            | Self::PhaseOut { .. }
            | Self::ExchangeControl { .. }
            | Self::ClearStatus { .. }
            | Self::Destroy { .. }
            | Self::ChangeFace { .. }
            | Self::Counter { .. }
            | Self::Shuffle { .. }
            | Self::GrantPlay { .. }
            | Self::Damage { .. }
            | Self::Counters { .. }
            | Self::Tokens { .. }
            | Self::Play { .. } => None,
        }
    }

    /// CR 701.21a: "sacrifice it" names one exact permanent instead of a
    /// choice among the player's permanents.
    pub fn designated(&self) -> Option<&'a Ref> {
        match *self {
            Self::Sacrifice {
                what: SetExpr::One { object },
                ..
            } => Some(object),
            _ => None,
        }
    }

    /// Each slot with the classes of the operands it holds, in slot order.
    pub fn classes(
        &self,
        signature: &'static VerbSignature,
    ) -> Vec<(&'static OperandSlot, Option<OperandClass>)> {
        let slot = |index: usize| &signature.slots[index];
        match *self {
            Self::PlayerAmount { player, amount }
            | Self::PartitionLibrary { player, amount, .. }
            | Self::Search {
                player,
                search: SearchSpec {
                    maximum: amount, ..
                },
            } => vec![
                (slot(0), OperandClass::player(player)),
                (slot(1), OperandClass::amount(amount)),
            ],
            Self::Shuffle { player } => vec![(slot(0), OperandClass::player(player))],
            Self::TapStatus { what, .. }
            | Self::PhaseOut { what }
            | Self::ExchangeControl { what }
            | Self::ClearStatus { what, .. }
            | Self::Destroy { what, .. } => OperandClass::sets(what)
                .into_iter()
                .map(|class| (slot(0), class))
                .collect(),
            Self::GrantPlay { what, .. } | Self::Play { what, .. } => {
                vec![(slot(0), OperandClass::set(what))]
            }
            Self::CopyCard { what, count } => vec![
                (slot(0), OperandClass::set(what)),
                (slot(1), OperandClass::amount(count)),
            ],
            Self::ChangeFace { what, .. } | Self::Counter { what } => {
                vec![(slot(0), OperandClass::reference(what))]
            }
            Self::Discard { player, amount, .. } => {
                let mut out = vec![(slot(0), OperandClass::player(player))];
                if let Some(amount) = amount {
                    out.push((slot(1), OperandClass::amount(amount)));
                }
                out
            }
            Self::Damage { source, hits } => {
                let mut out = vec![(slot(0), OperandClass::reference(source))];
                for hit in hits {
                    out.extend(
                        hit.to
                            .iter()
                            .map(|to| (slot(1), OperandClass::recipient(to))),
                    );
                    out.push((slot(2), OperandClass::amount(&hit.amount)));
                }
                out
            }
            Self::Counters { parts } => parts
                .iter()
                .flat_map(|part| {
                    [
                        (slot(0), OperandClass::set(&part.on)),
                        (slot(1), OperandClass::amount(&part.amount)),
                    ]
                })
                .collect(),
            Self::ExistingCounters {
                on,
                players,
                amount,
            } => {
                let mut slots = vec![(slot(0), OperandClass::set(on))];
                if let Some(player) = players {
                    slots.push((slot(1), OperandClass::player(player)));
                    slots.push((slot(2), OperandClass::amount(amount)));
                }
                slots
            }
            Self::Tokens {
                controller, parts, ..
            } => std::iter::once((slot(0), OperandClass::player(controller)))
                .chain(
                    parts
                        .iter()
                        .map(|part| (slot(1), OperandClass::amount(&part.count))),
                )
                .collect(),
            Self::Move { what, to } => {
                let mut out: Vec<_> = OperandClass::sets(what)
                    .into_iter()
                    .map(|class| (slot(0), class))
                    .collect();
                if let Destination::Battlefield { controller, .. }
                | Destination::BattlefieldWithEffects { controller, .. } = to
                {
                    out.push((slot(1), OperandClass::player(controller)));
                }
                out
            }
            Self::Sacrifice {
                player,
                count,
                what,
                ..
            } => [
                Some((slot(0), OperandClass::player(player))),
                count.map(|count| (slot(1), OperandClass::amount(count))),
                Some((slot(2), OperandClass::set(what))),
            ]
            .into_iter()
            .flatten()
            .collect(),
        }
    }
}

impl Verb {
    /// CR 611.2e: the move of a target, or of the card an event's object
    /// became, creates these fixed changes on its actual entrant.
    pub fn entry_changes(&self) -> Option<&[Change]> {
        match self {
            Self::Move {
                what:
                    SetExpr::One {
                        object:
                            Ref::Target { .. }
                            | Ref::EventObject {
                                role: EventObjectRole::ZoneChangeSuccessor,
                            },
                    },
                to: Destination::BattlefieldWithEffects { changes, .. },
            } if !changes.is_empty() => Some(changes),
            _ => None,
        }
    }

    /// CR 611.2c: inside a distributed sequence, an effect on objects
    /// created for this member reads the producing step at its own ordinal.
    pub fn member_result_step(&self) -> Option<u32> {
        match self {
            Self::Continuous(Lasting {
                hold: Fixed { what, .. },
                ..
            })
            | Self::SetCombatRules {
                affects: CombatScope::Target { target: what },
                ..
            } => match what {
                SetExpr::Pool {
                    pool:
                        Ref::StepResult {
                            step,
                            role: StepRole::Objects,
                        },
                } => Some(*step),
                _ => None,
            },
            _ => None,
        }
    }

    /// CR 608.2n, 701.24c: in a spell's program, the resolving spell's own
    /// departure from the stack (a shuffle into its owner's library or
    /// "exile [this spell]"). The executes tier and the core kernel route
    /// both read it, each with its own "this is a spell" fact; elsewhere a
    /// source's exile is the ordinary evaluated movement.
    pub fn spell_departure(&self) -> Option<&Destination> {
        match self {
            Self::Move {
                what: SetExpr::One {
                    object: Ref::Source,
                },
                to: to @ (Destination::OwnerLibraryShuffled | Destination::Exile { .. }),
            } => Some(to),
            _ => None,
        }
    }

    /// The signature and operands of a verb the resolving evaluator performs.
    pub fn evaluated(&self) -> Option<(&'static VerbSignature, Evaluated<'_>)> {
        match self {
            Self::AdditionalLandPlays { player, amount } => {
                Some((&LAND_PLAYS, Evaluated::PlayerAmount { player, amount }))
            }
            Self::Tap { what } | Self::Untap { what } => Some((
                &TAP_STATUS,
                Evaluated::TapStatus {
                    what,
                    tap: matches!(self, Self::Tap { .. }),
                },
            )),
            Self::PhaseOut { what } => Some((&PHASE_OUT, Evaluated::PhaseOut { what })),
            Self::ExchangeControl { what } => {
                Some((&EXCHANGE_CONTROL, Evaluated::ExchangeControl { what }))
            }
            Self::ClearStatus { what, status } => Some((
                &CLEAR_STATUS,
                Evaluated::ClearStatus {
                    what,
                    status: *status,
                },
            )),
            Self::Destroy {
                what,
                regeneration_forbidden,
            } => Some((
                &DESTROY,
                Evaluated::Destroy {
                    what,
                    regeneration_forbidden: *regeneration_forbidden,
                },
            )),
            Self::ChangeFace { what, change } => Some((
                &CHANGE_FACE,
                Evaluated::ChangeFace {
                    what,
                    change: *change,
                },
            )),
            Self::Counter { what } => Some((&COUNTER, Evaluated::Counter { what })),
            Self::Shuffle { player } => Some((
                if player.is_group() {
                    &SHUFFLE_GROUP
                } else {
                    &SHUFFLE
                },
                Evaluated::Shuffle { player },
            )),
            Self::Search { player, search } => {
                let signature = match (search.result_zone().is_some(), player.is_group()) {
                    (true, false) => &SEARCH_ENTRY,
                    (false, false) if search.returns_from_graveyard() => &GRAVEYARD_RETURN,
                    (false, false) => &SEARCH,
                    (true, true) => &SEARCH_ENTRY_GROUP,
                    (false, true) => &SEARCH_GROUP,
                };
                Some((signature, Evaluated::Search { player, search }))
            }
            Self::PartitionLibraryTop {
                player,
                amount,
                destination,
            } => Some((
                &PARTITION_LIBRARY,
                Evaluated::PartitionLibrary {
                    player,
                    amount,
                    destination: *destination,
                },
            )),
            Self::Mill { player, amount } => {
                Some((&MILL, Evaluated::PlayerAmount { player, amount }))
            }
            Self::ExileLibraryTop { player, amount, .. } => Some((
                &EXILE_LIBRARY_TOP,
                Evaluated::PlayerAmount { player, amount },
            )),
            Self::Play {
                what,
                action,
                spell,
                cost,
                any_number,
                ..
            } => Some((
                &PLAY,
                Evaluated::Play {
                    what,
                    action: *action,
                    spell,
                    cost,
                    any_number: *any_number,
                },
            )),
            Self::CopyCard { what, count } => {
                Some((&COPY_CARD, Evaluated::CopyCard { what, count }))
            }
            Self::GrantPlay {
                what,
                action,
                cost,
                spend,
                until,
            } => Some((
                &GRANT_PLAY,
                Evaluated::GrantPlay {
                    what,
                    action: *action,
                    cost: cost.as_ref(),
                    spend: *spend,
                    until,
                },
            )),
            // CR 608.2n: spell_departure handles the resolving spell
            // before evaluation. An ability moves its source normally.
            Self::Move { what, to } => Some((&MOVE, Evaluated::Move { what, to })),
            Self::Discard {
                player,
                amount,
                random,
                what,
            } => Some((
                &DISCARD,
                Evaluated::Discard {
                    player,
                    amount: amount.as_ref(),
                    random: *random,
                    what: what.as_ref(),
                },
            )),
            Self::Draw { player, amount } => {
                Some((&DRAW, Evaluated::PlayerAmount { player, amount }))
            }
            Self::GainLife { player, amount } => {
                Some((&GAIN, Evaluated::PlayerAmount { player, amount }))
            }
            Self::LoseLife { player, amount } => {
                Some((&LOSS, Evaluated::PlayerAmount { player, amount }))
            }
            Self::SetLife { player, amount } => {
                Some((&SET_LIFE, Evaluated::PlayerAmount { player, amount }))
            }
            Self::Damage { source, hits } => Some((&DAMAGE, Evaluated::Damage { source, hits })),
            Self::PutCounters { parts } => Some((&COUNTERS, Evaluated::Counters { parts })),
            Self::AddExistingCounters {
                on,
                players,
                amount,
            } => Some((
                &EXISTING_COUNTERS,
                Evaluated::ExistingCounters {
                    on,
                    players: players.as_ref(),
                    amount,
                },
            )),
            Self::Sacrifice {
                player,
                count,
                what,
            } => Some((
                &SACRIFICE,
                Evaluated::Sacrifice {
                    player,
                    count: count.as_ref(),
                    what,
                },
            )),
            Self::CreateTokens {
                controller,
                parts,
                tapped,
                attacking,
            } => Some((
                &TOKENS,
                Evaluated::Tokens {
                    controller,
                    parts,
                    tapped: *tapped,
                    attacking: attacking.as_ref(),
                },
            )),
            _ => None,
        }
    }

    pub fn is_evaluated(&self) -> bool {
        self.evaluated().is_some()
    }
}

/// The leaf that supplies one unambiguous projection within a Seq sibling.
/// Stage 1 allows a direct action or a single guarded body.
pub fn step_producer(node: &Node) -> Option<(&'static VerbSignature, Option<u32>)> {
    let (verb, child) = step_producer_verb(node)?;
    Some((producer_signature(verb)?, child))
}

/// CR 609.3, 701.9, 701.21: these group actions settle a player
/// projection even when nobody can act. An admitted destination redirect
/// preserves the discard or sacrifice action (CR 614.6).
pub fn group_movement_player(verb: &Verb) -> Option<&PlayerExpr> {
    let (player, amount) = match verb {
        Verb::Discard {
            player,
            amount,
            random: false,
            what: None,
        } => (player, amount),
        Verb::Sacrifice {
            player,
            count,
            what:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    ..
                },
        } => (player, count),
        _ => return None,
    };
    (amount.as_ref().and_then(Amount::as_fixed) == Some(&Quantity::from(1))
        && (*player == PlayerExpr::EachPlayer || player.is_opponents_of_you()))
    .then_some(player)
}

/// CR 608.2e–f: the straight-line player bodies the executor can perform
/// one action at a time, across all members. A draw's count, settled by
/// an earlier step or read from the member, is fixed for every member
/// before the first of them draws in APNAP order (CR 121.2c, 608.2h).
pub fn distributes_player_actions(var: u32, body: &Node) -> bool {
    let member = |player: &PlayerExpr| matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } } if *id == var);
    let attacks_member = |attack: &Option<AttackEntry>| {
        matches!(attack,
            Some(AttackEntry::Player { player: Ref::BoundVar { id } }
                | AttackEntry::Chosen { player: Some(Ref::BoundVar { id }) }) if *id == var)
    };
    let steps = match body {
        Node::Seq(steps) => steps.as_slice(),
        body => std::slice::from_ref(body),
    };
    !steps.is_empty()
        && steps.iter().all(|step| {
            let Node::Do(verb) = step else { return false };
            match verb {
                // CR 608.2c: each member creates its tokens, or you create
                // tokens attacking that member or their planeswalker (CR 508.4).
                Verb::CreateTokens {
                    controller,
                    parts,
                    attacking,
                    ..
                } if parts.iter().all(|part| matches!(part.token, TokenSpec::Recipe(_))) => member(controller) || controller.is_you() && attacks_member(attacking),
                Verb::CreateTokens { controller, parts, attacking, .. } if matches!(TokenPart::sole_copy(parts), Some(TokenSpec::Copy { original: Ref::Source, .. })) =>
                    controller.is_you() && (attacking.is_none() || matches!(attacking,
                        Some(AttackEntry::Chosen { player: Some(Ref::BoundVar { id }) }) if *id == var)),
                // Only source copies report separate object sets by member.
                // The ordinary projection walk also requires dominance.
                Verb::SetCombatRules { .. } | Verb::Continuous(_) =>
                    verb.member_result_step().and_then(|step| steps.get(step as usize)).is_some_and(|step|
                        matches!(step, Node::Do(Verb::CreateTokens { parts, .. }) if TokenPart::sole_copy(parts).is_some())),
                // CR 702.144a, 707.10: the member copies the spell.
                Verb::CopyStackObject { copier, .. } => member(copier),
                // CR 121.2c, 608.2h: each member's count is read before
                // the first draw; the members then draw in APNAP order.
                Verb::Draw { player, amount } => {
                    member(player)
                        && (settled_player_quantity(amount)
                            || super::check::member_amount(var, amount))
                }
                Verb::Discard { player, amount, .. }
                | Verb::Sacrifice {
                    player,
                    count: amount,
                    ..
                } => {
                    member(player)
                        && amount
                            .as_ref()
                            .is_none_or(|amount| amount.as_fixed().is_some())
                }
                // CR 120.3, 608.2h: once a hit's amount reads the member,
                // the step is read once per member, so every hit deals its
                // amount only to that member and what they control.
                Verb::Damage { hits, .. } => {
                    hits.iter().all(|hit| hit.amount.as_fixed().is_some())
                        || hits.iter().all(|hit| {
                            (hit.amount.as_fixed().is_some()
                                || super::check::member_amount(var, &hit.amount))
                                && hit.to.iter().all(|to| member_recipient(var, to))
                        })
                }
                Verb::LoseLife { player, amount } | Verb::SetLife { player, amount } => {
                    member(player)
                        && (amount.as_fixed().is_some() || super::check::member_amount(var, amount))
                }
                Verb::GainLife { player, amount } | Verb::Mill { player, amount, .. } => {
                    member(player) && amount.as_fixed().is_some()
                }
                _ => false,
            }
        })
        && steps
            .iter()
            .filter(|step| matches!(step, Node::Do(Verb::CreateTokens { .. })))
            .count()
            <= 1
}

/// CR 120.3, 608.2f, 608.2h: the object bodies the executor performs as
/// one simultaneous event with one reader per member: damage the member
/// deals, each hit's amount fixed or read from that member; your fixed
/// number of token copies of the member (CR 707.2); or the member's return
/// to the battlefield under its owner's control (CR 110.2a). Every other
/// object body is performed member by member.
pub fn distributes_object_actions(var: u32, body: &Node) -> bool {
    let member = |original: &Ref| matches!(original, Ref::BoundVar { id } if *id == var);
    match body {
        Node::Do(Verb::Move {
            what: SetExpr::One { object },
            to:
                Destination::Battlefield {
                    face_down: None,
                    controller: PlayerExpr::OwnerOf { object: owner },
                    counters,
                    ..
                },
        }) => member(object) && member(owner) && counters.is_empty(),
        Node::Do(Verb::Damage {
            source: Ref::BoundVar { id },
            hits,
        }) => {
            *id == var
                && !hits.is_empty()
                && hits.iter().all(|hit| {
                    hit.amount.as_fixed().is_some() || super::check::member_amount(var, &hit.amount)
                })
        }
        Node::Do(Verb::CreateTokens {
            controller,
            parts,
            tapped: false,
            attacking: None,
        }) => {
            controller.is_you()
                && matches!(parts.as_slice(), [TokenPart { count, token: TokenSpec::Copy { original, .. } }]
                    if count.as_fixed().is_some() && member(original))
        }
        _ => false,
    }
}

/// A damage recipient that is the member bound as `var`, or the
/// permanents that member controls.
fn member_recipient(var: u32, to: &DamageTo) -> bool {
    let member = PlayerExpr::Is {
        who: Ref::BoundVar { id: var },
    };
    match to {
        DamageTo::Attacked { .. } => false,
        DamageTo::Ref {
            who: Ref::BoundVar { id },
        } => *id == var,
        DamageTo::Objects {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
        } => filter
            .0
            .iter()
            .any(|atom| matches!(atom, Atom::ControlledBy { player } if *player == member)),
        _ => false,
    }
}

fn settled_player_quantity(amount: &Amount) -> bool {
    match amount {
        Amount::Fixed { .. }
        | Amount::Var {
            of:
                Ref::StepResult {
                    role: StepRole::Amount,
                    ..
                },
        } => true,
        Amount::Difference {
            minuend,
            subtrahend,
        } => settled_player_quantity(minuend) && settled_player_quantity(subtrahend),
        _ => false,
    }
}

/// The signature whose projections a step of `verb` records: an evaluated
/// verb's, a continuous effect's captured set, or the counters of one kind
/// one object lost.
pub fn producer_signature(verb: &Verb) -> Option<&'static VerbSignature> {
    match verb {
        Verb::Continuous(_) => Some(&CONTINUOUS),
        Verb::RemoveCounters {
            from: SetExpr::One { .. },
            counter: Some(_),
            ..
        } => Some(&REMOVE_COUNTERS),
        verb => Some(verb.evaluated()?.0),
    }
}

pub fn step_producer_verb(node: &Node) -> Option<(&Verb, Option<u32>)> {
    match node {
        Node::Do(verb) => Some((verb, None)),
        Node::Choose { body, .. } if node.tap_choice().is_some() => Some((body.verb()?, Some(0))),
        Node::Optional { node, .. }
        | Node::IfPays { node, .. }
        | Node::If {
            then: node,
            otherwise: None,
            ..
        } => Some((node.verb()?, Some(0))),
        _ => None,
    }
}

/// Why an instruction cannot be the event of a "When you do" trigger
/// ([`performed_producer`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerformedRejection {
    /// Not a direct or optional action: a payment's decision is
    /// [`super::ReflexiveWhen::Paid`]'s event (CR 118.12, 603.12a).
    Producer,
    /// The verb's result amount has not been checked to count its action.
    Verb,
    /// Not the ability controller's own action.
    Actor,
}

impl PerformedRejection {
    /// The checker's and the compiler's shared name.
    pub fn detail(self) -> &'static str {
        match self {
            Self::Producer => "reflexive trigger producer",
            Self::Verb => "reflexive trigger performed verb",
            Self::Actor => "reflexive trigger actor",
        }
    }
}

/// CR 400.7j: a singleton stays at most one through a return from exile.
fn singleton_movement(what: &SetExpr, earlier: &[Node]) -> bool {
    match what {
        SetExpr::One {
            object:
                Ref::Target { .. }
                | Ref::Source
                | Ref::EventObject {
                    role: EventObjectRole::ZoneChangeSuccessor,
                },
        } => true,
        SetExpr::LiveResult {
            step,
            zone: ResultZone::Exile,
            ..
        } => matches!(
            earlier.get(*step as usize).and_then(step_producer_verb),
            Some((
                Verb::Move {
                    what: SetExpr::One { .. },
                    to: Destination::Exile { .. }
                },
                _
            ))
        ),
        _ => false,
    }
}

/// CR 400.7j, 611.2c, 701.7: origins that can prove a complete
/// battlefield capture after resolution. The token controller is retained
/// as the creating effect's controller. Search keeps its own admission.
pub fn battlefield_producer(verb: &Verb, earlier: &[Node]) -> bool {
    match verb {
        Verb::Search { search, .. } => search.battlefield_result(),
        Verb::Move { what, to } => {
            move_result_zone(to) == Some(ResultZone::Battlefield)
                && singleton_movement(what, earlier)
        }
        Verb::CreateTokens { controller, .. } => controller.is_you(),
        _ => false,
    }
}

/// CR 400.7, 608.2f: a mass return, one move of every matching card
/// from a graveyard, a hand or exile onto the battlefield in one event.
/// A continuous effect may fix its live successors (CR 611.2c); other
/// readers keep [`battlefield_producer`].
pub fn mass_return(verb: &Verb) -> bool {
    matches!(
        verb,
        Verb::Move {
            what: SetExpr::Matching {
                zone: ZoneExpr::Graveyards
                    | ZoneExpr::Graveyard { .. }
                    | ZoneExpr::Hand { .. }
                    | ZoneExpr::Exile,
                ..
            },
            to,
        } if move_result_zone(to) == Some(ResultZone::Battlefield)
    )
}

/// CR 400.7j, 614.6: the public successor zone of a plain move.
/// Eligibility to read that successor is checked separately.
pub fn move_result_zone(to: &Destination) -> Option<ResultZone> {
    match to {
        Destination::Exile { .. } | Destination::ExileUntilSourceLeaves => Some(ResultZone::Exile),
        Destination::Battlefield { .. } => Some(ResultZone::Battlefield),
        _ => None,
    }
}

/// CR 111.1: a singular reference needs exactly one printed token.
pub fn single_token(parts: &[TokenPart]) -> bool {
    matches!(parts, [part] if part.count.as_fixed() == Some(&Quantity::from(1)))
}

/// What a later part of the same effect can find of a producing step's
/// objects ([`object_result`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectResult {
    /// At most one object, in a public zone (CR 400.7j).
    One,
    /// Possibly more than one object.
    Several,
    /// The step moved its object to a hidden zone (CR 400.7j).
    Hidden,
}

/// CR 400.7j, 608.2h: how many objects a later read of `verb`'s step finds,
/// and whether it can find them: a move of one object, one player's
/// discard or sacrifice of one, a destroy of one, one created token, or one
/// card exiled from the top of one library. `None` for a verb whose step
/// records no objects such a read may measure. The one rule for the
/// compiler and the checker.
pub fn object_result(verb: &Verb) -> Option<ObjectResult> {
    let one = |single: bool| {
        if single {
            ObjectResult::One
        } else {
            ObjectResult::Several
        }
    };
    let fixed_one =
        |amount: Option<&Amount>| amount.and_then(Amount::as_fixed) == Some(&Quantity::from(1));
    Some(match verb {
        Verb::Move { what, to } => match to {
            Destination::Exile { .. }
            | Destination::ExileUntilSourceLeaves
            | Destination::OwnerGraveyard
            | Destination::Battlefield { .. }
            | Destination::BattlefieldWithEffects { .. } => {
                one(matches!(what, SetExpr::One { .. }))
            }
            Destination::ExileLinkedToSource { .. }
            | Destination::OwnerHand
            | Destination::OwnerLibraryTop
            | Destination::OwnerLibraryBottom
            | Destination::OwnerLibraryNth { .. }
            | Destination::OwnerLibraryBottomRandom
            | Destination::OwnerLibraryShuffled => ObjectResult::Hidden,
            Destination::OneTappedRestOwnerHand => return None,
        },
        Verb::Tap { what } | Verb::Untap { what } | Verb::Destroy { what, .. } => {
            one(matches!(what, SetExpr::One { .. }))
        }
        Verb::Sacrifice { player, count, .. } => {
            one(!player.is_group() && fixed_one(count.as_ref()))
        }
        Verb::Discard {
            player,
            amount,
            what: None,
            ..
        } => one(!player.is_group() && fixed_one(amount.as_ref())),
        Verb::CreateTokens { parts, .. } => one(single_token(parts)),
        Verb::ExileLibraryTop {
            player,
            amount,
            until: None,
        } => one(!player.is_group() && fixed_one(Some(amount))),
        _ => return None,
    })
}

/// CR 603.12, 603.12a: the action `node` performs, when "When you do"
/// may read it as the trigger event: the ability controller's own direct
/// or optional action whose result amount counts how much of it happened.
/// The one rule for the compiler, the checker and core.
///
/// * Created tokens, however many a replacement made (CR 111.1, 614.1).
/// * Cards milled: as many as possible (CR 701.17b-c).
/// * Permanents sacrificed, a redirected one included (CR 701.21a, 614.6).
/// * Objects moved to exile or the battlefield: only those that reached
///   the verb's destination (CR 608.2c, 614.6).
///
/// Any other verb or destination rejects by name until its amount is
/// checked.
pub fn performed_producer(node: &Node) -> Result<&Verb, PerformedRejection> {
    let verb = match node {
        Node::Do(verb) => verb,
        Node::Optional {
            chooser,
            up_to: false,
            node,
        } => {
            let Node::Do(verb) = node.as_ref() else {
                return Err(PerformedRejection::Producer);
            };
            if !chooser.is_you() {
                return Err(PerformedRejection::Actor);
            }
            verb
        }
        _ => return Err(PerformedRejection::Producer),
    };
    let own = match verb {
        Verb::CreateTokens { controller, .. } => controller.is_you(),
        Verb::Mill { player, .. } | Verb::Sacrifice { player, .. } => player.is_you(),
        // CR 608.2c: the resolving ability's controller moves it.
        Verb::Move { to, .. } if move_result_zone(to).is_some() => true,
        _ => return Err(PerformedRejection::Verb),
    };
    if own {
        Ok(verb)
    } else {
        Err(PerformedRejection::Actor)
    }
}

/// CR 118.3, 608.2d, 701.26a: whether the resolving continuation decides,
/// before it offers "[a player] may [do something]", that `node` can be
/// started now. A player can't choose an impossible action, and an action
/// that can't be started records "can't" (CR 118.12). The one rule for the
/// compiler, the kernel checker and the core continuation (`performable`).
///
/// * A live player can draw from an empty library (CR 121.3), gain or lose
///   life (CR 119.3), and search, shuffle or look at a library (CR 701.23g,
///   701.24a, 701.22a). Mill needs the whole amount (CR 701.17b); discard
///   needs that many cards in hand (CR 118.3).
/// * Object verbs read their live operands: a target still legal
///   (CR 608.2b), an incarnation that still exists (CR 400.7), a permanent
///   that can change state (CR 701.26a-b, 122.1), a damage source and a
///   recipient (CR 120.1).
/// * A sacrifice (CR 701.21a): one player's, of one permanent the text
///   names, or that the player chooses from a battlefield set; as the whole
///   action, offered only while that player controls a candidate. A choice
///   whose object no later text reads is a resolution payment
///   ([`Node::IfPays`]).
/// * The source transforms only if it can (CR 701.27d-g).
/// * A continuous effect on one object (the source, a target or the event's
///   object), a copy included, needs that object and a copy's original
///   (CR 608.2b, 611.2c). A set of recipients is not offered.
/// * Tokens: one player's creation, of any amount the token audit admits;
///   not offered when it would create none.
/// * Proliferate: always possible, since choosing none is legal (CR
///   701.34a).
/// * A hidden-zone search is its own selection, not a separate yes/no
///   question that would reveal whether a hidden card matched (CR 402.3).
/// * A later step that moves an earlier step's result is decided once that
///   step is.
pub fn optional_feasible(node: &Node) -> bool {
    match node {
        Node::Seq(nodes) => nodes.iter().enumerate().all(|(index, node)| {
            optional_feasible(node)
                || matches!(node, Node::Do(Verb::Move {
                    what: SetExpr::LiveResult { step, .. }, ..
                }) if (*step as usize) < index
                    && nodes.get(*step as usize).is_some_and(optional_feasible))
        }),
        // CR 700.3, 701.20a: an optional split or the reveal and
        // split together depends only on a nonempty public prefix.
        node if node.pile_source().is_some() => true,
        Node::Inspect {
            var,
            source: InspectSource::LibraryTop { until: None, .. },
            visibility: InspectVisibility::Public,
            body,
            ..
        } if matches!(body.as_ref(), Node::Seq(steps)
            if matches!(steps.as_slice(), [split] if split.pile_source() == Some(*var))) =>
        {
            true
        }
        // CR 701.20a: a reveal "until" needs only a card to reveal, whatever
        // it finds.
        Node::Inspect {
            source:
                InspectSource::LibraryTop {
                    player,
                    until: Some(_),
                    ..
                },
            visibility: InspectVisibility::Public,
            ..
        } => !player.is_group(),
        // CR 701.20a: revealing cards already looked at is possible
        // exactly when what is done with them is.
        Node::Inspect {
            source: InspectSource::Objects { .. },
            visibility: InspectVisibility::Public,
            body,
            ..
        } => optional_feasible(body),
        // CR 402.3: a question over a condition on privately looked-at
        // cards is asked whatever they are; the kernel offers it without
        // reading them (CR 609.3: accepting does as much as possible), so
        // only the instruction's own kind decides this.
        Node::If {
            then,
            otherwise: None,
            ..
        } => optional_feasible(then),
        // CR 608.2b/d, 611.2c: an effect on one object (the source, an
        // announced target or the event's object) or on a board set, a copy
        // included. The
        // setter audit checks its changes, recipient and duration; core
        // offers it only while a recipient (and a copy's original) remains.
        // A creature-type addition alone is not offered: core gives it only
        // to a recipient that lacks one (CR 701.47a, amass).
        Node::Do(Verb::Continuous(Lasting {
            hold:
                Fixed {
                    what:
                        SetExpr::One {
                            object:
                                Ref::Source
                                | Ref::Target { .. }
                                | Ref::EventObject { .. }
                                | Ref::AttachedTo,
                        }
                        | SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            ..
                        },
                    ..
                },
            changes,
        })) => {
            !matches!(
                changes.as_slice(),
                [Change::Subtypes {
                    op: ChangeOp::Add,
                    family: SubtypeFamily::Creature,
                    ..
                }]
            ) && changes
                .iter()
                .all(|change| !change.grants_keywords() || !change.possible_keywords().is_empty())
        }
        // CR 608.2b/d, 611.2c: a combat rule on one creature; core offers it
        // while that creature and whoever the rule names remain.
        Node::Do(Verb::SetCombatRules {
            affects:
                CombatScope::Target {
                    target: SetExpr::One { .. },
                },
            ..
        }) => true,
        // CR 608.2d, 701.3: core tests both resolved objects together.
        node if node.attachment_operands().is_some() => true,
        // CR 608.2d: test the action with the current battlefield pool
        // before offering the optional. The accepted body chooses once.
        Node::Choose { var, body, .. } if node.fixed_battlefield_choice().is_some() => {
            matches!(body.as_ref(), Node::Do(verb) if verb.is_evaluated())
                && bound_reads(body).is_some_and(|reads| reads.contains(var))
                && optional_feasible(body)
        }
        // CR 701.34a: proliferate chooses any number, zero included.
        node if node.proliferate_choice() => true,
        // CR 707.10: the copier is live and the copied object is present.
        Node::Do(Verb::CopyStackObject { .. }) => true,
        // CR 608.2d: removal requires the chosen object to have the counters;
        // only a counted removal from one object is optional.
        Node::Do(Verb::RemoveCounters {
            from: SetExpr::One { .. },
            counter: Some(_),
            amount: Some(_),
        }) => true,
        // CR 122.5, 608.2d: core moves a counter only when both ends are
        // live permanents and the first holds the counters.
        Node::Do(Verb::TransferCounters { .. }) => true,
        // CR 608.2d: a value is chosen from a domain the checker keeps
        // nonempty, so the choice is always possible.
        Node::Choose {
            domain: ChoiceDomain::Value { .. },
            ..
        } => true,
        // CR 608.2d: core offers a division only with a candidate and a
        // positive total (and, for a move, its origin present).
        Node::Choose {
            domain: ChoiceDomain::Division { .. },
            ..
        } => true,
        // CR 608.2d: an instruction choice is possible when one of its
        // options is, so each option's possibility must be readable.
        Node::Choose {
            domain: ChoiceDomain::Instructions { options },
            ..
        } => options.iter().all(optional_feasible),
        Node::Do(verb) => verb.evaluated().is_some_and(|(signature, operands)| {
            use EvaluatedVerb as V;
            match (signature.verb, operands) {
                (V::Search, Evaluated::Search { search, .. }) => {
                    search.from == SelectionZone::Library
                }
                // CR 111.2: one player creates them.
                (V::CreateTokens, Evaluated::Tokens { controller, .. }) => !controller.is_group(),
                (
                    V::Sacrifice,
                    Evaluated::Sacrifice {
                        player,
                        count: Some(count),
                        what:
                            SetExpr::One { .. }
                            | SetExpr::Matching {
                                zone: ZoneExpr::Battlefield,
                                ..
                            },
                    },
                ) => !player.is_group() && count.as_fixed() == Some(&Quantity::from(1)),
                (V::ChangeFace, Evaluated::ChangeFace { what, change }) => {
                    *what == Ref::Source && change == FaceChange::OtherPrintedFace
                }
                (
                    V::Draw
                    | V::CopyCard
                    | V::GainLife
                    | V::LoseLife
                    | V::SetLife
                    | V::Mill
                    | V::Discard
                    | V::Damage
                    | V::PutCounters
                    | V::Move
                    | V::TapStatus
                    | V::PhaseOut
                    | V::ExchangeControl
                    | V::ClearStatus
                    | V::Destroy
                    | V::Shuffle
                    | V::PartitionLibrary,
                    _,
                ) => true,
                _ => false,
            }
        }),
        _ => false,
    }
}

/// CR 118.12: a step whose decision a later sibling may read as "if you do /
/// don't / can't": one player's optional action, or a resolution payment.
/// A choice made by each of several players is not one decision.
pub fn records_decision(node: &Node) -> bool {
    match node {
        // "Draw up to N" records a count, not a decision (CR 107.1c).
        Node::Optional { chooser, up_to, .. } => !chooser.is_group() && !*up_to,
        Node::Choose { .. } => node.tap_choice().is_some(),
        Node::IfPays { .. } | Node::UnlessPays { .. } => true,
        _ => false,
    }
}

/// CR 118.12, 608.2c: the decision step a later sibling's "if [player]
/// does / doesn't" reads at `node`, with its address below `node`: the node
/// itself, or the one decision step an `If` without an alternative
/// performs when its condition holds ("If it's a permanent card, you may
/// put it onto the battlefield. If you do, ..."). A non-empty address
/// means a condition guards the decision; when it did not hold nothing was
/// offered, so the checker admits only a positive "does" read of such a
/// step (`condition:guarded_decision_negative`).
pub fn decided_step(node: &Node) -> Option<(&Node, &'static [u32])> {
    match node {
        node if records_decision(node) => Some((node, &[])),
        Node::If {
            then,
            otherwise: None,
            ..
        } if records_decision(then) => Some((then, &[0])),
        _ => None,
    }
}
