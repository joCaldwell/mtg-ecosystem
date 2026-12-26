//! What each event supplies to the text it triggers, read from its act's row
//! and its own fields (CR 603.2, 608.2h).
use super::*;
use crate::FunctioningZone;

/// What one event supplies.
struct Reads<'a> {
    /// The thing it happened to, and the other one.
    subject: Option<ObjectFact<'a>>,
    other: Option<ObjectFact<'a>>,
    /// CR 400.7e, 603.6c: the move names its card's public zone.
    successor: bool,
    players: Players,
    /// CR 603.2, 608.2h: it has a number, "that much" or "that many".
    amount: bool,
    looks_back: bool,
    only_in_combat: bool,
    /// Whether a printed "while" can be read right after it.
    gate: bool,
    /// Where its ability functions; none when its alternatives disagree.
    zone: Option<FunctioningZone>,
}

#[derive(Clone, Copy)]
struct ObjectFact<'a> {
    /// The filter that matched it, when one leaf did.
    pred: Option<&'a Pred>,
    /// CR 110.1: whether it was then a permanent on the battlefield.
    battlefield: bool,
}

/// A set of player roles.
#[derive(Clone, Copy, Default)]
struct Players(u8);

impl Players {
    fn with(self, role: EventPlayerRole, when: bool) -> Self {
        Self(self.0 | u8::from(when) << role as u8)
    }

    fn contains(self, role: EventPlayerRole) -> bool {
        self.0 & (1 << role as u8) != 0
    }
}

fn both<'a>(a: Option<ObjectFact<'a>>, b: Option<ObjectFact<'a>>) -> Option<ObjectFact<'a>> {
    let (a, b) = a.zip(b)?;
    Some(ObjectFact {
        pred: None,
        battlefield: a.battlefield && b.battlefield,
    })
}

impl Reads<'_> {
    /// CR 603.2c: what an ability observing either event can read. The object
    /// of "attacks or blocks" is one thing.
    fn or(self, other: Self) -> Self {
        Self {
            subject: both(self.subject, other.subject),
            other: both(self.other, other.other),
            successor: self.successor && other.successor,
            players: Players(self.players.0 & other.players.0),
            amount: self.amount && other.amount,
            looks_back: self.looks_back || other.looks_back,
            only_in_combat: self.only_in_combat && other.only_in_combat,
            gate: self.gate && other.gate,
            zone: self.zone.filter(|zone| other.zone == Some(*zone)),
        }
    }
}

