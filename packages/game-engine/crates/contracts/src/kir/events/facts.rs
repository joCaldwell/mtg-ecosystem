//! The one list of events: what each supplies to the text it triggers, and
//! how it is observed (CR 603.2). A new event is one arm of
//! [`EventPattern::facts`].
use super::*;
use crate::FunctioningZone;

/// What one event supplies, read from the pattern's own fields.
pub(super) struct PatternFacts<'a> {
    pub(super) key: &'static str,
    /// The predicate on the event's object.
    pub(super) object: Option<&'a Pred>,
    /// The player the event names, matched as a trigger's player.
    pub(super) player: Option<&'a PlayerExpr>,
    /// The objects its text can name, besides a move's successor.
    objects: [Option<ObjectFact<'a>>; 2],
    /// The object both events of a union happened to, whatever each calls it.
    subject: Option<ObjectFact<'a>>,
    /// CR 400.7e, 603.6c: the move names its card's public zone.
    successor: bool,
    players: Players,
    /// CR 603.2, 608.2h: it has a number, "that much" or "that many".
    amount: bool,
    /// CR 603.10a: it is checked in the state immediately before it.
    looks_back: bool,
    only_in_combat: bool,
    /// Whether a printed "while" can be read right after it.
    gate: bool,
    /// Where its ability functions; none when its alternatives disagree.
    zone: Option<FunctioningZone>,
    /// CR 603.2c: the "one or more" readings it allows.
    groups: &'static [EventGroupBy],
}

#[derive(Clone, Copy)]
struct ObjectFact<'a> {
    role: EventObjectRole,
    /// The filter that matched it, when one leaf did.
    pred: Option<&'a Pred>,
    /// CR 110.1: whether it was then a permanent on the battlefield.
    battlefield: bool,
}

impl<'a> ObjectFact<'a> {
    fn new(role: EventObjectRole, pred: &'a Pred) -> Self {
        use EventObjectRole as Role;
        Self {
            role,
            pred: Some(pred),
            battlefield: !role.departed() && !matches!(role, Role::DealtDamage | Role::CastSpell),
        }
    }
}

/// A set of player roles.
#[derive(Clone, Copy, Default)]
struct Players(u16);

impl Players {
    const fn of(roles: &[EventPlayerRole]) -> Self {
        let (mut set, mut next) = (0, 0);
        while next < roles.len() {
            set |= 1 << roles[next] as u16;
            next += 1;
        }
        Self(set)
    }

    fn with(self, role: EventPlayerRole, when: bool) -> Self {
        Self(self.0 | u16::from(when) << role as u16)
    }

    fn contains(self, role: EventPlayerRole) -> bool {
        self.0 & (1 << role as u16) != 0
    }
}

impl<'a> PatternFacts<'a> {
    /// An event that supplies nothing.
    fn new(key: &'static str) -> Self {
        Self {
            key,
            object: None,
            player: None,
            objects: [None; 2],
            subject: None,
            successor: false,
            players: Players::default(),
            amount: false,
            looks_back: false,
            only_in_combat: false,
            gate: true,
            zone: Some(FunctioningZone::Battlefield),
            groups: &[],
        }
    }

    /// An event of `object`, which its text names in `role`.
    fn of(key: &'static str, role: EventObjectRole, object: &'a Pred) -> Self {
        Self {
            object: Some(object),
            players: Players::of(&[EventPlayerRole::ControllerOfEventObject]),
            ..Self::new(key).supplying(role, object)
        }
    }

    /// An event of `player`, which its text names in `role`.
    fn by(key: &'static str, role: EventPlayerRole, player: &'a PlayerExpr) -> Self {
        Self {
            player: Some(player),
            players: Players::of(&[role]),
            ..Self::new(key)
        }
    }

    fn supplying(mut self, role: EventObjectRole, pred: &'a Pred) -> Self {
        let place = usize::from(self.objects[0].is_some());
        self.objects[place] = Some(ObjectFact::new(role, pred));
        self
    }

    fn in_combat(self) -> Self {
        Self {
            only_in_combat: true,
            ..self
        }
    }

