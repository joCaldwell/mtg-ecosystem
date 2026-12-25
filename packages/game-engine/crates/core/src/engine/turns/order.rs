//! What comes after the current step: the saved order of turns, and the one
//! function that moves on in it (CR 500.1, 500.7, 800.4j-m).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{SkipDuring, SkipTimes, TurnPart};

/// The turn a player is in.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnState {
    /// Counts the turns that began, extra ones included.
    pub number: u64,
    /// `VisibleTurn::round`. No rule may read it.
    pub round: u64,
    pub step: TurnStep,
    pub lands_played: u32,
    pub schedule: PhaseSchedule,
    /// CR 500.7: the extra turn this is; `None` for a normal turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra: Option<ExtraTurnId>,
    /// CR 725.1: an effect ended this turn, and its cleanup step comes next.
    /// Until then nobody gets priority and no trigger is put on the stack.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ending: bool,
    /// CR 614.10: the parts this turn has gone without so far, each once. One
    /// that begins later in the turn leaves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<TurnPart>,
}

impl TurnState {
    /// A normal turn at `step` that has had only its printed phases.
    pub fn new(number: u64, round: u64, step: TurnStep) -> Self {
        Self {
            number,
            round,
            step,
            lands_played: 0,
            schedule: PhaseSchedule::printed_at(step),
            extra: None,
            ending: false,
            skipped: vec![],
        }
    }
    /// Whether the turn got to this step or combat phase, skipped or not.
    fn reached(&self, part: TurnPart) -> bool {
        let step = match part {
            TurnPart::Combat => return self.schedule.combats() > 0,
            TurnPart::Untap => TurnStep::Untap,
            TurnPart::Upkeep => TurnStep::Upkeep,
            TurnPart::Draw => TurnStep::Draw,
            TurnPart::Turn | TurnPart::ExtraTurn => return false,
        };
        self.step >= step || self.beginnings() > 1
    }
    fn beginnings(&self) -> usize {
        let begun = self.schedule.begun.iter();
        begun.filter(|e| e.phase == Phase::Beginning).count()
    }
    /// A step is saved as skipped once it is past, a combat phase while none
    /// began.
    pub(in crate::engine) fn validate_skipped(&self) -> Result<(), String> {
        let valid = self.skipped.iter().enumerate().all(|(at, what)| {
            PARTS.contains(what)
                && !self.skipped[..at].contains(what)
                && part(self.step) != Some(*what)
                && self.reached(*what) == (*what != TurnPart::Combat)
        });
        valid.then_some(()).ok_or("skipped part invariant".into())
    }
}

/// The turn one effect added, which "that turn" names.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ExtraTurnId(pub u64);

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtraTurn {
    pub id: ExtraTurnId,
    pub player: PlayerId,
}

/// A [`Skip`] without its player.
pub type NewSkip = (TurnPart, SkipTimes, SkipDuring);

/// The next turn of the order.
struct Taken {
    player: PlayerId,
    extra: Option<ExtraTurnId>,
    /// The turn itself, when it is skipped.
    skipped: Option<SkippedPart>,
}

/// Which turns follow the current one.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnOrder {
    /// CR 500.7: the extra turns still to come, the next one first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waiting: Vec<ExtraTurn>,
    /// The seat the normal order has reached. It goes on from here after an
    /// extra turn, whoever takes that.
    pub pass_from: PlayerId,
    #[serde(default, skip_serializing_if = "triggers::is_zero")]
    pub next_id: u64,
    /// No two rows differ only in how often they apply.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skips: Vec<Skip>,
}

