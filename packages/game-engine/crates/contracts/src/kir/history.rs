//! CR 500, 601.2i, 603.2, 603.4, 608.2h: read settled occurrences at a
//! named time. Event filters read the appearance belonging to the occurrence.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::ManaTest;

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
    /// CR 500.7, 800.4i: for each player who acted, the last turn of their own
    /// that is over, however many turns others took since. Only attacks are
    /// kept so long.
    OwnLastTurn,
    Combat,
    EventPrefix,
    CastInProgress,
    CommittedCast,
    Game,
}

impl HistoryWindow {
    /// This turn, a part of it, or the turn before.
    fn is_recent(self) -> bool {
        matches!(self, Self::Turn | Self::PreviousTurn | Self::Combat)
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum HistoryPlayer {
    Any,
    Controller,
    Opponents,
    /// The participant whose ordinal the event itself tests.
    EventParticipant,
    Target {
        slot: u32,
        member: Option<u32>,
    },
    EventPlayer {
        role: EventPlayerRole,
    },
    CandidateController,
    /// CR 608.2h: the player bound by a filter or instruction.
    BoundVar {
        id: u32,
    },
}

#[mtg_de::via_value(crate)]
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
        /// CR 400.7: the bound candidate is the incarnation that entered.
        #[serde(default, skip_serializing_if = "super::is_false")]
        candidate: bool,
    },
    /// CR 404.1, 700.11: a card, never a token, was put into the player's
    /// graveyard: that of its owner. The bound candidate is that card there.
    EnterGraveyard {
        from: HistoryZone,
        #[serde(default, skip_serializing_if = "Pred::is_empty")]
        card: Pred,
        #[serde(default, skip_serializing_if = "super::is_false")]
        candidate: bool,
    },
    /// CR 404.1: a card left the player's graveyard.
    LeaveGraveyard {
        #[serde(default, skip_serializing_if = "Pred::is_empty")]
        card: Pred,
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
    /// CR 120.3a: damage dealt to the player.
    Damage {
        source: Pred,
        #[serde(default, skip_serializing_if = "DamageKindFilter::is_all")]
        kind: DamageKindFilter,
        /// The bound candidate is what dealt it.
        #[serde(default, skip_serializing_if = "super::is_false")]
        candidate: bool,
    },
    /// CR 120.3c-e, 608.2i: damage dealt to a permanent, as both were then.
    /// The bound candidate is one of the two.
    ObjectDamage {
        candidate: HistoryDamageRole,
        /// The other one.
        #[serde(default, skip_serializing_if = "Pred::is_empty")]
        other: Pred,
        #[serde(default, skip_serializing_if = "DamageKindFilter::is_all")]
        kind: DamageKindFilter,
        /// CR 120.10: only damage beyond what was lethal.
        #[serde(default, skip_serializing_if = "super::is_false")]
        excess: bool,
    },
    Life {
        gain: bool,
    },
    Draw {},
    Discard {
        cycled: bool,
        /// Empty for any card, else the reader's own source, the object the
        /// discarded card became (CR 400.7), or for a turn ordinal what its
        /// event asks of the card.
        #[serde(default, skip_serializing_if = "Pred::is_empty")]
        card: Pred,
    },
    CreateToken {},
    /// CR 305.2: the player played a land; only the active player can (CR
    /// 305.3).
    PlayLand {},
    /// CR 122.1, 122.6, 608.2i: the player put one or more counters on a
    /// permanent matching `holder` as it was just after the placement.
    /// Counters a player gets have no permanent holder and never match.
    CountersChanged {
        holder: Pred,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        counter: Option<CounterKind>,
    },
    /// CR 115.1, 601.2c: the player's spell or ability had the reader's own
    /// source as a target.
    BecomeTarget {
        of: TargetingKind,
    },
    /// CR 701.21a: the player sacrificed a permanent matching `object` as it
    /// last existed on the battlefield. A replacement that changes only where
    /// the permanent goes leaves it sacrificed.
    Sacrifice {
        object: Pred,
    },
    /// CR 701.25c-d: the player completed the keyword action.
    Acted {
        act: EventAct,
    },
}

#[derive(
    Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct HistoryCast {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<HistoryZone>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_from: Option<HistoryZone>,
    #[serde(default, skip_serializing_if = "Pred::is_empty")]
    pub spell: Pred,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<HistoryPhase>,
    #[serde(default, skip_serializing_if = "super::is_false")]
    pub own_turn: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paid_cost: Option<PaidOptions>,
    #[serde(default, skip_serializing_if = "super::is_false")]
    pub exclude_invocation: bool,
    /// CR 400.7d, 608.2h: whose [`HistoryWindow::CommittedCast`] is read: an
    /// announced spell's, or the entering event object's. The reader's own, or its event's, when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<super::Ref>,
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
    /// CR 404.1: the graveyard of the player the reader passes.
    OwnGraveyard,
    /// CR 109.5: the hand or graveyard of the one who asks, whoever controlled
    /// what moved there.
    YourHand,
    YourGraveyard,
    Exile,
    Command,
    /// CR 401.1: any library, only as a zone cards left.
    Library,
}

impl HistoryZone {
    /// CR 603.6a: origins supported by an enters-the-battlefield trigger.
    pub fn is_entry_origin(self) -> bool {
        self.is_graveyard() || self == Self::Exile
    }