    fn back(self) -> Self {
        Self {
            looks_back: true,
            gate: false,
            ..self
        }
    }

    fn object_fact(&self, role: EventObjectRole) -> Option<ObjectFact<'a>> {
        (self.objects.into_iter().chain([self.subject]).flatten()).find(|fact| fact.role == role)
    }

    /// The object the event happened to.
    fn own_object(&self) -> Option<ObjectFact<'a>> {
        self.subject.or_else(|| {
            self.objects[0].filter(|fact| fact.pred.is_some() && fact.pred == self.object)
        })
    }

    /// CR 603.2c: what an ability observing either event can read. The object
    /// of "attacks or blocks" is one thing, though each event has its own
    /// name for it.
    fn or(self, other: &Self, groups: &'static [EventGroupBy]) -> Self {
        let subject = self.own_object().zip(other.own_object());
        let both = |fact: ObjectFact<'a>| {
            let second = other.object_fact(fact.role)?;
            Some(ObjectFact {
                pred: None,
                battlefield: fact.battlefield && second.battlefield,
                ..fact
            })
        };
        Self {
            key: "any_of",
            object: None,
            player: None,
            objects: self.objects.map(|fact| fact.and_then(both)),
            subject: subject.map(|(first, second)| ObjectFact {
                role: EventObjectRole::Subject,
                pred: None,
                battlefield: first.battlefield && second.battlefield,
            }),
            successor: self.successor && other.successor,
            players: Players(self.players.0 & other.players.0),
            amount: self.amount && other.amount,
            looks_back: self.looks_back || other.looks_back,
            only_in_combat: self.only_in_combat && other.only_in_combat,
            gate: self.gate && other.gate,
            zone: self.zone.filter(|zone| other.zone == Some(*zone)),
            groups,
        }
    }

    /// CR 603.2c: "one or more" of these events, by `by`.
    fn grouped(self, by: EventGroupBy, uncounted: bool) -> Self {
        let dealer = |fact: ObjectFact<'a>| {
            (by == EventGroupBy::Source && fact.role == EventObjectRole::DealtDamage)
                .then_some(ObjectFact { pred: None, ..fact })
        };
        Self {
            key: "grouped",
            object: None,
            player: None,
            objects: self.objects.map(|fact| fact.and_then(dealer)),
            subject: None,
            successor: false,
            players: Players::default().with(
                EventPlayerRole::DamagedPlayer,
                by == EventGroupBy::Recipient,
            ),
            // CR 603.2c: "that many" cards or permanents; a source's total,
            // or all the damage dealt to one player.
            amount: match by {
                EventGroupBy::Event => !uncounted,
                EventGroupBy::Source => true,
                EventGroupBy::Recipient => true,
            },
            zone: Some(FunctioningZone::Battlefield),
            groups: &[],
            ..self
        }
    }
}

const NOT_GROUPED: &[EventGroupBy] = &[];
const BY_EVENT: &[EventGroupBy] = &[EventGroupBy::Event];
const BY_ANY: &[EventGroupBy] = &[
    EventGroupBy::Event,
    EventGroupBy::Recipient,
    EventGroupBy::Source,
];

