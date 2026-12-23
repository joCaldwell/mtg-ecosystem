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
use super::*;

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
    /// CR 118.12: whether sibling `step`, earlier in the same sequence, is a
    /// decision step whose record the resolving frame keeps; `Ok(true)` when
    /// an `If` guards that decision ([`super::decided_step`]).
    fn decision(&self, step: u32) -> Result<bool, KirError>;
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
    /// CR 604.1, 611.3a: a continuous effect's condition, read inside
    /// layer application.
    Static,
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
                    && let Some((query, value)) = committed_cast(left, *cmp, right)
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
            Cond::Exists { set } => match (self.site, attachment_condition(set, self.site)) {
                (CondSite::Static | CondSite::Rule { source: true }, Some(rest)) => self.set(&rest),
                _ => self.set(set),
            },
            Cond::Among { player, players } if *player == PlayerExpr::active() => match self.site {
                CondSite::Static | CondSite::Rule { .. } => {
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
            },
            Cond::Among { player, players } => match self.site {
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
            },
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
                CondSite::Static | CondSite::Rule { .. } => {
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
            Cond::Decision { step, is } => match self.site {
                CondSite::Resolution { scope } => {
                    let guarded = scope.decision(*step)?;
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
                require(whole && defender.filter_readable(), "declared_attackers")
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
            // The game always answers it; an entry and a duration read it
            // from no printing.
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

    /// Whether the amount can read as absent, or why the site can't read it.
    fn amount(&self, amount: &Amount) -> Result<bool, KirError> {
        if let Amount::Fixed { .. } = amount {
            return Ok(false);
        }
        if let Amount::Distinct {
            set,
            characteristic: DistinctCharacteristic::Power,
        } = amount
        {
            require(
                matches!(self.site, CondSite::Trigger { .. }),
                "distinct_power_site",
            )?;
            let SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } = set
            else {
                return Err(unread("distinct_power_set"));
            };
            // CR 208.3, 613.4: each member must have fully derived power.
            require(filter.only_creatures(), "distinct_power_of_noncreatures")?;
            self.board(filter)?;
            return Ok(false);
        }
        match self.site {
            CondSite::Resolution { scope } => scope.amount(amount, &self.vars),
            CondSite::Duration { .. } => Err(unread("duration_amount")),
            // CR 119.1, 614.12: each existential member is a live seat
            // with public life and counters, including before the entrant moves.
            CondSite::Static | CondSite::Entry
                if let Amount::LifeOf {
                    player:
                        PlayerExpr::Is {
                            who: Ref::BoundVar { id },
                        },
                }
                | Amount::PlayerCounters {
                    player:
                        PlayerExpr::Is {
                            who: Ref::BoundVar { id },
                        },
                    ..
                } = amount =>
            {
                require(self.vars.contains(id), "player")
            }
            CondSite::Static => require(super::statics::condition_amount(amount), "static_amount"),
            CondSite::Entry => match amount {
                Amount::Count {
                    set:
                        SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            filter,
                        },
                } => require(super::statics::entry_pred(filter), "entry_count"),
                // CR 102.3: the number of opponents.
                Amount::CountPlayers { players } if players.is_opponents_of_you() => Ok(()),
                _ => Err(unread("entry_amount")),
            },
            CondSite::Trigger { .. }
            | CondSite::Activation { .. }
            | CondSite::SpellAnnouncement
            | CondSite::Rule { .. } => match amount {
                Amount::Count { set } => self.set(set),
                // CR 119.1: a player's life total.
                Amount::LifeOf { player } => self.player(player),
                // CR 122.1: the counters a player has.
                Amount::PlayerCounters { player, .. } => self.player(player),
                // CR 208.1, 208.3: the total power of matching creatures. Only
                // a creature has power, so the filter must admit only
                // creatures; a noncreature member would have none to add.
                Amount::Total {
                    set:
                        SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            filter,
                        },
                    stat: Stat::Power,
                } => {
                    require(filter.only_creatures(), "total_power_of_noncreatures")?;
                    self.board(filter)
                }
                // CR 102.2-102.3, 608.2h: the greatest value of `of` for
                // one player of a domain, each bound in turn as `var`.
                Amount::Greatest {
                    var,
                    over: Domain::Players { players },
                    of,
                } => {
                    require(
                        designation_domain(players) && !self.vars.contains(var),
                        "player_domain",
                    )?;
                    let mut vars = self.vars.clone();
                    vars.push(*var);
                    return Checker {
                        site: self.site,
                        vars,
                    }
                    .amount(of);
                }
                // CR 202.3, 208.3: the greatest mana value among matching
                // permanents, or power or toughness among creatures.
                greatest @ Amount::Greatest { .. }
                    if let Some((
                        SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            filter,
                        },
                        stat,
                    )) = greatest.greatest_stat() =>
                {
                    require(
                        stat == Stat::ManaValue || filter.only_creatures(),
                        "greatest_stat_of_noncreatures",
                    )?;
                    self.board(filter)
                }
                // CR 205.2a, 404: the card types among a graveyard's cards.
                Amount::Distinct {
                    set:
                        SetExpr::Matching {
                            zone: ZoneExpr::Graveyard { of },
                            filter,
                        },
                    characteristic: DistinctCharacteristic::CardType,
                } => {
                    self.player(of)?;
                    require(card_pred(filter), "graveyard_filter")
                }
                // CR 107.3m, 603.4: a self-entry trigger reads the X of the
                // spell that became its source, zero for any other entry.
                value
                    if value.is_announced_x()
                        && matches!(self.site, CondSite::Trigger { pattern }
                        if *pattern == EventPattern::self_enters()) =>
                {
                    Ok(())
                }
                // CR 608.2h, 702.30a: the source's control interval, absent
                // when "you" no longer control it.
                Amount::UpkeepsInControl {
                    object: Ref::Source,
                    player,
                } if let CondSite::Trigger { pattern } = self.site => {
                    trigger_source(pattern)?;
                    self.player(player)?;
                    return Ok(true);
                }
                // CR 122.1–2, 603.4, 608.2h: both reads need a public
                // battlefield appearance. A missing appearance is absent.
                Amount::CountersOn { object, counter }
                    if let CondSite::Trigger { pattern } = self.site =>
                {
                    require(
                        counter.as_ref().is_none_or(super::CounterKind::admitted),
                        "counter_kind",
                    )?;
                    match object {
                        Ref::Source => require(
                            pattern.functioning_zone() == Some(crate::FunctioningZone::Battlefield),
                            "source_zone",
                        )?,
                        Ref::EventObject { role } => departure_role(pattern, *role)?,
                        _ => return Err(unread("counter_object")),
                    }
                    return Ok(true);
                }
                // CR 122.1: counters of one kind on a battlefield static's
                // own permanent. A count of all kinds is rejected first.
                Amount::CountersOn {
                    object: Ref::Source,
                    counter: Some(counter),
                } if matches!(self.site, CondSite::Rule { source: true }) => {
                    require(*counter != super::CounterKind::Loyalty, "counter_kind")
                }
                // CR 700.5: the static's controller's devotion.
                Amount::Devotion { player, colors }
                    if matches!(self.site, CondSite::Rule { .. }) =>
                {
                    require(
                        player.is_you()
                            && !colors.is_empty()
                            && colors.iter().all(|c| *c != super::Color::C),
                        "devotion",
                    )
                }
                // CR 208.1, 608.2h: the source's own power or toughness, as it
                // is or last was. A source without one has nothing to compare:
                // both the comparison and its negation are then unmet.
                Amount::SignedStatOf {
                    object: Ref::Source,
                    stat: Stat::Power | Stat::Toughness,
                } if let CondSite::Trigger { pattern } = self.site => trigger_source(pattern),
                Amount::History { query } => self.history(query),
                _ => Err(unread("amount")),
            },
        }?;
        Ok(false)
    }

    /// CR 400.2, 402.3: a public set the current-state reader counts.
    fn set(&self, set: &SetExpr) -> Result<(), KirError> {
        match self.site {
            CondSite::Resolution { scope } => scope.set(set),
            CondSite::Static => {
                if let SetExpr::Matching { filter, .. } = set {
                    attachment_hosts(filter, Subject::Board)?;
                }
                require(super::statics::condition_set(set), "static_set")
            }
            // CR 611.2b: a battlefield set the duration reader counts.
            CondSite::Duration { .. } => match set {
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                } => self.board(filter),
                _ => Err(unread("set")),
            },
            CondSite::Entry => match set {
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                } => require(super::statics::entry_pred(filter), "entry_count"),
                _ => Err(unread("entry_set")),
            },
            CondSite::Trigger { .. }
            | CondSite::Activation { .. }
            | CondSite::SpellAnnouncement
            | CondSite::Rule { .. } => match set {
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                } => self.board(filter),
                // CR 404.2: every graveyard is public.
                SetExpr::Matching {
                    zone: ZoneExpr::Graveyards,
                    filter,
                } if matches!(self.site, CondSite::Rule { .. }) => {
                    require(card_pred(filter), "graveyard_filter")
                }
                SetExpr::Matching {
                    zone: ZoneExpr::Graveyard { of },
                    filter,
                } => {
                    self.player(of)?;
                    require(card_pred(filter), "graveyard_filter")
                }
                SetExpr::Matching {
                    zone: ZoneExpr::Hand { of },
                    filter,
                } => {
                    self.player(of)?;
                    // CR 402.3: a hand's size is public, its cards are not.
                    require(filter.0.is_empty(), "hidden_zone")
                }
                // CR 401.3: so is a library's.
                SetExpr::Matching {
                    zone: ZoneExpr::Library { of },
                    filter,
                } if matches!(self.site, CondSite::Rule { .. }) => {
                    self.player(of)?;
                    require(filter.0.is_empty(), "hidden_zone")
                }
                // CR 607.2a, 406.3: the cards in exile linked to the source
                // of a mana ability; a face-down card is counted, unseen.
                SetExpr::LinkedExile { filter }
                    if filter.is_empty()
                        && matches!(self.site, CondSite::Activation { source: true }) =>
                {
                    Ok(())
                }
                _ => Err(unread("set")),
            },
        }
    }

    /// CR 109.5, 613: a battlefield filter over derived facts. A controller
    /// is "you", an opponent, any player or one bound player; identity names
    /// only the source.
    fn board(&self, filter: &Pred) -> Result<(), KirError> {
        let mut controllers = Vec::new();
        collect_controllers(filter, &mut controllers);
        for player in controllers {
            if !designation_domain(player) {
                self.player(player)?;
            }
        }
        let subject = match self.site {
            CondSite::Duration { source, single } => Subject::DurationBoard { source, single },
            _ => Subject::Board,
        };
        attachment_hosts(filter, subject)?;
        // CR 608.2h: a comparison with the greatest stat among permanents
        // is measured once, before the set is read.
        if subject == Subject::Board {
            for bound in filter.computed_bounds() {
                require(bound.greatest_stat().is_some(), "board_filter")?;
                self.amount(bound)?;
            }
        }
        require(facts_pred(filter, 0, subject), "board_filter")
    }

    /// Whether the read can be absent, or why the site can't read it.
    fn satisfies(&self, object: &Ref, filter: &Pred) -> Result<bool, KirError> {
        require(!filter.0.is_empty(), "satisfies")?;
        match (self.site, object) {
            // CR 717.2a: the bar and its grant read only the source's level.
            (CondSite::Static | CondSite::Activation { source: true }, Ref::Source)
                if matches!(
                    filter.0.as_slice(),
                    [Atom::ClassLevel {
                        cmp: Cmp::Exactly | Cmp::AtLeast,
                        level: 1..
                    }]
                ) =>
            {
                Ok(false)
            }
            // CR 701.37b, 110.5: a persistent marker or the tap status,
            // independent of continuous layers.
            (CondSite::Static, Ref::Source)
                if filter.0.iter().all(|atom| {
                    matches!(
                        atom,
                        Atom::Designated {
                            designation: ObjectDesignation::Monstrous
                        } | Atom::Tapped
                            | Atom::Untapped
                    )
                }) =>
            {
                Ok(false)
            }
            // CR 506.4, 110.5, 208.1: the source's own facts. At a trigger's
            // match the source may have left the battlefield.
            // CR 702.62b: and its own counters of one kind, read live in
            // the zone it functions in ("if this card is suspended").
            (CondSite::Trigger { pattern }, Ref::Source) => {
                trigger_source(pattern)?;
                require(
                    facts_beside_counters(filter, |counter, value| {
                        counter.is_some() && !value.is_negative()
                    }),
                    "source_filter",
                )?;
                Ok(true)
            }
            // CR 603.4, 608.2h: an event object every branch binds on the
            // battlefield, measured as it is now or as it last existed at
            // both checks, against fixed or source-stat bounds.
            (CondSite::Trigger { pattern }, Ref::EventObject { role })
                if pattern.supplies_battlefield_object(*role) =>
            {
                require(
                    facts_pred(filter, 0, Subject::EventObject),
                    "event_object_filter",
                )?;
                Ok(true)
            }
            // CR 603.10a, 400.7: every branch must bind the same public
            // departure role. Only characteristics kept for that appearance
            // are readable, at collection and again at resolution (CR 603.4).
            (CondSite::Trigger { pattern }, Ref::EventObject { role }) => {
                departure_role(pattern, *role)?;
                require(
                    facts_pred(filter, 0, Subject::Departure),
                    "departure_filter",
                )?;
                Ok(true)
            }
            // CR 611.2b, 400.7: the effect's source incarnation; absent
            // once it is gone.
            (CondSite::Duration { source: true, .. }, Ref::Source) => {
                require(facts_pred(filter, 0, Subject::Source), "source_filter")?;
                Ok(true)
            }
            // CR 611.2b, 400.7a: "until you lose control of it": the one
            // captured recipient, the spell and then the permanent it became.
            // CR 122.1: its counters are read too ("as long as it has a vow
            // counter on it").
            (CondSite::Duration { single: true, .. }, Ref::Recipient) => {
                require(
                    facts_beside_counters(filter, super::pred::counter_test_valid),
                    "recipient_filter",
                )?;
                Ok(true)
            }
            (
                CondSite::Activation { source: true } | CondSite::Rule { source: true },
                Ref::Source,
            ) => {
                require(
                    facts_beside_counters(filter, super::pred::counter_test_valid),
                    "source_filter",
                )?;
                Ok(false)
            }
            // CR 608.2b, 608.2h: an object the resolving frame bound; read
            // as unsatisfied, never absent, once it is gone.
            (CondSite::Resolution { scope }, object) => {
                scope.object(object, filter)?;
                Ok(false)
            }
            _ => Err(unread("satisfies")),
        }
    }

    /// CR 602.5: the activation measures. A resolving "if" and a static's
    /// "as long as" read the life total against the starting one alone
    /// (CR 103.4, 604.2, 608.2c).
    fn measured(&self, measure: &Measure, cmp: Cmp, value: &Quantity) -> Result<(), KirError> {
        let source = match self.site {
            CondSite::Activation { source } | CondSite::Rule { source } => source,
            CondSite::SpellAnnouncement => false,
            CondSite::Resolution { .. } | CondSite::Static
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
                && rest.iter().all(|a| permanent_atom(a))
        };
        let ok = match measure {
            Measure::SharedName { filter } => yours(filter),
            Measure::SourceEnteredThisTurn {} => source && *value == Quantity::from(1),
            Measure::LifeAboveStarting {} | Measure::LandsPlayed {} => true,
        };
        require(ok, "measure")
    }

    /// CR 500, 601.2i: turn history the site's reader measures.
    fn history(&self, query: &HistoryQuery) -> Result<(), KirError> {
        if matches!(query.player, HistoryPlayer::BoundVar { .. })
            && !matches!(self.site, CondSite::Resolution { .. })
        {
            return Err(unread("history:bound_player"));
        }
        if *query == HistoryQuery::temptations()
            && matches!(
                self.site,
                CondSite::Trigger { .. } | CondSite::Resolution { .. } | CondSite::Rule { .. }
            )
        {
            return Ok(());
        }
        match self.site {
            // CR 400.7d, 601.2h, 603.4, 608.2h: a trigger on a cast, or on its
            // source entering, reads what that spell's cast recorded.
            CondSite::Trigger { pattern } if query.cast_number() => {
                require(
                    query.named_cast().is_none()
                        && (*pattern == EventPattern::self_enters()
                            || matches!(pattern, EventPattern::Cast { .. })),
                    "committed_cast",
                )?;
                query.check_at(super::HistoryReader::Trigger)
            }
            // CR 611.3a: the controller's own history, read continuously.
            CondSite::Static => require(query.static_read(), "history"),
            // CR 903.8: casts from the command zone, or a turn window.
            CondSite::Rule { .. } if query.command_zone_casts() => Ok(()),
            // CR 608.2i, 800.4i: damage already dealt to one opponent
            // still counts if they left the game before resolution.
            CondSite::Resolution { .. } => {
                require(
                    query.window == HistoryWindow::Turn
                        && query.event.sampled()
                        && match query.player {
                            HistoryPlayer::Controller | HistoryPlayer::BoundVar { .. } => true,
                            HistoryPlayer::Opponents => {
                                matches!(query.event, HistoryEvent::Damage { .. })
                                    && matches!(
                                        query.aggregate,
                                        HistoryAggregate::Exists {}
                                            | HistoryAggregate::MaxPerPlayer {
                                                field: Some(HistoryField::Amount {})
                                            }
                                    )
                            }
                            HistoryPlayer::Any
                            | HistoryPlayer::EventPlayer
                            | HistoryPlayer::CandidateController => false,
                        },
                    "history",
                )?;
                self.turn_history(query, super::HistoryReader::Shared)
            }
            CondSite::Entry | CondSite::Duration { .. } => Err(unread("history")),
            CondSite::Trigger { .. } => self.turn_history(query, super::HistoryReader::Trigger),
            CondSite::Activation { .. } | CondSite::SpellAnnouncement | CondSite::Rule { .. } => {
                require(
                    !matches!(query.aggregate, HistoryAggregate::DistinctDefenders {}),
                    "history",
                )?;
                let names_source = matches!(&query.event,
                    HistoryEvent::Discard { card, .. } if !card.is_empty());
                require(
                    !names_source || matches!(self.site, CondSite::Activation { source: true }),
                    "history",
                )?;
                let reader = match self.site {
                    CondSite::SpellAnnouncement => super::HistoryReader::Announcement,
                    _ => super::HistoryReader::Activation,
                };
                self.turn_history(query, reader)
            }
        }
    }

    /// CR 500: a turn-relative window over the controller's seats.
    fn turn_history(
        &self,
        query: &HistoryQuery,
        reader: super::HistoryReader,
    ) -> Result<(), KirError> {
        require(
            matches!(
                query.window,
                HistoryWindow::Turn | HistoryWindow::PreviousTurn | HistoryWindow::Combat
            ) && match query.player {
                HistoryPlayer::CandidateController | HistoryPlayer::EventPlayer => false,
                HistoryPlayer::BoundVar { .. } => reader == super::HistoryReader::Shared,
                HistoryPlayer::Any | HistoryPlayer::Controller | HistoryPlayer::Opponents => true,
            },
            "history",
        )?;
        query.check_at(reader)
    }

    /// CR 400.7d, 601.2, 603.4, 707.10: a cast trigger reads its event's
    /// cast. Self-entry reads the completing spell for a positive paid
    /// cost test and the cast for origin or mana.
    fn committed_cast(
        &self,
        query: &HistoryQuery,
        value: &Quantity,
        negated: bool,
    ) -> Result<(), KirError> {
        let paid = !negated
            && query
                .paid_options()
                .is_some_and(|paid| *query == HistoryQuery::paid_cost(paid.clone()));
        let pattern = match self.site {
            CondSite::Trigger { pattern } => pattern,
            // CR 400.7d, 607.2i: a permanent's own static reads what the
            // spell that became it paid.
            CondSite::Static if paid && *value == Quantity::from(1) => return Ok(()),
            _ => return Err(unread("committed_cast")),
        };
        let own_entry = *pattern == EventPattern::self_enters()
            && (*query == HistoryQuery::own_cast()
                || (!negated
                    && *query == HistoryQuery::own_cast_from(super::HistoryZone::OwnHand)));
        let own_paid = paid
            && (pattern.reads_own_payment() || matches!(pattern, EventPattern::StepBegins { .. }));
        let event_paid = matches!(pattern, EventPattern::Cast { .. }) && paid;
        require(
            *value == Quantity::from(1) && (own_entry || own_paid || event_paid),
            "committed_cast",
        )?;
        query.check_at(super::HistoryReader::Trigger)
    }
}