impl Happening {
    /// What one occurrence supplies, before any grouping.
    fn single(&self) -> Reads<'_> {
        use EventAct as Act;
        use EventPlayerRole as Who;
        let row = self.act.row();
        let combat = self.damage_kind() == DamageKindFilter::Combat;
        // CR 120.2, 510.1a: a dealer can also be a spell, unless the damage is
        // combat damage, the source's host deals it or the text says "a
        // creature" (CR 109.2).
        let stands = row.stands
            && (self.act != Act::DealsDamage
                || combat
                || self.thing().is_ref(Ref::AttachedTo)
                || (Pred::creatures().0.iter()).all(|atom| self.thing().0.contains(atom)));
        let subject = (self.what.as_ref())
            .filter(|_| row.names_what)
            .map(|what| ObjectFact {
                pred: Some(what),
                battlefield: stands,
            });
        // CR 113.6: an ability of a card elsewhere can be activated.
        let other = match (self.act, &self.other.thing) {
            (Act::Activates, thing) => Some(ObjectFact {
                pred: Some(thing.as_ref().unwrap_or(&super::ANYTHING)),
                battlefield: false,
            }),
            // Those of a declaration are many.
            (Act::Blocks | Act::BecomesBlocked, _) => None,
            (_, thing) => thing.as_ref().map(|thing| ObjectFact {
                pred: Some(thing),
                battlefield: true,
            }),
        };
        let attacked = match self.act {
            // CR 508.3b: each part of a declaration has its one defender.
            Act::DeclaresAttack => {
                self.attack().per_defender
                    && (self.other.attacked.as_ref()).is_some_and(|test| {
                        test.planeswalker_controller.is_none() && test.player.is_some()
                    })
            }
            _ => row.defended,
        };
        let controlled = match self.act {
            Act::Spared | Act::DamagePrevented | Act::BlocksCreature => false,
            Act::Activates => true,
            _ => subject.is_some(),
        };
        // A permanent's mark has a giver, whom only the event tests.
        let actor = row.names_who && !(self.act == Act::GainsMark && self.what.is_some());
        let players = Players::default()
            .with(Who::Actor, actor)
            .with(Who::Other, attacked || self.other.player.is_some())
            .with(Who::ControllerOfEventObject, controlled)
            .with(Who::ActivePlayer, self.act == Act::StepBegins);
        let looks_back = row.seen == Seen::Back;
        let casts_source = self.casts_source();
        Reads {
            subject,
            other,
            successor: row.successor
                || self.act == Act::Leaves && self.to == Some(HistoryZone::Exile),
            players,
            amount: row.counts
                && self.reaches().is_none()
                && self.attack().including.is_none()
                && (self.counters()).is_none_or(|(which, _)| which.named().is_some()),
            looks_back,
            only_in_combat: row.in_combat
                || combat
                || self.step().is_some_and(BeginningStep::in_combat),
            gate: !looks_back
                && !matches!(self.act, Act::Copies | Act::Activates)
                && (self.act != Act::Casts || casts_source),
            zone: Some(if casts_source {
                FunctioningZone::Stack
            } else if self.puts_source_card() {
                FunctioningZone::Graveyard
            } else {
                FunctioningZone::Battlefield
            }),
        }
    }

    /// What it supplies, a "one or more" group what its members share.
    fn reads(&self) -> Reads<'_> {
        let one = self.single();
        let Some(by) = self.together else {
            return one;
        };
        // Members of one event are no count of damage or of counters.
        let uncounted = matches!(
            self.act,
            EventAct::DealsDamage | EventAct::CountersPut | EventAct::CountersRemoved
        );
        Reads {
            // A source-keyed damage group has one dealer.
            subject: (one.subject)
                .filter(|_| by == EventGroupBy::Source)
                .map(|fact| ObjectFact { pred: None, ..fact }),
            other: None,
            successor: false,
            players: Players::default().with(EventPlayerRole::Other, by == EventGroupBy::Recipient),
            // CR 603.2c: "that many" cards or permanents; a source's total,
            // or all the damage dealt to one player.
            amount: by != EventGroupBy::Event || !uncounted,
            zone: Some(FunctioningZone::Battlefield),
            ..one
        }
    }

    /// CR 603.2c: whether the event has this "one or more" reading.
    pub(super) fn groups_by(&self, by: EventGroupBy) -> bool {
        self.act.row().together.contains(&by)
            && match self.act {
                EventAct::Enters => self.from.is_none(),
                EventAct::CountersPut | EventAct::CountersRemoved => {
                    self.much.is_none() && self.counters().is_some_and(|(_, each)| !each)
                }
                // CR 701.9a: one player's discards.
                EventAct::Discards => {
                    self.who.as_ref().is_some_and(PlayerExpr::is_you)
                        && self.detail.is_none()
                        && self.by.is_none()
                }
                // CR 603.2c, 603.10a: one card filter and one observer view.
                EventAct::LeavesGraveyard | EventAct::PutIntoGraveyard | EventAct::PutIntoExile => {
                    self.not_from.is_none() && self.thing().asks_nontoken()
                }
                _ => true,
            }
    }
}