impl EventPattern {
    pub(super) fn facts(&self) -> PatternFacts<'_> {
        use EventObjectRole as Role;
        use EventPlayerRole as Who;
        type Facts<'a> = PatternFacts<'a>;
        let controller = Players::of(&[Who::ControllerOfEventObject]);
        match self {
            Self::CountersChanged {
                object,
                counter,
                by,
                occurs,
                ..
            } => Facts {
                player: by.as_ref(),
                amount: counter.named().is_some()
                    && !matches!(occurs, CounterOccurrence::Reaching(_)),
                groups: if *occurs == CounterOccurrence::Together {
                    BY_EVENT
                } else {
                    NOT_GROUPED
                },
                ..Facts::of("counters_changed", Role::Subject, object)
            },
            Self::Enters { object, from, .. } => Facts {
                successor: true,
                groups: if from.is_none() {
                    BY_EVENT
                } else {
                    NOT_GROUPED
                },
                ..Facts::of("enters", Role::Entered, object)
            },
            Self::Dies { object } => Facts {
                successor: true,
                groups: BY_EVENT,
                ..Facts::of("dies", Role::Died, object)
                    .supplying(Role::LeftBattlefield, object)
                    .back()
            },
            Self::BecomesTapped {
                object,
                activator,
                payment,
                untapped,
                ..
            } => {
                let (key, role) = match activator {
                    Some(_) => ("taps_for_mana", Role::ManaProducer),
                    None if *untapped => ("becomes_untapped", Role::Subject),
                    None => ("becomes_tapped", Role::Subject),
                };
                let facts = Facts {
                    player: activator.as_ref(),
                    players: controller.with(Who::ActivatingPlayer, activator.is_some()),
                    ..Facts::of(key, role, object)
                };
                match payment {
                    Some(TapPayment { source, .. }) => facts.supplying(Role::AbilitySource, source),
                    None => facts,
                }
            }
            Self::BecomesStatus { object, status } => {
                let role = match status {
                    ObjectStatus::FaceUp => Role::TurnedFaceUp,
                    ObjectStatus::Transformed => Role::Transformed,
                    _ => Role::Subject,
                };
                Facts::of("becomes_status", role, object)
            }
            Self::MarkGained { subject, .. } => match subject {
                ActionSubject::Player(player) => {
                    Facts::by("mark_gained", Who::ActingPlayer, player)
                }
                ActionSubject::Object(object) => Facts::of("mark_gained", Role::Subject, object),
            },
            Self::Attacks { attacker, .. } => Facts {
                players: controller
                    .with(Who::AttackingPlayer, true)
                    .with(Who::DefendingPlayer, true),
                ..Facts::of("attacks", Role::Attacked, attacker).in_combat()
            },
            Self::AttackDeclaration {
                player,
                attackers,
                including,
                defender,
                per_defender,
                ..
            } => {
                let attacked = (defender.as_ref())
                    .filter(|test| *per_defender && test.planeswalker_controller.is_none())
                    .and_then(|test| test.player.as_ref());
                Facts {
                    object: Some(attackers),
                    amount: including.is_none(),
                    players: Players::of(&[Who::AttackingPlayer])
                        .with(Who::DefendingPlayer, attacked.is_some()),
                    ..Facts::by("attack_declaration", Who::AttackingPlayer, player).in_combat()
                }
            }
            Self::AttacksAlone { attacker, .. } => Facts {
                players: controller
                    .with(Who::AttackingPlayer, true)
                    .with(Who::DefendingPlayer, true),
                ..Facts::of("attacks_alone", Role::Attacked, attacker).in_combat()
            },
            Self::AttacksWithGreaterPower { attacker } => {
                Facts::of("attacks_with_greater_power", Role::Attacked, attacker).in_combat()
            }
            Self::AttacksUnblocked { attacker, .. } => Facts {
                players: controller.with(Who::DefendingPlayer, true),
                ..Facts::of("attacks_unblocked", Role::Attacked, attacker).in_combat()
            },
            Self::Cast { caster, spell, .. } => {
                let own = self.casts_source();
                Facts {
                    player: Some(caster),
                    players: controller.with(Who::Caster, true),
                    gate: own,
                    zone: Some(if own {
                        FunctioningZone::Stack
                    } else {
                        FunctioningZone::Battlefield
                    }),
                    ..Facts::of("cast", Role::CastSpell, spell)
                }
            }
            Self::Copy { copier, spell } => Facts {
                player: Some(copier),
                players: controller.with(Who::Caster, true),
                gate: false,
                ..Facts::of("copy", Role::CastSpell, spell)
            },
            Self::Activates { player, source, .. } => {
                let mut facts = Facts {
                    object: Some(source),
                    players: controller.with(Who::ActivatingPlayer, true),
                    gate: false,
                    ..Facts::by("activates", Who::ActivatingPlayer, player)
                        .supplying(Role::AbilitySource, source)
                };
                // CR 113.6: an ability of a card elsewhere can be activated.
                if let Some(source) = &mut facts.objects[0] {
                    source.battlefield = false;
                }
                facts
            }
            Self::ManaSpent { spell } => Facts {
                players: Players::default(),
                ..Facts::of("mana_spent", Role::CastSpell, spell)
            },
            Self::BecomesTarget {
                player: Some(_),
                by,
                ..
            } => Facts::by("becomes_target", Who::TargetingPlayer, by),
            Self::BecomesTarget { object, by, .. } => Facts {
                player: Some(by),
                players: controller.with(Who::TargetingPlayer, true),
                ..Facts::of("becomes_target", Role::Subject, object)
            },
            Self::AttachmentChanges {
                attachment,
                host,
                detached: true,
            } => Facts {
                object: Some(attachment),
                ..Facts::new("becomes_unattached")
                    .supplying(Role::Host, host)
                    .back()
            },
            Self::AttachmentChanges {
                attachment, host, ..
            } => {
                Facts::of("becomes_attached", Role::Subject, attachment).supplying(Role::Host, host)
            }
            Self::Expends { player, .. } => Facts::by("expends", Who::ActingPlayer, player),
            Self::Draws { player } => Facts::by("draws", Who::DrawingPlayer, player),
            Self::GainsLife { player } => Facts {
                amount: true,
                ..Facts::by("gains_life", Who::ActingPlayer, player)
            },
            Self::LosesLife { player } => Facts {
                amount: true,
                ..Facts::by("loses_life", Who::ActingPlayer, player)
            },
            Self::Sacrifices { player, object, .. } => Facts {
                player: Some(player),
                players: controller.with(Who::ActingPlayer, true),
                ..Facts::of("sacrifices", Role::Sacrificed, object).back()
            },
            Self::LandPlayed { player, land, .. } => Facts {
                object: Some(land),
                ..Facts::by("land_played", Who::Caster, player)
            },
            Self::Discards {
                player,
                card,
                cycled,
                cause,
            } => Facts {
                object: Some(card),
                successor: true,
                // CR 701.9a: one player's discards.
                groups: if player.is_you() && !cycled && cause.is_none() {
                    BY_EVENT
                } else {
                    NOT_GROUPED
                },
                // CR 702.29c: "when you discard this card" triggers from the
                // graveyard it was put into.
                zone: Some(if self.puts_source_card() {
                    FunctioningZone::Graveyard
                } else {
                    FunctioningZone::Battlefield
                }),
                ..Facts::by("discards", Who::ActingPlayer, player)
            },
            Self::Mills { player, card } => Facts {
                object: Some(card),
                ..Facts::by("mills", Who::ActingPlayer, player)
            },
            Self::CoinFlip { player, .. } => Facts::by("coin_flip", Who::ActingPlayer, player),
            Self::LinkedStaticApplied { .. } => Facts::new("linked_static_applied"),
            Self::KeywordAction { subject, action } => {
                let key = "keyword_action";
                match subject {
                    // CR 701.22a: the cards the scry looked at.
                    ActionSubject::Player(player) => Facts {
                        amount: *action == KeywordAction::Scry,
                        ..Facts::by(key, Who::ActingPlayer, player)
                    },
                    ActionSubject::Object(object) => Facts::of(key, Role::Subject, object),
                }
            }
            Self::Moves {
                object,
                from,
                not_from,
                to,
            } => {
                let facts = Facts {
                    object: Some(object),
                    successor: to.is_some_and(HistoryZone::is_graveyard),
                    // CR 603.2c, 603.10a: one card filter and one observer
                    // view.
                    groups: if not_from.is_none() && object.asks_nontoken() {
                        BY_EVENT
                    } else {
                        NOT_GROUPED
                    },
                    zone: Some(if self.puts_source_card() {
                        FunctioningZone::Graveyard
                    } else {
                        FunctioningZone::Battlefield
                    }),
                    ..Facts::new("moves")
                };
                if from.is_some_and(HistoryZone::is_graveyard) && *to != Some(HistoryZone::Exile) {
                    facts.back()
                } else {
                    facts
                }
            }
            Self::LeavesBattlefield { object, to, .. } => Facts {
                successor: *to == Some(HistoryZone::Exile),
                groups: BY_EVENT,
                ..Facts::of("leaves_battlefield", Role::LeftBattlefield, object).back()
            },
            Self::Blocks { blocker, .. } => Facts::of("blocks", Role::Subject, blocker).in_combat(),
            Self::BecomesBlocked { attacker, .. } => Facts {
                players: controller.with(Who::DefendingPlayer, true),
                ..Facts::of("becomes_blocked", Role::Attacked, attacker).in_combat()
            },
            Self::BlockingPair {
                subject,
                attacker,
                blocker,
            } => {
                let of_attacker = *subject == BlockingSubject::Attacker;
                let (object, other) = if of_attacker {
                    (attacker, blocker)
                } else {
                    (blocker, attacker)
                };
                Facts {
                    object: Some(object),
                    players: Players::default().with(Who::ControllerOfEventObject, of_attacker),
                    ..Facts::of("blocking_pair", Role::Subject, object)
                        .supplying(Role::CombatCounterpart, other)
                        .in_combat()
                }
            }
            Self::IsDealtDamage { object, kind } => Facts {
                amount: true,
                only_in_combat: *kind == DamageKindFilter::Combat,
                ..Facts::of("is_dealt_damage", Role::Damaged, object)
            },
            Self::DamagePrevented {
                source,
                recipient,
                permanent_recipient,
            } => {
                let mut facts = Facts {
                    object: source.as_ref(),
                    player: recipient.as_ref(),
                    amount: true,
                    players: Players::default().with(Who::DamagedPlayer, recipient.is_some()),
                    ..Facts::new("damage_prevented")
                };
                if let Some(source) = source {
                    facts = facts.supplying(Role::DealtDamage, source);
                }
                if let Some(permanent) = permanent_recipient {
                    facts = facts.supplying(Role::Damaged, permanent);
                }
                facts
            }
            Self::Spared { object } => Facts {
                players: Players::default(),
                ..Facts::of("spared", Role::Spared, object)
            },
            Self::StepBegins { step, active } => Facts {
                only_in_combat: step.in_combat(),
                ..Facts::by("step_begins", Who::ActivePlayer, active)
            },
            Self::DayNightChanged { .. } => Facts::new("day_night_changed"),
            Self::DealsDamage {
                source,
                kind,
                recipient,
                permanent_recipient,
                ..
            } => {
                let combat = *kind == DamageKindFilter::Combat;
                let mut facts = Facts {
                    player: recipient.as_ref(),
                    amount: true,
                    only_in_combat: combat,
                    players: controller.with(Who::DamagedPlayer, recipient.is_some()),
                    groups: BY_ANY,
                    ..Facts::of("deals_damage", Role::DealtDamage, source)
                };
                // CR 120.2, 510.1a: a dealer can also be a spell, unless the
                // damage is combat damage, the source's host deals it or the
                // text says "a creature" (CR 109.2).
                let creature = Pred::creatures().0;
                let permanent = combat
                    || source.is_ref(Ref::AttachedTo)
                    || creature.iter().all(|atom| source.0.contains(atom));
                if let Some(dealer) = &mut facts.objects[0] {
                    dealer.battlefield = permanent;
                }
                match permanent_recipient {
                    Some(object) => facts.supplying(Role::Damaged, object),
                    None => facts,
                }
            }
            Self::Grouped { pattern, by } => {
                // Its members are no count of damage or of counters.
                let uncounted = (pattern.alternatives()).any(|leaf| {
                    matches!(
                        leaf,
                        Self::DealsDamage { .. } | Self::CountersChanged { .. }
                    )
                });
                pattern.facts().grouped(*by, uncounted)
            }
            Self::AnyOf { first, second } => {
                let groups = if self
                    .alternatives()
                    .all(|leaf| matches!(leaf, Self::DealsDamage { .. }))
                {
                    BY_ANY
                } else if (self.alternatives())
                    .all(|leaf| matches!(leaf, Self::Enters { from: None, .. }))
                    || (self.alternatives()).all(|leaf| {
                        matches!(leaf, Self::Moves { to: Some(_), .. })
                            && leaf.groups_by(EventGroupBy::Event)
                    })
                {
                    BY_EVENT
                } else {
                    NOT_GROUPED
                };
                first.facts().or(&second.facts(), groups)
            }
        }
    }

    pub fn reporting_key(&self) -> &'static str {
        self.facts().key
    }

    /// The predicate on the event's object, when the event has one.
    pub fn object(&self) -> Option<&Pred> {
        self.facts().object
    }

    /// CR 603.10a: a leaves-the-battlefield or sacrifice event, which the
    /// game checks in the state immediately before it. A "one or more" group
    /// looks back when its members do.
    pub fn looks_back(&self) -> bool {
        self.facts().looks_back
    }

    /// CR 506.1: the event happens only during a combat phase. A step never
    /// ends with an object on the stack (CR 500.2), so an ability this event
    /// triggers also resolves in that combat phase.
    pub fn only_in_combat(&self) -> bool {
        self.facts().only_in_combat
    }

    /// The source must be in the zone from which this event's ability functions.
    /// An ability has one functioning zone, so all its alternatives agree.
    pub fn functioning_zone(&self) -> Option<FunctioningZone> {
        self.facts().zone
    }

    /// CR 603.2, 603.10: a printed "while" is read in the state immediately
    /// after its event. A look-back event ([`Self::looks_back`], CR 603.10a)
    /// would read it before the event, and a copy event as the copy is put
    /// on the stack (CR 707.10); neither has a gate reader. A spell's own
    /// cast reads it as that spell becomes cast (CR 601.2i); another spell's
    /// cast has no gate reader.
    pub fn supports_trigger_gate(&self) -> bool {
        self.facts().gate
    }

    /// CR 603.2c: whether the event has this "one or more" reading.
    pub(super) fn groups_by(&self, by: EventGroupBy) -> bool {
        self.facts().groups.contains(&by)
    }

    /// CR 603.2: the filter matching a particular object role in one leaf.
    /// A zone-change successor is proved by the move, not a second filter.
    pub fn object_role_predicate(&self, role: EventObjectRole) -> Option<&Pred> {
        self.facts().object_fact(role)?.pred
    }

    /// CR 603.2c: each alternative must supply the exact role read by
    /// the body. A source-keyed damage group has one dealer.
    pub fn supplies_object(&self, role: EventObjectRole) -> bool {
        let facts = self.facts();
        if role == EventObjectRole::ZoneChangeSuccessor {
            facts.successor
        } else {
            facts.object_fact(role).is_some()
        }
    }

    /// CR 110.1, 120.2, 510.1a: a live permanent action requires a
    /// battlefield appearance. A characteristic filter alone does not prove
    /// a zone.
    pub fn supplies_battlefield_object(&self, role: EventObjectRole) -> bool {
        (self.facts().object_fact(role)).is_some_and(|fact| fact.battlefield)
    }

    /// CR 603.2, 608.2h: whether every alternative supplies the named player.
    pub fn supplies_player(&self, role: EventPlayerRole) -> bool {
        self.facts().players.contains(role)
    }

    /// Of these, the players a condition can read as the event is matched.
    pub(in crate::kir) fn supplies_condition_player(&self, role: EventPlayerRole) -> bool {
        use EventPlayerRole as Role;
        self.supplies_player(role)
            && match role {
                Role::ControllerOfEventObject => {
                    (self.alternatives()).all(|event| matches!(event, Self::Enters { .. }))
                }
                // A planeswalker's damage names no player.
                Role::DamagedPlayer => (self.alternatives()).all(|event| {
                    matches!(
                        event,
                        Self::DealsDamage {
                            recipient: Some(_),
                            permanent_recipient: None,
                            ..
                        }
                    )
                }),
                _ => true,
            }
    }

    /// CR 603.2, 608.2h: whether every alternative records a scalar quantity.
    pub fn supplies_amount(&self, role: EventAmountRole) -> bool {
        match role {
            EventAmountRole::Occurrence => self.facts().amount,
        }
    }
}
