//! The one evaluator of a checked [`Cond`] at every site that reads one.
//! CR 603.4 (intervening "if", checked when the trigger event occurs and
//! again as the ability resolves), 602.5 and 605.3a (an activation
//! condition, read as the activation begins), 604.1 and 611.3a (a static
//! ability's condition), 608.2h (current information, else last-known
//! information about an object that left its zone). Pinned rules:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! The evaluator owns the condition's structure (`Not`, `All`, `AnyPlayer`,
//! `Compare`) and the leaves that aren't amounts. Each site reads its
//! operands through one reader:
//!
//! | Site | Operand reader |
//! | --- | --- |
//! | Static | `static_amount` / `static_count` (type-layer facts) and public life totals |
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
use crate::engine::layers::types::Layer4;
use crate::query::{self, ObjectFacts, Tri};
use history_query::HistoryContext;
use mtg_contracts::CardKind as Kind;
use mtg_contracts::kir::{
    Amount, Atom, AttackRead, Cmp, Cond, DistinctCharacteristic, HistoryAggregate, HistoryQuery,
    HistoryWindow, Measure, PlayerExpr, Pred, Ref, Resolved, SetExpr, Stat, ZoneExpr,
};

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
    /// CR 604.1: a static's condition. `types` is the in-progress layer-4
    /// state when the condition gates a layer-4 effect (CR 613.1d, 613.8a);
    /// otherwise counts read each object's layer-4 result.
    Static {
        source: &'a Object,
        types: Option<&'a Layer4<'a>>,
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
                            attacked.passes(defender, you)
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
            | Cond::Decision { .. }
            | Cond::DayNight { .. }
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

// The operand reads, by site.
impl Walk<'_, '_, '_> {
    fn bound_var(&self, id: u32) -> Result<PlayerId, String> {
        self.vars
            .iter()
            .rev()
            .find(|(var, _)| *var == id)
            .map(|(_, player)| *player)
            .ok_or_else(|| "unbound condition player".into())
    }

    /// The players `expr` denotes, in seat order.
    fn read_players(&self, expr: &PlayerExpr) -> Result<Vec<PlayerId>, String> {
        let txn = self.txn;
        let you = self.ctx.you(txn)?;
        Ok(match expr {
            _ if expr.is_you() => vec![you],
            player if player.is_opponents_of_you() => txn.opponents(you),
            PlayerExpr::EachPlayer => txn.live_players(),
            PlayerExpr::Is {
                who: Ref::ActivePlayer,
            } => txn.state.rules.active.into_iter().collect(),
            PlayerExpr::Is {
                who: Ref::BoundVar { id },
            } => vec![self.bound_var(*id)?],
            PlayerExpr::Is {
                who: Ref::EventPlayer { role },
            } if let CondCtx::Trigger(read) = self.ctx => vec![
                read.witness
                    .comparison_player(*role)
                    .ok_or("missing condition event player")?,
            ],
            _ => return Err("condition player has no binding at this site".into()),
        })
    }

    fn one_player(&self, expr: &PlayerExpr) -> Result<PlayerId, String> {
        match self.read_players(expr)?.as_slice() {
            [player] => Ok(*player),
            _ => Err("condition reads one player".into()),
        }
    }

    fn read_leaf(&self, cond: &Cond) -> Result<Option<bool>, String> {
        let txn = self.txn;
        Ok(match (self.ctx, cond) {
            // CR 400.7, 603.4, 702.26b: no LKI for existence.
            (
                CondCtx::Trigger(read),
                Cond::Exists {
                    set:
                        SetExpr::One {
                            object: Ref::Source,
                        },
                },
            ) => Some(
                txn.current(read.source)
                    .is_ok_and(|o| o.phased_out.is_none()),
            ),
            // CR 701.37b, 110.5: the source's monstrous designation, class
            // level and tap status, the facts the checker admits here without
            // reading layers.
            (
                CondCtx::Static { source, .. },
                Cond::Satisfies {
                    object: Ref::Source,
                    filter,
                },
            ) => {
                struct SourceStatus<'a>(&'a Object);
                impl ObjectFacts for SourceStatus<'_> {
                    fn zone(&self) -> Zone {
                        self.0.zone
                    }
                    fn controller(&self) -> PlayerId {
                        self.0.controller
                    }
                    fn phased_out(&self) -> bool {
                        self.0.phased_out.is_some()
                    }
                    fn level_matches(&self, cmp: Cmp, level: u8) -> Tri {
                        self.0.designations.level_matches(cmp, level).into()
                    }
                    fn designated(
                        &self,
                        designation: mtg_contracts::kir::ObjectDesignation,
                    ) -> Tri {
                        match designation {
                            mtg_contracts::kir::ObjectDesignation::Monstrous => {
                                self.0.designations.monstrous.into()
                            }
                            _ => Tri::Unknown,
                        }
                    }
                    fn tapped(&self) -> Tri {
                        self.0.tapped.into()
                    }
                }
                match query::matches_pred(&SourceStatus(source), source.controller, filter) {
                    Tri::Yes => Some(true),
                    Tri::No => Some(false),
                    Tri::Unknown => return Err("unchecked static source condition".into()),
                }
            }
            (
                CondCtx::Resolution { .. },
                Cond::Satisfies {
                    object: Ref::Source,
                    filter,
                },
            ) => {
                let entry = txn.entry(txn.kernel_root()?.stack_id)?;
                Some(txn.current(entry.source_id()?).is_ok_and(|o| {
                    o.present_on_battlefield()
                        && query::matches_pred(&txn.object_facts(o), entry.controller, filter)
                            == Tri::Yes
                }))
            }
            (CondCtx::Static { source, types }, Cond::Exists { set }) => {
                Some(txn.static_count(source, set, *types)? > 0)
            }
            (CondCtx::Resolution { task }, Cond::Exists { set }) => {
                Some(!txn.control_objects(task, set)?.is_empty())
            }
            (CondCtx::Entry { entrant }, Cond::Exists { set }) => {
                Some(txn.entry_count(entrant, set)? > 0)
            }
            (_, Cond::Exists { set }) => Some(self.current_count(set)? > 0),
            (CondCtx::Static { source, .. }, Cond::Among { player, players }) => {
                let denoted = self.read_players(player)?;
                Some(
                    denoted
                        .into_iter()
                        .any(|player| txn.static_player(players, source.controller, player)),
                )
            }
            (CondCtx::Resolution { task }, Cond::Among { player, players }) => {
                match (
                    txn.denoted_players(task, player)?,
                    txn.denoted_players(task, players)?,
                ) {
                    (Resolved::Present(player), Resolved::Present(players)) => {
                        Some(player.iter().any(|player| players.contains(player)))
                    }
                    _ => None,
                }
            }
            // CR 602.5, 726.3, 702.131c. The activation site admits only "you".
            (CondCtx::Activation { player, .. }, Cond::Designated { designation, .. }) => {
                Some(txn.holds_designation(*player, *designation))
            }
            (
                CondCtx::Static { source, .. },
                Cond::Designated {
                    designation,
                    players,
                },
            ) => Some(txn.live_players().into_iter().any(|holder| {
                txn.holds_designation(holder, *designation)
                    && txn.static_player(players, source.controller, holder)
            })),
            (
                CondCtx::Trigger(_) | CondCtx::Resolution { .. } | CondCtx::Rule { .. },
                Cond::Designated {
                    designation,
                    players,
                },
            ) => Some(
                self.read_players(players)?
                    .into_iter()
                    .any(|holder| txn.holds_designation(holder, *designation)),
            ),
            // CR 118.12: an earlier sibling's does / doesn't / can't.
            (CondCtx::Resolution { task }, Cond::Decision { step, is }) => {
                Some(txn.read_decision(task, *step)? == Some(*is))
            }
            (_, Cond::DeclaredAttackers { .. }) => {
                return Err("declared attackers are read with their witness".into());
            }
            (_, Cond::DayNight { is }) => Some(txn.state.rules.day_night == Some(*is)),
            (_, Cond::CurrentPhase { phase, ordinal }) => Some(txn.in_phase(*phase, *ordinal)),
            (_, Cond::Decision { .. }) => return Err("decision has no reader at this site".into()),
            (_, Cond::Among { player, players }) => {
                let denoted = self.read_players(player)?;
                let players = self.read_players(players)?;
                Some(denoted.iter().any(|player| players.contains(player)))
            }
            // CR 603.4, 608.2h: a live event object as it is now, or as it
            // last existed, against bounds read from the source the same way.
            // Both checks measure again; an unbound role is unsatisfied.
            (
                CondCtx::Trigger(read),
                Cond::Satisfies {
                    object: Ref::EventObject { role },
                    filter,
                },
            ) => {
                let Some(facts) = read.binding.measured_object(txn, *role)? else {
                    return Ok(Some(false));
                };
                let source = trigger_source_facts(txn, read);
                let absent = Resolved::Absent(mtg_contracts::kir::AbsentReason::NotPerformed);
                match filter.measured(&mut |value| {
                    Ok::<_, String>(Some(
                        source_bound(source.as_ref().map(|s| &s.characteristics), value)
                            .map_or_else(|| absent.clone(), Resolved::Present),
                    ))
                })? {
                    Resolved::Present(filter) => Some(triggers::holds(
                        &filter,
                        Some(&txn.frozen_event_fact(&facts)),
                        read.controller.into(),
                        facts.object,
                        &|r: &Ref| (*r == Ref::Source).then_some(read.source),
                    )),
                    Resolved::Absent(_) => None,
                }
            }
            // CR 506.4, 110.5: the source's own facts. At a trigger's match
            // its current facts; as it resolves, current facts or the facts
            // it last had on the battlefield (CR 608.2h). A phased-out
            // source is read as it phased out (CR 702.26b).
            (
                CondCtx::Trigger(read),
                Cond::Satisfies {
                    object: Ref::Source,
                    filter,
                },
            ) => match txn.current(read.source) {
                // CR 702.62a: an ability that functions in exile reads its
                // card there, the same object while it stays exiled.
                Ok(o) if o.present_on_battlefield() || o.zone == Zone::Exile => Some(
                    query::matches_pred(&txn.object_facts(o), read.controller, filter) == Tri::Yes,
                ),
                _ if read.stage == TriggerStage::Resolution
                    && read.last_known.object == read.source
                    && read.last_known.zone == Zone::Battlefield =>
                {
                    let facts = triggers::Frozen {
                        names: None,
                        facts: read.last_known,
                        token: txn.is_token_card(read.last_known.components()),
                        commander: None,
                        live: false,
                    };
                    Some(query::matches_pred(&facts, read.controller, filter) == Tri::Yes)
                }
                _ => None,
            },
            // CR 611.2b, 400.7: the effect's source incarnation as it is now,
            // absent once it is gone from the battlefield.
            (
                CondCtx::Effect {
                    source, controller, ..
                },
                Cond::Satisfies {
                    object: Ref::Source,
                    filter,
                },
            ) => txn.duration_battlefield(*source).then(|| {
                txn.current(*source).is_ok_and(|o| {
                    query::matches_pred(&txn.object_facts(o), *controller, filter) == Tri::Yes
                })
            }),
            // CR 611.2b, 400.7a: "until you lose control of it" reads the
            // one captured recipient still the same object: the spell, then
            // the permanent it became. None remains once it is gone (a
            // countered spell), and the effect ends.
            (
                CondCtx::Effect {
                    controller,
                    recipients,
                    ..
                },
                Cond::Satisfies {
                    object: Ref::Recipient,
                    filter,
                },
            ) => {
                let mut live = recipients.iter().filter_map(|id| txn.current(*id).ok());
                Some(match (live.next(), live.next()) {
                    // CR 702.26f: phasing preserves the incarnation but
                    // ends a duration tracking the absent permanent.
                    (Some(o), None) if o.zone == Zone::Stack || txn.duration_battlefield(o.id) => {
                        query::matches_pred(&txn.object_facts(o), *controller, filter) == Tri::Yes
                    }
                    _ => false,
                })
            }
            // CR 506.4, 208.1: the source's own current facts.
            (
                CondCtx::Activation {
                    player,
                    source: Some(source),
                    ..
                }
                | CondCtx::Rule {
                    controller: player,
                    source: Some(source),
                },
                Cond::Satisfies {
                    object: Ref::Source,
                    filter,
                },
            ) => Some(
                query::matches_pred(&txn.object_facts(txn.current(*source)?), *player, filter)
                    == Tri::Yes,
            ),
            // CR 603.12, 608.2h: the event's object as the resolving
            // ability's characteristic amounts read it. A face-down
            // permanent or spell reads its face-down values (CR 708.2a);
            // a face-down exiled card or a hand or library card is hidden
            // and gives no answer (CR 406.3a).
            (
                CondCtx::Resolution { .. },
                Cond::Satisfies {
                    object: Ref::EventObject { role },
                    filter,
                },
            ) => {
                let entry = txn.entry(txn.kernel_root()?.stack_id)?;
                let facts = entry.kind.event_binding()?.measured_object(txn, *role)?;
                facts
                    .filter(|facts| {
                        facts.exiled_face_down.is_none()
                            && !matches!(facts.zone, Zone::Hand { .. } | Zone::Library { .. })
                    })
                    .map(|facts| {
                        query::matches_pred(
                            &txn.frozen_event_fact(&facts),
                            entry.controller,
                            filter,
                        ) == Tri::Yes
                    })
            }
            // CR 301.5, 303.4, 608.2h: the source's host as it is now; no
            // host is unsatisfied.
            (
                CondCtx::Resolution { .. },
                Cond::Satisfies {
                    object: Ref::AttachedTo,
                    filter,
                },
            ) => {
                let entry = txn.entry(txn.kernel_root()?.stack_id)?;
                let you = self.ctx.you(txn)?;
                Some(txn.source_host(entry)?.is_some_and(|host| {
                    txn.current(host).is_ok_and(|o| {
                        o.present_on_battlefield()
                            && query::matches_pred(&txn.object_facts(o), you, filter) == Tri::Yes
                    })
                }))
            }
            // CR 608.2h: the bound target incarnation (never its successor,
            // CR 400.7), read as it is now while it exists, otherwise from
            // the facts the step that moved it recorded just before the
            // move. A card in a graveyard has its front face (CR 712.6a). An
            // illegal or unchosen target is unsatisfied (CR 608.2b).
            (
                CondCtx::Resolution { .. },
                Cond::Satisfies {
                    object: Ref::Target { slot },
                    filter,
                },
            ) => {
                let frame = txn.kernel_root()?;
                let entry = txn.entry(frame.stack_id)?;
                let you = self.ctx.you(txn)?;
                match txn.bound_object_target(entry, *slot as usize) {
                    Some(id) if frame.legal_targets.get(*slot as usize) == Some(&true) => {
                        match txn.current(*id) {
                            Ok(o) => Some(
                                query::matches_pred(&txn.object_facts(o), you, filter) == Tri::Yes,
                            ),
                            Err(_) => {
                                let facts = frame
                                    .target_facts
                                    .get(*slot as usize)
                                    .and_then(Option::as_ref)
                                    .and_then(|facts| facts.object())
                                    .ok_or("missing last-known target")?;
                                let facts = triggers::Frozen {
                                    names: None,
                                    facts,
                                    token: txn.is_token_card(facts.components()),
                                    commander: None,
                                    live: false,
                                };
                                Some(query::matches_pred(&facts, you, filter) == Tri::Yes)
                            }
                        }
                    }
                    _ => Some(false),
                }
            }
            _ => return Err("condition leaf has no reader at this site".into()),
        })
    }

    fn read_amount(&self, amount: &Amount) -> Result<Option<Quantity>, String> {
        // CR 119.1, 614.12: each static or entry quantifier member is
        // read in the same game state as its surrounding condition.
        if let Amount::LifeOf { player } = amount
            && matches!(self.ctx, CondCtx::Static { .. } | CondCtx::Entry { .. })
        {
            return self.life_of(player).map(Some);
        }
        if let Amount::PlayerCounters {
            player:
                player @ PlayerExpr::Is {
                    who: Ref::BoundVar { .. },
                },
            counter,
        } = amount
            && matches!(self.ctx, CondCtx::Static { .. } | CondCtx::Entry { .. })
        {
            let player = self.one_player(player)?;
            return Ok(Some(self.txn.player_counter_total(player, *counter)));
        }
        match self.ctx {
            CondCtx::Static { source, types } => self.txn.static_amount(source, amount, *types),
            CondCtx::Resolution { task } => self.txn.signed_control_amount(task, amount).map(Some),
            CondCtx::Entry { entrant } => self.txn.entry_amount(entrant, amount).map(Some),
            CondCtx::Trigger(_) | CondCtx::Activation { .. } | CondCtx::Rule { .. } => {
                self.current_amount(amount)
            }
            CondCtx::Effect { .. } => Err("condition amount has no reader at this site".into()),
        }
    }

    fn life_of(&self, player: &PlayerExpr) -> Result<Quantity, String> {
        let player = self.one_player(player)?;
        Ok(self.txn.state.rules.players[player.0 as usize].life.clone())
    }

    fn current_history(&self, query: &HistoryQuery) -> Result<Quantity, String> {
        let cast = match self.ctx {
            CondCtx::Trigger(read) if query.window == HistoryWindow::CommittedCast => {
                if !matches!(read.witness, TriggerEventWitness::SpellCast { .. })
                    && let Some(PaidOptions::Own(options)) = query.paid_options()
                {
                    return entry_paid_cost(self.txn, read, options);
                }
                witnessed_cast(self.txn, read.source, read.witness)
            }
            _ => None,
        };
        // CR 603.2: a trigger reads history up to its own event, whose
        // player is the event's ("your second spell each turn").
        let (event, event_player) = match self.ctx {
            CondCtx::Trigger(read) => (read.witness.history_id(), read.witness.event_player()),
            _ => (None, None),
        };
        let spell = match self.ctx {
            CondCtx::Activation { spell, .. } => *spell,
            _ => None,
        };
        self.txn.read_history(
            query,
            HistoryContext {
                source: self.source(),
                spell,
                cast,
                event: event.as_ref(),
                event_player,
                ..HistoryContext::for_controller(self.ctx.you(self.txn)?)
            },
        )
    }
}