    pub fn is_graveyard(self) -> bool {
        matches!(self, Self::Graveyard | Self::OwnGraveyard)
    }

    /// CR 400.2, 406.3: everyone sees what a card there is. A card can be
    /// exiled face down.
    fn is_public(self) -> bool {
        self.is_graveyard()
            || matches!(
                self,
                Self::Battlefield | Self::YourGraveyard | Self::Command
            )
    }

    /// Whether it is told by who asks, not by who acted.
    fn is_askers(self) -> bool {
        matches!(self, Self::YourHand | Self::YourGraveyard)
    }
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

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "aggregate", rename_all = "snake_case", deny_unknown_fields)]
pub enum HistoryAggregate {
    Exists {},
    Count {},
    Sum {
        field: HistoryField,
    },
    DistinctDefenders {
        current: bool,
    },
    /// CR 400.7, 508.1, 509.1, 608.2i: distinct objects declared by one
    /// player, counting a participant only once across repeated combats.
    DistinctParticipants {},
    /// CR 105.1, 105.2c, 601.2h, 702.44a: "the number of colors of mana
    /// spent": the colours among the mana paid on the matched casts.
    /// Colorless is not a colour.
    Colors {},
    /// CR 105.1, 601.2h: "mana of the same color": the most mana of one
    /// color paid on the matched casts.
    SameColor {},
}

/// What a place that asks about the past knows. Any place names you, your
/// opponents and everyone.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Recall<'a> {
    /// CR 603.2, 603.4: the event of the triggered ability that asks.
    pub event: Option<&'a EventPattern>,
    /// The source of the ability that asks, or the spell itself.
    pub source: bool,
    /// CR 400.7: the thing a description is asked of.
    pub candidate: bool,
    /// CR 601.2b: a spell that is being announced asks.
    pub announced: bool,
    /// CR 607.2i: the asker is the permanent a spell became, and keeps what
    /// was paid for it.
    pub paid: bool,
    /// CR 400.7d, 614.12: it is entering, and its spell's cast is at hand.
    pub entering: bool,
    /// A bot's sampled world must answer it too.
    pub sampled: bool,
    pub members: Members,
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
#[serde(rename_all = "snake_case")]
pub enum HistoryDamageRole {
    Source,
    Recipient,
}

#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "field", rename_all = "snake_case", deny_unknown_fields)]
pub enum HistoryField {
    Amount {},
    ManaValue {},
    /// CR 208.1, 608.2i: an attacker's power as it was declared.
    Power {},
    /// CR 601.2h: the paid mana that passes the test, colorless included.
    ManaSpent {
        #[serde(default, skip_serializing_if = "ManaTest::is_any")]
        test: ManaTest,
    },
}

impl HistoryEvent {
    /// Whether a sampled search world keeps the rows this event reads. The
    /// projection drops counter placements and targets, whose
    /// subjects are raw objects, and what a hidden discarded card is.
    pub fn sampled(&self) -> bool {
        match self {
            Self::CountersChanged { .. } | Self::BecomeTarget { .. } => false,
            Self::Discard { card, .. } => card.is_empty() || card.is_ref(Ref::Source),
            _ => true,
        }
    }

    /// CR 400.2: whether it asks what a card is that no public zone showed: a
    /// discarded one may have gone anywhere.
    pub(crate) fn tells_hidden_cards(&self) -> bool {
        match self {
            Self::Discard { card, .. } => !card.is_empty() && !card.is_ref(Ref::Source),
            Self::Move {
                from, to, object, ..
            } => !object.is_empty() && ![from, to].into_iter().any(|zone| zone.is_public()),
            _ => false,
        }
    }