impl Cond {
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

    /// CR 400.7d, 614.12: only an entry placement reads this cast test. The
    /// ordinary entry site has no completing spell binding. The placement
    /// happens if the comparison comes out as the last value says.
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
        let (query, value) = committed_cast(left, *cmp, right)?;
        ((*query == HistoryQuery::own_cast_from(HistoryZone::OwnHand)
            || (positive
                && query
                    .paid_options()
                    .is_some_and(|paid| *query == HistoryQuery::paid_cost(paid.clone()))))
            && *value == Quantity::from(1))
        .then_some((query, *cmp, value, positive))
    }
}

/// A committed-cast comparison, the only form a committed-cast query has.
fn committed_cast<'a>(
    left: &'a Amount,
    cmp: Cmp,
    right: &'a Amount,
) -> Option<(&'a HistoryQuery, &'a Quantity)> {
    match (left, right) {
        (Amount::History { query }, Amount::Fixed { value })
            if query.window == HistoryWindow::CommittedCast && cmp == Cmp::AtLeast =>
        {
            Some((query, value))
        }
        (Amount::History { query }, _) | (_, Amount::History { query })
            if query.window == HistoryWindow::CommittedCast =>
        {
            // Any other shape is rejected by `history`.
            None
        }
        _ => None,
    }
}

