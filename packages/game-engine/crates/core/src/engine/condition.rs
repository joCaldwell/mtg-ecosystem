//! The one evaluator of a checked [`Cond`] at every site that reads one.
//! CR 603.4 (intervening "if", checked when the trigger event occurs and
//! again as the ability resolves), 602.5 and 605.3a (an activation
//! condition, read as the activation begins), 604.1 and 611.3a (a static
//! ability's condition), 608.2h (current information, else last-known
//! information about an object that left its zone). Pinned rules:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
//!
//! The evaluator owns the condition's structure (`Not`, `All`, `AnyPlayer`,
//! `Compare`) and the leaves that aren't amounts. Each site reads its
//! operands through one reader:
//!
//! | Site | Operand reader |
//! | --- | --- |
//! | Static | `static_amount` / `static_count` (type-layer facts) |
//! | Resolution | `control_amount` / `control_objects` (the resolving frame) |
//! | Trigger, activation, mana `Instead` | the current-state reader below, over derived `object_facts` |
//!
//! An operand the site can't supply reads as absent. A leaf with an absent
//! operand is unsatisfied, and `Not` never turns it into true.
//!
//! Trigger and activation checks record what they read as
//! [`ConditionEvidence`]: each non-fixed operand, each boolean leaf as 0 or 1
//! and each player domain's members, in evaluation order. Restore replays the
//! condition over that evidence. Every recorded value must lie within a bound
//! that can only have grown since it was read, and the result must
//! reproduce `passed`. Cast and cost leaves at a trigger are re-derived from
//! the instance's [`EntryCast`], never trusted from the evidence.
use super::*;
use crate::query::{self, ObjectFacts, Tri};
use mtg_contracts::CardKind as Kind;
use mtg_contracts::kir::{
    Amount, Atom, Cmp, Cond, DistinctCharacteristic, Measure, PlayerExpr, Pred, Ref, SetExpr, Stat,
    ZoneExpr,
};

/// One value a condition read: an operand, a boolean leaf (0 or 1), or the
/// members of a player domain in seat order.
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
    /// The source as the event left it (CR 603.10), or as it last existed.
    pub last_known: &'a ObjectBefore,
    pub history: &'a [triggers::TurnCastHistory; 4],
    pub witness: &'a TriggerEventWitness,
    pub entry_cast: Option<EntryCast>,
    pub stage: TriggerStage,
}

/// The site a condition is read at, with the bindings that site supplies.
pub(super) enum CondCtx<'a> {
    Static {
        source: &'a Object,
    },
    Trigger(TriggerRead<'a>),
    Resolution {
        task: &'a kir::Task,
    },
    /// An activation (CR 602.5) or a mana replacement read with the
    /// activation's state (CR 605.3a, 614.15). `source` is `None` when the
    /// condition can't name the source.
    Activation {
        player: PlayerId,
        source: Option<ObjectId>,
    },
}

impl CondCtx<'_> {
    /// The player "you" denotes.
    fn you(&self, txn: &RulesTxn) -> Result<PlayerId, String> {
        Ok(match self {
            Self::Static { source } => source.controller,
            Self::Trigger(read) => read.controller,
            Self::Resolution { .. } => txn.entry(txn.kernel_root()?.stack_id)?.controller,
            Self::Activation { player, .. } => *player,
        })
    }
}

