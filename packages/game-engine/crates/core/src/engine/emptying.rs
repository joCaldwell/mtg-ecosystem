//! CR 106.4, 500.5, 514.2: what becomes of a player's unspent mana as a step
//! or phase ends and when an effect makes them lose it all.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::{ManaTest, kir::StaticRule};

/// What one player's unspent mana does now, whichever kinds they have.
pub(super) struct Unspent {
    /// The step that ends, unless an effect takes the mana.
    ending: Option<TurnStep>,
    /// The static rules about it, oldest first.
    rules: Vec<(ManaTest, Option<Color>)>,
}

enum Fate {
    Stays,
    Lost,
    Becomes(Color),
}

/// What a pool lost, and what the rest of it that would have been lost became.
#[derive(Default)]
pub(super) struct Emptied {
    pub lost: ManaUnits,
    pub became: ManaUnits,
}

impl Unspent {
    /// The mana `player` would lose as the current step ends or, with `all`,
    /// to an effect.
    pub(super) fn of(txn: &RulesTxn, player: PlayerId, all: bool) -> Result<Self, String> {
        let ending = (!all).then_some(txn.state.rules.turn.step);
        let summary = txn.static_summary();
        if txn.state.rules.players[usize::from(player.0)]
            .mana
            .is_empty()
            || !summary.unresolved && !summary.unspent_mana
        {
            let rules = vec![];
            return Ok(Self { ending, rules });
        }
        let mut rules: Vec<_> = txn
            .live_static_rules(txn.battlefield_statics(None)?, |rule| {
                matches!(rule, StaticRule::UnspentMana { .. })
            })?
            .into_iter()
            .filter_map(|(source, rule)| {
                let StaticRule::UnspentMana {
                    player: who,
                    mana,
                    becomes,
                } = rule
                else {
                    return None;
                };
                txn.static_player(who, txn.seats(source), player)
                    .then_some((
                        (source.keyword_timestamp, source.keyword_rank),
                        (*mana, *becomes),
                    ))
            })
            .collect();
        rules.sort_by_key(|(timestamp, _)| *timestamp);
        let rules = rules.into_iter().map(|(_, rule)| rule).collect();
        Ok(Self { ending, rules })
    }

    /// CR 500.5a, 514.2: mana that lasts longer stays. "You don't lose" is
    /// about the end of steps and phases alone, and leaves nothing for "if
    /// you would lose" to replace (CR 614.1a, 614.7).
    fn fate(&self, kind: &ManaKind) -> Fate {
        let speaks = |keeps: bool| {
            (self.rules.iter())
                .find(move |(test, becomes)| becomes.is_none() == keeps && test.admits(kind))
        };
        let lasts = self.ending.is_some_and(|ending| match kind.until {
            ManaUntil::Step => false,
            ManaUntil::Combat => ending != TurnStep::EndCombat && ending.phase() == Phase::Combat,
            ManaUntil::Turn => ending != TurnStep::Cleanup,
        });
        if lasts || self.ending.is_some() && speaks(true).is_some() {
            return Fate::Stays;
        }
        match speaks(false) {
            Some((_, Some(color))) if *color == kind.color => Fate::Stays,
            Some((_, Some(color))) => Fate::Becomes(*color),
            _ => Fate::Lost,
        }
    }

    pub(super) fn loses(&self, kind: &ManaKind) -> bool {
        matches!(self.fate(kind), Fate::Lost)
    }
}

/// CR 106.4: empties the pool. Mana that becomes another type keeps what its
/// source and its effect said of it.
pub(super) fn empty(txn: &mut RulesTxn, player: PlayerId, all: bool) -> Result<Emptied, String> {
    let unspent = Unspent::of(txn, player, all)?;
    let seat = usize::from(player.0);
    let mut emptied = Emptied::default();
    let mut left = ManaUnits::new();
    for unit in txn.state.rules.players[seat].mana.iter() {
        match unspent.fate(&unit.kind) {
            Fate::Stays => left.add(unit.kind.clone(), &unit.amount),
            Fate::Lost => emptied.lost.add(unit.kind.clone(), &unit.amount),
            Fate::Becomes(color) => {
                let kind = ManaKind {
                    color,
                    ..unit.kind.clone()
                };
                left.add(kind.clone(), &unit.amount);
                emptied.became.add(kind, &unit.amount);
            }
        }
    }
    if !emptied.lost.is_empty() || !emptied.became.is_empty() {
        txn.rules_mut().players[seat].mana = left;
    }
    Ok(emptied)
}

/// CR 106.4: each of these players loses all unspent mana.
pub(super) fn lose_all(
    txn: &mut RulesTxn,
    players: &[PlayerId],
    cause: BatchCause,
) -> Result<(), String> {
    let children: Vec<_> = (players.iter())
        .filter(|player| {
            let pool = &txn.state.rules.players[usize::from(player.0)].mana;
            txn.is_live(**player) && !pool.is_empty()
        })
        .map(|&player| EventGroup::Occurrence {
            proposed: ProposedEvent::ClearMana { player, all: true },
        })
        .collect();
    if !children.is_empty() {
        txn.commit_batch(cause, EventGroup::Ordered { children })?;
    }
    Ok(())
}
