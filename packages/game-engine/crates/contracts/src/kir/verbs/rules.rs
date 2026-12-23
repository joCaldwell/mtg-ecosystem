use super::*;

/// CR 603.7b, 603.7c: a delayed watch of an ordinary event pattern.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DelayedEvent {
    pub pattern: EventPattern,
    /// The one turn it watches; without one, it waits until its event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<NamedTurn>,
}

/// CR 603.7b: the turn a [`DelayedEvent`] names. It ends with that turn, or
/// when that turn turns out not to happen (CR 500.7, 614.10a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NamedTurn {
    /// The turn it is created in.
    This,
    /// The turn that begins next.
    Next,
    /// "That turn": the one turn the instruction just before added.
    That,
}

impl DelayedEvent {
    pub fn step(step: crate::BeginningStep, active: PlayerExpr, turn: Option<NamedTurn>) -> Self {
        Self {
            pattern: EventPattern::StepBegins { step, active },
            turn,
        }
    }

    /// CR 400.7, 603.7c, 700.4: test the captured target's identity at death.
    pub fn target_dies_this_turn(slot: u32) -> Self {
        Self {
            pattern: EventPattern::Dies {
                object: Pred(vec![Atom::Is {
                    object: Ref::Target { slot },
                }]),
            },
            turn: Some(NamedTurn::This),
        }
    }

