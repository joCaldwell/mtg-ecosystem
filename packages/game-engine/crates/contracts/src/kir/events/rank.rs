//! CR 603.2: "for the first time each turn", "your second spell each turn":
//! an event's place among those of its kind, counted in the turn's history up
//! to and with itself.
use super::*;
use crate::kir::{
    HistoryAggregate, HistoryCast, HistoryCombatRole, HistoryEvent, HistoryPlayer, HistoryZone,
};
use crate::kir::{HistoryQuery, HistoryWindow, Recall};

/// Which of its kind an event must be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rank {
    pub nth: u32,
    /// Or any later one: "other than the first".
    #[serde(default, skip_serializing_if = "is_false")]
    pub or_later: bool,
    /// "The second spell of a turn", whoever cast the first. Otherwise each
    /// player's own are counted.
    #[serde(default, skip_serializing_if = "is_false")]
    pub anyone: bool,
    /// CR 504.1: counted in each of that player's draw steps, where "except
    /// the first" excludes nothing drawn at another time.
    #[serde(default, skip_serializing_if = "is_false")]
    pub in_draw_step: bool,
}

/// Those counted when an event of `who` is.
fn all_of(who: &PlayerExpr) -> Option<HistoryPlayer> {
    Some(match who {
        PlayerExpr::EachPlayer => HistoryPlayer::Any,
        who if who.is_you() => HistoryPlayer::Controller,
        who if *who == PlayerExpr::opponents(Context::Triggered) => HistoryPlayer::Opponents,
        _ => return None,
    })
}

impl Happening {
    /// How often it had happened this turn as it happens this time. An event
    /// no other of its kind is simultaneous with counts the turn so far; any
    /// other counts up to its own row. None for what history doesn't keep.
    pub fn so_far(&self, player: HistoryPlayer) -> Option<HistoryQuery> {
        let counts = |who: &PlayerExpr| all_of(who) == Some(player);
        let mut window = HistoryWindow::EventPrefix;
        let is_source = *self.thing() == Pred::source();
        let grouped = self.together == Some(EventGroupBy::Event);
        if self.together.is_some() != grouped {
            return None;
        }
        let who = self.who.as_ref();
        let acting = player == HistoryPlayer::EventPlayer;
        let event = match self.act {
            _ if grouped => match self.act {
                EventAct::Discards if who.is_some_and(counts) => HistoryEvent::Discard {
                    cycled: false,
                    card: self.thing().clone(),
                },
                // CR 111.2: a token's creator is its owner.
                EventAct::IsCreated
                    if matches!(&self.thing().0[..], [Atom::Token, Atom::OwnedBy { player: who }]
                    if counts(who)) =>
                {
                    HistoryEvent::CreateToken {}
                }
                // CR 404.1: a card, never a token.
                EventAct::PutIntoGraveyard
                    if self.to == Some(HistoryZone::OwnGraveyard)
                        && player == HistoryPlayer::Controller =>
                {
                    let mut card = self.thing().clone();
                    card.0.retain(|atom| *atom != Atom::isnt(Atom::Token));
                    HistoryEvent::EnterGraveyard {
                        from: self.from.unwrap_or(HistoryZone::Any),
                        card,
                        candidate: false,
                    }
                }
                _ => return None,
            },
            EventAct::BecomesTarget
                if let Some(EventCause::Targeting { kind, spell }) = &self.by
                    && is_source
                    && spell.is_empty()
                    && who.is_some_and(counts) =>
            {
                window = HistoryWindow::Turn;
                HistoryEvent::BecomeTarget { of: *kind }
            }
            EventAct::Attacks
                if is_source
                    && self.other.attacked.is_none()
                    && self.detail.is_none()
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
                    && self.damage_kind() == DamageKindFilter::Combat
                    && self.other.thing.is_none()
                    && self.other.player.as_ref().is_some_and(counts) =>
            {
                window = HistoryWindow::Turn;
                HistoryEvent::Damage {
                    source: Pred::source(),
                    kind: DamageKindFilter::Combat,
                    candidate: false,
                }
            }
            EventAct::CountersPut
                if let Some((which, false)) = self.counters()
                    && is_source
                    && who.is_none()
                    && self.much.is_none()
                    && player == HistoryPlayer::Any =>
            {
                HistoryEvent::CountersChanged {
                    holder: Pred::source(),
                    counter: which.named().cloned(),
                }
            }
            // `HistoryCast.from` has no negation.
            EventAct::Casts
                if self.not_from.is_none()
                    && !self.thing().reads_targets()
                    && (acting
                        || player == HistoryPlayer::Any
                            && who == Some(&PlayerExpr::EachPlayer)) =>
            {
                HistoryEvent::Cast {
                    filter: HistoryCast {
                        from: self.from,
                        spell: self.thing().clone(),
                        ..HistoryCast::default()
                    },
                }
            }
            EventAct::Draws if acting => HistoryEvent::Draw {},
            EventAct::GainsLife if acting => HistoryEvent::Life { gain: true },
            EventAct::LosesLife if acting => HistoryEvent::Life { gain: false },
            EventAct::Discards
                if acting
                    && self.cycled()
                    && self.by.is_none()
                    && !self.thing().reads_characteristics()
                    && !self.thing().is_ref(Ref::Source) =>
            {
                HistoryEvent::Discard {
                    cycled: true,
                    card: Pred::default(),
                }
            }
            act if act.is_action() && acting => HistoryEvent::Acted { act },
            _ => return None,
        };
        let query = HistoryQuery {
            window,
            event,
            player,
            aggregate: HistoryAggregate::Count {},
        };
        let pattern = EventPattern::Happens(self.clone());
        let recall = Recall {
            event: Some(&pattern),
            source: true,
            ..Recall::default()
        };
        (query.check_form(&recall).ok()).map(|()| query)
    }