fn departure_role(pattern: &EventPattern, role: super::EventObjectRole) -> Result<(), KirError> {
    require(
        (matches!(
            role,
            super::EventObjectRole::Died | super::EventObjectRole::LeftBattlefield
        ) && pattern.supplies_object(role))
            || pattern.may_supply_object(role),
        "departure_role",
    )
}

/// CR 107.1b, 208.3: a fixed value, or the source's power or toughness
/// (signed or not), or a sum of those.
fn source_bound(value: &Amount, depth: usize) -> bool {
    match value {
        Amount::Fixed { .. } => true,
        Amount::StatOf {
            object: Ref::Source,
            stat,
        }
        | Amount::SignedStatOf {
            object: Ref::Source,
            stat,
        } => matches!(stat, super::Stat::Power | super::Stat::Toughness),
        Amount::Sum { terms } => {
            depth == 0 && (2..=4).contains(&terms.len()) && terms.iter().all(|t| source_bound(t, 1))
        }
        _ => false,
    }
}

fn collect_controllers<'p>(filter: &'p Pred, out: &mut Vec<&'p PlayerExpr>) {
    for atom in &filter.0 {
        if let Atom::ControlledBy { player } = atom {
            out.push(player);
        }
    }
}

/// CR 301.5a, 303.4b: strip the one top-level attachment relation
/// answered by the static source. Only battlefield rules read its host.
fn attachment_condition(set: &SetExpr, site: CondSite<'_>) -> Option<SetExpr> {
    let SetExpr::Matching {
        zone: ZoneExpr::Battlefield,
        filter,
    } = set
    else {
        return None;
    };
    let host = |atom: &Atom| {
        matches!(atom, Atom::AttachedTo { host: Ref::Source })
            || matches!(
                (site, atom),
                (
                    CondSite::Rule { source: true },
                    Atom::Is {
                        object: Ref::AttachedTo
                    }
                )
            )
    };
    (filter.0.iter().filter(|atom| host(atom)).count() == 1).then(|| {
        SetExpr::battlefield(Pred(
            filter
                .0
                .iter()
                .filter(|atom| !host(atom))
                .cloned()
                .collect(),
        ))
    })
}

