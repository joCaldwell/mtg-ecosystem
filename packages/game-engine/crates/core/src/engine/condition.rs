//! The one evaluator of a checked [`Cond`] at every site that reads one.
//! CR 603.4 (intervening "if", checked when the trigger event occurs and
//! again as the ability resolves), 602.5 and 605.3a (an activation
//! condition, read as the activation begins), 604.1 and 611.3a (a static
//! ability's condition), 608.2h (current information, else last-known
//! information about an object that left its zone). Pinned rules:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! Modules:
//! - `current`: current-state board, graveyard, count, amount, and measure readers.
//! - `leaves`: site-specific leaf, amount, and history readers.
//!
//! The evaluator owns the condition's structure (`Not`, `All`, `AnyPlayer`,
//! `Compare`) and the leaves that aren't amounts. Each site reads its
//! operands through one reader:
//!
//! | Site | Operand reader |
//! | --- | --- |
//! | Static | `static_amount` / `static_members`, at the moment the effect is read |
//! | Resolution | `control_amount` / `control_objects` (the resolving frame) |
//! | Entry | `entry_amount` / `entry_count` and public life totals before the move |
//! | Trigger | the current-state reader and the trigger's frozen departure facts |
//! | Activation, mana `Instead` | the current-state reader below, over derived `object_facts` |
//! | Effect (an "as long as" duration) | the same current-state reader, with the effect's source and controller |
//!
//! An operand the site can't supply reads as absent. A leaf with an absent
//! operand is unsatisfied, and `Not` never turns it into true.
//!
//! Trigger and activation checks record what they read as
//! [`ConditionEvidence`]: each non-fixed operand, each boolean leaf as 0 or 1
//! and each player domain's members, in evaluation order. Restore replays the
//! condition over that evidence. Every recorded value must lie within a bound
//! that can only have grown since it was read, and the result must
//! reproduce `passed`. Committed spell facts are re-derived from the
//! triggering cast or exact entry and checked against the recorded value.
use super::*;
use mtg_contracts::CardKind as Kind;
use mtg_contracts::kir::{
    Amount, AttackRead, Cmp, Cond, DistinctCharacteristic, HistoryAggregate, HistoryQuery,
    HistoryWindow, Measure, PlayerExpr, Ref, SetExpr, ZoneExpr,
};

mod current;
mod leaves;

/// One value a condition read: an operand, a boolean leaf (0 or 1), or the
/// members of a player domain in seat order.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "read", content = "value", rename_all = "snake_case")]
pub enum Observed {
    Value(Quantity),
    Absent,
    Members(Vec<PlayerId>),
}

/// CR 603.4, 602.5: what a trigger or activation condition read, and
/// whether it held.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConditionEvidence {
    pub passed: bool,
    pub observed: Vec<Observed>,
}

/// When a trigger's condition is read (CR 603.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TriggerStage {
    Match,
    Resolution,
}

/// The bindings a triggered ability's condition reads.
pub(super) struct TriggerRead<'a> {
    pub controller: PlayerId,
    pub source: ObjectId,
    /// The values key the trigger was read from (CR 113.7a).
    pub key: Option<copiable_identity::ValuesKey>,
    /// The source as the event left it (CR 603.10), or as it last existed.
    pub last_known: &'a ObjectBefore,
    pub witness: &'a TriggerEventWitness,
    pub binding: &'a triggers::EventBinding,
    pub stage: TriggerStage,
}