    pub fn watched_target(&self) -> Option<u32> {
        match &self.pattern {
            EventPattern::Dies { object } if self.turn == Some(NamedTurn::This) => {
                match object.0.as_slice() {
                    [
                        Atom::Is {
                            object: Ref::Target { slot },
                        },
                    ] => Some(*slot),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// CR 614.1, 615.1, 616: one replacement or prevention effect, whether a
/// static ability states it (`StaticRule::Replacement`) or a resolving
/// instruction makes it (`Verb::InstallReplacement`). A static's condition
/// (CR 614.4) and an installed effect's duration (CR 611.2a) stay with them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Replacement {
    /// What would happen.
    pub event: ReplacedEvent,
    /// What happens instead.
    pub change: EventChange,
    /// CR 614.6, 615.5: what else the effect does, right after the changed
    /// event. It reads that event as a trigger would ([`Self::body_event`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<Box<Node>>,
    /// CR 616.1: "you may [do this] instead": its controller, whom the event
    /// affects, may decline.
    #[serde(default, skip_serializing_if = "is_false")]
    pub optional: bool,
    #[serde(default, skip_serializing_if = "ReplacementUses::is_each")]
    pub uses: ReplacementUses,
}

/// The event a [`Replacement`] watches. An object or player the effect names
/// as it is created is an identity operand (`Atom::Is`, `PlayerExpr::Is`).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReplacedEvent {
    /// CR 400.6, 614.1a: a move, before its destination is reached.
    Move {
        object: Scope,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<ZoneExpr>,
        /// None: wherever else it would go, as in "if it would leave the
        /// battlefield, exile it instead of putting it anywhere else"
        /// (CR 702.84a).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<ZoneExpr>,
        /// CR 702.35a: the move is replaced only when this causes it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cause: Option<MoveCause>,
    },
    /// CR 701.8a: a permanent would be destroyed.
    Destroy {
        object: Scope,
        /// CR 701.19c: the effect regenerates it ([`Replacement::regeneration`]).
        /// "Can't be regenerated" withholds only such effects.
        #[serde(default, skip_serializing_if = "is_false")]
        regeneration: bool,
    },
    /// CR 120.1, 609.7: a source would deal damage.
    Damage(DamageEvent),
    /// CR 121.6, 614.11: one draw of a player, a child of a replaced draw
    /// included.
    DrawCard {
        player: PlayerExpr,
        except_first_in_draw_step: bool,
    },
    /// CR 119.10: positive life one source would cause the player to gain.
    GainLife { player: PlayerExpr },
    /// CR 119.4, 120.3a: life the player would lose at once, by an effect, a
    /// payment or damage.
    LoseLife { player: PlayerExpr },
    /// CR 701.17a: cards the player would mill at once.
    Mill { player: PlayerExpr },
    /// CR 122.6: counters of one kind, or any kind when `counter` is absent,
    /// that `by`, or anyone when it is absent, would put on a recipient. An
    /// entering permanent's counters count (CR 122.6a).
    PutCounters {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        counter: Option<CounterKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<PlayerExpr>,
        on: EventRecipients,
        origin: ReplacementOrigin,
    },
    /// CR 106.12a-b: mana produced when the effect's controller taps a
    /// permanent for mana. A resolving mana effect or triggered child has no
    /// tap.
    ProduceMana,
    /// CR 111.1, 614.16: one or more tokens would be created under the
    /// effect's controller's control. `tokens` admits only `Type`/`Subtype`
    /// atoms, read on the proposed token's copiable values; empty matches
    /// every token.
    CreateTokens {
        origin: ReplacementOrigin,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tokens: Vec<Atom>,
    },
}

/// Which kind of event a [`ReplacedEvent`] watches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplacedKind {
    Move,
    Destroy,
    Damage,
    DrawCard,
    GainLife,
    LoseLife,
    Mill,
    PutCounters,
    ProduceMana,
    CreateTokens,
}

impl ReplacedEvent {
    pub fn kind(&self) -> ReplacedKind {
        match self {
            Self::Move { .. } => ReplacedKind::Move,
            Self::Destroy { .. } => ReplacedKind::Destroy,
            Self::Damage(_) => ReplacedKind::Damage,
            Self::DrawCard { .. } => ReplacedKind::DrawCard,
            Self::GainLife { .. } => ReplacedKind::GainLife,
            Self::LoseLife { .. } => ReplacedKind::LoseLife,
            Self::Mill { .. } => ReplacedKind::Mill,
            Self::PutCounters { .. } => ReplacedKind::PutCounters,
            Self::ProduceMana => ReplacedKind::ProduceMana,
            Self::CreateTokens { .. } => ReplacedKind::CreateTokens,
        }
    }

    /// The object scopes the event reads.
    pub fn scopes(&self) -> Vec<&Scope> {
        match self {
            Self::Move { object, .. } | Self::Destroy { object, .. } => vec![object],
            Self::Damage(event) => event.scopes().collect(),
            Self::PutCounters { on, .. } => on.permanents.iter().collect(),
            Self::DrawCard { .. }
            | Self::GainLife { .. }
            | Self::LoseLife { .. }
            | Self::Mill { .. }
            | Self::ProduceMana
            | Self::CreateTokens { .. } => vec![],
        }
    }

    /// CR 608.2h, 611.2c: the objects and players the event names by
    /// identity, each once, which an installed effect binds as it is
    /// created. What the event itself supplies is never among them.
    pub fn named(&self) -> Vec<Ref> {
        let mut named = vec![];
        let mut name = |of: &Ref| {
            if !named.contains(of) {
                named.push(*of);
            }
        };
        for (object, _) in self.scopes().into_iter().filter_map(Scope::named) {
            name(object);
        }
        for player in self.players() {
            if let PlayerExpr::Is { who } = player {
                name(who);
            }
        }
        for who in self.scopes().into_iter().flat_map(Scope::controllers) {
            name(who);
        }
        named
    }

    /// The players the event watches: whom it happens to, then who does it.
    pub fn players(&self) -> impl Iterator<Item = &PlayerExpr> {
        let (to, by) = match self {
            Self::Damage(DamageEvent { to: Some(on), .. }) => (on.players.as_ref(), None),
            Self::PutCounters { on, by, .. } => (on.players.as_ref(), by.as_ref()),
            Self::GainLife { player }
            | Self::LoseLife { player }
            | Self::Mill { player }
            | Self::DrawCard { player, .. } => (Some(player), None),
            _ => (None, None),
        };
        to.into_iter().chain(by)
    }
}

/// What a [`Replacement`] makes of its event.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "instead", rename_all = "snake_case", deny_unknown_fields)]
pub enum EventChange {
    /// CR 614.1a: the same event with another count or amount.
    Amount { change: crate::QuantityModification },
    /// CR 614.6, 614.10, 119.10: the event doesn't happen.
    Nothing,
    /// CR 615.1, 615.10: some or all of the damage isn't dealt.
    Prevent { amount: PreventionAmount },
    /// CR 614.9: the whole event is dealt to this permanent or player instead.
    Redirect { to: Ref },
    /// CR 614.1a, 614.6: the object goes somewhere else.
    Destination {
        to: Destination,
        /// CR 701.20a: it is revealed on the way.
        #[serde(default, skip_serializing_if = "is_false")]
        reveal: bool,
    },
    /// CR 614.16: other or more tokens are created.
    Tokens { change: TokenChange },
}

/// How often, or for how much, a [`Replacement`] applies.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "uses", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReplacementUses {
    /// CR 614.3: every matching event while the effect lasts.
    #[default]
    Each,
    /// CR 615.8, 701.19a: the next matching event only. Simultaneous damage
    /// is one event.
    Next,
    /// CR 615.7: until it has prevented this much damage.
    Amount { amount: Quantity },
}

impl ReplacementUses {
    fn is_each(&self) -> bool {
        *self == Self::Each
    }
}

impl Replacement {
    pub fn each(event: ReplacedEvent, change: EventChange) -> Self {
        Self {
            event,
            change,
            then: None,
            optional: false,
            uses: ReplacementUses::Each,
        }
    }