/// Where a facts predicate is read: over each permanent of a battlefield
/// count, of a duration's battlefield set, or over the source alone.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Subject {
    Board,
    DurationBoard {
        source: bool,
        single: bool,
    },
    Source,
    Departure,
    /// A live event object, which may also be bounded by the source's stats.
    EventObject,
}

/// CR 301.5, 303.4b, 611.2c: an attachment atom names a host only at the
/// top level of a duration's battlefield set, where that host is the
/// effect's captured recipient, or of a static's battlefield Exists, where
/// it is the source ([`attachment_condition`] strips that one before this).
fn attachment_hosts(filter: &Pred, subject: Subject) -> Result<(), KirError> {
    fn nested(filter: &Pred) -> bool {
        filter.0.iter().any(|atom| match atom {
            Atom::AttachedTo { .. } => true,
            Atom::AnyOf { alternatives } => alternatives.iter().any(nested),
            _ => false,
        })
    }
    for atom in &filter.0 {
        match atom {
            Atom::AttachedTo { host } => match (subject, host) {
                (Subject::DurationBoard { single: true, .. }, Ref::Recipient) => {}
                (Subject::DurationBoard { .. }, _) => return Err(unread("attached_to:host")),
                _ => return Err(unread("attached_to:site")),
            },
            Atom::AnyOf { alternatives } if alternatives.iter().any(nested) => {
                return Err(unread("attached_to:site"));
            }
            _ => {}
        }
    }
    Ok(())
}