/// The site a condition is read at, with the bindings that site supplies.
pub(super) enum CondCtx<'a> {
    /// CR 604.1: a static's condition, read as its effect's first layer
    /// begins (CR 613.6), or as a cost it changes is determined.
    Static {
        source: &'a Object,
        at: effects::ReadAt<'a>,
    },
    Trigger(TriggerRead<'a>),
    Resolution {
        task: &'a kir::Task,
    },
    /// An activation (CR 602.5) or a mana replacement read with the
    /// activation's state (CR 605.3a, 614.15). `source` is `None` when the
    /// condition can't name the source; `spell` is the one announcing its
    /// own condition (CR 601.2b).
    Activation {
        player: PlayerId,
        source: Option<ObjectId>,
        spell: Option<&'a Characteristics>,
    },
    /// CR 604.1, 611.3a: a static rule's condition, read on the current,
    /// fully layered game as the rule applies, with the static's controller
    /// as "you". `source` is the permanent of a battlefield static; a
    /// spell's own or a graveyard static reads none.
    Rule {
        controller: PlayerId,
        source: Option<ObjectId>,
    },
    /// CR 614.12: read against the battlefield before `entrant` enters,
    /// with its controller as "you".
    Entry {
        entrant: &'a Object,
    },
    /// CR 611.2b: an "as long as" duration's bound, read after an event
    /// batch with the effect's source incarnation and the controller fixed
    /// when the effect was created (CR 109.5). The source is absent once it
    /// has left the battlefield, phased out (CR 702.26d) or its owner has
    /// left the game (CR 800.4a). `recipients` is the effect's captured
    /// recipient record (CR 611.2c), filled only by [`CondCtx::duration`].
    Effect {
        source: ObjectId,
        controller: PlayerId,
        recipients: &'a [ObjectId],
    },
}

impl<'a> CondCtx<'a> {
    /// CR 611.2b-c: the reader of `effect`'s "as long as" bound. Its
    /// recipients are the incarnations the effect captured as it began,
    /// the same record its changes apply to; a recipient that has since
    /// changed zones is a new object (CR 400.7) and is never looked up.
    pub(super) fn duration(effect: &'a ResolvedEffect) -> Self {
        let recipients = match &effect.kind {
            ResolvedEffectKind::Continuous { targets, .. } => targets.as_slice(),
            ResolvedEffectKind::Combat {
                affects: mtg_contracts::kir::CombatScope::Target { target },
                ..
            } => std::slice::from_ref(target),
            _ => &[],
        };
        Self::Effect {
            source: effect.origin.source,
            controller: effect.origin.controller,
            recipients,
        }
    }
}

impl CondCtx<'_> {
    /// The player "you" denotes.
    fn you(&self, txn: &RulesTxn) -> Result<PlayerId, String> {
        Ok(match self {
            Self::Static { source, .. } => source.controller,
            Self::Trigger(read) => read.controller,
            Self::Resolution { .. } => txn.entry(txn.kernel_root()?.stack_id)?.controller,
            Self::Activation { player, .. } => *player,
            Self::Rule { controller, .. } => *controller,
            Self::Entry { entrant } => entrant.controller,
            Self::Effect { controller, .. } => *controller,
        })
    }
}

pub(super) fn compare(left: &Quantity, cmp: Cmp, right: &Quantity) -> bool {
    match cmp {
        Cmp::AtLeast => left >= right,
        Cmp::AtMost => left <= right,
        Cmp::Exactly => left == right,
    }
}

fn flag(value: bool) -> Quantity {
    Quantity::from(i64::from(value))
}

enum Mode<'r> {
    Live(Option<&'r mut Vec<Observed>>),
    Replay(std::slice::Iter<'r, Observed>),
}

struct Walk<'t, 'c, 'r> {
    txn: &'t RulesTxn,
    ctx: &'c CondCtx<'c>,
    mode: Mode<'r>,
    vars: Vec<(u32, PlayerId)>,
}

impl RulesTxn {
    /// Whether `cond` holds at `ctx`. An absent read never holds.
    #[inline]
    pub(super) fn evaluate_condition(
        &self,
        ctx: &CondCtx<'_>,
        cond: &Cond,
    ) -> Result<bool, String> {
        evaluate_condition(self, ctx, cond)
    }

    /// CR 601.2c, 608.2b: a number a target's description compares with, as
    /// it is now, with `you` the targeting ability's controller.
    pub(super) fn table_amount(&self, you: PlayerId, amount: &Amount) -> Result<Quantity, String> {
        let ctx = CondCtx::Activation {
            player: you,
            source: None,
            spell: None,
        };
        self.walk(&ctx, Mode::Live(None))
            .read_amount(amount)?
            .ok_or_else(|| "a target's bound read nothing".into())
    }

    /// Read `cond` at `ctx` and record what it read.
    #[inline]
    pub(super) fn condition_evidence(
        &self,
        ctx: &CondCtx<'_>,
        cond: &Cond,
    ) -> Result<ConditionEvidence, String> {
        condition_evidence(self, ctx, cond)
    }

