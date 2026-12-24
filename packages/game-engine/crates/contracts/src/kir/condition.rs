//! The one admission of a [`Cond`] at the site that reads it. CR 603.4
//! (intervening "if"), 602.5 and 605.3a (activation conditions), 604.1 and
//! 611.3a (static abilities), 614.12 (entry replacement), 608.2h (last-known
//! information). Pinned rules:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! A leaf is admitted at a site only if that site's reader in the rules
//! core supplies every read it needs: the players, the bound objects, the
//! facts, history and visibility. The site table:
//!
//! | Site | Reader | Reads |
//! | --- | --- | --- |
//! | [`CondSite::Static`] | type-layer static reader | counts, counters, devotion, active player, member life totals, designation holders, command-zone casts |
//! | [`CondSite::Trigger`] | current-state reader and kept battlefield appearances | board, graveyard and hand-size counts, life, total power, greatest mana value, card types, designation holders, the source's facts and control interval, frozen departure facts, turn history, the triggering cast or completing spell, the attackers of the triggering declaration |
//! | [`CondSite::Activation`] | the same reader | the same, plus the activation measures |
//! | [`CondSite::SpellAnnouncement`] | the activation reader for the caster, with no source | what [`CondSite::Activation`] reads without a source |
//! | [`CondSite::Entry`] | the pre-entry static reader | battlefield counts, the number of opponents and member life totals |
//! | [`CondSite::Resolution`] | the resolving frame (`control_amount` / `control_objects`) | what its [`ResolutionScope`] admits: amounts, counted sets and bound objects; designation holders for "you" or a domain; an earlier sibling's decision (CR 118.12); the attackers of the triggering declaration; your life above the starting total; the current phase |
//! | [`CondSite::Duration`] | the current-state reader over layered facts, in the effect's context | the source's facts and battlefield sets, with the effect's controller as "you" |
//!
//! At resolution (CR 608.2c, 608.2h) the kernel node checker owns the scope:
//! the players, announced targets, earlier step results and decisions, and
//! bound variables of the resolving instruction ([`super::check`]). It supplies the operand
//! audits through [`ResolutionScope`]; this module owns the structure.
//!
//! **Visibility.** A trigger's presence and an activation's legality are
//! public, so no site reads a hidden zone's characteristics: only a hand's
//! size is read (CR 402.3), and no library is read.
//!
//! **Absent operands.** A leaf whose operand can be absent at its site is
//! unsatisfied when it is, and no rule says what negating that means
//! (CR 607.5a, 208.5 cover narrower cases). Such a leaf under any `Not` is
//! rejected (`condition:negated_absent`). An event player tested for a
//! designation is one such operand: the player may have left the game.
//!
//! **Durations.** An "as long as" duration (CR 611.2b) is read after each
//! event batch, outside layer application, so it reads fully layered facts.
//! Its "you" is the controller of the spell or ability that created the
//! effect, fixed when the effect is created (CR 109.5). Its source is that
//! source's incarnation (CR 400.7), absent once it has left, phased out
//! (CR 702.26d) or left the game with its owner (CR 800.4a).
//!
//! - `amounts`: amount, set, and board-filter admission per condition site.
//! - `predicates`: `Satisfies` and derived-facts, card, and permanent predicate admission.
//! - `history`: turn-history and committed-cast condition admission.
use super::*;

mod amounts;
mod history;
mod predicates;

pub(super) use amounts::reads_the_table;
pub(crate) use predicates::object_facts_pred;