    /// What it asks of each object it names.
    pub(crate) fn filters(&self) -> impl Iterator<Item = &Pred> {
        let (one, other) = match self {
            Self::Cast { filter } => (Some(&filter.spell), None),
            Self::Move { object, .. } | Self::Sacrifice { object } => (Some(object), None),
            Self::EnterGraveyard { card, .. }
            | Self::LeaveGraveyard { card }
            | Self::Discard { card, .. } => (Some(card), None),
            Self::CombatDeclaration {
                participant,
                counterpart,
                ..
            } => (Some(participant), counterpart.as_ref()),
            Self::Damage { source, .. } => (Some(source), None),
            Self::ObjectDamage { other, .. } => (Some(other), None),
            Self::CountersChanged { holder, .. } => (Some(holder), None),
            Self::Activate { .. }
            | Self::Life { .. }
            | Self::Draw {}
            | Self::CreateToken {}
            | Self::PlayLand {}
            | Self::BecomeTarget { .. }
            | Self::Acted { .. } => (None, None),
        };
        one.into_iter().chain(other)
    }
}

impl HistoryEvent {
    /// CR 404.1: the candidate it names is a card in a graveyard.
    pub(crate) fn binds_card(&self) -> bool {
        matches!(
            self,
            Self::EnterGraveyard {
                candidate: true,
                ..
            }
        )
    }

    /// CR 400.7: the occurrence names the bound candidate itself.
    pub fn binds_candidate(&self) -> bool {
        matches!(
            self,
            Self::Move {
                candidate: true,
                ..
            } | Self::CombatDeclaration {
                candidate: true,
                ..
            } | Self::Damage {
                candidate: true,
                ..
            } | Self::EnterGraveyard {
                candidate: true,
                ..
            } | Self::ObjectDamage { .. }
        )
    }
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

    /// CR 400.7d: an entry can exclude the spell it was, even when
    /// asking about other casts over the whole turn.
    pub fn excludes_invocation(&self) -> bool {
        matches!(&self.event, HistoryEvent::Cast { filter } if filter.exclude_invocation)
    }

    pub fn casts(window: HistoryWindow, player: HistoryPlayer, filter: HistoryCast) -> Self {
        Self::count(window, HistoryEvent::Cast { filter }, player)
    }

    /// CR 603.2: how often the event had occurred this turn as it occurs
    /// this time. An event no other of its kind is simultaneous with counts
    /// the turn so far; any other counts up to its own row.
    pub fn event_prefix(pattern: &EventPattern, player: HistoryPlayer) -> Option<Self> {
        // The player an event of the source, or of a group, is counted for.
        let counts = |who: &PlayerExpr| {
            player
                == match who {
                    PlayerExpr::EachPlayer => HistoryPlayer::Any,
                    who if who.is_you() => HistoryPlayer::Controller,
                    who if *who == PlayerExpr::opponents(Context::Triggered) => {
                        HistoryPlayer::Opponents
                    }
                    _ => return false,
                }
        };
        let mut window = HistoryWindow::EventPrefix;
        let one = pattern.happening()?;
        let is_source = *one.thing() == Pred::source();
        let grouped = one.together == Some(EventGroupBy::Event);
        if one.together.is_some() != grouped {
            return None;
        }
        let who = one.who.as_ref();
        let acting = player == HistoryPlayer::EventParticipant;
        let event = match one.act {
            _ if grouped => match one.act {
                EventAct::Discards if who.is_some_and(counts) => HistoryEvent::Discard {
                    cycled: false,
                    card: one.thing().clone(),
                },
                // CR 111.2: a token's creator is its owner.
                EventAct::IsCreated
                    if matches!(&one.thing().0[..], [Atom::Token, Atom::OwnedBy { player: who }]
                    if counts(who)) =>
                {
                    HistoryEvent::CreateToken {}
                }
                _ => return None,
            },
            EventAct::BecomesTarget
                if let Some(EventCause::Targeting { kind, spell }) = &one.by
                    && is_source
                    && spell.is_empty()
                    && who.is_some_and(counts) =>
            {
                window = HistoryWindow::Turn;
                HistoryEvent::BecomeTarget { of: *kind }
            }
            EventAct::Attacks
                if is_source
                    && one.other.attacked.is_none()
                    && one.detail.is_none()
                    && player == HistoryPlayer::Any =>
            {
                window = HistoryWindow::Turn;
                HistoryEvent::CombatDeclaration {
                    role: HistoryCombatRole::Attacker,
                    participant: Pred::source(),
                    defender: None,
                    counterpart: None,
                    candidate: false,
                }
            }
            // CR 510.1b: a creature deals its combat damage to one player.
            EventAct::DealsDamage
                if is_source
                    && one.damage_kind() == DamageKindFilter::Combat
                    && one.other.thing.is_none()
                    && one.other.player.as_ref().is_some_and(counts) =>
            {
                window = HistoryWindow::Turn;
                HistoryEvent::Damage {
                    source: Pred::source(),
                    kind: DamageKindFilter::Combat,
                    candidate: false,
                }
            }
            EventAct::CountersPut
                if let Some((which, false)) = one.counters()
                    && is_source
                    && who.is_none()
                    && one.much.is_none()
                    && player == HistoryPlayer::Any =>
            {
                HistoryEvent::CountersChanged {
                    holder: Pred::source(),
                    counter: which.named().cloned(),
                }
            }
            EventAct::Casts
                if one.not_from.is_none()
                    && !one.thing().reads_targets()
                    && (acting
                        || player == HistoryPlayer::Any
                            && who == Some(&PlayerExpr::EachPlayer)) =>
            {
                HistoryEvent::Cast {
                    filter: HistoryCast {
                        from: one.from,
                        spell: one.thing().clone(),
                        ..HistoryCast::default()
                    },
                }
            }
            EventAct::Draws if acting => HistoryEvent::Draw {},
            EventAct::GainsLife if acting => HistoryEvent::Life { gain: true },
            EventAct::LosesLife if acting => HistoryEvent::Life { gain: false },
            EventAct::Discards
                if acting
                    && one.cycled()
                    && one.by.is_none()
                    && !one.thing().reads_characteristics()
                    && !one.thing().is_ref(Ref::Source) =>
            {
                HistoryEvent::Discard {
                    cycled: true,
                    card: Pred::default(),
                }
            }
            act if act.is_action() && acting => HistoryEvent::Acted { act },
            _ => return None,
        };
        let query = Self::count(window, event, player);
        let recall = Recall {
            event: Some(pattern),
            source: true,
            ..Recall::default()
        };
        (query.check_form(&recall).ok()).map(|()| query)
    }