fn compare(left: &Quantity, cmp: Cmp, right: &Quantity) -> bool {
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
    pub(super) fn evaluate_condition(
        &self,
        ctx: &CondCtx<'_>,
        cond: &Cond,
    ) -> Result<bool, String> {
        Ok(self.walk(ctx, Mode::Live(None)).holds(cond)? == Some(true))
    }

    /// Read `cond` at `ctx` and record what it read.
    pub(super) fn condition_evidence(
        &self,
        ctx: &CondCtx<'_>,
        cond: &Cond,
    ) -> Result<ConditionEvidence, String> {
        let mut observed = Vec::new();
        let passed = self
            .walk(ctx, Mode::Live(Some(&mut observed)))
            .holds(cond)?
            == Some(true);
        Ok(ConditionEvidence { passed, observed })
    }

    /// Snapshot validation: `evidence` is what `cond` could have read at
    /// `ctx` within bounds that only grow, and it reproduces `passed`.
    pub(super) fn validate_condition_evidence(
        &self,
        ctx: &CondCtx<'_>,
        cond: &Cond,
        evidence: &ConditionEvidence,
    ) -> Result<(), String> {
        let mut walk = self.walk(ctx, Mode::Replay(evidence.observed.iter()));
        let passed = walk.holds(cond)? == Some(true);
        let Mode::Replay(rest) = &walk.mode else {
            unreachable!("replay mode")
        };
        if rest.len() != 0 || passed != evidence.passed {
            return Err("condition evidence does not reproduce its result".into());
        }
        Ok(())
    }

    fn walk<'t, 'c, 'r>(&'t self, ctx: &'c CondCtx<'c>, mode: Mode<'r>) -> Walk<'t, 'c, 'r> {
        Walk {
            txn: self,
            ctx,
            mode,
            vars: Vec::new(),
        }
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
                if matches!(
                    self.ctx,
                    CondCtx::Static { .. } | CondCtx::Resolution { .. }
                ) {
                    return Err("player domain has no reader at this site".into());
                }
                let members = self.members(players)?;
                let mut any = Some(false);
                for member in members {
                    self.vars.push((*var, member));
                    let held = self.holds(condition);
                    self.vars.pop();
                    match held? {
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
            Cond::TurnHistory { fact, cmp, value } => self
                .value(&Bound::History(*fact), |walk| walk.turn_history(*fact))?
                .map(|observed| compare(&observed, *cmp, value)),
            Cond::Measured {
                measure,
                cmp,
                value,
            } => self
                .value(&Bound::of_measure(measure), |walk| walk.measured(measure))?
                .map(|observed| compare(&observed, *cmp, value)),
            Cond::Exists { .. }
            | Cond::Satisfies { .. }
            | Cond::CastBy { .. }
            | Cond::CostPaid { .. }
            | Cond::ActivePlayer { .. } => self.leaf(cond)?,
        })
    }

    /// A boolean leaf, recorded as 0 or 1. A trigger's cast and cost leaves
    /// are re-derived from its instance, never read from the evidence.
    fn leaf(&mut self, cond: &Cond) -> Result<Option<bool>, String> {
        let derived = matches!(self.ctx, CondCtx::Trigger(_))
            && matches!(cond, Cond::CastBy { .. } | Cond::CostPaid { .. });
        if derived && let Mode::Replay(_) = self.mode {
            let live = self.read_leaf(cond)?;
            let recorded = self.replayed(&Bound::Flag)?;
            if recorded != live.map(flag) {
                return Err("cast-entry condition evidence differs from its instance".into());
            }
            return Ok(live);
        }
        Ok(self
            .value(&Bound::Flag, |walk| Ok(walk.read_leaf(cond)?.map(flag)))?
            .map(|value| value != Quantity::zero()))
    }

    /// One recorded operand: read and recorded live, or replayed within
    /// `bound`.
    fn value(
        &mut self,
        bound: &Bound,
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

    fn replayed(&mut self, bound: &Bound) -> Result<Option<Quantity>, String> {
        let Mode::Replay(observed) = &mut self.mode else {
            return Err("condition replay outside restore".into());
        };
        let invalid = || "condition evidence value outside its bound".to_string();
        match observed.next().ok_or_else(invalid)? {
            Observed::Absent => Ok(None),
            Observed::Value(value) => {
                let value = value.clone();
                if !self.within(bound, &value)? {
                    return Err(invalid());
                }
                Ok(Some(value))
            }
            Observed::Members(_) => Err(invalid()),
        }
    }

    fn amount(&mut self, amount: &Amount) -> Result<Option<Quantity>, String> {
        if let Amount::Fixed { value } = amount {
            return Ok(Some(value.clone()));
        }
        let bound = Bound::of_amount(amount);
        self.value(&bound, |walk| walk.read_amount(amount))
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
            PlayerExpr::EachOpponent => members.iter().all(|p| *p != you),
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
enum Bound {
    /// A boolean leaf.
    Flag,
    /// CR 500.2: a turn fact only grows during the turn the evidence is from.
    History(mtg_contracts::kir::TurnFact),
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

impl Bound {
    fn of_amount(amount: &Amount) -> Self {
        match amount {
            Amount::Count {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Hand { of } | ZoneExpr::Graveyard { of },
                        ..
                    },
            } => Self::OwnedCards(of.clone()),
            Amount::Count { .. } => Self::Count,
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
    fn within(&self, bound: &Bound, value: &Quantity) -> Result<bool, String> {
        let txn = self.txn;
        let at_most = |limit: Quantity| !value.is_negative() && *value <= limit;
        Ok(match bound {
            Bound::Flag => *value == Quantity::zero() || *value == Quantity::from(1),
            Bound::History(fact) => at_most(triggers::TurnCastHistory::measure(
                &txn.state.rules.cast_history,
                self.ctx.you(txn)?,
                *fact,
            )?),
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
                txn.state.rules.players[self.ctx.you(txn)?.0 as usize].upkeeps,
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
            PlayerExpr::EachOpponent => txn.opponents(you),
            PlayerExpr::EachPlayer => txn.live_players(),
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
            (CondCtx::Static { source }, Cond::Exists { set }) => {
                Some(txn.static_count(source, set)? > 0)
            }
            (CondCtx::Resolution { task }, Cond::Exists { set }) => {
                Some(!txn.control_objects(*task, set)?.is_empty())
            }
            (_, Cond::Exists { set }) => Some(self.current_count(set)? > 0),
            (CondCtx::Static { source }, Cond::ActivePlayer { player }) => Some(
                txn.state
                    .rules
                    .active
                    .is_some_and(|active| txn.static_player(player, source.controller, active)),
            ),
            (_, Cond::ActivePlayer { player }) => {
                let player = self.one_player(player)?;
                Some(txn.state.rules.active == Some(player))
            }
            (
                CondCtx::Trigger(read),
                Cond::CastBy {
                    object: Ref::Source,
                    caster,
                },
            ) => {
                let caster = self.one_player(caster)?;
                Some(read.entry_cast.is_some_and(|cast| cast.caster == caster))
            }
            // CR 702.74a: the entry's spell paid its alternative cost.
            (CondCtx::Trigger(read), Cond::CostPaid { identity })
                if identity == mtg_contracts::EVOKE_COST =>
            {
                Some(
                    read.entry_cast
                        .is_some_and(|cast| cast.alternative_cost_paid),
                )
            }
            (CondCtx::Resolution { .. }, Cond::CostPaid { identity }) => Some(
                txn.entry(txn.kernel_root()?.stack_id)?
                    .selected_additional_costs
                    .as_ref()
                    .is_some_and(|paid| paid.contains(identity)),
            ),
            // CR 506.4, 110.5: the source's own facts. At a trigger's match
            // its current facts; as it resolves, current facts or the facts
            // it last had on the battlefield (CR 608.2h).
            (
                CondCtx::Trigger(read),
                Cond::Satisfies {
                    object: Ref::Source,
                    filter,
                },
            ) => match txn.current(read.source) {
                Ok(o) if o.zone == Zone::Battlefield => Some(
                    query::matches_pred(&txn.object_facts(o), read.controller, filter) == Tri::Yes,
                ),
                _ if read.stage == TriggerStage::Resolution
                    && read.last_known.object == read.source
                    && read.last_known.zone == Zone::Battlefield =>
                {
                    let facts = triggers::Frozen {
                        facts: read.last_known,
                        token: txn.state.rules.tokens.contains_key(&read.source.card),
                        live: false,
                    };
                    Some(query::matches_pred(&facts, read.controller, filter) == Tri::Yes)
                }
                _ => None,
            },
            // CR 506.4, 208.1: the source's own current facts.
            (
                CondCtx::Activation {
                    player,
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
            // CR 400.7, 608.2h, 712.8a: a card in a graveyard has its
            // physical front face. Read the bound incarnation even after
            // the move rather than the successor on the battlefield/exile.
            (
                CondCtx::Resolution { .. },
                Cond::Satisfies {
                    object: Ref::Target { slot },
                    filter,
                },
            ) if filter.0.as_slice()
                == [Atom::Type {
                    kind: Kind::Creature,
                }] =>
            {
                let frame = txn.kernel_root()?;
                let entry = txn.entry(frame.stack_id)?;
                Some(
                    frame.legal_targets.get(*slot as usize) == Some(&true)
                        && txn
                            .bound_object_target(entry, *slot as usize)
                            .is_some_and(|id| {
                                txn.copiable_definition(id)
                                    .is_ok_and(|d| d.characteristics.has_type(Kind::Creature))
                            }),
                )
            }
            _ => return Err("condition leaf has no reader at this site".into()),
        })
    }

    fn read_amount(&self, amount: &Amount) -> Result<Option<Quantity>, String> {
        match self.ctx {
            CondCtx::Static { source } => self.txn.static_amount(source, amount),
            CondCtx::Resolution { task } => self.txn.control_amount(*task, amount).map(Some),
            CondCtx::Trigger(_) | CondCtx::Activation { .. } => self.current_amount(amount),
        }
    }

    fn turn_history(&self, fact: mtg_contracts::kir::TurnFact) -> Result<Option<Quantity>, String> {
        let txn = self.txn;
        let history = match self.ctx {
            CondCtx::Trigger(read) => read.history,
            // CR 500: the resolving controller's graveyard history.
            CondCtx::Resolution { .. }
                if matches!(
                    fact,
                    mtg_contracts::kir::TurnFact::SpellsCastFromGraveyard
                        | mtg_contracts::kir::TurnFact::AbilitiesActivatedFromGraveyard
                ) =>
            {
                &txn.state.rules.cast_history
            }
            CondCtx::Activation { .. } => &txn.state.rules.cast_history,
            _ => return Err("turn history has no reader at this site".into()),
        };
        triggers::TurnCastHistory::measure(history, self.ctx.you(txn)?, fact).map(Some)
    }
}

// The current-state reader: trigger, activation and mana `Instead`
// conditions read derived `object_facts` (CR 613) as the condition is
// checked.
impl Walk<'_, '_, '_> {
    fn source(&self) -> Option<ObjectId> {
        match self.ctx {
            CondCtx::Trigger(read) => Some(read.source),
            CondCtx::Activation { source, .. } => *source,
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
        let mut controller = None;
        let mut rest = Vec::with_capacity(filter.0.len());
        for atom in &filter.0 {
            match atom {
                Atom::ControlledBy { player } if !player.is_you() => {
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
        let identity = |r: &Ref| (*r == Ref::Source).then_some(source).flatten();
        Ok(txn
            .state
            .rules
            .objects
            .values()
            .filter(|o| o.present_on_battlefield())
            .filter(|o| controller.is_none_or(|c| o.controller == c))
            .filter(|o| triggers::holds(&rest, Some(&txn.object_facts(o)), you, o.id, &identity))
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
                    && !facts.is_token()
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
            Amount::Fixed { value } => value.clone(),
            Amount::Count { set } => quantity(self.current_count(set)?)?,
            // CR 119.1: a player's life total.
            Amount::LifeOf { player } => txn.state.rules.players
                [self.one_player(player)?.0 as usize]
                .life
                .clone(),
            // CR 208.1: total power of the matching permanents.
            Amount::Total {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
                stat: Stat::Power,
            } => {
                let mut total = Quantity::zero();
                for object in self.board(filter)? {
                    total.add(
                        &txn.characteristics(object)?
                            .power
                            .ok_or("missing battlefield creature power")?,
                    );
                }
                total
            }
            // CR 202.3: the greatest mana value among the matching
            // permanents; zero when none match.
            Amount::Greatest {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
                stat,
            } => txn.greatest_stat(self.board(filter)?, *stat)?,
            // CR 205.2a, 404: every card type among a player's graveyard cards.
            Amount::Distinct {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Graveyard { of },
                        filter,
                    },
                characteristic: DistinctCharacteristic::CardType,
            } => {
                let mut types = [false; Kind::CARD_TYPES.len()];
                for o in self.graveyard(of, filter)? {
                    let facts = txn.object_facts(o);
                    let c = facts.derived().ok_or("graveyard card characteristics")?;
                    for kind in std::iter::once(c.kind).chain(c.additional_types.iter().copied()) {
                        types[kind.card_type_index()] = true;
                    }
                }
                quantity(types.iter().filter(|t| **t).count())?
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
                let upkeeps = txn.state.rules.players[player.0 as usize].upkeeps;
                let Some(since) = since.filter(|_| holder == player) else {
                    return Ok(None);
                };
                let Some(held) = upkeeps.checked_sub(since) else {
                    return Ok(None);
                };
                Quantity::from_u64(held)
            }
            _ => return Err("condition amount has no current-state reader".into()),
        }))
    }

    /// The activation measures (CR 602.5).
    fn measured(&self, measure: &Measure) -> Result<Option<Quantity>, String> {
        let txn = self.txn;
        let CondCtx::Activation { player, source } = self.ctx else {
            return Err("measure has no reader at this site".into());
        };
        let player = *player;
        let count = |n: usize| {
            i64::try_from(n)
                .map(Quantity::from)
                .map_err(|_| "condition count limit".to_string())
        };
        let matching = |o: &Object, filter: &Pred| {
            query::matches_battlefield_pred(&txn.object_facts(o), player, filter) == Tri::Yes
        };
        Ok(Some(match measure {
            // CR 102.2-102.3: the most matching permanents one opponent controls.
            Measure::OpponentControls { filter } => count(
                txn.opponents(player)
                    .into_iter()
                    .map(|p| {
                        txn.state
                            .rules
                            .objects
                            .values()
                            .filter(|o| {
                                txn.object_facts(o).controller() == p && matching(o, filter)
                            })
                            .count()
                    })
                    .max()
                    .unwrap_or(0),
            )?,
            // CR 201.2, 707.2: copiable names of the matching permanents.
            // CR 201.2a: objects with no name (face-down, CR 708.2a) share
            // no name with anything.
            Measure::SharedName { filter } => {
                let mut names: BTreeMap<String, usize> = BTreeMap::new();
                for o in txn.state.rules.objects.values() {
                    if matching(o, filter) {
                        let name = &txn.copiable_definition(o.id)?.name;
                        if !name.is_empty() {
                            *names.entry(name.clone()).or_default() += 1;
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
            // CR 208.1, 107.1b: negative powers count as themselves; the
            // measure is zero when the total is negative.
            Measure::TotalPower { filter } => {
                let mut total = Quantity::zero();
                for o in txn.state.rules.objects.values() {
                    let facts = txn.object_facts(o);
                    if query::matches_battlefield_pred(&facts, player, filter) == Tri::Yes {
                        let power = facts.derived().and_then(|c| c.power.clone());
                        total.add(&power.unwrap_or_else(Quantity::zero));
                    }
                }
                total.max(Quantity::zero())
            }
            // CR 400.7: this incarnation's own battlefield entry.
            Measure::SourceEnteredThisTurn {} => {
                let current = txn.current(source.ok_or("measure reads no source")?)?;
                flag(
                    current.present_on_battlefield()
                        && current.battlefield_entry_turn == Some(txn.state.rules.turn.number),
                )
            }
        }))
    }
}
