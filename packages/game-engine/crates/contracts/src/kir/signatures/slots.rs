//! `OperandSlot` and `VerbSignature` definitions per verb family, `SearchSpec` helpers, and `producer_signature`.
use crate::kir::{Destination, SearchSpec, SelectionZone, SetExpr, StepRole, Verb, ZoneExpr};

use super::{
    Absent, Distribution, EvaluatedVerb, ObjectUse, OperandClass, OperandSlot, QuantityDomain,
    VerbSignature,
};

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
            OperandClass::StepResult,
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
    // CR 701.62a: a bound player is a manifest dread's actor; the checker's `admits`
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

pub(super) const DRAW: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Draw,
    slots: PLAYER_AMOUNT,
    distribution: Distribution::EachSequential,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[StepRole::Amount, StepRole::Objects, StepRole::Player],
};
pub(super) const GAIN: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::GainLife,
    slots: PLAYER_AMOUNT,
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[StepRole::Amount, StepRole::Player],
};
pub(super) const LOSS: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::LoseLife,
    ..GAIN
};
pub(super) const SET_LIFE: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::SetLife,
    slots: &[PLAYER, quantity(QuantityDomain::Signed)],
    projections: &[],
    ..GAIN
};
pub(super) const DAMAGE: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Damage,
    slots: DAMAGE_SLOTS,
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[StepRole::Amount, StepRole::Objects, StepRole::Player],
};
pub(super) const COUNTERS: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::PutCounters,
    slots: COUNTER_SLOTS,
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[StepRole::Amount, StepRole::Objects],
};
/// CR 701.34a: one simultaneous placement over every chosen permanent and
/// player; a later step reads no result of it.
pub(super) const EXISTING_COUNTERS: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::AddExistingCounters,
    slots: EXISTING_COUNTER_SLOTS,
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[],
};
pub(super) const MILL: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Mill,
    slots: PLAYER_AMOUNT,
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ReadCurrentOrLastKnown,
    projections: &[StepRole::Amount, StepRole::Objects, StepRole::Player],
};
/// CR 401.2, 406.3, 400.7: the library prefix moves to exile together; the
/// public successors are the step's result.
pub(super) const EXILE_LIBRARY_TOP: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::ExileLibraryTop,
    ..MILL
};
/// CR 608.2g, 400.7: the live cards the controller may cast or play now.
/// CR 702.62a: the source is the exiled card itself while it stays exiled.
pub(super) const PLAY: VerbSignature = VerbSignature {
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
pub(super) const GRANT_PLAY: VerbSignature = VerbSignature {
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
pub(super) const DISCARD: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Discard,
    distribution: Distribution::CollectThenSimultaneous,
    ..MILL
};
/// CR 400.7, 608.2c: the moved objects and their number. Characteristics of
/// a moved card are its public successor's or its last-known ones.
pub(super) const MOVE: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Move,
    slots: MOVE_SLOTS,
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ReadCurrentOrLastKnown,
    projections: &[StepRole::Amount, StepRole::Objects],
};
pub(super) const TAP_STATUS: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::TapStatus,
    slots: &[BATTLEFIELD_SUBJECTS],
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[StepRole::Amount, StepRole::Objects],
};
/// CR 702.26b, d, g, h: the selected permanents phase out together.
pub(super) const PHASE_OUT: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::PhaseOut,
    projections: &[],
    ..TAP_STATUS
};
/// CR 701.12a: both permanents change controller together, or neither.
pub(super) const EXCHANGE_CONTROL: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::ExchangeControl,
    ..PHASE_OUT
};
pub(super) const CLEAR_STATUS: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::ClearStatus,
    ..PHASE_OUT
};
/// CR 701.8a, 608.2h: the permanents the destruction moved off the
/// battlefield and their number, read by last-known information.
pub(super) const DESTROY: VerbSignature = VerbSignature {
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
/// CR 608.2c, 701.15a: the permanents one instruction designated.
const DESIGNATE: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Designate,
    ..CONTINUOUS
};
/// CR 608.2c, 609.3: how many counters of one kind one object lost.
const REMOVE_COUNTERS: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::RemoveCounters,
    distribution: Distribution::Single,
    projections: &[StepRole::Amount],
    ..CONTINUOUS
};
/// CR 701.27a: the selected permanents turn over together.
pub(super) const CHANGE_FACE: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::ChangeFace,
    ..PHASE_OUT
};
pub(super) const COUNTER: VerbSignature = VerbSignature {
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
pub(super) const SHUFFLE: VerbSignature = VerbSignature {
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
pub(super) const SEARCH: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::Search,
    slots: &[LIBRARY_ACTOR, quantity(QuantityDomain::Positive)],
    distribution: Distribution::CollectThenSimultaneous,
    ..SHUFFLE
};
// CR 400.3, 608.2d: a player returns cards from their own graveyard.
// audit_selection proves the bound actor is the chosen opponent.
pub(super) const GRAVEYARD_RETURN: VerbSignature = VerbSignature {
    slots: &[
        OperandSlot {
            accepts: &[OperandClass::Controller, OperandClass::Bound],
            ..LIBRARY_ACTOR
        },
        quantity(QuantityDomain::Positive),
    ],
    ..SEARCH
};
pub(super) const SEARCH_ENTRY: VerbSignature = VerbSignature {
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
pub(super) const SHUFFLE_GROUP: VerbSignature = VerbSignature {
    slots: &[LIBRARY_GROUP],
    distribution: Distribution::EachSequential,
    ..SHUFFLE
};
pub(super) const SEARCH_GROUP: VerbSignature = VerbSignature {
    slots: &[LIBRARY_GROUP, quantity(QuantityDomain::Positive)],
    ..SEARCH
};
pub(super) const SEARCH_ENTRY_GROUP: VerbSignature = VerbSignature {
    slots: SEARCH_GROUP.slots,
    ..SEARCH_ENTRY
};

impl SearchSpec {
    /// CR 400.3: the chosen cards return to their owners' hands.
    pub(in crate::kir) fn returns_from_graveyard(&self) -> bool {
        self.from == SelectionZone::Graveyard && self.to == Destination::OwnerHand
    }

    /// CR 400.7j: the one public zone every card found is put in, wherever it
    /// came from: the battlefield, or exile face up. A split destination has
    /// no such projection.
    pub fn result_zone(&self) -> Option<ZoneExpr> {
        match self.to {
            Destination::Battlefield { .. } => Some(ZoneExpr::Battlefield),
            Destination::Exile {
                face_down: false, ..
            } if self.from == SelectionZone::Hand => Some(ZoneExpr::Exile),
            _ => None,
        }
    }

    pub fn battlefield_result(&self) -> bool {
        self.result_zone() == Some(ZoneExpr::Battlefield)
    }
}

pub(super) const PARTITION_LIBRARY: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::PartitionLibrary,
    slots: SEARCH.slots,
    ..SEARCH
};
pub(super) const LAND_PLAYS: VerbSignature = VerbSignature {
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
pub(super) const SACRIFICE: VerbSignature = VerbSignature {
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
pub(super) const TOKENS: VerbSignature = VerbSignature {
    verb: EvaluatedVerb::CreateTokens,
    slots: TOKEN_SLOTS,
    distribution: Distribution::EachSimultaneous,
    object_result_read: ObjectUse::ActOnLiveIncarnation,
    projections: &[StepRole::Objects],
};

/// CR 707.12, 608.2h: the cards an earlier step of the instruction (or the
/// source's linked exile) holds, and how many copies of each; the step's
/// objects are the copies.
pub(super) const COPY_CARD: VerbSignature = VerbSignature {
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
        Verb::DesignateObjects { .. } => Some(&DESIGNATE),
        verb => Some(verb.evaluated()?.0),
    }
}
