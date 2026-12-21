use super::*;

/// CR 603.7b, 603.7c: a delayed watch of an ordinary event pattern.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct DelayedEvent {
    pub pattern: EventPattern,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub next_turn_only: bool,
    /// CR 603.7b: register through the end of the current turn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub this_turn: bool,
}

impl DelayedEvent {
    pub fn step(step: crate::BeginningStep, active: PlayerExpr, next_turn_only: bool) -> Self {
        Self {
            pattern: EventPattern::StepBegins { step, active },
            next_turn_only,
            this_turn: false,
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
            next_turn_only: false,
            this_turn: true,
        }
    }

    pub fn watched_target(&self) -> Option<u32> {
        match &self.pattern {
            EventPattern::Dies { object } if self.this_turn && !self.next_turn_only => {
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

/// A replacement effect installed by a resolving instruction.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReplacementRule {
    /// CR 615.1, 615.7: prevent damage matching the given scope.
    Damage { prevention: ResolvedPrevention },
    /// CR 701.19: replace the next destruction with tapping, damage clearing
    /// and removal from combat.
    Destruction { what: SetExpr },
    /// CR 614.1a: redirect a move before its proposed destination is reached.
    Move {
        affects: Scope,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<ZoneExpr>,
        to: ZoneExpr,
        instead: Destination,
        /// CR 702.35a: the move is replaced only when this event causes it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cause: Option<MoveCause>,
    },
    /// CR 614.1a, 701.8a: "If [a permanent] would be destroyed, [this]
    /// instead". Only a printed static ability states it.
    Destroyed {
        affects: Scope,
        instead: DestroyedInstead,
    },
}

/// What a static ability does instead of a destruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum DestroyedInstead {
    /// CR 701.19b: "regenerate it".
    Regenerate,
    /// CR 702.89a: "instead remove all damage marked on it and destroy this
    /// Aura".
    DestroySource,
}

impl ReplacementRule {
    /// CR 701.19b, 702.89a: a permanent regenerates itself, and an Aura is
    /// destroyed in place of the permanent it enchants.
    pub(crate) fn static_destruction(&self, subtypes: &[String]) -> bool {
        match self {
            Self::Destroyed { affects, instead } => match instead {
                DestroyedInstead::Regenerate => *affects == Scope::Source,
                DestroyedInstead::DestroySource => {
                    affects.attachment().is_some_and(<[Atom]>::is_empty)
                        && subtypes.iter().any(|subtype| subtype == "Aura")
                }
            },
            _ => false,
        }
    }

    /// CR 614.1a, 700.4: an initial identity operand names a single
    /// announced permanent or membership in an earlier step's object set.
    pub fn battlefield_exile_subject(&self) -> Option<MoveSubject<u32, u32>> {
        let Self::Move {
            affects:
                Scope::Matching {
                    filter,
                    member: None,
                    zone: ZoneExpr::Battlefield,
                },
            from: Some(ZoneExpr::Battlefield),
            to: ZoneExpr::Graveyards,
            instead: Destination::Exile { counters },
            cause: None,
        } = self
        else {
            return None;
        };
        if !counters.is_empty() {
            return None;
        }
        match filter.0.as_slice() {
            [
                Atom::Is {
                    object: Ref::Target { slot },
                },
            ] => Some(MoveSubject::Target { target: *slot }),
            [
                Atom::Is {
                    object:
                        Ref::StepResult {
                            step,
                            role: StepRole::Objects,
                        },
                },
                rest @ ..,
            ] => Some(MoveSubject::Captured {
                objects: *step,
                filter: Pred(rest.to_vec()),
            }),
            _ => Some(MoveSubject::Matching {
                filter: filter.clone(),
            }),
        }
    }

    pub fn battlefield_exile_target(&self) -> Option<u32> {
        match self.battlefield_exile_subject()? {
            MoveSubject::Target { target } => Some(target),
            _ => None,
        }
    }
}

/// The event that must cause a replaced move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum MoveCause {
    /// CR 701.9a: the card is discarded.
    Discard,
}

/// CR 611.2c, 400.7: the class is read at each move. A damage result
/// limits membership to the incarnations hit by the indicated step.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "scope", rename_all = "snake_case", deny_unknown_fields)]
pub enum MoveSubject<T, C = Vec<T>> {
    Target { target: T },
    Matching { filter: Pred },
    Captured { objects: C, filter: Pred },
}

/// CR 611.2a-c: a rule a resolving instruction installs for a duration.
/// Each arm carries the payload of the static rule it shares readers with
/// (`StaticRule::PlayerRestriction`, `DamageCantBePrevented`,
/// `ActivationProhibition`). The affected
/// players are read once, as the rule is installed (CR 608.2h); the compiler
/// admits only player sets no game event can grow, since a rules-changing
/// effect is not locked to its first players (CR 611.2c).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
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
}

impl InstallableRule {
    /// CR 611.2a, 514.2, 800.4m: the durations each installed rule is
    /// admitted with. Player rules last until cleanup, the controller's next
    /// turn or game end. A player restriction can also last through that
    /// next turn. Damage and spell rules last until cleanup. An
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
            Self::DamageCantBePrevented { .. } | Self::SpellRule(_) => *until == Until::EndOfTurn,
            Self::Activation(_) => *until == Until::ControllerNextTurn,
            // A `next` rule ends at its step or as its permanent leaves.
            Self::UntapSkip { next: true, .. } => *until == Until::Indefinite,
            Self::UntapSkip { next: false, .. } => matches!(until, Until::AsLongAs { .. }),
        }
    }
}