impl TurnOrder {
    pub fn from_seat(pass_from: PlayerId) -> Self {
        Self {
            waiting: vec![],
            pass_from,
            next_id: 0,
            skips: vec![],
        }
    }
    /// Whether the turns after `owner`'s go around the table from `owner`, and
    /// no effect skips a part of them.
    pub(in crate::engine) fn is_plain(&self, owner: PlayerId) -> bool {
        self.waiting.is_empty() && self.skips.is_empty() && self.pass_from == owner
    }
    /// CR 500.7: a turn directly after the current one, before any added
    /// earlier.
    pub(super) fn add(&mut self, player: PlayerId) -> Result<(), String> {
        let id = ExtraTurnId(self.next_id);
        self.next_id = id.0.checked_add(1).ok_or("extra turn resource limit")?;
        self.waiting.insert(0, ExtraTurn { id, player });
        Ok(())
    }
    pub(in crate::engine) fn last_added(&self) -> Option<ExtraTurnId> {
        self.next_id.checked_sub(1).map(ExtraTurnId)
    }
    /// CR 614.10a: skips of the same thing add up.
    pub(in crate::engine) fn skip(
        &mut self,
        player: PlayerId,
        (what, times, during): NewSkip,
    ) -> Result<(), String> {
        let same = self.skips.iter_mut().find(|skip| {
            (skip.player, skip.what, skip.during) == (player, what, during)
                && std::mem::discriminant(&skip.times) == std::mem::discriminant(&times)
        });
        match (same.map(|skip| &mut skip.times), times) {
            (Some(SkipTimes::Next { count }), SkipTimes::Next { count: more }) => {
                *count = count.checked_add(more).ok_or("skip resource limit")?;
            }
            (Some(_), _) => {}
            (None, _) => self.skips.push(Skip {
                player,
                what,
                times,
                during,
            }),
        }
        Ok(())
    }
    /// Whether an effect skips this for `player` as it would begin, which uses
    /// up one that counts. CR 616.1 lets the player choose among several; the
    /// engine takes one that counts first, and of those the one that could
    /// have waited longest.
    fn use_skip(&mut self, player: PlayerId, what: TurnPart) -> bool {
        let fits = |skip: &&mut Skip| {
            skip.player == player && skip.what == what && skip.during != SkipDuring::NextTurn
        };
        let first = self
            .skips
            .iter_mut()
            .filter(fits)
            .min_by_key(|skip| (skip.times == SkipTimes::All, skip.during != SkipDuring::Any));
        let Some(skip) = first else { return false };
        if let SkipTimes::Next { count } = &mut skip.times {
            *count -= 1;
            self.skips
                .retain(|skip| skip.times != SkipTimes::Next { count: 0 });
        }
        true
    }
    /// This step or phase, if an effect or a static ability skips it.
    fn skips_part(
        &mut self,
        txn: &RulesTxn,
        player: PlayerId,
        what: TurnPart,
    ) -> Result<Option<SkippedPart>, String> {
        let part = |source| SkippedPart {
            player,
            what,
            source,
        };
        Ok(if self.use_skip(player, what) {
            Some(part(None))
        } else {
            let source = txn.static_skip(player, what)?;
            source.map(|id| part(Some(id)))
        })
    }
    /// The next turn. The normal order goes seat by seat, players who left
    /// included.
    fn take(&mut self, txn: &RulesTxn) -> Result<Taken, String> {
        let (player, extra) = if self.waiting.is_empty() {
            self.pass_from = txn.seating().next(self.pass_from);
            (self.pass_from, None)
        } else {
            let turn = self.waiting.remove(0);
            (turn.player, Some(turn.id))
        };
        let part = |source| SkippedPart {
            player,
            what: match extra {
                Some(_) => TurnPart::ExtraTurn,
                None => TurnPart::Turn,
            },
            source,
        };
        let skipped = if self.use_skip(player, TurnPart::Turn) {
            Some(part(None))
        } else if extra.is_some() {
            let source = txn.static_skip(player, TurnPart::ExtraTurn)?;
            source.map(|id| part(Some(id)))
        } else {
            None
        };
        Ok(Taken {
            player,
            extra,
            skipped,
        })
    }
    /// What was to be skipped in the turn before is over, and `owner`'s next
    /// turn is this one. A departed player whose turn would have begun
    /// (not `waits`) has no more to skip.
    fn turn_begins(&mut self, owner: PlayerId, waits: impl Fn(PlayerId) -> bool) {
        self.skips.retain(|skip| {
            skip.during != SkipDuring::ThisTurn && (skip.player == owner || waits(skip.player))
        });
        for skip in &mut self.skips {
            if skip.player == owner && skip.during == SkipDuring::NextTurn {
                skip.during = SkipDuring::ThisTurn;
            }
        }
    }
    pub(in crate::engine) fn validate(
        &self,
        seating: Seating,
        turn: &TurnState,
        owner: PlayerId,
    ) -> Result<(), String> {
        let ids: BTreeSet<_> = self.waiting.iter().map(|turn| turn.id).collect();
        if !seating.has(self.pass_from)
            || turn.extra.is_none() && self.pass_from != owner
            || self.waiting.iter().any(|turn| !seating.has(turn.player))
            || ids.len() != self.waiting.len()
            || turn.extra.is_some_and(|id| ids.contains(&id))
            || ids.iter().chain(&turn.extra).any(|id| id.0 >= self.next_id)
        {
            return Err("turn order invariant".into());
        }
        let kind = |skip: &Skip| (skip.times == SkipTimes::All, skip.during);
        for (at, skip) in self.skips.iter().enumerate() {
            let same = |other: &Skip| {
                (other.player, other.what, kind(other)) == (skip.player, skip.what, kind(skip))
            };
            if !seating.has(skip.player)
                || !skip.what.skipped_by_effect(skip.times, skip.during)
                || self.skips[..at].iter().any(same)
            {
                return Err("skip invariant".into());
            }
        }
        Ok(())
    }
}