    /// CR 701.19a-b: regenerating `object`: instead of its destruction, its
    /// damage is removed, it is tapped and it leaves combat.
    pub fn regeneration(object: Scope) -> Self {
        Self {
            then: Some(Box::new(Node::Seq(vec![
                Node::Do(Self::clear_spared(ClearedStatus::Damage)),
                Node::Do(Verb::Tap {
                    what: Self::spared(),
                }),
                Node::Do(Self::clear_spared(ClearedStatus::Combat)),
            ]))),
            ..Self::each(
                ReplacedEvent::Destroy {
                    object,
                    regeneration: true,
                },
                EventChange::Nothing,
            )
        }
    }

    /// CR 702.89a: instead of the enchanted permanent's destruction, its
    /// damage is removed and this Aura is destroyed.
    pub fn umbra_armor() -> Self {
        Self {
            then: Some(Box::new(Node::Seq(vec![
                Node::Do(Self::clear_spared(ClearedStatus::Damage)),
                Node::Do(Verb::Destroy {
                    what: SetExpr::One {
                        object: Ref::Source,
                    },
                    regeneration_forbidden: false,
                }),
            ]))),
            ..Self::each(
                ReplacedEvent::Destroy {
                    object: Scope::attached(Pred(vec![])),
                    regeneration: false,
                },
                EventChange::Nothing,
            )
        }
    }

    /// CR 614.6: the permanent that isn't destroyed, as a body names it.
    fn spared() -> SetExpr {
        SetExpr::One {
            object: Ref::EventObject {
                role: EventObjectRole::Spared,
            },
        }
    }

    fn clear_spared(status: ClearedStatus) -> Verb {
        Verb::ClearStatus {
            what: Self::spared(),
            status,
        }
    }

    /// CR 701.19a-c: whether an effect said to regenerate a permanent does
    /// exactly that.
    pub(crate) fn regenerates_only(&self) -> bool {
        let ReplacedEvent::Destroy { object, .. } = &self.event else {
            return false;
        };
        let regeneration = Self::regeneration(object.clone());
        self.event == regeneration.event && self.then == regeneration.then
    }