/// CR 608.2c, 608.2h: what a resolving instruction's scope reads. The
/// kernel node checker implements it over the instruction it checks.
pub trait ResolutionScope {
    /// An amount the resolving frame reads with these existential player
    /// bindings; never absent.
    fn amount(&self, amount: &Amount, members: &[u32]) -> Result<(), KirError>;
    /// A set the resolving frame counts.
    fn set(&self, set: &SetExpr) -> Result<(), KirError>;
    /// Whether the frame reads `filter` on the object `object` names.
    fn object(&self, object: &Ref, filter: &Pred) -> Result<(), KirError>;
    /// CR 118.12: whether `of` is an earlier step whose decision the
    /// resolving frame keeps; `Ok(true)` when an `If` guards that decision
    /// ([`super::decided_step`]).
    fn decision(&self, of: Past) -> Result<bool, KirError>;
    /// Whether the frame can read both sides of a player membership test.
    fn membership(
        &self,
        player: &PlayerExpr,
        players: &PlayerExpr,
        negated: bool,
    ) -> Result<(), KirError>;
    /// CR 508.3d: whether the resolving ability's own trigger event is a
    /// whole attack declaration, whose attackers its stack entry keeps.
    fn whole_declaration(&self) -> bool;
}

impl std::fmt::Debug for dyn ResolutionScope + '_ {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ResolutionScope")
    }
}

/// Where a condition is read, with what that site binds.
#[derive(Clone, Copy, Debug)]
pub enum CondSite<'a> {
    /// CR 604.1, 611.3a: a continuous effect's condition, read as its first
    /// layer begins, or a cost change's, read as the cost is determined.
    Static { moment: Moment },
    /// CR 604.1, 611.3a: a static rule's condition, read as the rule is
    /// applied: the current, fully layered game and turn history, with the
    /// static's controller as "you". `source` is true for a battlefield
    /// static, whose source is that permanent; a spell's own static or a
    /// graveyard static reads no source.
    Rule { source: bool },
    /// CR 603.4: a triggered ability's intervening "if", read when the
    /// event occurs and again as the ability resolves.
    Trigger { pattern: &'a EventPattern },
    /// CR 602.5, 605.3a: read as an activation begins. `source` is false
    /// where the condition can't read the ability's source (a mana
    /// replacement, CR 614.15).
    Activation { source: bool },
    /// CR 601.2b: read once as the caster announces a mode range or an
    /// alternative cost. Its reader is the activation reader with no source
    /// (the spell is on the stack, CR 601.2a), so the site admits what
    /// `Activation { source: false }` admits.
    SpellAnnouncement,
    /// CR 614.12: read against the battlefield before the entrant enters.
    Entry,
    /// CR 608.2c: a resolving instruction's "if", read in its scope.
    Resolution { scope: &'a dyn ResolutionScope },
    /// CR 611.2b: the bound of an "as long as" duration, read after each
    /// event batch with the effect's source and controller. `source` says
    /// the source is a permanent's: a spell's is never on the battlefield.
    /// `single` says each saved effect has at most one recipient
    /// (CR 611.2c), which the bound may then read as [`Ref::Recipient`],
    /// the only host an attachment atom names there.
    Duration { source: bool, single: bool },
}

/// Whether the site reads `cond`; see the module table.
pub fn check_cond(site: CondSite<'_>, cond: &Cond) -> Result<(), KirError> {
    if let CondSite::Trigger { pattern } = site
        && pattern
            .alternatives()
            .any(|event| matches!(event, EventPattern::BecomesTarget { .. }))
    {
        // CR 603.2, 601.2c: a targeting trigger is checked mid-announcement,
        // before any condition reader has a settled game state.
        return Err(unread("condition at a targeting trigger"));
    }
    Checker {
        site,
        vars: Vec::new(),
    }
    .cond(cond, false)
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
    require(pattern.supports_trigger_gate(), "trigger gate event")?;
    check_cond(CondSite::Trigger { pattern }, cond)
}

/// Whether an activation of a permanent's ability reads `amount`.
pub(crate) fn activation_reads(amount: &Amount) -> Result<(), KirError> {
    let site = CondSite::Activation { source: true };
    let absent = Checker { site, vars: vec![] }.amount(amount)?;
    require(!absent, "amount")
}

fn unread(what: &str) -> KirError {
    KirError::Unaudited(format!("condition:{what}"))
}

/// CR 726.3: a designation read over a domain of players ("an opponent",
/// "a player"): true when any member holds it, false when none does.
fn designation_domain(players: &PlayerExpr) -> bool {
    players.is_opponents_of_you() || matches!(players, PlayerExpr::EachPlayer)
}

fn require(ok: bool, what: &str) -> Result<(), KirError> {
    if ok { Ok(()) } else { Err(unread(what)) }
}

/// CR 601.2a, 113.7a: the source of an own-cast trigger is a spell, and the
/// trigger may outlive it. The trigger's condition reader has no facts of a
/// spell, so a condition about that source is refused. One about the cast
/// itself ("if it was kicked") reads the turn's history instead.
fn trigger_source(pattern: &EventPattern) -> Result<(), KirError> {
    require(!pattern.casts_source(), "own_cast_source")
}

struct Checker<'a> {
    site: CondSite<'a>,
    vars: Vec<u32>,
}