    /// Snapshot validation: `evidence` is what `cond` could have read at
    /// `ctx` within bounds that only grow, and it reproduces `passed`.
    #[inline]
    pub(super) fn validate_condition_evidence(
        &self,
        ctx: &CondCtx<'_>,
        cond: &Cond,
        evidence: &ConditionEvidence,
    ) -> Result<(), String> {
        validate_condition_evidence(self, ctx, cond, evidence)
    }

    /// An amount `ctx` reads now; none for one that has no value there.
    pub(super) fn condition_amount(
        &self,
        ctx: &CondCtx<'_>,
        amount: &Amount,
    ) -> Result<Option<Quantity>, String> {
        self.walk(ctx, Mode::Live(None)).current_amount(amount)
    }

    /// The permanents or graveyard cards of a set `ctx` counts.
    pub(super) fn condition_members(
        &self,
        ctx: &CondCtx<'_>,
        set: &SetExpr,
    ) -> Result<Vec<ObjectId>, String> {
        let walk = self.walk(ctx, Mode::Live(None));
        match set {
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => walk.board(filter),
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of },
                filter,
            } => Ok((walk.graveyard(of, filter)?.into_iter().map(|o| o.id)).collect()),
            _ => Err("this set has no members a condition reads".into()),
        }
    }

    #[inline]
    fn walk<'t, 'c, 'r>(&'t self, ctx: &'c CondCtx<'c>, mode: Mode<'r>) -> Walk<'t, 'c, 'r> {
        walk(self, ctx, mode)
    }
}

fn evaluate_condition(txn: &RulesTxn, ctx: &CondCtx<'_>, cond: &Cond) -> Result<bool, String> {
    Ok(txn.walk(ctx, Mode::Live(None)).holds(cond)? == Some(true))
}
fn condition_evidence(
    txn: &RulesTxn,
    ctx: &CondCtx<'_>,
    cond: &Cond,
) -> Result<ConditionEvidence, String> {
    let mut observed = Vec::new();
    let passed = txn.walk(ctx, Mode::Live(Some(&mut observed))).holds(cond)? == Some(true);
    Ok(ConditionEvidence { passed, observed })
}
fn validate_condition_evidence(
    txn: &RulesTxn,
    ctx: &CondCtx<'_>,
    cond: &Cond,
    evidence: &ConditionEvidence,
) -> Result<(), String> {
    let mut walk = txn.walk(ctx, Mode::Replay(evidence.observed.iter()));
    let passed = walk.holds(cond)? == Some(true);
    let Mode::Replay(rest) = &walk.mode else {
        unreachable!("replay mode")
    };
    if rest.len() != 0 || passed != evidence.passed {
        return Err("condition evidence does not reproduce its result".into());
    }
    Ok(())
}
fn walk<'t, 'c, 'r>(
    rules_txn: &'t RulesTxn,
    ctx: &'c CondCtx<'c>,
    mode: Mode<'r>,
) -> Walk<'t, 'c, 'r> {
    Walk {
        txn: rules_txn,
        ctx,
        mode,
        vars: Vec::new(),
    }
}