/// One object's own facts, and tests of its counters that `counters` admits.
fn facts_beside_counters(
    filter: &Pred,
    counters: impl Fn(Option<&CounterKind>, &Quantity) -> bool,
) -> bool {
    let is_counters = |atom: &&Atom| matches!(atom, Atom::Counters { counter, value, .. } if counters(counter.as_ref(), value));
    let rest: Vec<Atom> = (filter.0.iter())
        .filter(|atom| !is_counters(atom))
        .cloned()
        .collect();
    rest.is_empty() || facts_pred(&Pred(rest), 0, Subject::Source)
}

/// CR 613: the atoms the derived-facts reader answers for a permanent. In
/// a count, a top-level controller is any one bound player and only
/// "another" names the source; nested controllers and the source's own
/// facts read only "you", an opponent or any player.
fn facts_pred(filter: &Pred, depth: usize, subject: Subject) -> bool {
    filter.0.len() <= 16
        && filter.0.iter().all(|atom| match atom {
            Atom::ClassLevel { .. } => false,
            Atom::Type { .. }
            | Atom::NotType { .. }
            | Atom::Legendary
            | Atom::NotLegendary
            | Atom::Basic
            | Atom::NotBasic
            | Atom::ManaCostX {}
            | Atom::Color { .. }
            | Atom::NotColor { .. } => true,
            Atom::AnyType { kinds } => !kinds.is_empty(),
            Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => {
                crate::cast_subtype::subtype_spelling(subtype)
            }
            Atom::Power { value, .. } | Atom::Toughness { value, .. }
                if subject == Subject::EventObject =>
            {
                source_bound(value, 0)
            }
            // Bound by `Checker::board`.
            Atom::Power { value, .. }
            | Atom::Toughness { value, .. }
            | Atom::ManaValue { value, .. } => {
                value.as_fixed().is_some()
                    || (subject == Subject::Board && value.greatest_stat().is_some())
            }
            Atom::AnyOf { alternatives } => {
                depth < 8
                    && alternatives.len() >= 2
                    && alternatives
                        .iter()
                        .all(|p| !p.0.is_empty() && facts_pred(p, depth + 1, subject))
            }
            // CR 109.5, 400.7: "other than this": identity against the
            // trigger's source incarnation.
            Atom::IsNot {
                object: Ref::Source,
            } if matches!(subject, Subject::Departure | Subject::EventObject) => true,
            Atom::FaceUp | Atom::FaceDown => matches!(subject, Subject::Board | Subject::Departure),
            // CR 603.10a, 608.2h: only a departure retains the last-known
            // keywords in ObjectBefore for both intervening-if reads.
            _ if subject == Subject::EventObject
                || (subject == Subject::Departure
                    && !matches!(atom, Atom::Keyword { .. } | Atom::NotKeyword { .. })) =>
            {
                false
            }
            atom if atom.unreadable_attack() => false,
            Atom::Designated { .. }
            | Atom::Tapped
            | Atom::Untapped
            | Atom::Attacking { .. }
            | Atom::Unblocked
            | Atom::Blocking
            | Atom::Token
            | Atom::NotToken
            | Atom::Keyword { .. }
            | Atom::NotKeyword { .. } => true,
            // CR 201.2: the copiable names (CR 707.2), on the board only.
            // A source or bound object read here may be gone (CR 608.2h),
            // and its last-known facts carry no names, so "named" there
            // rejects rather than reading unsatisfied.
            Atom::Named { .. } | Atom::NotNamed { .. } => subject != Subject::Source,
            // Bound by `Checker::board`.
            Atom::ControlledBy { .. } if depth == 0 && subject != Subject::Source => true,
            Atom::ControlledBy { player } => player.is_you() || designation_domain(player),
            // CR 903.3, 903.3d: "your commander", or "a commander" of any
            // player.
            Atom::CommanderOf { player } => player.is_you() || designation_domain(player),
            // "another": a count never names the source itself, which
            // `Cond::Satisfies` reads.
            Atom::IsNot { object } => subject != Subject::Source && *object == Ref::Source,
            // CR 611.2b, 400.7: a duration's set may be the source
            // incarnation itself, "for as long as this remains on the
            // battlefield".
            Atom::Is { object } => {
                matches!(subject, Subject::DurationBoard { source: true, .. })
                    && *object == Ref::Source
            }
            // Bound by `attachment_hosts`.
            Atom::AttachedTo { .. } => {
                depth == 0 && matches!(subject, Subject::DurationBoard { .. })
            }
            Atom::OwnedBy { .. }
            | Atom::SharesValue { .. }
            | Atom::Counters { .. }
            | Atom::Equipped
            | Atom::Modified
            | Atom::SourceChosenColor {}
            | Atom::SourceChosenCreatureType {}
            | Atom::ChosenValue { .. }
            | Atom::History { .. } => false,
        })
}

