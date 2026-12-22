//! What comes after the current step: the saved order of turns, and the one
//! function that moves on in it (CR 500.1, 500.7, 800.4j-m).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::TurnPart;

/// The turn a player is in.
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
        }
    }
    /// Step beginnings in strict game order: turn, phase of the turn, step.
    pub fn position(&self) -> (u64, usize, TurnStep) {
        (self.number, self.schedule.current(), self.step)
    }
}

/// The turn one effect added, which "that turn" names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ExtraTurnId(pub u64);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtraTurn {
    pub id: ExtraTurnId,
    pub player: PlayerId,
}

/// Which turns follow the current one.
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
}

impl TurnOrder {
    pub fn from_seat(pass_from: PlayerId) -> Self {
        Self {
            waiting: vec![],
            pass_from,
            next_id: 0,
        }
    }
    /// Whether the turns after `owner`'s go around the table from `owner`.
    pub(in crate::engine) fn is_plain(&self, owner: PlayerId) -> bool {
        self.waiting.is_empty() && self.pass_from == owner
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
    /// The next turn's player, and its id if it is an extra turn. The normal
    /// order goes seat by seat, players who left included.
    fn take(&mut self) -> (PlayerId, Option<ExtraTurnId>) {
        if self.waiting.is_empty() {
            self.pass_from = PlayerId((self.pass_from.0 + 1) % 4);
            (self.pass_from, None)
        } else {
            let turn = self.waiting.remove(0);
            (turn.player, Some(turn.id))
        }
    }
    pub(in crate::engine) fn validate(&self, turn: &TurnState) -> Result<(), String> {
        let ids: BTreeSet<_> = self.waiting.iter().map(|turn| turn.id).collect();
        if self.pass_from.0 >= 4
            || self.waiting.iter().any(|turn| turn.player.0 >= 4)
            || ids.len() != self.waiting.len()
            || turn.extra.is_some_and(|id| ids.contains(&id))
            || ids.iter().chain(&turn.extra).any(|id| id.0 >= self.next_id)
        {
            return Err("turn order invariant".into());
        }
        Ok(())
    }
}

/// CR 614.10: a part of the game a player went past.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkippedPart {
    pub player: PlayerId,
    pub what: TurnPart,
}

/// The game moved on by one step.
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

/// The one place that moves the game on. It reads only saved state, so a
/// replay finds the same step.
pub(super) fn advance(txn: &RulesTxn) -> Result<TurnAdvance, String> {
    let rules = &txn.state.rules;
    let mut next = (*rules.turn).clone();
    let mut goes_on = proceed(txn, &mut next)?;
    let mut skipped = vec![];
    // CR 614.10, 500.11: a skipped draw step is proceeded past as though it
    // didn't exist, so nothing of it begins.
    if goes_on
        && next.step == TurnStep::Draw
        && let Some(player) = rules.active
        && txn.static_skip(player, TurnPart::Draw)?
    {
        skipped.push(SkippedPart {
            player,
            what: TurnPart::Draw,
        });
        goes_on = proceed(txn, &mut next)?;
    }
    let mut order = rules.turn_order.clone();
    if goes_on {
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
        let (player, extra) = order.take();
        // CR 614.10a, 800.4k: a skipped turn never would have begun, so
        // nothing that lasts until it ends.
        if extra.is_some() && txn.static_skip(player, TurnPart::ExtraTurn)? {
            skipped.push(SkippedPart {
                player,
                what: TurnPart::ExtraTurn,
            });
            continue;
        }
        // A round is one pass of the normal order, so it goes up as the pass
        // reaches the first player's seat, whoever takes a turn there.
        round += u64::from(extra.is_none() && player == txn.prepared.first_player());
        began.retain(|before| *before != player);
        began.push(player);
        if txn.is_live(player) {
            break (player, extra);
        }
    };
    Ok(TurnAdvance {
        next: TurnState {
            extra,
            ..TurnState::new(number, round, TurnStep::Untap)
        },
        owner,
        order,
        began,
        skipped,
    })
}

/// The turn as every player sees it. Turns that would be skipped as the game
/// stands are not among those to come.
pub(in crate::engine) fn visible_turn(txn: &RulesTxn) -> Result<VisibleTurn, String> {
    let rules = &txn.state.rules;
    let TurnState {
        number,
        round,
        step,
        lands_played,
        schedule,
        extra,
    } = &*rules.turn;
    let order = &rules.turn_order;
    let mut waiting = vec![];
    for turn in &order.waiting {
        if !txn.static_skip(turn.player, TurnPart::ExtraTurn)? {
            waiting.push((turn.player, true));
        }
    }
    let coming = if waiting.is_empty() && order.pass_from == rules.turn_owner {
        vec![]
    } else {
        let pass = (1..=4).map(|n| (PlayerId((order.pass_from.0 + n) % 4), false));
        waiting
            .into_iter()
            .chain(pass)
            .filter(|(player, _)| txn.is_live(*player))
            .map(|(player, extra)| ComingTurn { player, extra })
            .collect()
    };
    Ok(VisibleTurn {
        number: *number,
        round: *round,
        step: *step,
        lands_played: *lands_played,
        schedule: schedule.clone(),
        extra: extra.is_some(),
        coming,
    })
}