impl Walk<'_, '_, '_> {
    /// `Some(result)`, or `None` when a leaf it depends on read an absent
    /// operand. A false conjunct decides `All`, and a true member decides
    /// `AnyPlayer`, whatever else was absent.
    fn holds(&mut self, cond: &Cond) -> Result<Option<bool>, String> {
        Ok(match cond {
            Cond::Not { condition } => self.holds(condition)?.map(|held| !held),
            Cond::All { conditions } => {
                let mut all = Some(true);
                for condition in conditions {
                    match self.holds(condition)? {
                        Some(false) => all = Some(false),
                        None if all == Some(true) => all = None,
                        _ => {}
                    }
                }
                all
            }
            Cond::AnyPlayer {
                var,
                players,
                condition,
            } => {
                // Keep this site list aligned with the KIR CondSite check:
                // CondCtx::Effect is the reader for Duration.
                if matches!(self.ctx, CondCtx::Effect { .. }) {
                    return Err("player domain has no reader at this site".into());
                }
                let members = self.members(players)?;
                let mut any = Some(false);
                for member in members {
                    match self.holds_for_member(*var, member, condition)? {
                        Some(true) => any = Some(true),
                        None if any == Some(false) => any = None,
                        _ => {}
                    }
                }
                any
            }
            Cond::Compare { left, cmp, right } => {
                let left = self.amount(left)?;
                let right = self.amount(right)?;
                left.zip(right)
                    .map(|(left, right)| compare(&left, *cmp, &right))
            }
            Cond::Measured {
                measure,
                cmp,
                value,
            } => self
                .value(&Bound::of_measure(measure), |walk| walk.measured(measure))?
                .map(|observed| compare(&observed, *cmp, value)),
            // CR 603.4, 603.10a: both checks read the same occurrence facts.
            // Restore can verify this leaf exactly, even after history expires.
            Cond::Satisfies {
                object: Ref::EventObject { role },
                filter,
            } if let CondCtx::Trigger(read) = self.ctx
                && triggers::frozen_role(*role) =>
            {
                // CR 109.5, 400.7: "other than this" names the trigger's
                // source incarnation, even after either has changed zones.
                let identity = |r: &Ref| (*r == Ref::Source).then_some(read.source);
                let held = match read.binding.departure_facts(*role) {
                    Some(facts) => Some(triggers::holds(
                        filter,
                        Some(&self.txn.frozen_event_fact(facts)),
                        read.controller.into(),
                        facts.object,
                        &identity,
                    )),
                    // CR 701.54d: an action that chose nothing binds no object.
                    None if !read.binding.binds(*role) => Some(false),
                    None => None,
                };
                self.departure_value(&Bound::Flag, held.map(flag))?;
                held
            }
            // CR 508.6, 603.4: the declaration itself decides whom each
            // creature attacked, and at the trigger whom each is attacking.
            // Restore can verify those reads exactly.
            Cond::DeclaredAttackers {
                defender,
                read,
                cmp,
                count,
            } => {
                let you = self.ctx.you(self.txn)?;
                let declared = *read == AttackRead::Declared
                    || matches!(self.ctx, CondCtx::Trigger(read) if read.stage == TriggerStage::Match);
                let held = |walk: &Self| {
                    let attacks = walk
                        .declaration()?
                        .iter()
                        .filter(|row| {
                            let attacked = if declared {
                                row.defender.attacked()
                            } else {
                                last_known::attacked_now(walk.txn, row)
                            };
                            attacked.passes(defender, you.into())
                        })
                        .count();
                    Ok(Some(flag(match cmp {
                        Cmp::AtLeast => attacks >= *count as usize,
                        Cmp::AtMost => attacks <= *count as usize,
                        Cmp::Exactly => attacks == *count as usize,
                    })))
                };
                if declared {
                    let held = held(self)?;
                    self.departure_value(&Bound::Flag, held)?
                } else {
                    self.value(&Bound::Flag, held)?
                }
                .map(|value| value != Quantity::zero())
            }
            Cond::Exists { .. }
            | Cond::Satisfies { .. }
            | Cond::Among { .. }
            | Cond::Designated { .. }
            | Cond::Past { .. }
            | Cond::DayNight { .. }
            | Cond::ChoseWord { .. }
            | Cond::CurrentPhase { .. } => self
                .value(&Bound::Flag, |walk| Ok(walk.read_leaf(cond)?.map(flag)))?
                .map(|value| value != Quantity::zero()),
        })
    }

    /// CR 508.1m: the creatures of the declaration that triggered the
    /// ability, each with its destination.
    fn declaration(&self) -> Result<&[triggers::DeclaredAttacker], String> {
        let witness = match self.ctx {
            CondCtx::Trigger(read) => Some(read.witness),
            CondCtx::Resolution { .. } => self
                .txn
                .entry(self.txn.kernel_root()?.stack_id)?
                .trigger_witness(),
            _ => None,
        };
        match witness {
            Some(TriggerEventWitness::AttackDeclared { attackers, .. }) => Ok(attackers),
            _ => Err("no attack declaration at this site".into()),
        }
    }

    fn holds_for_member(
        &mut self,
        var: u32,
        member: PlayerId,
        cond: &Cond,
    ) -> Result<Option<bool>, String> {
        if let CondCtx::Resolution { task } = self.ctx {
            // Resolution shares the quantifier's lexical binding with its
            // operand reader, including any nested player filter.
            let task = task.with_player(var, member)?;
            let ctx = CondCtx::Resolution { task: &task };
            return self.txn.walk(&ctx, Mode::Live(None)).holds(cond);
        }
        self.vars.push((var, member));
        let held = self.holds(cond);
        self.vars.pop();
        held
    }

    /// One recorded operand: read and recorded live, or replayed within
    /// `bound`.
    fn value(
        &mut self,
        bound: &Bound<'_>,
        read: impl FnOnce(&Self) -> Result<Option<Quantity>, String>,
    ) -> Result<Option<Quantity>, String> {
        if let Mode::Replay(_) = self.mode {
            return self.replayed(bound);
        }
        let value = read(self)?;
        if let Mode::Live(Some(rec)) = &mut self.mode {
            rec.push(value.clone().map_or(Observed::Absent, Observed::Value));
        }
        Ok(value)
    }

    fn replayed(&mut self, bound: &Bound<'_>) -> Result<Option<Quantity>, String> {
        let Mode::Replay(observed) = &mut self.mode else {
            return Err("condition replay outside restore".into());
        };
        let invalid = || "condition evidence value outside its bound".to_string();
        match observed.next().ok_or_else(invalid)? {
            Observed::Absent if !matches!(bound, Bound::History(_)) => Ok(None),
            Observed::Value(value) => {
                let value = value.clone();
                if !self.within(bound, &value)? {
                    return Err(invalid());
                }
                Ok(Some(value))
            }
            Observed::Absent | Observed::Members(_) => Err(invalid()),
        }
    }

    fn amount(&mut self, amount: &Amount) -> Result<Option<Quantity>, String> {
        if let Amount::Fixed { value } = amount {
            return Ok(Some(value.clone()));
        }
        if let CondCtx::Trigger(read) = self.ctx
            && let Amount::CountersOn {
                object: Ref::EventObject { role },
                counter,
            } = amount
        {
            // CR 122.2, 603.10a: the binding keeps the pre-move balance;
            // the resulting incarnation cannot answer for it.
            let value = read
                .binding
                .departure_facts(*role)
                .map(|facts| facts.counter_balance(counter.as_ref()));
            return self.departure_value(&Bound::Count, value);
        }
        if let CondCtx::Trigger(read) = self.ctx
            && amount.is_announced_x()
        {
            // CR 107.3m, 603.4: both reads see the same entry's X.
            let value = super::kir::entry_x(self.txn, read.source, read.witness)?;
            return self.departure_value(&Bound::Any, value);
        }
        let bound = Bound::of_amount(amount);
        self.value(&bound, |walk| walk.read_amount(amount))
    }

    /// A trigger keeps the same departure facts from collection through
    /// resolution. The recorded read must agree with those facts on restore.
    fn departure_value(
        &mut self,
        bound: &Bound<'_>,
        expected: Option<Quantity>,
    ) -> Result<Option<Quantity>, String> {
        let observed = self.value(bound, |_| Ok(expected.clone()))?;
        if observed != expected {
            return Err("condition evidence differs from event departure facts".into());
        }
        Ok(observed)
    }

    /// The players a domain denotes, in seat order, recorded as members
    /// (CR 102.2-102.3, 800.4a). Replay checks they are distinct, in seat
    /// order and consistent with the domain.
    fn members(&mut self, players: &PlayerExpr) -> Result<Vec<PlayerId>, String> {
        let Mode::Replay(observed) = &mut self.mode else {
            let members = self.read_players(players)?;
            if let Mode::Live(Some(rec)) = &mut self.mode {
                rec.push(Observed::Members(members.clone()));
            }
            return Ok(members);
        };
        let invalid = || "condition evidence members invariant".to_string();
        let Some(Observed::Members(members)) = observed.next() else {
            return Err(invalid());
        };
        let members = members.clone();
        let seats = &self.txn.state.rules.original_seating;
        let mut seat = 0usize;
        for member in &members {
            let found = seats[seat..]
                .iter()
                .position(|p| p == member)
                .ok_or_else(invalid)?;
            seat += found + 1;
        }
        let you = self.ctx.you(self.txn)?;
        let consistent = match players {
            player if player.is_opponents_of_you() => members.iter().all(|p| *p != you),
            PlayerExpr::EachPlayer => true,
            one => {
                let bound = self.read_players(one)?;
                members.len() <= 1 && members.iter().all(|p| bound.contains(p))
            }
        };
        if !consistent {
            return Err(invalid());
        }
        Ok(members)
    }
}

