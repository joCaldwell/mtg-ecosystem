//! CR 500, 601.2i, 603.2, 603.4, 608.2h: read settled occurrences at a
//! named time. Event filters read the appearance belonging to the occurrence.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HistoryQuery {
    pub window: HistoryWindow,
    pub event: HistoryEvent,
    /// The occurrence's actor, or its recipient for damage (CR 120.2a).
    pub player: HistoryPlayer,
    pub aggregate: HistoryAggregate,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HistoryWindow {
    Turn,
    PreviousTurn,
    Combat,
    EventPrefix,
    CastInProgress,
    CommittedCast,
    Game,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HistoryPlayer {
    Any,
    Controller,
    Opponents,
    EventPlayer,
    CandidateController,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum HistoryEvent {
    Cast {
        filter: HistoryCast,
    },
    Activate {
        from: HistoryZone,
    },
    Move {
        from: HistoryZone,
        to: HistoryZone,
        object: Pred,
    },
    CombatDeclaration {
        role: HistoryCombatRole,
        participant: Pred,
        defender: Option<HistoryPlayer>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        counterpart: Option<Pred>,
        #[serde(default, skip_serializing_if = "super::is_false")]
        candidate: bool,
    },
    Damage {
        source: Pred,
        combat: bool,
    },
    Life {
        gain: bool,
    },
    Draw {},
    Discard {
        cycled: bool,
    },
    CreateToken {},
}

#[derive(
    Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct HistoryCast {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<HistoryZone>,
    #[serde(default, skip_serializing_if = "Pred::is_empty")]
    pub spell: Pred,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<HistoryPhase>,
    #[serde(default, skip_serializing_if = "super::is_false")]
    pub own_turn: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paid_cost: Option<String>,
    #[serde(default, skip_serializing_if = "super::is_false")]
    pub exclude_invocation: bool,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HistoryZone {
    Any,
    Battlefield,
    Hand,
    OwnHand,
    Graveyard,
    Exile,
    Command,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HistoryPhase {
    Beginning,
    Main,
    PrecombatMain,
    Combat,
    PostcombatMain,
    Ending,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "aggregate", rename_all = "snake_case", deny_unknown_fields)]
pub enum HistoryAggregate {
    Exists {},
    Count {},
    Sum { field: HistoryField },
    DistinctDefenders {},
    MaxCountPerPlayer {},
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HistoryCombatRole {
    Attacker,
    Blocker,
    Either,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "field", rename_all = "snake_case", deny_unknown_fields)]
pub enum HistoryField {
    Amount {},
    ManaValue {},
    ManaSpent { color: Color },
}

impl HistoryQuery {
    pub fn count(window: HistoryWindow, event: HistoryEvent, player: HistoryPlayer) -> Self {
        Self {
            window,
            event,
            player,
            aggregate: HistoryAggregate::Count {},
        }
    }

    pub fn casts(window: HistoryWindow, player: HistoryPlayer, filter: HistoryCast) -> Self {
        Self::count(window, HistoryEvent::Cast { filter }, player)
    }

    pub fn event_prefix(pattern: &EventPattern, player: HistoryPlayer) -> Option<Self> {
        let event = match pattern {
            EventPattern::Cast {
                caster,
                spell,
                targets_source: false,
                target,
            } if target.is_empty()
                && (player == HistoryPlayer::EventPlayer
                    || player == HistoryPlayer::Any && *caster == PlayerExpr::EachPlayer) =>
            {
                HistoryEvent::Cast {
                    filter: HistoryCast {
                        spell: spell.clone(),
                        ..HistoryCast::default()
                    },
                }
            }
            EventPattern::Draws { .. } if player == HistoryPlayer::EventPlayer => {
                HistoryEvent::Draw {}
            }
            EventPattern::GainsLife { .. } if player == HistoryPlayer::EventPlayer => {
                HistoryEvent::Life { gain: true }
            }
            EventPattern::Discards {
                cycled: true, card, ..
            } if player == HistoryPlayer::EventPlayer
                && !card.reads_characteristics()
                && !card.is_ref(Ref::Source) =>
            {
                HistoryEvent::Discard { cycled: true }
            }
            _ => return None,
        };
        let query = Self::count(HistoryWindow::EventPrefix, event, player);
        query.check().ok().map(|()| query)
    }

    pub fn own_cast() -> Self {
        Self::casts(
            HistoryWindow::CommittedCast,
            HistoryPlayer::Controller,
            HistoryCast::default(),
        )
    }

    /// CR 400.7d, 601.2a: the zone the source's own cast left.
    pub fn own_cast_from(zone: HistoryZone) -> Self {
        Self::casts(
            HistoryWindow::CommittedCast,
            HistoryPlayer::Controller,
            HistoryCast {
                from: Some(zone),
                ..HistoryCast::default()
            },
        )
    }

    /// CR 601.2h, 400.7d: the amount of this type paid on one committed cast.
    pub fn mana_spent(color: Color) -> Self {
        Self {
            aggregate: HistoryAggregate::Sum {
                field: HistoryField::ManaSpent { color },
            },
            ..Self::casts(
                HistoryWindow::CommittedCast,
                HistoryPlayer::Any,
                HistoryCast::default(),
            )
        }
    }

    /// CR 400.7d: the supported single-symbol threshold on a self-entry.
    pub(super) fn entry_mana_test(&self, cmp: Cmp, value: &Quantity) -> bool {
        cmp == Cmp::AtLeast
            && *value == Quantity::from(1)
            && matches!(self.aggregate, HistoryAggregate::Sum { field: HistoryField::ManaSpent { color } }
                if *self == Self::mana_spent(color))
    }

    pub fn paid_cost(identity: impl Into<String>) -> Self {
        Self::casts(
            HistoryWindow::CommittedCast,
            HistoryPlayer::Any,
            HistoryCast {
                paid_cost: Some(identity.into()),
                ..HistoryCast::default()
            },
        )
    }

    pub fn compared(condition: &Cond) -> Option<(&Self, Cmp, &Quantity)> {
        match condition {
            Cond::Compare {
                left: Amount::History { query },
                cmp,
                right: Amount::Fixed { value },
            } => Some((query, *cmp, value)),
            _ => None,
        }
    }

    pub fn paid_identity(&self) -> Option<&str> {
        match &self.event {
            HistoryEvent::Cast { filter } if self.window == HistoryWindow::CommittedCast => {
                filter.paid_cost.as_deref()
            }
            _ => None,
        }
    }

    pub fn amount(self) -> Amount {
        Amount::History {
            query: Box::new(self),
        }
    }

    pub fn compare(self, cmp: Cmp, value: Quantity) -> Cond {
        Cond::Compare {
            left: self.amount(),
            cmp,
            right: Amount::Fixed { value },
        }
    }

    pub fn command_zone_casts(&self) -> bool {
        self.window == HistoryWindow::Game
            && self.player == HistoryPlayer::Controller
            && self.aggregate == (HistoryAggregate::Count {})
            && matches!(&self.event, HistoryEvent::Cast { filter } if *filter == HistoryCast {
                from: Some(HistoryZone::Command), ..HistoryCast::default()
            })
    }

    /// Prove that every field is carried by the selected occurrence and is
    /// readable in the selected window. Callers additionally prove their
    /// context supplies any required anchors and reference bindings.
    pub fn check(&self) -> Result<(), KirError> {
        self.check_in(false)
    }

    pub(super) fn check_for_candidate(&self) -> Result<(), KirError> {
        self.check_in(true)
    }

    fn check_in(&self, binds_candidate: bool) -> Result<(), KirError> {
        use HistoryAggregate::*;
        use HistoryEvent::*;
        use HistoryWindow::*;

        let error = |message: &str| KirError::Unaudited(format!("history: {message}"));
        if self.window == Game && !self.command_zone_casts() {
            return Err(error("game aggregate has no retained summary"));
        }
        if matches!(self.window, CastInProgress | CommittedCast)
            && !matches!(self.event, Cast { .. })
        {
            return Err(error("cast window requires a cast occurrence"));
        }
        match (&self.aggregate, &self.event) {
            (Count {} | Exists {}, _)
            | (
                DistinctDefenders {},
                CombatDeclaration {
                    role: HistoryCombatRole::Attacker,
                    ..
                },
            )
            | (MaxCountPerPlayer {}, _)
            | (
                Sum {
                    field: HistoryField::Amount {},
                },
                Life { .. } | Damage { .. },
            )
            | (
                Sum {
                    field: HistoryField::ManaValue {} | HistoryField::ManaSpent { .. },
                },
                Cast { .. },
            ) if self.window != CastInProgress
                || matches!(self.aggregate, Count {} | Exists {}) => {}
            _ => return Err(error("aggregate field is unavailable for occurrence")),
        }
        let appearance = match &self.event {
            Cast { filter } => {
                if filter.paid_cost.as_ref().is_some_and(String::is_empty)
                    || self.window == CastInProgress && filter.paid_cost.is_some()
                    || filter.exclude_invocation && !matches!(self.window, Turn | EventPrefix)
                {
                    return Err(error("cast selector is unavailable in this window"));
                }
                Some(&filter.spell)
            }
            Move { from, to, object } => {
                // CR 603.6a, 603.10a: only battlefield movements retain
                // their appropriate before/after appearance.
                if (*from == HistoryZone::Battlefield) == (*to == HistoryZone::Battlefield) {
                    return Err(error("move must enter or leave the battlefield"));
                }
                Some(object)
            }
            CombatDeclaration {
                role,
                participant,
                defender,
                counterpart,
                candidate,
            } => {
                if let Some(counterpart) = counterpart {
                    // CR 509.1g–h: a block relation is read as existence for
                    // one bound participant in a retained declaration window.
                    if !binds_candidate
                        || !candidate
                        || defender.is_some()
                        || self.player != HistoryPlayer::Any
                        || !matches!(self.aggregate, Exists {})
                        || !matches!(self.window, Turn | PreviousTurn | Combat)
                        || !participant.0.iter().all(|atom| captured(atom, false))
                        || !counterpart.0.iter().all(|atom| captured(atom, false))
                    {
                        return Err(error(
                            "block relation requires a bound candidate and declaration window",
                        ));
                    }
                } else if *candidate {
                    return Err(error("candidate selector requires a block relation"));
                }
                if defender.is_some() && *role != HistoryCombatRole::Attacker
                    || matches!(
                        defender,
                        Some(HistoryPlayer::EventPlayer | HistoryPlayer::CandidateController)
                    )
                {
                    return Err(error("defender selector has no anchor"));
                }
                Some(participant)
            }
            Damage { source, .. } => Some(source),
            Activate { .. } | Life { .. } | Draw {} | Discard { .. } | CreateToken {} => None,
        };
        fn captured(atom: &Atom, source: bool) -> bool {
            match atom {
                Atom::Type { .. }
                | Atom::NotType { .. }
                | Atom::AnyType { .. }
                | Atom::Subtype { .. }
                | Atom::NotSubtype { .. }
                | Atom::Legendary
                | Atom::NotLegendary
                | Atom::Color { .. }
                | Atom::NotColor { .. } => true,
                Atom::Is {
                    object: Ref::Source,
                }
                | Atom::IsNot {
                    object: Ref::Source,
                } => source,
                Atom::AnyOf { alternatives } => alternatives
                    .iter()
                    .all(|p| p.0.iter().all(|atom| captured(atom, source))),
                _ => false,
            }
        }
        if appearance.is_some_and(|pred| !pred.0.iter().all(|atom| captured(atom, true))) {
            return Err(error(
                "predicate needs facts absent from retained appearance",
            ));
        }
        Ok(())
    }
}