/// CR 614.10: a part of the game a player went past.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkippedPart {
    pub player: PlayerId,
    pub what: TurnPart,
    /// The permanent whose static ability skipped it; `None` for an effect
    /// that had resolved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ObjectId>,
}

/// The game moved on by one step.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnAdvance {
    pub next: TurnState,
    pub owner: PlayerId,
    pub order: TurnOrder,
    /// Empty unless a new turn begins. Then its owner, last, after each
    /// departed player whose turn would have begun before it (CR 800.4k).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub began: Vec<PlayerId>,
    /// What was skipped on the way, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<SkippedPart>,
}

/// Move `next` on to the step that follows its own in this turn. False if the
/// turn has none left.
fn proceed(txn: &RulesTxn, next: &mut TurnState) -> Result<bool, String> {
    let rules = &txn.state.rules;
    let current = next.step;
    // CR 725.1d: straight to the cleanup step, a new one from within it.
    if std::mem::take(&mut next.ending) {
        next.schedule.begun.append(&mut next.schedule.to_come);
        next.step = TurnStep::Cleanup;
        return Ok(true);
    }
    // CR 508.8: no declared attacker and no creature put onto the
    // battlefield attacking skips blockers and damage.
    next.step = if current == TurnStep::DeclareAttackers
        && !rules.combat_declared
        && !rules.combat_entrants
    {
        TurnStep::EndCombat
    } else if current == TurnStep::DeclareBlockers && !txn.first_strikers()?.is_empty() {
        TurnStep::FirstStrikeDamage
    } else if current == TurnStep::Cleanup && rules.cleanup_repeat {
        TurnStep::Cleanup
    } else if current.next_step().phase() == current.phase() {
        current.next_step()
    } else if next.schedule.to_come.is_empty() {
        return Ok(false);
    } else {
        let entry = next.schedule.to_come.remove(0);
        next.schedule.begun.push(entry);
        entry.phase.first_step()
    };
    Ok(true)
}

/// What a turn can go without, in order.
const PARTS: [TurnPart; 4] = [
    TurnPart::Untap,
    TurnPart::Upkeep,
    TurnPart::Draw,
    TurnPart::Combat,
];

/// What a player skips by not beginning this step.
fn part(step: TurnStep) -> Option<TurnPart> {
    match step {
        TurnStep::Untap => Some(TurnPart::Untap),
        TurnStep::Upkeep => Some(TurnPart::Upkeep),
        TurnStep::Draw => Some(TurnPart::Draw),
        TurnStep::BeginningCombat => Some(TurnPart::Combat),
        _ => None,
    }
}