/// What a recorded value can be at restore: each bound only grows during
/// the life of the evidence.
enum Bound<'a> {
    /// A boolean leaf.
    Flag,
    /// CR 500.2: a turn or combat window cannot end while its invocation
    /// is outstanding. An entry cast is immutable.
    History(&'a HistoryQuery),
    /// CR 111.8, 404.1: cards a player owns, never a token; cards aren't
    /// created, so the number owned never shrinks.
    OwnedCards(PlayerExpr),
    /// CR 205.2a: the number of card types.
    CardTypes,
    /// CR 122.1: upkeeps only accumulate.
    Upkeeps,
    /// A count: any number of objects could have been present.
    Count,
    /// Life, power and mana value: any amount.
    Any,
}

impl<'a> Bound<'a> {
    fn of_amount(amount: &'a Amount) -> Self {
        match amount {
            Amount::History { query } => Self::History(query),
            Amount::Count {
                set:
                    SetExpr::Matching {
                        zone:
                            ZoneExpr::Hand { of }
                            | ZoneExpr::Library { of }
                            | ZoneExpr::Graveyard { of },
                        ..
                    },
            } => Self::OwnedCards(of.clone()),
            Amount::Count { .. }
            | Amount::CountersOn { .. }
            | Amount::Distinct {
                characteristic: DistinctCharacteristic::Power,
                ..
            } => Self::Count,
            Amount::Distinct {
                characteristic: DistinctCharacteristic::CardType,
                ..
            } => Self::CardTypes,
            Amount::UpkeepsInControl { .. } => Self::Upkeeps,
            _ => Self::Any,
        }
    }