    /// CR 611.2c: the filter of a destruction replaced for each of a set of
    /// permanents, found as the effect is created.
    pub fn each_destroyed(&self) -> Option<&Pred> {
        match &self.event {
            ReplacedEvent::Destroy {
                object:
                    scope @ Scope::Matching {
                        filter,
                        member: None,
                        zone: ZoneExpr::Battlefield,
                    },
                ..
            } if scope.named().is_none() => Some(filter),
            _ => None,
        }
    }

    /// CR 615.11: the effect one permanent of the set gets.
    #[must_use]
    pub fn for_recipient(&self) -> Self {
        let mut one = self.clone();
        if let ReplacedEvent::Destroy { object, .. } = &mut one.event {
            *object = Scope::one(Ref::Recipient);
        }
        one
    }

    /// CR 603.2, 614.6: the event a body reads, as the pattern a trigger
    /// would match it with. None when the body reads nothing of it.
    pub fn body_event(&self) -> Option<EventPattern> {
        let watched = |object: &Scope| match object {
            Scope::Source => Some(Pred::source()),
            _ => object.filter().map(std::borrow::Cow::into_owned),
        };
        match (&self.event, &self.change) {
            (ReplacedEvent::GainLife { player }, _) => Some(EventPattern::GainsLife {
                player: player.clone(),
            }),
            (ReplacedEvent::DrawCard { player, .. }, _) => Some(EventPattern::Draws {
                player: player.clone(),
            }),
            (ReplacedEvent::Damage(event), EventChange::Prevent { .. }) => Some(event.prevented()),
            (
                ReplacedEvent::Move {
                    object,
                    from: Some(ZoneExpr::Battlefield),
                    ..
                },
                EventChange::Destination { to, .. },
            ) => Some(EventPattern::LeavesBattlefield {
                object: watched(object)?,
                without_dying: false,
                to: matches!(to, Destination::Exile { .. }).then_some(HistoryZone::Exile),
            }),
            (ReplacedEvent::Destroy { object, .. }, EventChange::Nothing) => {
                Some(EventPattern::Spared {
                    object: watched(object)?,
                })
            }
            _ => None,
        }
    }

    /// What the watched event names ([`ReplacedEvent::named`]) and a
    /// redirection's recipient, each once.
    pub fn named(&self) -> Vec<Ref> {
        let mut named = self.event.named();
        if let EventChange::Redirect { to } = &self.change
            && !named.contains(to)
        {
            named.push(*to);
        }
        named
    }

    /// CR 614.1a: the objects an installed effect exiles instead of letting
    /// them move, and the move it watches: "if [it] would die this turn" or
    /// "if it would leave the battlefield" (CR 700.4, 702.84a), or "if a card
    /// would be put into your graveyard from anywhere this turn"; and what
    /// must cause it.
    pub fn exiled_instead(&self) -> Option<ExiledMove<'_>> {
        match self {
            Self {
                event:
                    ReplacedEvent::Move {
                        object:
                            object @ Scope::Matching {
                                member: None,
                                zone: ZoneExpr::Battlefield,
                                ..
                            },
                        from,
                        to,
                        cause,
                    },
                change:
                    EventChange::Destination {
                        to:
                            Destination::Exile {
                                counters,
                                face_down: false,
                            },
                        reveal: false,
                    },
                then: None,
                optional: false,
                uses: ReplacementUses::Each,
            } if counters.is_empty() => Some((object, from.as_ref(), to.as_ref(), cause.as_ref())),
            _ => None,
        }
    }
}

/// The objects, origin, destination and cause of a move that ends in exile.
type ExiledMove<'a> = (
    &'a Scope,
    Option<&'a ZoneExpr>,
    Option<&'a ZoneExpr>,
    Option<&'a MoveCause>,
);

/// What a replaced move must be caused by.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "cause", rename_all = "snake_case", deny_unknown_fields)]
pub enum MoveCause {
    /// CR 701.9a: the card is discarded.
    Discard {
        /// CR 609.1: only as an effect of a spell or ability these players
        /// control. None: also as a cost or a game action.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<PlayerExpr>,
    },
    /// CR 601.2a, 614.12: a permanent would enter other than by the
    /// resolution of a spell that was cast.
    #[serde(deserialize_with = "no_operands")]
    NotCast,
}

