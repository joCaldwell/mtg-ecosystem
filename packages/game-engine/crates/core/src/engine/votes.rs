//! CR 701.38a: the public record of votes. A vote's entry is created as it
//! begins, with a game-unique id, its turn, its source as each seat was
//! permitted to know it then and the words voted between; each ballot is
//! appended as it is cast, so the record is the vote's only tally. Every
//! seat sees the same entries; only the source follows the viewer's
//! permission. As a turn begins, entries older than the previous turn are
//! dropped, as the random outcome record's are.
//!
//! Pinned Comprehensive Rules 2026-09-25:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_view::{Ballot, Vote};
use random_outcomes::CapturedSource;

/// One vote (CR 701.38a).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoteRecord {
    id: u64,
    turn: u64,
    source: CapturedSource,
    options: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ballots: Vec<Ballot>,
}

impl RulesTxn {
    /// Opens the resolving instruction's vote between `options`; returns
    /// its id.
    #[inline]
    pub(in crate::engine) fn begin_vote(&mut self, options: Vec<String>) -> Result<u64, String> {
        begin_vote(self, options)
    }

    /// Records `voter`'s vote for `options[choice]` in vote `id`.
    #[inline]
    pub(in crate::engine) fn cast_ballot(
        &mut self,
        id: u64,
        voter: PlayerId,
        choice: u32,
    ) -> Result<(), String> {
        cast_ballot(self, id, voter, choice)
    }

    /// The ballots cast in vote `id`, in voting order.
    #[inline]
    pub(in crate::engine) fn ballots(&self, id: u64) -> Result<&[Ballot], String> {
        ballots(self, id)
    }

    /// As turn `number` begins, keeps only this turn's and the previous
    /// turn's votes.
    #[inline]
    pub(in crate::engine) fn retire_votes(&mut self, number: u64) {
        retire_votes(self, number)
    }

    #[inline]
    pub(in crate::engine) fn votes(&self, viewer: PlayerId) -> Vec<Vote> {
        votes(self, viewer)
    }

    #[inline]
    pub(in crate::engine) fn validate_votes(&self) -> Result<(), String> {
        validate_votes(self)
    }
}

fn begin_vote(txn: &mut RulesTxn, options: Vec<String>) -> Result<u64, String> {
    let source = random_outcomes::capture_source(txn)?;
    let rules = txn.rules_mut();
    let id = rules.next_vote;
    rules.next_vote = id.checked_add(1).ok_or("vote id limit")?;
    let turn = rules.turn.number;
    rules.votes.push(VoteRecord {
        id,
        turn,
        source,
        options,
        ballots: vec![],
    });
    Ok(id)
}

fn cast_ballot(txn: &mut RulesTxn, id: u64, voter: PlayerId, choice: u32) -> Result<(), String> {
    let record = txn
        .rules_mut()
        .votes
        .iter_mut()
        .find(|record| record.id == id)
        .ok_or("missing vote record")?;
    // CR 701.38a: each voter votes once, for one of the options.
    if usize::try_from(choice).map_or(true, |choice| choice >= record.options.len())
        || record.ballots.iter().any(|ballot| ballot.voter == voter)
    {
        return Err("invalid ballot".into());
    }
    record.ballots.push(Ballot { voter, choice });
    Ok(())
}

fn ballots(txn: &RulesTxn, id: u64) -> Result<&[Ballot], String> {
    txn.state
        .rules
        .votes
        .iter()
        .find(|record| record.id == id)
        .map(|record| record.ballots.as_slice())
        .ok_or_else(|| "missing vote record".into())
}

fn retire_votes(txn: &mut RulesTxn, number: u64) {
    if txn
        .state
        .rules
        .votes
        .iter()
        .any(|entry| entry.turn.saturating_add(1) < number)
    {
        txn.rules_mut()
            .votes
            .retain(|entry| entry.turn.saturating_add(1) >= number);
    }
}

fn votes(txn: &RulesTxn, viewer: PlayerId) -> Vec<Vote> {
    txn.state
        .rules
        .votes
        .iter()
        .map(|entry| Vote {
            id: entry.id,
            turn: entry.turn,
            source: random_outcomes::public_source(txn, &entry.source, viewer),
            options: entry.options.clone(),
            ballots: entry.ballots.clone(),
        })
        .collect()
}

fn validate_votes(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let mut next = 0;
    for entry in &rules.votes {
        let options_valid = entry.options.len() == 2
            && entry.options.iter().all(|word| !word.is_empty())
            && entry.options[0] != entry.options[1];
        let ballots_valid = entry.ballots.iter().enumerate().all(|(at, ballot)| {
            usize::from(ballot.voter.0) < rules.players.len()
                && usize::try_from(ballot.choice).is_ok_and(|choice| choice < entry.options.len())
                && entry.ballots[..at]
                    .iter()
                    .all(|earlier| earlier.voter != ballot.voter)
        });
        if entry.id < next
            || entry.id >= rules.next_vote
            || entry.turn > rules.turn.number
            || entry.turn.saturating_add(1) < rules.turn.number
            || !options_valid
            || !ballots_valid
        {
            return Err("vote record invariant".into());
        }
        next = entry.id + 1;
    }
    Ok(())
}