    fn of_measure(measure: &Measure) -> Self {
        match measure {
            Measure::SourceEnteredThisTurn {} => Self::Flag,
            _ => Self::Count,
        }
    }
}

impl Walk<'_, '_, '_> {
    fn within(&self, bound: &Bound<'_>, value: &Quantity) -> Result<bool, String> {
        let txn = self.txn;
        let at_most = |limit: Quantity| !value.is_negative() && *value <= limit;
        Ok(match bound {
            Bound::Flag => *value == Quantity::zero() || *value == Quantity::from(1),
            // A cast or completion receipt is immutable, and so is a
            // turn's history up to a retained event (CR 603.2, 603.4).
            Bound::History(query)
                if matches!(
                    query.window,
                    HistoryWindow::CommittedCast | HistoryWindow::EventPrefix
                ) =>
            {
                *value == self.current_history(query)?
            }
            // CR 800.4a: the live defender count may shrink as players leave.
            Bound::History(query)
                if query.aggregate == (HistoryAggregate::DistinctDefenders {}) =>
            {
                at_most(Quantity::from_u64(
                    txn.state.rules.original_seating.len() as u64
                ))
            }
            Bound::History(query) => at_most(self.current_history(query)?),
            Bound::OwnedCards(of) => {
                let owner = self.one_player(of)?;
                let owned = txn
                    .state
                    .rules
                    .cards
                    .iter()
                    .filter(|(id, card)| {
                        card.owner == owner && !txn.state.rules.tokens.contains_key(id)
                    })
                    .count()
                    .min(txn.prepared.config.owned_limit());
                at_most(Quantity::from(owned as i64))
            }
            Bound::CardTypes => at_most(Quantity::from(Kind::CARD_TYPES.len() as i64)),
            Bound::Upkeeps => at_most(Quantity::from_u64(
                txn.state.rules.players[self.ctx.you(txn)?.0 as usize]
                    .steps
                    .upkeeps(),
            )),
            Bound::Count => !value.is_negative(),
            Bound::Any => true,
        })
    }
}

/// The committed cast a trigger's event witnessed. CR 603.4, 608.2h: a cast
/// trigger follows its spell's cast even after the spell left the stack.
/// CR 400.7d: the source's entry witnessed this cast becoming a permanent;
/// a copied spell has a stack predecessor but was never cast, and a copy
/// event witnesses no cast (CR 707.10).
pub(super) fn witnessed_cast(
    txn: &RulesTxn,
    source: ObjectId,
    witness: &TriggerEventWitness,
) -> Option<StackId> {
    match witness {
        TriggerEventWitness::SpellCast { cast } => Some(cast.stack_id),
        TriggerEventWitness::ZoneChange { member, change, .. } if change.successor == source => {
            txn.state.rules.history.completed_cast(member, change)
        }
        _ => None,
    }
}
