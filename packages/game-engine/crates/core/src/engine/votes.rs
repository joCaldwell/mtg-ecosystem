//! CR 701.38a: the public record of votes. A vote's entry is created as it
//! begins, with a game-unique id, its turn, its source as each seat was
//! permitted to know it then and the words voted between; each ballot is
//! appended as it is cast, so the record is the vote's only tally. Every
//! seat sees the same entries; only the source follows the viewer's
//! permission. As a turn begins, entries older than the previous turn are
//! dropped, as the random outcome record's are.
//!
//! An entry also keeps, privately, the stack id of the resolution that
//! holds it, so restore can tie a vote in progress and a finished vote's
//! binding to the one record they own: the binding names its record's id,
//! and that record must be this resolution's, between the node's words,
//! with the binding's ballots. A binding never outlives its record: it
//! lives only in a resolving kernel task, a turn begins only from a
//! parentless transition frame once every saved frame has returned, and an
//! entry survives until the second turn after its own begins. One gap
//! stays: two votes with the same words in one resolution (two such vote
//! nodes, or a vote under a repeat, which the checker admits though no card
//! compiles to it) are told apart only by the id; closing it would record
//! the task's path and iterations on the entry.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{ChoiceAnswer, Picked};
use mtg_view::{Ballot, Vote};
use random_outcomes::CapturedSource;

/// One vote (CR 701.38a).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoteRecord {
    id: u64,
    turn: u64,
    source: CapturedSource,
    /// The resolution that holds this vote; private, never published.
    stack: StackId,
    /// The words, or what the objects were called as the vote began.
    options: Vec<String>,
    /// The objects voted for, one for each option; none between words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    objects: Vec<ObjectId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ballots: Vec<ChoiceAnswer>,
}

impl RulesTxn {
    /// Opens the resolving instruction's vote between `options`, the names of
    /// `objects` when it is for objects; returns its id.
    #[inline]
    pub(in crate::engine) fn begin_vote(
        &mut self,
        options: Vec<String>,
        objects: Vec<ObjectId>,
    ) -> Result<u64, String> {
        begin_vote(self, options, objects)
    }

    /// Records one voter's answer in vote `id`.
    #[inline]
    pub(in crate::engine) fn cast_ballot(
        &mut self,
        id: u64,
        ballot: ChoiceAnswer,
    ) -> Result<(), String> {
        cast_ballot(self, id, ballot)
    }

    /// What vote `id` is for, when it is for objects.
    pub(in crate::engine) fn voted_objects(&self, id: u64) -> &[ObjectId] {
        let record = (self.state.rules.votes.iter()).find(|record| record.id == id);
        record.map_or(&[], |record| &record.objects)
    }

    /// The ballots of vote `id`, when it is the resolving instruction's own
    /// vote between `words`, or for objects without them.
    #[inline]
    pub(in crate::engine) fn own_ballots(
        &self,
        id: u64,
        words: Option<&[String]>,
    ) -> Result<&[ChoiceAnswer], String> {
        own_ballots(self, id, words)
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

fn begin_vote(
    txn: &mut RulesTxn,
    options: Vec<String>,
    objects: Vec<ObjectId>,
) -> Result<u64, String> {
    let source = random_outcomes::capture_source(txn)?;
    let stack = txn.kernel_root()?.stack_id;
    let rules = txn.rules_mut();
    let id = rules.next_vote;
    rules.next_vote = id.checked_add(1).ok_or("vote id limit")?;
    let turn = rules.turn.number;
    rules.votes.push(VoteRecord {
        id,
        turn,
        source,
        stack,
        options,
        objects,
        ballots: vec![],
    });
    Ok(id)
}

fn cast_ballot(txn: &mut RulesTxn, id: u64, ballot: ChoiceAnswer) -> Result<(), String> {
    let record = txn
        .rules_mut()
        .votes
        .iter_mut()
        .find(|record| record.id == id)
        .ok_or("missing vote record")?;
    // CR 701.38a: each voter votes once, for one of the options.
    if record.option(&ballot).is_none()
        || (record.ballots.iter()).any(|cast| cast.for_ == ballot.for_)
    {
        return Err("invalid ballot".into());
    }
    record.ballots.push(ballot);
    Ok(())
}

impl VoteRecord {
    /// The option `ballot` is for.
    fn option(&self, ballot: &ChoiceAnswer) -> Option<u32> {
        let index = match (&ballot.picked, ballot.picked.objects()) {
            (Picked::Option(index), _) if self.objects.is_empty() => *index,
            (_, [object]) => {
                let at = self.objects.iter().position(|option| option == object)?;
                u32::try_from(at).ok()?
            }
            _ => return None,
        };
        ((index as usize) < self.options.len()).then_some(index)
    }
}

/// CR 701.38a, 701.38b: the ballots for the objects with the most votes, ties
/// included.
pub(in crate::engine) fn leading(ballots: &[ChoiceAnswer]) -> Vec<ChoiceAnswer> {
    let votes = |ballot: &ChoiceAnswer| {
        let same = |other: &&ChoiceAnswer| other.picked == ballot.picked;
        ballots.iter().filter(same).count()
    };
    let most = ballots.iter().map(votes).max();
    (ballots.iter())
        .filter(|ballot| Some(votes(ballot)) == most)
        .cloned()
        .collect()
}

fn own_ballots<'a>(
    txn: &'a RulesTxn,
    id: u64,
    words: Option<&[String]>,
) -> Result<&'a [ChoiceAnswer], String> {
    let record = txn
        .state
        .rules
        .votes
        .iter()
        .find(|record| record.id == id)
        .ok_or("missing vote record")?;
    if record.stack != txn.kernel_root()?.stack_id {
        return Err("vote record of another resolution".into());
    }
    if words.is_some_and(|words| record.options != words)
        || words.is_none() == record.objects.is_empty()
    {
        return Err("vote record words differ from its node".into());
    }
    Ok(&record.ballots)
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
            ballots: (entry.ballots.iter())
                .filter_map(|ballot| {
                    let voter = ballot.for_;
                    let choice = entry.option(ballot)?;
                    Some(Ballot { voter, choice })
                })
                .collect(),
        })
        .collect()
}

fn validate_votes(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let mut next = 0;
    for entry in &rules.votes {
        let distinct = entry.objects.iter().collect::<BTreeSet<_>>().len();
        let options_valid = entry.options.iter().all(|word| !word.is_empty())
            && if entry.objects.is_empty() {
                entry.options.len() == 2 && entry.options[0] != entry.options[1]
            } else {
                entry.options.len() == entry.objects.len() && distinct == entry.objects.len()
            };
        let ballots_valid = entry.ballots.iter().enumerate().all(|(at, ballot)| {
            usize::from(ballot.for_.0) < rules.players.len()
                && ballot.by == Some(ballot.for_)
                && entry.option(ballot).is_some()
                && entry.ballots[..at]
                    .iter()
                    .all(|earlier| earlier.for_ != ballot.for_)
        });
        if entry.id < next
            || entry.id >= rules.next_vote
            || entry.turn > rules.turn.number
            || entry.turn.saturating_add(1) < rules.turn.number
            || entry.stack.0 >= rules.next_stack_id
            || !options_valid
            || !ballots_valid
        {
            return Err("vote record invariant".into());
        }
        next = entry.id + 1;
    }
    Ok(())
}