    /// Whether it is the one its rank says, `None` when that can't be told.
    /// Simultaneous members are one occurrence but several rows, so only the
    /// first of those is counted.
    pub fn ranked(&self) -> Option<Cond> {
        let rank = self.rank?;
        let whose = match self.act {
            _ if rank.anyone => HistoryPlayer::Any,
            EventAct::IsCreated => (self.thing().0.iter()).find_map(|atom| match atom {
                Atom::OwnedBy { player } => all_of(player),
                _ => None,
            })?,
            EventAct::DealsDamage => all_of(self.other.player.as_ref()?)?,
            EventAct::PutIntoGraveyard => HistoryPlayer::Controller,
            EventAct::BecomesTarget => all_of(self.who.as_ref()?)?,
            _ if self.who.is_none() => HistoryPlayer::Any,
            _ if self.together.is_some() => all_of(self.who.as_ref()?)?,
            _ => HistoryPlayer::EventPlayer,
        };
        let query = self.so_far(whose)?;
        if rank.in_draw_step {
            let first = Rank {
                nth: 2,
                or_later: true,
                anyone: false,
                in_draw_step: true,
            };
            if self.act != EventAct::Draws || rank != first {
                return None;
            }
            // Outside a draw step there is none to except.
            let theirs = Cond::Among {
                player: PlayerExpr::active(),
                players: PlayerExpr::Is {
                    who: Ref::EventPlayer {
                        role: EventPlayerRole::Actor,
                    },
                },
            };
            let query = HistoryQuery {
                window: HistoryWindow::DrawStepPrefix,
                ..query
            };
            let conditions = vec![theirs, query.compare(Cmp::Exactly, 1.into())];
            return Some(Cond::Not {
                condition: Box::new(Cond::All { conditions }),
            });
        }
        let rows = self.together.is_some() || self.counters().is_some() && self.reaches().is_none();
        let (last, cmp) = match rank.or_later {
            true => (2, Cmp::AtLeast),
            false => (if rows { 1 } else { 4 }, Cmp::Exactly),
        };
        let told = if rank.or_later {
            rank.nth == last && !rows
        } else {
            (1..=last).contains(&rank.nth)
        };
        told.then(|| query.compare(cmp, i64::from(rank.nth).into()))
    }

    /// What must be true right after it, beside what the matcher reads of it
    /// (CR 603.2): its `when`, but whose turn it is, and its rank.
    pub fn asks(&self) -> impl Iterator<Item = Cond> {
        let when = (self.when.as_deref()).filter(|_| self.in_turn_of().is_none());
        when.cloned().into_iter().chain(self.ranked())
    }
}