impl Checker<'_> {
    /// What a static ability's condition can ask, with the players bound
    /// around it.
    fn static_site(&self, moment: Moment) -> Site<'_> {
        Site {
            players: &self.vars,
            ..Site::permanents(moment)
        }
    }

    fn cond(&mut self, cond: &Cond, negated: bool) -> Result<(), KirError> {
        match cond {
            Cond::Not { condition } => self.cond(condition, true),
            Cond::All { conditions } => {
                require(!conditions.is_empty(), "empty_all")?;
                conditions.iter().try_for_each(|c| self.cond(c, negated))
            }
            Cond::AnyPlayer {
                var,
                players,
                condition,
            } => {
                // Keep this site list aligned with the engine's CondCtx check:
                // Duration is evaluated through CondCtx::Effect.
                require(
                    !matches!(self.site, CondSite::Duration { .. }),
                    "player_domain",
                )?;
                require(designation_domain(players), "player_domain")?;
                require(!self.vars.contains(var), "player_domain")?;
                self.vars.push(*var);
                let checked = self.cond(condition, negated);
                self.vars.pop();
                checked
            }
            Cond::Compare { left, cmp, right } => {
                // The resolving frame reads a committed cast through its
                // own history audit (CR 702.33d: this spell's).
                if !matches!(self.site, CondSite::Resolution { .. })
                    && let Some((query, value)) = history::committed_cast(left, *cmp, right)
                    && !query.cast_number()
                {
                    return self.committed_cast(query, value, negated);
                }
                for amount in [left, right] {
                    let absent = self.amount(amount)?;
                    require(!(absent && negated), "negated_absent")?;
                }
                Ok(())
            }
            // CR 301.5a, 303.4b, 604.1: "as long as this is equipped": an
            // attachment to the source, read only by a static's own
            // battlefield Exists. The rest of the set is the static set.
            // CR 400.7, 603.4: the same source object still exists.
            Cond::Exists {
                set: SetExpr::One {
                    object: Ref::Source,
                },
            } if let CondSite::Trigger { pattern } = self.site => trigger_source(pattern),
            Cond::Exists { set } => {
                match (self.site, predicates::attachment_condition(set, self.site)) {
                    (CondSite::Static { .. } | CondSite::Rule { source: true }, Some(rest)) => {
                        self.set(&rest)
                    }
                    _ => self.set(set),
                }
            }
            Cond::Among { player, players } => self.among(player, players, negated),
            // CR 726.3, 702.131c, 602.5: at activation test only the activator.
            Cond::Designated {
                players,
                designation,
            } => match self.site {
                CondSite::Activation { .. } => match designation {
                    PlayerDesignation::Monarch | PlayerDesignation::CitysBlessing => require(
                        *players == PlayerExpr::you(Context::Activated),
                        "designation",
                    ),
                },
                CondSite::Static { .. } | CondSite::Rule { .. } => {
                    require(super::statics::player_is_bound(players), "designation")
                }
                CondSite::Trigger { .. } => self.designation_players(players, negated),
                CondSite::Resolution { .. } => require(
                    players.is_you() || designation_domain(players),
                    "designation",
                ),
                CondSite::Entry | CondSite::Duration { .. } | CondSite::SpellAnnouncement => {
                    Err(unread("designation"))
                }
            },
            Cond::Satisfies { object, filter } => {
                let absent = self.satisfies(object, filter)?;
                require(!(absent && negated), "negated_absent")
            }
            // CR 118.12: only a resolving instruction records decisions.
            // When an `If` guards the decision ([`super::decided_step`]) and
            // its condition did not hold, no choice was offered, and neither
            // CR 118.12 nor 608.2c says what "doesn't" or "can't" means
            // then. Only "does" is read through a guarded decision: a
            // negated, declined or unable read of one is refused.
            Cond::Past { of, is } => match self.site {
                CondSite::Resolution { scope } => {
                    let guarded = scope.decision(*of)?;
                    require(
                        !guarded || (!negated && *is == StepDecision::Accepted),
                        "guarded_decision_negative",
                    )
                }
                _ => Err(unread("decision")),
            },
            // CR 508.1m, 603.4: the trigger keeps each declared creature and
            // its destination, so neither read is ever absent.
            Cond::DeclaredAttackers { defender, .. } => {
                let whole = match self.site {
                    CondSite::Trigger { pattern } => pattern.is_whole_declaration(),
                    CondSite::Resolution { scope } => scope.whole_declaration(),
                    _ => false,
                };
                require(
                    whole && defender.filter_readable() && !defender.reads_chosen(),
                    "declared_attackers",
                )
            }
            // Only an added phase is named as a beginning phase.
            Cond::CurrentPhase { phase, .. } => require(
                *phase != PhaseKind::Beginning
                    && matches!(
                        self.site,
                        CondSite::Resolution { .. } | CondSite::Trigger { .. }
                    ),
                "current_phase",
            ),
            // The game always answers it; a duration reads it from no
            // printing.
            Cond::ChoseWord { of, .. } => require(
                match self.site {
                    CondSite::Static { .. }
                    | CondSite::Rule { source: true }
                    | CondSite::Trigger { .. } => of.answer_link().is_some(),
                    CondSite::Resolution { .. } => of.answer_var().is_some(),
                    _ => false,
                },
                "chosen_word",
            ),
            Cond::DayNight { .. } => require(
                !matches!(
                    self.site,
                    CondSite::Entry | CondSite::Duration { .. } | CondSite::SpellAnnouncement
                ),
                "day_night",
            ),
            Cond::Measured {
                measure,
                cmp,
                value,
            } => self.measured(measure, *cmp, value),
        }
    }

    fn among(
        &self,
        player: &PlayerExpr,
        players: &PlayerExpr,
        negated: bool,
    ) -> Result<(), KirError> {
        if *player == PlayerExpr::active() {
            return match self.site {
                CondSite::Static { .. } | CondSite::Rule { .. } => {
                    require(super::statics::player_is_bound(players), "active_player")
                }
                CondSite::Resolution { scope } => scope.membership(player, players, negated),
                CondSite::Entry | CondSite::Duration { .. } => Err(unread("active_player")),
                // CR 601.2, 603.4, 800.4j: the cast records its caster
                // even if that caster later leaves the game. This compares
                // identities and needs no further facts about the caster.
                CondSite::Trigger { pattern }
                    if *players == PlayerExpr::event(EventPlayerRole::Caster) =>
                {
                    require(
                        pattern
                            .alternatives()
                            .all(|event| matches!(event, EventPattern::Cast { .. })),
                        "player",
                    )
                }
                _ => self.player(players),
            };
        }
        match self.site {
            // CR 508.5, 603.4: one recorded defender per attacker.
            // A grouped declaration need not name that player.
            CondSite::Trigger { pattern }
                if *player == PlayerExpr::event(EventPlayerRole::DefendingPlayer)
                    && *players == PlayerExpr::you(Context::Triggered) =>
            {
                require(
                    pattern.alternatives().all(|event| {
                        matches!(
                            event,
                            EventPattern::Attacks { .. }
                                | EventPattern::AttacksUnblocked { .. }
                                | EventPattern::BecomesBlocked { .. }
                        )
                    }),
                    "player",
                )
            }
            CondSite::Resolution { scope } => scope.membership(player, players, negated),
            _ => Err(unread("player_membership")),
        }
    }

    /// One player the site binds: "you", an [`Cond::AnyPlayer`] member, or
    /// an event participant the core records for this pattern.
    fn player(&self, player: &PlayerExpr) -> Result<(), KirError> {
        let bound = match player {
            PlayerExpr::Is {
                who: Ref::AttachedPlayer,
            } => return require(false, "enchanted player in condition"),
            _ if player.is_you() => true,
            PlayerExpr::Is {
                who: Ref::BoundVar { id },
            } => self.vars.contains(id),
            PlayerExpr::Is {
                who: Ref::EventPlayer { role },
            } => match self.site {
                CondSite::Trigger { pattern } => pattern.supplies_condition_player(*role),
                _ => false,
            },
            _ => false,
        };
        require(bound, "player")
    }

    /// CR 726.3, 800.4a: the players a designation read tests at a
    /// trigger: a domain, or one bound player. An event player can have
    /// left the game, where no rule says what "isn't the monarch" means.
    fn designation_players(&self, players: &PlayerExpr, negated: bool) -> Result<(), KirError> {
        if designation_domain(players) {
            return Ok(());
        }
        self.player(players)?;
        let event = matches!(
            players,
            PlayerExpr::Is {
                who: Ref::EventPlayer { .. }
            }
        );
        require(!(event && negated), "negated_absent")
    }

    /// CR 602.5: the activation measures. A resolving "if" and a static's
    /// "as long as" read the life total against the starting one alone
    /// (CR 103.4, 604.2, 608.2c).
    fn measured(&self, measure: &Measure, cmp: Cmp, value: &Quantity) -> Result<(), KirError> {
        let source = match self.site {
            CondSite::Activation { source } | CondSite::Rule { source } => source,
            CondSite::SpellAnnouncement => false,
            CondSite::Resolution { .. } | CondSite::Static { .. }
                if matches!(measure, Measure::LifeAboveStarting {}) =>
            {
                false
            }
            _ => return Err(unread("measure")),
        };
        require(
            cmp == Cmp::AtLeast && !value.is_negative() && *value != Quantity::zero(),
            "measure",
        )?;
        let yours = |filter: &Pred| {
            let controller = Atom::ControlledBy {
                player: PlayerExpr::you(Context::Activated),
            };
            let rest: Vec<_> = filter.0.iter().filter(|a| **a != controller).collect();
            rest.len() + 1 == filter.0.len()
                && !rest.is_empty()
                && rest.iter().all(|a| predicates::permanent_atom(a))
        };
        let ok = match measure {
            Measure::SharedName { filter } => yours(filter),
            Measure::SourceEnteredThisTurn {} => source && *value == Quantity::from(1),
            Measure::LifeAboveStarting {} | Measure::LandsPlayed {} => true,
        };
        require(ok, "measure")
    }
}

impl Cond {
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
        let (query, value) = history::committed_cast(left, *cmp, right)?;
        ((*query == HistoryQuery::own_cast_from(HistoryZone::OwnHand)
            || (positive
                && query
                    .paid_options()
                    .is_some_and(|paid| *query == HistoryQuery::paid_cost(paid.clone()))))
            && *value == Quantity::from(1))
        .then_some((query, *cmp, value, positive))
    }
}