/// CR 608.2h: the atoms the facts reader answers for one object a resolving
/// frame bound, as it is now or as it last existed; a controller reads only
/// "you", an opponent or any player, as for the source. Last-known facts do
/// not record combat (CR 506.4), so a combat status rejects.
pub(crate) fn object_facts_pred(filter: &Pred) -> bool {
    fn combat(filter: &Pred) -> bool {
        filter.0.iter().any(|atom| match atom {
            Atom::Attacking { .. } | Atom::Unblocked | Atom::Blocking => true,
            Atom::AnyOf { alternatives } => alternatives.iter().any(combat),
            _ => false,
        })
    }
    !filter.0.is_empty() && !combat(filter) && facts_pred(filter, 0, Subject::Source)
}

/// CR 404.2: a graveyard card's types and subtypes.
fn card_pred(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::Type { .. }
        | Atom::NotType { .. }
        | Atom::AnyType { .. }
        | Atom::Subtype { .. }
        | Atom::Legendary
        | Atom::NotLegendary
        // CR 201.2: a graveyard card's names (CR 709.4a, 712.6a).
        | Atom::Named { .. }
        | Atom::NotNamed { .. } => true,
        Atom::AnyOf { alternatives } => {
            alternatives.len() >= 2 && alternatives.iter().all(|p| !p.0.is_empty() && card_pred(p))
        }
        _ => false,
    })
}