/// CR 608.2h: the trigger source's facts on the battlefield (or in exile,
/// CR 702.62a) now, or as it last existed there once it resolves.
fn trigger_source_facts(txn: &RulesTxn, read: &TriggerRead<'_>) -> Option<ObjectBefore> {
    match txn.current(read.source) {
        Ok(o) if o.present_on_battlefield() || o.zone == Zone::Exile => {
            txn.object_before(read.source).ok()
        }
        _ => (read.stage == TriggerStage::Resolution
            && read.last_known.object == read.source
            && read.last_known.zone == Zone::Battlefield)
            .then(|| read.last_known.clone()),
    }
}

/// CR 107.1b, 208.3: a bound the checker admits for a measured event
/// object: fixed, or the source's signed power or toughness (a comparison
/// keeps the sign), or their sum. Absent when the source has no such stat.
fn source_bound(source: Option<&Characteristics>, value: &Amount) -> Option<Quantity> {
    let stat = |stat: &Stat| match stat {
        Stat::Power => source?.power.clone(),
        Stat::Toughness => source?.toughness.clone(),
        Stat::ManaValue => None,
    };
    match value {
        Amount::Fixed { value } => Some(value.clone()),
        Amount::SignedStatOf {
            object: Ref::Source,
            stat: s,
        }
        | Amount::StatOf {
            object: Ref::Source,
            stat: s,
        } => stat(s),
        Amount::Sum { terms } => terms.iter().try_fold(Quantity::zero(), |mut total, term| {
            total.add(&source_bound(source, term)?);
            Some(total)
        }),
        _ => None,
    }
}