    /// CR 603.2: whether `condition` is a turn ordinal of `pattern`: its first
    /// to fourth occurrence each turn, or any but the first. Simultaneous
    /// members are one occurrence but several rows, so only the first of
    /// those is counted.
    pub fn is_ordinal(pattern: &EventPattern, condition: &Cond) -> bool {
        let Some((query, cmp, value)) = Self::compared(condition) else {
            return false;
        };
        let rows = pattern.any(|one| {
            one.together.is_some() || one.counters().is_some() && one.reaches().is_none()
        });
        value.to_u32().is_some_and(|nth| match cmp {
            Cmp::Exactly => (1..=if rows { 1 } else { 4 }).contains(&nth),
            Cmp::AtLeast => nth == 2 && !rows,
            _ => false,
        }) && Self::event_prefix(pattern, query.player).as_ref() == Some(query)
    }

    /// CR 702.187b: whether the controller discarded the reader's own card
    /// this turn.
    pub fn own_discard() -> Self {
        Self {
            aggregate: HistoryAggregate::Exists {},
            ..Self::count(
                HistoryWindow::Turn,
                HistoryEvent::Discard {
                    cycled: false,
                    card: Pred::source(),
                },
                HistoryPlayer::Controller,
            )
        }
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

    /// CR 119.3, 119.10: the life one player or a group gained or lost
    /// over a window, in points.
    pub fn life(window: HistoryWindow, player: HistoryPlayer, gain: bool) -> Self {
        Self {
            window,
            event: HistoryEvent::Life { gain },
            player,
            aggregate: HistoryAggregate::Sum {
                field: HistoryField::Amount {},
            },
        }
    }

    /// CR 105.1, 601.2h, 702.44a: the colours of mana paid on one committed
    /// cast.
    pub fn colors_spent() -> Self {
        Self {
            aggregate: HistoryAggregate::Colors {},
            ..Self::mana_spent(ManaTest::ANY)
        }
    }

    /// CR 601.2h, 400.7d: how much mana that passes the test was paid on one
    /// committed cast.
    pub fn mana_spent(test: ManaTest) -> Self {
        Self {
            aggregate: HistoryAggregate::Sum {
                field: HistoryField::ManaSpent { test },
            },
            ..Self::casts(
                HistoryWindow::CommittedCast,
                HistoryPlayer::Any,
                HistoryCast::default(),
            )
        }
    }

    /// CR 202.3: the mana value of one committed cast's spell.
    pub fn cast_value() -> Self {
        Self {
            aggregate: HistoryAggregate::Sum {
                field: HistoryField::ManaValue {},
            },
            ..Self::mana_spent(ManaTest::ANY)
        }
    }

    /// The same number read from the cast of the spell `object` names.
    pub fn of_cast(mut self, object: super::Ref) -> Self {
        if let HistoryEvent::Cast { filter } = &mut self.event {
            filter.of = Some(object);
        }
        self
    }

    /// The spell a cast window names, if it isn't the reader's own.
    pub fn named_cast(&self) -> Option<super::Ref> {
        match &self.event {
            HistoryEvent::Cast { filter } => filter.of,
            _ => None,
        }
    }

    /// CR 601.2h: a number that one cast's own record holds: the mana paid
    /// for it, its colors, or the spell's mana value. A spell copy, or a
    /// permanent that wasn't cast, has no record and reads 0.
    pub fn cast_number(&self) -> bool {
        matches!(
            self.aggregate,
            HistoryAggregate::Sum {
                field: HistoryField::ManaSpent { .. } | HistoryField::ManaValue {}
            } | HistoryAggregate::Colors {}
                | HistoryAggregate::SameColor {}
        ) && self.window == HistoryWindow::CommittedCast
            && self.player == HistoryPlayer::Any
            && matches!(&self.event, HistoryEvent::Cast { filter }
                if *filter == HistoryCast { of: filter.of, ..HistoryCast::default() })
    }

    /// CR 400.7d: whether, by whom, whence and when the thing that entered was
    /// cast.
    pub fn entry_cast(&self) -> bool {
        self.window == HistoryWindow::CommittedCast
            && matches!(self.player, HistoryPlayer::Any | HistoryPlayer::Controller)
            && self.aggregate == (HistoryAggregate::Count {})
            && matches!(&self.event, HistoryEvent::Cast { filter }
            if *filter == HistoryCast {
                from: filter.from,
                phase: filter.phase,
                own_turn: filter.own_turn,
                of: Some(super::Ref::EventObject {
                    role: super::EventObjectRole::Subject,
                }),
                ..HistoryCast::default()
            })
    }

    pub fn paid_cost(paid: PaidOptions) -> Self {
        Self::casts(
            HistoryWindow::CommittedCast,
            HistoryPlayer::Any,
            HistoryCast {
                paid_cost: Some(paid),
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

    pub fn paid_options(&self) -> Option<&PaidOptions> {
        match &self.event {
            HistoryEvent::Cast { filter } if self.window == HistoryWindow::CommittedCast => {
                filter.paid_cost.as_ref()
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

    /// CR 702.54a-b: damage from any source dealt to your opponents this turn.
    pub fn damage_to_opponents(aggregate: HistoryAggregate) -> Self {
        Self {
            aggregate,
            ..Self::count(
                HistoryWindow::Turn,
                HistoryEvent::Damage {
                    source: Pred::default(),
                    kind: DamageKindFilter::All,
                    candidate: false,
                },
                HistoryPlayer::Opponents,
            )
        }
    }

    /// CR 614.12: damage a permanent reads as it enters.
    pub fn entry_damage(&self) -> bool {
        self.window == HistoryWindow::Turn
            && self.player == HistoryPlayer::Opponents
            && matches!(self.event, HistoryEvent::Damage { .. })
            && self.check().is_ok()
    }

    /// CR 701.54c-d: a game total, retained independently of the turn log.
    pub fn temptations() -> Self {
        Self::count(
            HistoryWindow::Game,
            HistoryEvent::Acted {
                act: EventAct::Tempts,
            },
            HistoryPlayer::Controller,
        )
    }

    /// CR 903.8, 903.3d: how many times the card of the object read as
    /// Source has been cast from the command zone this game, by anyone; the
    /// commander tax keys the same facts by card.
    pub fn source_command_casts() -> Self {
        Self::command_casts_of(super::Ref::Source)
    }

    /// [`Self::source_command_casts`] of the card cast as the trigger's
    /// event spell. [`Self::check`] refuses it: only an amount of a
    /// triggered ability whose event supplies that spell reads it.
    pub fn event_command_casts() -> Self {
        Self::command_casts_of(Self::EVENT_SPELL)
    }

    /// The spell [`Self::event_command_casts`] reads.
    pub const EVENT_SPELL: super::Ref = super::Ref::EventObject {
        role: super::EventObjectRole::Subject,
    };

    fn command_casts_of(object: super::Ref) -> Self {
        Self::count(
            HistoryWindow::Game,
            HistoryEvent::Cast {
                filter: HistoryCast {
                    from: Some(HistoryZone::Command),
                    spell: Pred(vec![super::Atom::Is { object }]),
                    ..HistoryCast::default()
                },
            },
            HistoryPlayer::Any,
        )
    }

    pub fn command_zone_casts(&self) -> bool {
        self.window == HistoryWindow::Game
            && self.player == HistoryPlayer::Controller
            && self.aggregate == (HistoryAggregate::Count {})
            && matches!(&self.event, HistoryEvent::Cast { filter } if *filter == HistoryCast {
                from: Some(HistoryZone::Command), ..HistoryCast::default()
            })
    }

    /// Whether a query with no event and no candidate has an answer wherever
    /// its players are named.
    pub fn check(&self) -> Result<(), KirError> {
        self.check_form(&Recall {
            source: true,
            sampled: true,
            ..Recall::default()
        })
    }

    /// Whether a place that knows `who` can answer.
    pub(crate) fn read_by(&self, who: &Recall<'_>) -> Result<(), KirError> {
        use HistoryWindow as Window;
        self.check_form(who)?;
        let player = match self.player {
            HistoryPlayer::Any | HistoryPlayer::Controller | HistoryPlayer::Opponents => true,
            HistoryPlayer::Target { .. } => false,
            HistoryPlayer::BoundVar { id } => who.members.has(id),
            HistoryPlayer::CandidateController => who.candidate,
            // CR 603.2: the event itself says who it is counted for.
            HistoryPlayer::EventParticipant => self.window == Window::EventPrefix,
            HistoryPlayer::EventPlayer { role } => {
                who.event.is_some_and(|p| p.supplies_condition_player(role))
            }
        };
        let own = || {
            self.paid_options()
                .is_some_and(|paid| *self == Self::paid_cost(paid.clone()))
        };
        let window = match self.window {
            Window::Turn
            | Window::PreviousTurn
            | Window::OwnLastTurn
            | Window::Combat
            | Window::Game => true,
            // CR 603.2: the turn up to the event that asks.
            Window::EventPrefix => (who.event)
                .is_some_and(|event| Self::event_prefix(event, self.player).as_ref() == Some(self)),
            // CR 400.7d, 601.2, 607.2i, 707.10: the cast that is the event,
            // or that made the source; of one that has been there since, what
            // it paid.
            Window::CommittedCast => {
                self.entry_cast() && who.event.is_some_and(EventPattern::enters)
                    || self.named_cast().is_none()
                        && (who.event.is_some_and(|event| {
                            event.is(EventAct::Casts)
                                || event.enters_itself()
                                || own()
                                    && (event.reads_own_payment() || event.is(EventAct::StepBegins))
                        }) || who.paid && own()
                            || who.entering && self.cast_number())
            }
            Window::CastInProgress => false,
        };
        match player && window {
            true => Ok(()),
            false => Err(KirError::Unaudited("history: nothing here knows it".into())),
        }
    }

    /// Every field is carried by the selected occurrence, and what the query
    /// names besides players is something the place knows.
    fn check_form(&self, who: &Recall<'_>) -> Result<(), KirError> {
        use HistoryAggregate::*;
        use HistoryEvent::*;
        use HistoryWindow::*;

        let error = |message: &str| KirError::Unaudited(format!("history: {message}"));
        if self.window == Game
            && !self.command_zone_casts()
            && *self != Self::temptations()
            && *self != Self::source_command_casts()
        {
            return Err(error("game aggregate has no retained summary"));
        }
        if matches!(self.window, CastInProgress | CommittedCast)
            && !matches!(self.event, Cast { .. })
        {
            return Err(error("cast window requires a cast occurrence"));
        }
        if who.sampled && !self.event.sampled() {
            return Err(error("a sampled world keeps no such occurrence"));
        }
        if self.window == OwnLastTurn
            && !matches!(
                self.event,
                CombatDeclaration {
                    role: HistoryCombatRole::Attacker,
                    counterpart: None,
                    ..
                }
            )
        {
            return Err(error("only attacks are kept until a player's next turn"));
        }
        if matches!(self.event, CountersChanged { .. })
            && !matches!(
                (&self.aggregate, self.window),
                (Exists {}, Turn) | (Count {}, EventPrefix)
            )
        {
            return Err(error(
                "counter placement is read only as existence this turn",
            ));
        }
        if self.event == (PlayLand {})
            && !matches!((&self.aggregate, self.window), (Count {}, Turn))
        {
            return Err(error("land plays are counted this turn"));
        }
        if matches!(self.event, BecomeTarget { .. }) && (!who.source || self.window != Turn) {
            return Err(error("targets are counted for a source this turn"));
        }
        if matches!(self.event, Sacrifice { .. }) && self.window != Turn {
            return Err(error("sacrifices are kept this turn"));
        }
        if self.aggregate == (DistinctDefenders { current: true })
            && !(self.window == Combat
                && matches!(self.player, HistoryPlayer::Controller | HistoryPlayer::Any)
                && matches!(&self.event, CombatDeclaration { role: HistoryCombatRole::Attacker, participant, defender: None, counterpart: None, candidate: false } if participant.is_empty()))
        {
            return Err(error("current defenders require this combat"));
        }
        match (&self.aggregate, &self.event) {
            (Count {} | Exists {}, _)
            | (
                DistinctDefenders { .. },
                CombatDeclaration {
                    role: HistoryCombatRole::Attacker,
                    ..
                },
            )
            | (Colors {} | SameColor {}, Cast { .. })
            | (
                Sum {
                    field: HistoryField::Amount {},
                },
                Life { .. } | Damage { .. } | ObjectDamage { .. },
            )
            | (
                Sum {
                    field: HistoryField::ManaValue {} | HistoryField::ManaSpent { .. },
                },
                Cast { .. },
            )
            | (
                Sum {
                    field: HistoryField::Power {},
                },
                CombatDeclaration {
                    role: HistoryCombatRole::Attacker,
                    ..
                },
            ) if self.window != CastInProgress
                || matches!(self.aggregate, Count {} | Exists {}) => {}
            // A sample starts at precombat main (CR 505.1a). Earlier turns
            // can have detached public appearances without an identity.
            (DistinctParticipants {}, CombatDeclaration { .. }) => {
                if !matches!(self.window, Turn | Combat)
                    || !matches!(
                        self.player,
                        HistoryPlayer::Controller
                            | HistoryPlayer::Any
                            | HistoryPlayer::CandidateController
                            | HistoryPlayer::BoundVar { .. }
                    )
                {
                    return Err(error(
                        "distinct participants require one player or any this turn or combat",
                    ));
                }
            }
            _ => return Err(error("aggregate field is unavailable for occurrence")),
        }
        let appearance = match &self.event {
            Cast { filter } => {
                if matches!(&filter.paid_cost, Some(PaidOptions::Own(keys)) if keys.is_empty())
                    || self.window == CastInProgress && filter.paid_cost.is_some()
                    || filter.exclude_invocation && !matches!(self.window, Turn | EventPrefix)
                    || filter
                        .from
                        .or(filter.not_from)
                        .is_some_and(HistoryZone::is_askers)
                    || filter.from.is_some() && filter.not_from.is_some()
                    || filter.of.is_some() && !self.cast_number() && !self.entry_cast()
                {
                    return Err(error("cast selector is unavailable in this window"));
                }
                Some(&filter.spell)
            }
            Move {
                from,
                to,
                object,
                candidate,
            } => {
                // CR 603.6a, 603.10a: only battlefield movements retain
                // their appropriate before/after appearance.
                if (*from == HistoryZone::Battlefield) == (*to == HistoryZone::Battlefield) {
                    return Err(error("move must enter or leave the battlefield"));
                }
                if from.is_askers() {
                    return Err(error("a move starts nowhere of the asker's"));
                }
                // CR 400.7: the bound candidate is the incarnation that
                // entered this turn.
                if *candidate
                    && (!who.candidate
                        || (*from, *to) != (HistoryZone::Any, HistoryZone::Battlefield)
                        || !object.0.is_empty()
                        || self.player != HistoryPlayer::Any
                        || !matches!(self.aggregate, Exists {})
                        || self.window != Turn)
                {
                    return Err(error("candidate move must be a bound entry this turn"));
                }
                Some(object)
            }
            EnterGraveyard {
                from,
                card,
                candidate,
            } => {
                if from.is_askers() || from.is_graveyard() {
                    return Err(error("a card enters a graveyard from another zone"));
                }
                if *candidate
                    && (!who.candidate || !card.is_empty() || self.player != HistoryPlayer::Any)
                {
                    return Err(error(
                        "a card put into a graveyard must be a bound candidate",
                    ));
                }
                Some(card)
            }
            LeaveGraveyard { card } => Some(card),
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
                    if !who.candidate
                        || !candidate
                        || defender.is_some()
                        || self.player != HistoryPlayer::Any
                        || !matches!(self.aggregate, Exists {})
                        || !matches!(self.window, Turn | PreviousTurn | Combat)
                        || described(&Kept::default(), participant).is_err()
                        || described(&Kept::default(), counterpart).is_err()
                    {
                        return Err(error(
                            "block relation requires a bound candidate and declaration window",
                        ));
                    }
                } else if *candidate
                    // CR 400.7, 508.1, 509.1: the bound candidate itself was
                    // declared in its role, in someone's own last turn or in
                    // this one.
                    && (!who.candidate
                        || defender.is_some()
                        || !participant.0.is_empty()
                        || !matches!(self.aggregate, Exists {})
                        || !match self.window {
                            Turn | Combat => self.player == HistoryPlayer::Any,
                            OwnLastTurn => matches!(
                                self.player,
                                HistoryPlayer::Controller | HistoryPlayer::CandidateController
                            ),
                            _ => false,
                        })
                {
                    return Err(error(
                        "candidate declaration requires a bound candidate this turn",
                    ));
                }
                if matches!(defender, Some(HistoryPlayer::BoundVar { .. })) {
                    return Err(error("bound player as a defender selector"));
                }
                if defender.is_some() && *role != HistoryCombatRole::Attacker
                    || matches!(
                        defender,
                        Some(
                            HistoryPlayer::EventPlayer { .. }
                                | HistoryPlayer::EventParticipant
                                | HistoryPlayer::CandidateController
                        )
                    )
                {
                    return Err(error("defender selector has no anchor"));
                }
                Some(participant)
            }
            Damage {
                source, candidate, ..
            } => {
                if *candidate && (!who.candidate || !source.is_empty() || !self.window.is_recent())
                {
                    return Err(error("a dealer of damage must be a bound candidate"));
                }
                Some(source)
            }
            ObjectDamage { other, .. } => {
                if !who.candidate || !self.window.is_recent() || self.player != HistoryPlayer::Any {
                    return Err(error("damage to a permanent requires a bound candidate"));
                }
                Some(other)
            }
            CountersChanged { holder, .. } => Some(holder),
            Sacrifice { object } => Some(object),
            Discard { card, .. } if self.window == EventPrefix => Some(card),
            // CR 702.187b: what else was discarded may be hidden again.
            Discard { card, .. } if !card.is_empty() => {
                if !who.source || *card != Pred::source() {
                    return Err(error("only a source's own discard names its card"));
                }
                None
            }
            Activate { from } if from.is_askers() => {
                return Err(error("an ability comes from the actor's own zones"));
            }
            Activate { .. }
            | Life { .. }
            | Draw {}
            | Discard { .. }
            | CreateToken {}
            | PlayLand {}
            | BecomeTarget { .. }
            | Acted { .. } => None,
        };
        let kept = Kept {
            source: who.source || who.announced,
            moved: matches!(self.event, Move { .. } | Sacrifice { .. }),
            cast: matches!(self.event, Cast { .. }) && self.window != CastInProgress,
            announced: who.announced && matches!(self.event, Damage { .. }),
        };
        if appearance.is_some_and(|is| described(&kept, is).is_err()) {
            return Err(error(
                "predicate needs facts absent from retained appearance",
            ));
        }
        Ok(())
    }
}

/// What the turn's record keeps of a thing: the characteristics it had.
#[derive(Clone, Copy, Default)]
struct Kept {
    /// Which object it was, for whoever asks from its source.
    source: bool,
    /// CR 603.6, 603.10a: public battlefield appearance.
    moved: bool,
    /// CR 202.3e: mana value including an announced X.
    cast: bool,
    /// CR 702.76a, 702.173a: a source of damage as an announced spell reads
    /// it: under the caster's control as it dealt the damage, and a creature
    /// type of the spell or a commander.
    announced: bool,
}

impl Knows for Kept {
    fn here(&self) -> FoundOn {
        FoundOn::NOWHERE
    }
    fn player(&self, player: &PlayerExpr) -> bool {
        (self.announced || self.moved || self.cast) && player.is_you()
    }
    fn owner(&self, player: &PlayerExpr) -> bool {
        self.announced && *player == PlayerExpr::EachPlayer
    }
    fn object(&self, object: &Ref, names: Compared) -> bool {
        self.source && *object == Ref::Source && names != Compared::Related
    }
    fn shares(&self, what: SharedCharacteristic, set: &SetExpr) -> bool {
        self.announced
            && what == SharedCharacteristic::CreatureType
            && *set
                == SetExpr::One {
                    object: Ref::Source,
                }
    }
    fn closed(&self, atom: &Atom, _part: bool) -> bool {
        match atom {
            Atom::Is { .. }
            | Atom::IsNot { .. }
            | Atom::ControlledBy { .. }
            | Atom::CommanderOf { .. }
            | Atom::SharesValue { .. } => false,
            Atom::Named { .. } | Atom::Keyword { .. } | Atom::Token => !self.moved,
            Atom::ManaValue { value, .. } => !self.cast || value.as_fixed().is_none(),
            Atom::FaceDown | Atom::FaceUp => !self.moved && !self.cast,
            atom => !atom.is_characteristic(),
        }
    }
}