impl EventPattern {
    fn reads(&self) -> Reads<'_> {
        match self {
            Self::Happens(one) => one.reads(),
            Self::AnyOf { first, second } => first.reads().or(second.reads()),
            Self::ManaSpent { spell } => Reads {
                subject: Some(ObjectFact {
                    pred: Some(spell),
                    battlefield: false,
                }),
                other: None,
                successor: false,
                players: Players::default(),
                amount: false,
                looks_back: false,
                only_in_combat: false,
                gate: true,
                zone: Some(FunctioningZone::Battlefield),
            },
        }
    }

    pub fn reporting_key(&self) -> &'static str {
        match self {
            Self::Happens(one) if one.together.is_some() => "grouped",
            Self::Happens(one) => one.act.row().key,
            Self::AnyOf { .. } if self.together().is_some() => "grouped",
            Self::AnyOf { .. } => "any_of",
            Self::ManaSpent { .. } => "mana_spent",
        }
    }

    /// The predicate on the one event's object, when it has one.
    pub fn object(&self) -> Option<&Pred> {
        match self {
            Self::Happens(one) if one.together.is_none() => one.what.as_ref(),
            Self::ManaSpent { spell } => Some(spell),
            _ => None,
        }
    }

    /// CR 603.10a: a leaves-the-battlefield or sacrifice event, which the
    /// game checks in the state immediately before it. A "one or more" group
    /// looks back when its members do.
    pub fn looks_back(&self) -> bool {
        self.reads().looks_back
    }

    /// CR 506.1: the event happens only during a combat phase. A step never
    /// ends with an object on the stack (CR 500.2), so an ability this event
    /// triggers also resolves in that combat phase.
    pub fn only_in_combat(&self) -> bool {
        self.reads().only_in_combat
    }

    /// The source must be in the zone from which this event's ability functions.
    /// An ability has one functioning zone, so all its alternatives agree.
    pub fn functioning_zone(&self) -> Option<FunctioningZone> {
        self.reads().zone
    }

    /// CR 603.2, 603.10: a printed "while" is read in the state immediately
    /// after its event. A look-back event ([`Self::looks_back`], CR 603.10a)
    /// would read it before the event, and a copy event as the copy is put
    /// on the stack (CR 707.10); neither has a gate reader. A spell's own
    /// cast reads it as that spell becomes cast (CR 601.2i); another spell's
    /// cast has no gate reader.
    pub fn supports_trigger_gate(&self) -> bool {
        self.reads().gate
    }

    fn object_fact(&self, role: EventObjectRole) -> Option<ObjectFact<'_>> {
        match role {
            EventObjectRole::Subject => self.reads().subject,
            EventObjectRole::Other => self.reads().other,
            EventObjectRole::ZoneChangeSuccessor | EventObjectRole::Chosen => None,
        }
    }

    /// CR 603.2: the filter matching a particular object role in one leaf.
    /// A zone-change successor is proved by the move, not a second filter.
    pub fn object_role_predicate(&self, role: EventObjectRole) -> Option<&Pred> {
        self.object_fact(role)?.pred
    }

    /// CR 603.2c: each alternative must supply the exact role read by
    /// the body. A source-keyed damage group has one dealer.
    pub fn supplies_object(&self, role: EventObjectRole) -> bool {
        if role == EventObjectRole::ZoneChangeSuccessor {
            self.reads().successor
        } else {
            self.object_fact(role).is_some()
        }
    }

    /// CR 701.54d: the role is bound only when the action actually chose
    /// an object; a condition reads it absent as unsatisfied.
    pub fn may_supply_object(&self, role: EventObjectRole) -> bool {
        role == EventObjectRole::Chosen && self.all(|one| one.act.chooses_object())
    }

    /// CR 110.1, 120.2, 510.1a: a live permanent action requires a
    /// battlefield appearance. A characteristic filter alone does not prove
    /// a zone.
    pub fn supplies_battlefield_object(&self, role: EventObjectRole) -> bool {
        (self.object_fact(role)).is_some_and(|fact| fact.battlefield)
    }

    /// CR 603.10a, 608.2h: whether it names in this role the permanent it
    /// moved off the battlefield, as it last existed there.
    pub fn departs(&self, role: EventObjectRole) -> bool {
        role == EventObjectRole::Subject
            && self.supplies_object(role)
            && self.all(|one| one.act.looks_back())
    }

    /// CR 601.2, 707.10: whether it names in this role a spell on the stack.
    pub fn names_spell(&self, role: EventObjectRole) -> bool {
        role == EventObjectRole::Subject
            && self.alternatives().all(|leaf| match leaf {
                Self::Happens(one) => one.act.of_spell(),
                _ => matches!(leaf, Self::ManaSpent { .. }),
            })
    }

    /// CR 110.1, 400.7e, 603.2c: each leaf of a real group supplies a
    /// battlefield appearance in this role, or the cards its members became.
    pub fn supplies_members(&self, role: EventObjectRole) -> bool {
        self.all(|one| {
            let member = one.single();
            match role {
                _ if one.act == EventAct::DeclaresAttack => role == EventObjectRole::Subject,
                _ if one.together.is_none() => false,
                EventObjectRole::Subject => member.subject.is_some_and(|fact| fact.battlefield),
                EventObjectRole::Other => member.other.is_some_and(|fact| fact.battlefield),
                EventObjectRole::ZoneChangeSuccessor => member.successor,
                EventObjectRole::Chosen => false,
            }
        })
    }

    /// CR 603.2, 608.2h: whether every alternative supplies the named player.
    pub fn supplies_player(&self, role: EventPlayerRole) -> bool {
        self.reads().players.contains(role)
    }

    /// CR 508.5: whether the other player is the defending one.
    pub fn names_defender(&self) -> bool {
        self.supplies_player(EventPlayerRole::Other) && self.all(|one| one.act.row().defended)
    }

    /// CR 120.3: whether the other player is one dealt damage.
    pub fn names_damaged(&self) -> bool {
        self.supplies_player(EventPlayerRole::Other)
            && self.all(|one| matches!(one.act, EventAct::DealsDamage | EventAct::DamagePrevented))
    }

    /// Of these, the players a condition can read as the event is matched.
    pub(in crate::kir) fn supplies_condition_player(&self, role: EventPlayerRole) -> bool {
        use EventPlayerRole as Role;
        self.supplies_player(role)
            && match role {
                Role::ControllerOfEventObject => {
                    self.all(|one| matches!(one.act, EventAct::Enters | EventAct::IsCreated))
                }
                // A planeswalker's damage names no player.
                Role::Other => {
                    self.names_defender()
                        || self.all(|one| {
                            one.act == EventAct::DealsDamage
                                && one.together.is_none()
                                && one.other.thing.is_none()
                        })
                }
                Role::Actor | Role::ActivePlayer => true,
            }
    }

    /// CR 603.2, 608.2h: whether every alternative records a scalar quantity.
    pub fn supplies_amount(&self, role: EventAmountRole) -> bool {
        match role {
            EventAmountRole::Occurrence => self.reads().amount,
            EventAmountRole::Incoming => self.is(EventAct::DamagePrevented),
        }
    }
}