/// The characteristic and status atoms the activation measures read with
/// fully derived facts (CR 613).
fn permanent_atom(atom: &Atom) -> bool {
    match atom {
        Atom::Type { .. }
        | Atom::NotType { .. }
        | Atom::AnyType { .. }
        | Atom::Subtype { .. }
        | Atom::NotSubtype { .. }
        | Atom::Legendary
        | Atom::NotLegendary
        | Atom::Basic
        | Atom::NotBasic
        | Atom::ManaCostX {}
        | Atom::Named { .. }
        | Atom::NotNamed { .. }
        | Atom::Color { .. }
        | Atom::NotColor { .. }
        | Atom::Token
        | Atom::NotToken
        | Atom::Designated { .. }
        | Atom::Tapped
        | Atom::Untapped
        | Atom::FaceUp
        | Atom::FaceDown
        | Atom::Keyword {
            keyword: KeywordAbility::Flying,
        } => true,
        Atom::Power { value, .. } | Atom::Toughness { value, .. } => {
            value.as_fixed().is_some_and(|v| !v.is_negative())
        }
        Atom::AnyOf { alternatives } => {
            alternatives.len() >= 2
                && alternatives
                    .iter()
                    .all(|p| !p.0.is_empty() && p.0.iter().all(permanent_atom))
        }
        _ => false,
    }
}
