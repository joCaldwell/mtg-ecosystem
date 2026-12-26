//! CR 603.4, 602.5, 604.1, 608.2c, 611.2b, 614.12: whether the place that
//! asks a condition can answer it. Pinned rules:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! Each leaf says what it asks: a number, by its own rows ([`Ask`]), or a
//! [`Fact`]. The place says what it knows ([`Knows`]): a resolving step
//! (`check::numbers`), a static ability (`statics::amounts`), or an
//! [`Asker`]. No place refuses a leaf by its shape.
//!
//! **Absence.** A thing that left is read as it last was. Where nothing is
//! known of it, or it may never have been (an Aura's host, an illegal
//! target), the leaf is absent: it holds neither as printed nor under "not"
//! (CR 607.5a, 208.5 cover narrower cases). A leaf that may be absent is
//! refused under a "not" (`condition:negated_absent`), counted by pairs: "A
//! or B" is "not (not A and not B)".
//!
//! **Visibility.** Of a hand or a library only the size is read (CR 401.3,
//! 402.3), and of a card exiled face down nothing (CR 406.3).
use super::*;

mod asker;
pub use asker::Asker;
pub(in crate::kir) use asker::event_object;

/// What a leaf of a condition asks, besides a number.
#[derive(Clone, Copy, Debug)]
pub enum Fact<'a> {
    /// CR 608.2h: whether a thing is what is described.
    Is {
        object: &'a Ref,
        is: &'a Pred,
    },
    /// CR 102.1: whether a player is one of these.
    Among {
        player: &'a PlayerExpr,
        players: &'a PlayerExpr,
    },
    /// CR 726.3, 702.131c: whether one of these players has it.
    Marked {
        players: &'a PlayerExpr,
    },
    /// CR 118.12: what was decided at an earlier step.
    Decision {
        of: Past,
    },
    /// CR 508.1m: whom the creatures of the whole declaration attack.
    Attackers {
        defender: &'a AttackDefenderTest,
    },
    Phase {
        phase: PhaseKind,
    },
    DayNight,
    /// CR 607.2d, 607.2m: whether a word was the answer.
    Word {
        of: &'a Ref,
    },
}

impl Fact<'_> {
    fn name(&self) -> &'static str {
        match self {
            Self::Is { .. } => "satisfies",
            Self::Among { .. } => "player_membership",
            Self::Marked { .. } => "designation",
            Self::Decision { .. } => "decision",
            Self::Attackers { .. } => "declared_attackers",
            Self::Phase { .. } => "current_phase",
            Self::DayNight => "day_night",
            Self::Word { .. } => "chosen_word",
        }
    }
}

/// How sure an answer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Always,
    /// What it asks about may be missing.
    Perhaps,
    /// CR 118.12: an "if" guards the decision. When that did not hold no
    /// choice was offered, and no rule says what "doesn't" or "can't" means
    /// then, so only "does" is read.
    Guarded,
}

impl Answer {
    pub(crate) fn sure(sure: bool) -> Self {
        if sure { Self::Always } else { Self::Perhaps }
    }
}

/// Whether `site` can answer `cond`.
pub(crate) fn asked(site: &impl Knows, cond: &Cond) -> Result<(), KirError> {
    parts(site, cond, false)
}

/// Whether `site` can say that `cond` does not hold.
pub(crate) fn denied(site: &impl Knows, cond: &Cond) -> Result<(), KirError> {
    parts(site, cond, true)
}

/// `cond` below an odd number of "not"s when `negated`.
fn parts(site: &impl Knows, cond: &Cond, negated: bool) -> Result<(), KirError> {
    let leaf = |answer: Answer| match answer {
        Answer::Always => Ok(()),
        Answer::Perhaps => require(!negated, "negated_absent"),
        Answer::Guarded => require(!negated, "guarded_decision_negative"),
    };
    let fact = match cond {
        Cond::Not { condition } => return parts(site, condition, !negated),
        Cond::All { conditions } => {
            require(!conditions.is_empty(), "empty_all")?;
            return (conditions.iter()).try_for_each(|cond| parts(site, cond, negated));
        }
        Cond::Compare { left, right, .. } => {
            return [left, right].into_iter().try_for_each(|amount| {
                numbered(site, amount)?;
                leaf(Answer::sure(!amount.any_ask(|ask| lacks(site, ask))))
            });
        }
        Cond::Exists { set } => {
            let ask = Ask::Things {
                set,
                fact: OfThings::Number,
            };
            site.measures(ask)?;
            // CR 400.7: whether the source is still there is always known.
            let there = *set
                == SetExpr::One {
                    object: Ref::Source,
                };
            return leaf(Answer::sure(there || !site.may_lack(ask)));
        }
        Cond::Satisfies { object, filter } => {
            require(!filter.is_empty(), "satisfies")?;
            Fact::Is { object, is: filter }
        }
        Cond::Among { player, players } => Fact::Among { player, players },
        Cond::CompletedDungeon { player, .. } => Fact::Marked { players: player },
        Cond::Marked { players, name, is } => {
            require(
                name.of_player() && MarkIs::fits(is.as_ref(), *name),
                "a player's mark",
            )?;
            Fact::Marked { players }
        }
        Cond::Past { of, is } => {
            let answer = site.states(Fact::Decision { of: *of })?;
            let does = *is == StepDecision::Accepted;
            require(
                does || answer != Answer::Guarded,
                "guarded_decision_negative",
            )?;
            return leaf(answer);
        }
        Cond::DeclaredAttackers { defender, .. } => Fact::Attackers { defender },
        Cond::CurrentPhase { phase, .. } => Fact::Phase { phase: *phase },
        Cond::DayNight { .. } => Fact::DayNight,
        Cond::ChoseWord { of, .. } => Fact::Word { of },
    };
    leaf(site.states(fact)?)
}