/// CR 603.4, 608.2h: check the linked payment again on resolution.
fn entry_paid_cost(
    txn: &RulesTxn,
    read: &TriggerRead<'_>,
    options: &[CastOptionKey],
) -> Result<Quantity, String> {
    // CR 603.10a: a dying permanent's ability looks back at it. Another
    // object's move says nothing of the source; a step's beginning does.
    if matches!(read.witness, TriggerEventWitness::ZoneChange { change, .. }
        if ![change.successor, change.previous].contains(&read.source))
    {
        return Ok(Quantity::zero());
    }
    let count = if read.stage == TriggerStage::Resolution && txn.is_battlefield_object(read.source)
    {
        history_query::payments(txn, txn.current(read.source)?, options, None)?
    } else {
        let at_match = (read.stage == TriggerStage::Match)
            .then_some(read.key)
            .flatten();
        history_query::payments(txn, &read.last_known.restored_object(), options, at_match)?
    };
    Ok(Quantity::from(i64::from(count > Quantity::zero())))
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

// The current-state reader: trigger, activation and mana `Instead`
// conditions read derived `object_facts` (CR 613) as the condition is
// checked.
impl Walk<'_, '_, '_> {
    /// CR 611.2c: an attachment host is the duration's one captured
    /// recipient; the checker admits no other.
    fn recipient(&self, host: &Ref) -> Result<ObjectId, String> {
        match (self.ctx, host) {
            (
                CondCtx::Effect {
                    recipients: [one], ..
                },
                Ref::Recipient,
            ) => Ok(*one),
            // CR 301.5a, 303.4b: a battlefield static's own permanent.
            (
                CondCtx::Rule {
                    source: Some(source),
                    ..
                },
                Ref::Source,
            ) => Ok(*source),
            _ => Err("attachment host has no reader at this site".into()),
        }
    }

    fn source(&self) -> Option<ObjectId> {
        match self.ctx {
            CondCtx::Trigger(read) => Some(read.source),
            CondCtx::Activation { source, .. } | CondCtx::Rule { source, .. } => *source,
            CondCtx::Effect { source, .. } => Some(*source),
            _ => None,
        }
    }

    /// CR 109.5, 110.1, 702.26b: the phased-in permanents matching
    /// `filter`. A `ControlledBy` atom naming a player other than "you" is
    /// resolved to that player; the source compares by identity, including
    /// after it has left (CR 603.4).
    fn board(&self, filter: &Pred) -> Result<Vec<ObjectId>, String> {
        let txn = self.txn;
        let you = self.ctx.you(txn)?;
        // CR 608.2h: each computed comparison is measured once.
        let absent = Resolved::Absent(mtg_contracts::kir::AbsentReason::NotPerformed);
        let measured = filter.measured(&mut |value| {
            Ok::<_, String>(Some(
                self.current_amount(value)?
                    .map_or_else(|| absent.clone(), Resolved::Present),
            ))
        })?;
        let Resolved::Present(filter) = measured else {
            return Ok(Vec::new());
        };
        let mut controller = None;
        let mut hosts = Vec::new();
        let mut rest = Vec::with_capacity(filter.0.len());
        for atom in &filter.0 {
            match atom {
                // CR 303.4b, 611.2c: the duration's one captured recipient.
                Atom::AttachedTo { host } => hosts.push(self.recipient(host)?),
                // CR 102.2-102.3: "an opponent" and "a player" are read per
                // permanent; any other player is one bound player.
                Atom::ControlledBy {
                    player: player @ PlayerExpr::Is { .. },
                } if !player.is_you() => {
                    let player = self.one_player(player)?;
                    if controller.is_some_and(|c| c != player) {
                        return Ok(Vec::new());
                    }
                    controller = Some(player);
                }
                _ => rest.push(atom.clone()),
            }
        }
        let rest = Pred(rest);
        let source = self.source();
        let identity = |r: &Ref| match r {
            Ref::Source => source,
            // CR 301.5a: a battlefield rule names the current host only.
            Ref::AttachedTo => txn.current(source?).ok()?.attached_to?.object(),
            _ => None,
        };
        Ok(txn
            .state
            .rules
            .objects
            .values()
            .filter(|o| o.present_on_battlefield())
            // CR 800.4a: a duration reads the battlefield without a departed
            // owner's objects, even mid-removal.
            .filter(|o| {
                !matches!(self.ctx, CondCtx::Effect { .. }) || txn.duration_battlefield(o.id)
            })
            .filter(|o| controller.is_none_or(|c| o.controller == c))
            .filter(|o| hosts.iter().all(|host| o.is_attached_to(*host)))
            .filter(|o| {
                triggers::holds(
                    &rest,
                    Some(&txn.object_facts(o)),
                    you.into(),
                    o.id,
                    &identity,
                )
            })
            .map(|o| o.id)
            .collect())
    }

    /// CR 111.8, 404.1: the cards a player owns in their graveyard.
    fn graveyard(&self, of: &PlayerExpr, filter: &Pred) -> Result<Vec<&Object>, String> {
        let txn = self.txn;
        let owner = self.one_player(of)?;
        let you = self.ctx.you(txn)?;
        Ok(txn
            .state
            .rules
            .objects
            .values()
            .filter(|o| {
                let facts = txn.object_facts(o);
                o.zone == (Zone::Graveyard { owner })
                    && facts.is_token() == Tri::No
                    && query::matches_pred(&facts, you, filter) == Tri::Yes
            })
            .collect())
    }

    fn current_count(&self, set: &SetExpr) -> Result<usize, String> {
        let txn = self.txn;
        Ok(match set {
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.board(filter)?.len(),
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of },
                filter,
            } => self.graveyard(of, filter)?.len(),
            // CR 404.2: the cards in every graveyard.
            SetExpr::Matching {
                zone: ZoneExpr::Graveyards,
                filter,
            } => {
                let you = self.ctx.you(txn)?;
                txn.state
                    .rules
                    .objects
                    .values()
                    .filter(|o| {
                        let facts = txn.object_facts(o);
                        matches!(o.zone, Zone::Graveyard { .. })
                            && facts.is_token() == Tri::No
                            && query::matches_pred(&facts, you, filter) == Tri::Yes
                    })
                    .count()
            }
            // CR 402.3: the number of cards in a hand is public. CR 108.2:
            // a token isn't a card.
            SetExpr::Matching {
                zone: ZoneExpr::Hand { of },
                filter,
            } if filter.0.is_empty() => {
                let owner = self.one_player(of)?;
                txn.state
                    .rules
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == (Zone::Hand { owner })
                            && !txn.state.rules.tokens.contains_key(&o.id.card)
                    })
                    .count()
            }
            // CR 401.3: a library's size is public.
            SetExpr::Matching {
                zone: ZoneExpr::Library { of },
                filter,
            } if filter.0.is_empty() => txn
                .state
                .rules
                .libraries
                .get(&self.one_player(of)?)
                .map_or(0, Vec::len),
            // CR 607.2a, 400.7: the cards linked to the activation's source.
            SetExpr::LinkedExile { .. } if matches!(self.ctx, CondCtx::Activation { .. }) => txn
                .linked_cards(self.source().ok_or("linked exile read has no source")?)
                .len(),
            _ => return Err("condition set has no current-state reader".into()),
        })
    }

    fn current_amount(&self, amount: &Amount) -> Result<Option<Quantity>, String> {
        let txn = self.txn;
        let quantity = |n: usize| {
            i64::try_from(n)
                .map(Quantity::from)
                .map_err(|_| "condition count limit".to_string())
        };
        Ok(Some(match amount {
            // CR 102.2-102.3, 608.2h: the greatest value of `of` with each
            // player of the domain bound in turn; zero when there is none.
            Amount::Greatest {
                var,
                over: mtg_contracts::kir::Domain::Players { players },
                of,
            } => {
                let mut greatest = Quantity::zero();
                for member in self.read_players(players)? {
                    let mut vars = self.vars.clone();
                    vars.push((*var, member));
                    let walk = Walk {
                        txn,
                        ctx: self.ctx,
                        mode: Mode::Live(None),
                        vars,
                    };
                    let Some(value) = walk.current_amount(of)? else {
                        return Ok(None);
                    };
                    greatest = greatest.max(value);
                }
                greatest
            }
            Amount::History { query } => self.current_history(query)?,
            Amount::Fixed { value } => value.clone(),
            // CR 208.1, 603.4, 608.2h: the trigger's own source.
            Amount::SignedStatOf {
                object: Ref::Source,
                ..
            } if let CondCtx::Trigger(read) = self.ctx => {
                let source = trigger_source_facts(txn, read);
                return Ok(source_bound(
                    source.as_ref().map(|facts| &facts.characteristics),
                    amount,
                ));
            }
            Amount::Count { set } => quantity(self.current_count(set)?)?,
            // CR 119.1: a player's life total.
            Amount::LifeOf { player } => self.life_of(player)?,
            // CR 122.1: the counters a player has.
            Amount::PlayerCounters { player, counter } => {
                txn.player_counter_total(self.one_player(player)?, *counter)
            }
            // CR 122.1, 603.4, 608.2h: at collection the event observer
            // provides the source appearance. At resolution the invocation
            // owns the last-known balance, refreshed on departure.
            Amount::CountersOn {
                object: Ref::Source,
                counter,
            } if let CondCtx::Trigger(read) = self.ctx => {
                if read.stage == TriggerStage::Resolution && txn.is_battlefield_object(read.source)
                {
                    return Ok(Some(
                        txn.object_before(read.source)?
                            .counter_balance(counter.as_ref()),
                    ));
                }
                let facts = read.last_known;
                return Ok((facts.object == read.source
                    && facts.zone == Zone::Battlefield
                    && facts.phased_out.is_none())
                .then(|| facts.counter_balance(counter.as_ref())));
            }
            // CR 122.1: counters of one kind on a battlefield static's own
            // permanent, as it is now.
            Amount::CountersOn {
                object: Ref::Source,
                counter: Some(counter),
            } if let CondCtx::Rule {
                source: Some(source),
                ..
            } = self.ctx =>
            {
                txn.current(*source)?.counter_count(counter)
            }
            // CR 700.5: a player's devotion.
            Amount::Devotion { player, colors } if matches!(self.ctx, CondCtx::Rule { .. }) => {
                txn.devotion(self.one_player(player)?, colors)?
            }
            // CR 208.1, 208.3: total power or toughness of the matching
            // permanents.
            Amount::Total {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
                stat: stat @ (Stat::Power | Stat::Toughness),
            } => txn.total_stat(self.board(filter)?, *stat)?,
            // CR 202.3, 208.1: the greatest stat among the matching
            // permanents; zero when none match.
            greatest @ Amount::Greatest { .. }
                if let Some((
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
                    stat,
                )) = greatest.greatest_stat() =>
            {
                txn.extreme_stat(
                    self.board(filter)?,
                    stat,
                    mtg_contracts::kir::Extremum::Greatest,
                )?
            }
            // CR 107.1b, 208.3, 613.4: negative and positive derived
            // powers both contribute one value, however many objects share it.
            Amount::Distinct {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
                characteristic: DistinctCharacteristic::Power,
            } => {
                let mut powers = BTreeSet::new();
                for object in self.board(filter)? {
                    powers.insert(
                        txn.characteristics(object)?
                            .power
                            .ok_or("missing battlefield creature power")?,
                    );
                }
                quantity(powers.len())?
            }
            // CR 205.2a, 404: every card type among a player's graveyard cards.
            Amount::Distinct {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Graveyard { of },
                        filter,
                    },
                characteristic: DistinctCharacteristic::CardType,
            } => {
                let cards = self
                    .graveyard(of, filter)?
                    .into_iter()
                    .map(|o| {
                        txn.object_facts(o)
                            .derived()
                            .map(std::borrow::Cow::into_owned)
                            .ok_or("graveyard card characteristics")
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                crate::engine::effects::distinct_values(DistinctCharacteristic::CardType, &cards)?
            }
            // CR 608.2h, 702.30a: the source's current control interval, or
            // the interval it had as it departed. Absent when the player
            // doesn't control it.
            Amount::UpkeepsInControl {
                object: Ref::Source,
                player,
            } => {
                let CondCtx::Trigger(read) = self.ctx else {
                    return Err("control history has no reader at this site".into());
                };
                let player = self.one_player(player)?;
                let (holder, since) = match txn.current(read.source) {
                    Ok(o) if o.zone == Zone::Battlefield => (o.controller, o.control_upkeeps),
                    _ => (read.last_known.controller, read.last_known.control_upkeeps),
                };
                let upkeeps = txn.state.rules.players[player.0 as usize].steps.upkeeps();
                let Some(since) = since.filter(|_| holder == player) else {
                    return Ok(None);
                };
                let Some(held) = upkeeps.checked_sub(since) else {
                    return Ok(None);
                };
                Quantity::from_u64(held)
            }
            // CR 903.4f: read only as an activation's locked life cost.
            Amount::CommanderIdentityColors { .. } => {
                return Err("commander identity colors outside an activation's life cost".into());
            }
            _ => return Err("condition amount has no current-state reader".into()),
        }))
    }

    /// The activation measures (CR 602.5), one of them also read by a
    /// resolving "if" (CR 608.2c) and a static's "as long as" (CR 604.2).
    fn measured(&self, measure: &Measure) -> Result<Option<Quantity>, String> {
        let txn = self.txn;
        let (player, source) = match self.ctx {
            CondCtx::Activation { player, source, .. }
            | CondCtx::Rule {
                controller: player,
                source,
            } => (*player, *source),
            CondCtx::Resolution { .. } | CondCtx::Static { .. }
                if matches!(measure, Measure::LifeAboveStarting {}) =>
            {
                (self.ctx.you(txn)?, None)
            }
            _ => return Err("measure has no reader at this site".into()),
        };
        let count = |n: usize| {
            i64::try_from(n)
                .map(Quantity::from)
                .map_err(|_| "condition count limit".to_string())
        };
        let matching = |o: &Object, filter: &Pred| {
            query::matches_battlefield_pred(&txn.object_facts(o), player, filter) == Tri::Yes
        };
        Ok(Some(match measure {
            // CR 201.2a: the most matching permanents with one name in
            // common. An object with no name (CR 708.2a) shares none.
            Measure::SharedName { filter } => {
                let mut names: BTreeMap<&str, usize> = BTreeMap::new();
                for o in txn.state.rules.objects.values() {
                    if matching(o, filter) {
                        for name in txn.object_names(o)? {
                            *names.entry(name).or_default() += 1;
                        }
                    }
                }
                count(names.into_values().max().unwrap_or(0))?
            }
            // CR 103.4: the life total against the configured starting one,
            // never below zero.
            Measure::LifeAboveStarting {} => {
                let mut above = txn.state.rules.players[player.0 as usize].life.clone();
                above.subtract(&txn.prepared.config.initial_life(player));
                above.max(Quantity::zero())
            }
            // CR 305.3: only the active player can play a land.
            Measure::LandsPlayed {} => {
                let rules = &txn.state.rules;
                match rules.active == Some(player) {
                    true => count(rules.turn.lands_played as usize)?,
                    false => Quantity::zero(),
                }
            }
            // CR 400.7: this incarnation's own battlefield entry.
            Measure::SourceEnteredThisTurn {} => {
                flag(txn.entered_this_turn(source.ok_or("measure reads no source")?)?)
            }
        }))
    }
}