/// CR 614.10, 500.11: go past every step and combat phase that `player`
/// skips, as though it didn't exist, so nothing of it begins. False if the
/// turn has nothing left.
fn go_past(
    txn: &RulesTxn,
    player: PlayerId,
    next: &mut TurnState,
    order: &mut TurnOrder,
    skipped: &mut Vec<SkippedPart>,
) -> Result<bool, String> {
    while let Some(what) = part(next.step)
        && let Some(part) = order.skips_part(txn, player, what)?
    {
        skipped.push(part);
        if what == TurnPart::Combat {
            next.schedule.begun.pop();
            next.step = TurnStep::EndCombat;
        }
        let first = match what {
            TurnPart::Combat => next.schedule.combats() == 0,
            _ => next.beginnings() == 1,
        };
        if first && !next.skipped.contains(&what) {
            next.skipped.push(what);
        }
        if !proceed(txn, next)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The one place that moves the game on. It reads only saved state, so a
/// replay finds the same step.
pub(super) fn advance(txn: &RulesTxn) -> Result<TurnAdvance, String> {
    let rules = &txn.state.rules;
    let mut next = (*rules.turn).clone();
    let mut order = rules.turn_order.clone();
    let mut skipped = vec![];
    let mut goes_on = proceed(txn, &mut next)?;
    if goes_on && let Some(player) = rules.active {
        goes_on = go_past(txn, player, &mut next, &mut order, &mut skipped)?;
    }
    if goes_on {
        next.skipped.retain(|what| part(next.step) != Some(*what));
        return Ok(TurnAdvance {
            next,
            owner: rules.turn_owner,
            order,
            began: vec![],
            skipped,
        });
    }
    if txn.next_live(rules.turn_owner).is_none() {
        return Err("no next turn owner".into());
    }
    let number = next
        .number
        .checked_add(1)
        .ok_or("turn number resource limit")?;
    let mut round = next.round;
    let mut began = vec![];
    let (owner, extra) = loop {
        let turn = order.take(txn)?;
        // A round is one pass of the normal order, so it goes up as the pass
        // reaches the first player's seat, whoever takes a turn there.
        round += u64::from(turn.extra.is_none() && turn.player == txn.prepared.first_player());
        // CR 614.10a, 800.4k: a skipped turn never would have begun, so
        // nothing that lasts until it ends.
        if let Some(part) = turn.skipped {
            if txn.is_live(turn.player) {
                skipped.push(part);
            }
            continue;
        }
        began.retain(|before| *before != turn.player);
        began.push(turn.player);
        if txn.is_live(turn.player) {
            break (turn.player, turn.extra);
        }
    };
    order.turn_begins(owner, |player| !began.contains(&player));
    let mut next = TurnState {
        extra,
        ..TurnState::new(number, round, TurnStep::Untap)
    };
    go_past(txn, owner, &mut next, &mut order, &mut skipped)?;
    Ok(TurnAdvance {
        next,
        owner,
        order,
        began,
        skipped,
    })
}

/// The turn as every player sees it. Turns and combat phases that would be
/// skipped as the game stands are not among those to come.
pub(in crate::engine) fn visible_turn(txn: &RulesTxn) -> Result<VisibleTurn, String> {
    let rules = &txn.state.rules;
    let turn = &*rules.turn;
    let TurnState {
        number,
        round,
        step,
        lands_played,
        schedule,
        extra,
        ending,
        skipped,
    } = turn;
    let mut order = rules.turn_order.clone();
    let mut schedule = schedule.clone();
    let (mut missed, mut comes) = (vec![], vec![]);
    // Whether this part, the next to come, is skipped as the game stands.
    let mut skips = |what: TurnPart| -> Result<bool, String> {
        let skips = match rules.active {
            Some(player) => order.skips_part(txn, player, what)?.is_some(),
            None => false,
        };
        (if skips { &mut missed } else { &mut comes }).push(what);
        Ok(skips)
    };
    let steps = &PARTS[..3];
    let later = match step {
        TurnStep::Untap if !ending => &steps[1..],
        TurnStep::Upkeep if !ending => &steps[2..],
        _ => &[],
    };
    for what in later {
        skips(*what)?;
    }
    let mut to_come = vec![];
    for entry in schedule.to_come {
        match entry.phase {
            Phase::Beginning => {
                for what in steps {
                    skips(*what)?;
                }
            }
            Phase::Combat if skips(TurnPart::Combat)? => continue,
            _ => {}
        }
        to_come.push(entry);
    }
    schedule.to_come = to_come;
    let gone =
        |what: &TurnPart| skipped.contains(what) || missed.contains(what) && !turn.reached(*what);
    let without = PARTS
        .into_iter()
        .filter(|what| gone(what) && !comes.contains(what));
    let waits = |skip: &&Skip| skip.during != SkipDuring::ThisTurn && txn.is_live(skip.player);
    let skips = rules.turn_order.skips.iter().filter(waits).cloned();
    let mut coming = vec![];
    if !order.is_plain(rules.turn_owner) {
        let mut seats = 0;
        while seats < txn.seating().len() {
            let turn = order.take(txn)?;
            seats += usize::from(turn.extra.is_none());
            if turn.skipped.is_none() && txn.is_live(turn.player) {
                coming.push(ComingTurn {
                    player: turn.player,
                    extra: turn.extra.is_some(),
                });
            }
        }
        let pass = (txn.seating().after(rules.turn_owner)).chain([rules.turn_owner]);
        let plain = pass.filter(|player| txn.is_live(*player));
        if coming.iter().all(|turn| !turn.extra) && plain.eq(coming.iter().map(|turn| turn.player))
        {
            coming.clear();
        }
    }
    Ok(VisibleTurn {
        number: *number,
        round: *round,
        step: *step,
        lands_played: *lands_played,
        schedule,
        extra: extra.is_some(),
        day_night: txn.state.rules.day_night,
        coming,
        skips: skips.collect(),
        without: without.collect(),
    })
}
