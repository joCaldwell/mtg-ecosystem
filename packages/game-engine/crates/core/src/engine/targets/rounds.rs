//! CR 601.2c, 603.3d, 800.4g: who chooses the targets. The printed groups are
//! chosen in rounds, each the longest run of groups with one picker, and each
//! round is one question.
use super::*;
use mtg_contracts::Picker;

/// Who makes the picks of a round.
pub(super) enum Asked {
    Player(PlayerId),
    /// The controller decides which of these does.
    OneOf(Vec<PlayerId>),
    Chance,
}

impl RulesTxn {
    /// Every group of the entry's targets is chosen.
    pub(in crate::engine) fn targets_announced(
        &self,
        entry: &StackInstance,
    ) -> Result<bool, String> {
        let groups = entry.targets.groups().len();
        Ok(groups != 0 && groups == self.program_for(entry)?.targets.len())
    }

    /// CR 733.1: taking the entry back would allow another random draw.
    pub(in crate::engine) fn chance_announced(
        &self,
        entry: &StackInstance,
    ) -> Result<bool, String> {
        let mut chosen = (self.program_for(entry)?.targets.iter()).zip(entry.targets.groups());
        Ok(chosen.any(|(spec, _)| spec.picker == Picker::Chance))
    }

    /// CR 602.2b, 733.1: an activation whose cost asks for mana can fail
    /// after its random target is drawn, so none is offered while another
    /// card would make it ask for some.
    pub(in crate::engine) fn chance_stays_free(
        &self,
        by: &Targeting<'_>,
        source: ObjectId,
        ability: &mtg_contracts::ActivatedAbility,
    ) -> Result<bool, String> {
        let random = (ability.programs())
            .flat_map(|program| &program.targets)
            .filter(|spec| spec.picker == Picker::Chance);
        for spec in random {
            for target in self.legal_targets(by, spec, None)? {
                let targets = Picks::quoted(&target)?.priced(self);
                let (lock, _) =
                    self.activation_cost_lock(source, by.controller, Some(ability), &targets)?;
                let mana = ability.cost().announced_mana(&[], None);
                if costs::locked_activation_total(mana, lock.as_ref())? != zero_mana_cost() {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
}

/// The groups chosen next, none once all are.
pub(super) fn next_round<'a>(program: &'a SpellProgram, picks: &Picks) -> &'a [TargetSpec] {
    let left = program.targets.get(picks.groups().len()..);
    let mut rounds = left.unwrap_or_default().chunk_by(same_picker);
    rounds.next().unwrap_or_default()
}

pub(super) fn same_picker(one: &TargetSpec, other: &TargetSpec) -> bool {
    one.picker == other.picker
}

/// CR 601.2c, 603.3d: whether someone can make the picks this round requires.
pub(super) fn can_be_picked(
    txn: &RulesTxn,
    program: &SpellProgram,
    by: &Targeting<'_>,
    round: &[TargetSpec],
) -> Result<bool, String> {
    match &round[0].picker {
        Picker::You | Picker::Chance => round_feasible(txn, program, by, round, None),
        _ => Ok(!able(txn, program, by, round)?.is_empty()),
    }
}

/// CR 800.4g: the players one of whom makes this round's picks, and who can.
/// A player who left is replaced by one of the controller's opponents.
fn able(
    txn: &RulesTxn,
    program: &SpellProgram,
    by: &Targeting<'_>,
    round: &[TargetSpec],
) -> Result<Vec<PlayerId>, String> {
    let mut players = vec![];
    if let Picker::Player { who } = &round[0].picker {
        let mtg_contracts::kir::Resolved::Present(named) =
            described::Binder::targeting(txn, by, None)?.named(txn, who)?
        else {
            return Ok(vec![]);
        };
        players.extend(named.into_iter().filter(|player| txn.is_live(*player)));
    }
    if players.is_empty() {
        players = txn.apnap_players();
        players.retain(|player| *player != by.controller);
    }
    let mut able = vec![];
    for player in players {
        if round_feasible(txn, program, by, round, Some(player))? {
            able.push(player);
        }
    }
    Ok(able)
}

pub(super) fn asked(
    txn: &RulesTxn,
    entry: &StackInstance,
    program: &SpellProgram,
    by: &Targeting<'_>,
    round: &[TargetSpec],
) -> Result<Asked, String> {
    match &round[0].picker {
        Picker::You => return Ok(Asked::Player(entry.controller)),
        Picker::Chance => return Ok(Asked::Chance),
        _ => {}
    }
    let able = able(txn, program, by, round)?;
    let named = (entry.declaration.named).filter(|player| able.contains(player));
    Ok(match (named, able.as_slice()) {
        (Some(player), _) | (None, &[player]) => Asked::Player(player),
        (None, []) => return Err("nobody can choose these targets".into()),
        (None, _) => Asked::OneOf(able),
    })
}

/// CR 601.2c: one legal target, each as likely as any other. A sole one needs
/// no draw.
pub(super) fn draw(txn: &mut RulesTxn, spec: u32) -> Result<Candidate<Rules>, String> {
    let entry = txn.top()?;
    let spec = (txn.program_for(entry)?.targets.get(spec as usize)).ok_or("missing group")?;
    let mut legal = txn.legal_targets(&Targeting::entry(txn, entry), spec, None)?;
    let controller = entry.controller;
    let count = u32::try_from(legal.len()).map_err(|_| "target choice limit")?;
    let at = if count < 2 {
        0
    } else {
        let mut sampling = None;
        loop {
            if let Some(face) = txn.advance_die_roll(controller, count, &mut sampling)? {
                break face as usize - 1;
            }
        }
    };
    if at >= legal.len() {
        return Err("no target to draw".into());
    }
    Ok(legal.swap_remove(at))
}