/// CR 611.2a-c: a rule a resolving instruction installs for a duration.
/// Each arm carries the payload of the static rule it shares readers with
/// (`StaticRule::PlayerRestriction`, `DamageCantBePrevented`,
/// `ActivationProhibition`). The affected
/// players are read once, as the rule is installed (CR 608.2h); the compiler
/// admits only player sets no game event can grow, since a rules-changing
/// effect is not locked to its first players (CR 611.2c).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "rule", rename_all = "snake_case", deny_unknown_fields)]
pub enum InstallableRule {
    /// CR 101.2: the players `player` names as the rule is installed can't
    /// take `action`.
    Player(PlayerRestriction),
    /// CR 611.2c, 702.11c, 702.16j, 702.18a.
    PlayerKeywords {
        player: PlayerExpr,
        keywords: Vec<KeywordAbility>,
    },
    /// CR 402.2, 514.1.
    MaximumHandSize {
        player: PlayerExpr,
        change: HandSizeChange,
    },
    /// CR 615.12: matching damage can't be prevented.
    DamageCantBePrevented { event: DamageEvent },
    /// CR 602.5, 701.35a: the named permanent's activated abilities can't be
    /// activated. The ban binds the incarnation the reference names as the
    /// rule is installed (CR 400.7), whoever controls it later.
    Activation(ActivationProhibition<Ref>),
    /// CR 113.10, 611.2a, 611.2f: a rule over the spells a player casts
    /// after it is installed ("as you cast spells from your hand this turn,
    /// they gain cascade"; "the next noncreature spell you cast this turn
    /// has cascade").
    SpellRule(SpellRule),
    /// CR 502.3, 400.7: each permanent `affects` names as the rule is
    /// installed doesn't untap during its controller's untap step. A `next`
    /// rule is spent by the first such step to begin (Vorinclex, Voice of
    /// Hunger); otherwise it lasts its "as long as" bound (Tidebinder Mage).
    UntapSkip { affects: SetExpr, next: bool },
    /// CR 614.17, 701.19c: no effect that watches exactly this event applies:
    /// a regenerated destruction for "can't be regenerated". What the event
    /// names is bound as the rule is installed.
    CantBeReplaced { event: ReplacedEvent },
}

impl InstallableRule {
    /// CR 611.2a, 514.2, 800.4m: the durations each installed rule is
    /// admitted with. Player rules last until cleanup, the controller's next
    /// turn or game end. A player restriction can also last through that
    /// next turn. Damage, spell and replacement rules last until cleanup. An
    /// activation ban lasts until its controller's next turn begins (detain,
    /// CR 701.35a); an untap skip has its `next` step or an "as long as"
    /// bound (CR 611.2b). The checker, the stored-effect invariant and restore read
    /// this one predicate.
    pub fn admits_until(&self, until: &Until) -> bool {
        match self {
            Self::Player(_) if *until == Until::EndOfControllerNextTurn => true,
            Self::Player(_) | Self::PlayerKeywords { .. } | Self::MaximumHandSize { .. } => {
                matches!(
                    until,
                    Until::EndOfTurn | Until::ControllerNextTurn | Until::Indefinite
                )
            }
            Self::DamageCantBePrevented { .. }
            | Self::SpellRule(_)
            | Self::CantBeReplaced { .. } => *until == Until::EndOfTurn,
            Self::Activation(_) => *until == Until::ControllerNextTurn,
            // A `next` rule ends at its step or as its permanent leaves.
            Self::UntapSkip { next: true, .. } => *until == Until::Indefinite,
            Self::UntapSkip { next: false, .. } => matches!(until, Until::AsLongAs { .. }),
        }
    }
}