/// Whether an answer to `ask` may be missing: of players a condition tells
/// apart, that of one of them.
fn lacks(site: &impl Knows, ask: Ask<'_>) -> bool {
    match ask {
        Ask::Player {
            who: PlayerExpr::Where { var, condition, .. },
            ..
        } if let Some(member) = site.binding(*var) => denied(&member, condition).is_err(),
        ask => site.may_lack(ask),
    }
}

/// CR 603.2: a printed "while" is part of the trigger event. The ability
/// triggers only if the condition holds as the event occurs; unlike an
/// intervening "if" (CR 603.4) it is never checked again as the ability
/// resolves. The rules core reads it once, as it checks the event, with the
/// reader and the state of an intervening "if"'s first read (CR 603.10: the
/// game state immediately after the event). So a gate admits exactly what
/// that first read admits on the same event, on any event that is read after
/// it ([`EventPattern::supports_trigger_gate`]).
pub fn check_trigger_gate(pattern: &EventPattern, cond: &Cond) -> Result<(), KirError> {
    // CR 702.169b: what the source has become is no fact of the event, so it
    // reads the same at any that finds the source where it is.
    let of_source = matches!(cond, Cond::Satisfies { object: Ref::Source, filter }
        if matches!(filter.0.as_slice(), [Atom::Marked { .. }]));
    require(
        pattern.supports_trigger_gate() || of_source && !pattern.looks_back(),
        "trigger gate event",
    )?;
    Asker::trigger(pattern).check(cond)
}

fn unread(what: &str) -> KirError {
    KirError::Unaudited(format!("condition:{what}"))
}

fn require(ok: bool, what: &str) -> Result<(), KirError> {
    if ok { Ok(()) } else { Err(unread(what)) }
}

impl Cond {
    /// CR 702.178a, 702.179e: each of `players` has max speed.
    pub fn max_speed(players: PlayerExpr) -> Self {
        Self::Marked {
            name: MarkName::Speed,
            is: Some(MarkIs::Number {
                cmp: Cmp::AtLeast,
                number: super::MAX_SPEED,
            }),
            players,
        }
    }

    /// CR 602.2, 605.3: whether tapping or sacrificing the source, or paying
    /// life, to activate an ability this gates cannot change the answer.
    pub(super) fn holds_while_paid(&self) -> bool {
        match self {
            Self::CompletedDungeon { .. } | Self::Marked { .. } => true,
            Self::Compare { left, right, .. } => {
                matches!(
                    left,
                    Amount::CountersOn {
                        object: Ref::Source,
                        ..
                    }
                ) && right.as_fixed().is_some()
            }
            Self::All { conditions } => conditions.iter().all(Self::holds_while_paid),
            _ => false,
        }
    }

    /// CR 608.2h: whether this never holds while `target` is absent, and
    /// asks nothing else of a target.
    pub(crate) fn fails_without(&self, target: super::TargetUse) -> bool {
        match self {
            Self::Satisfies { object, filter } => {
                *object == target.reference()
                    && super::target_free_condition(&Self::Satisfies {
                        object: Ref::Source,
                        filter: filter.clone(),
                    })
            }
            Self::Not { condition } => condition.fails_without(target),
            Self::All { conditions } => {
                conditions.iter().any(|c| c.fails_without(target))
                    && conditions
                        .iter()
                        .all(|c| c.fails_without(target) || super::target_free_condition(c))
            }
            _ => false,
        }
    }

    /// CR 110.5: whether this is false once its source untaps.
    pub fn requires_tapped_source(&self) -> bool {
        match self {
            Cond::All { conditions } => conditions.iter().any(Self::requires_tapped_source),
            Cond::Satisfies {
                object: Ref::Source,
                filter,
            } => filter.0.contains(&Atom::Tapped),
            _ => false,
        }
    }

    /// CR 614.12: what a fixed entry placement can read of the past: the
    /// entrant's own cast, or damage dealt to opponents this turn. The
    /// placement happens if the comparison comes out as the last value says.
    pub fn entry_history_test(&self) -> Option<(&HistoryQuery, Cmp, &Quantity, bool)> {
        self.entry_cast_test().or_else(|| {
            let (query, cmp, value) = HistoryQuery::compared(self)?;
            (query.entry_damage() && cmp == Cmp::AtLeast && *value == Quantity::from(1))
                .then_some((query, cmp, value, true))
        })
    }

    /// CR 400.7d, 614.12: only an entry placement reads this cast test. The
    /// ordinary entry site has no completing spell binding.
    pub fn entry_cast_test(&self) -> Option<(&HistoryQuery, Cmp, &Quantity, bool)> {
        let (test, positive) = match self {
            Cond::Not { condition } => (condition.as_ref(), false),
            _ => (self, true),
        };
        let Cond::Compare { left, cmp, right } = test else {
            return None;
        };
        if let (Amount::History { query }, Amount::Fixed { value }) = (left, right)
            && query.cast_number()
            && query.named_cast().is_none()
        {
            return Some((query, *cmp, value, positive));
        }
        let (Amount::History { query }, Cmp::AtLeast, Amount::Fixed { value }) = (left, cmp, right)
        else {
            return None;
        };
        ((**query == HistoryQuery::own_cast_from(HistoryZone::OwnHand)
            || (positive
                && query
                    .paid_options()
                    .is_some_and(|paid| **query == HistoryQuery::paid_cost(paid.clone()))))
            && *value == Quantity::from(1))
        .then_some((query, *cmp, value, positive))
    }
}
