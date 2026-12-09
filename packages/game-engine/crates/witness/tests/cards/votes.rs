//! CR 701.38a-b: votes between two named words, from exact current-cut
//! source on four-seat private boards. Tyrant's Choice reads which word got
//! more votes, or a tie; Orchard Elemental counts each word's votes. Every
//! player still in the game votes once, starting with the controller and
//! proceeding in turn order (CR 101.4b, 800.4a); each ballot is public as it
//! is cast. Every board is checked for state validity, an exact snapshot
//! round trip and journal recovery.
//! Pinned CR: https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::Capability;
use mtg_contracts::kir::ValueKind;
use mtg_core::testkit::*;
use mtg_core::{Ballot, DecisionSourceKind, Vote};

use mtg_witness::record;
const ORCHARD_ELEMENTAL: &str = record!("189b7c2b-81df-41c3-94ae-6b32dbd48cec");
const TYRANTS_CHOICE: &str = record!("ee7d2c2f-e32f-4be6-82ac-ff1e32055376");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);
const DEATH: u32 = 0;
const TORTURE: u32 = 1;
const SPROUT: u32 = 0;
const HARVEST: u32 = 1;

/// The witness catalog with both voting cards lowered from pinned source;
/// each derives the vote capability.
fn board() -> Board {
    let definitions = [ORCHARD_ELEMENTAL, TYRANTS_CHOICE].map(|raw| {
        let definition = mtg_witness::lower(raw);
        assert!(
            definition.capabilities.contains(&Capability::VoteV1),
            "{}",
            definition.name
        );
        definition
    });
    Board::from_catalog(mtg_witness::catalog_defs(definitions), "votes")
}

fn votes(g: &Game, seat: PlayerId) -> Vec<Vote> {
    let QueryResult::Complete(QueryValue::Observation(observation)) =
        g.player_session(seat).observe(Budget::unlimited())
    else {
        panic!("expected permitted observation");
    };
    observation.view.votes
}

/// `seat`'s votes without the source handle, which is the seat's own:
/// every seat sees the same entries otherwise.
fn unhandled(g: &Game, seat: PlayerId) -> Vec<Vote> {
    let mut votes = votes(g, seat);
    for vote in &mut votes {
        vote.source.object = None;
    }
    votes
}

fn ballots(cast: &[(PlayerId, u32)]) -> Vec<Ballot> {
    cast.iter()
        .map(|&(voter, choice)| Ballot { voter, choice })
        .collect()
}

/// What happens at each vote request, by voter.
#[derive(Clone, Copy)]
enum Ballot_ {
    Cast(u32),
    /// The voter concedes instead of answering.
    Concede,
}
use Ballot_::{Cast, Concede};

/// Answer every decision until priority returns on an empty stack: each
/// voter as `plan` says, each sacrifice with its first candidate. Checks
/// that every seat sees the ballots cast so far, and returns the voters
/// asked, in order.
fn settle(g: &mut Game, quantum: u64, plan: [Ballot_; 4]) -> Vec<PlayerId> {
    let mut asked = vec![];
    let mut cast: Option<Vec<(PlayerId, u32)>> = None;
    for _ in 0..256 {
        let d = Driver::request(g, quantum);
        match &d.reason {
            Reason::Priority
                if g.state.rules.stack.is_empty() && g.state.rules.pending_triggers.is_empty() =>
            {
                return asked;
            }
            Reason::Priority => Driver::pass(g),
            Reason::ChooseValue {
                kind: ValueKind::Vote,
            } => {
                assert_eq!(
                    d.candidates,
                    vec![
                        Candidate::Instruction { index: 0 },
                        Candidate::Instruction { index: 1 }
                    ]
                );
                // CR 101.4b: each voter knows the votes already cast.
                let cast = cast.get_or_insert_with(|| {
                    let vote = votes(g, d.player).pop().unwrap();
                    vote.ballots.iter().map(|b| (b.voter, b.choice)).collect()
                });
                for seat in [P0, P1, P2, P3].into_iter().filter(|p| g.is_live(*p)) {
                    let vote = votes(g, seat).pop().unwrap();
                    assert_eq!(vote.ballots, ballots(cast));
                }
                asked.push(d.player);
                match plan[usize::from(d.player.0)] {
                    Cast(choice) => {
                        let answer = Answer::Pick {
                            picks: vec![vec![choice]],
                        };
                        g.reply(&d, answer);
                        cast.push((d.player, choice));
                    }
                    Concede => g.concede(d.player).unwrap(),
                }
            }
            _ if !d.candidates.is_empty() => {
                let answer = d.pick_one(&d.candidates[0]).unwrap();
                g.reply(&d, answer);
            }
            reason => panic!("unexpected decision {reason:?}"),
        }
    }
    panic!("no empty-stack priority");
}

/// Tyrant's Choice (0) in seat 0's hand with two Swamps (1-2); each
/// opponent controls a Grizzly Bears (3-5).
fn tyrant(mode: TraceMode) -> Game {
    let prepared = board()
        .hand(0, "Tyrant's Choice")
        .battlefield_n(0, "Swamp", 2)
        .battlefield(1, "Grizzly Bears")
        .battlefield(2, "Grizzly Bears")
        .battlefield(3, "Grizzly Bears")
        .libraries("Forest", 6)
        .prepare();
    let mut g = Game::with_trace(prepared, mode);
    g.play_spell(0).pay(&[1, 2]).to_priority();
    g
}

fn bears(g: &Game) -> Vec<bool> {
    bears_from(g, 3)
}

/// Whether each opponent's Grizzly Bears, cards `first..first + 3`, is on
/// the battlefield.
fn bears_from(g: &Game, first: u32) -> Vec<bool> {
    (first..first + 3)
        .map(|card| {
            g.object_id(CardId(card))
                .is_some_and(|object| g.zone(object) == Some(Zone::Battlefield))
        })
        .collect()
}

/// CR 701.38a: what Tyrant's Choice did to each opponent: (bears left,
/// life lost).
fn outcome(g: &Game) -> (Vec<bool>, Vec<Quantity>) {
    (
        bears(g),
        [P1, P2, P3]
            .map(|p| {
                let mut lost = Quantity::from(40);
                lost.subtract(&g.life(p.0));
                lost
            })
            .to_vec(),
    )
}

/// CR 701.38a: every player votes once, in turn order from the caster; a
/// strict majority for death makes each opponent sacrifice a creature, a
/// majority for torture or a two-two tie makes each lose 4 life. The record
/// is public alike to every seat, with the spell as its source.
#[test]
fn tyrants_choice_follows_the_vote() {
    let four = Quantity::from(4);
    let zero = Quantity::zero();
    for (plan, sacrificed) in [
        ([Cast(DEATH), Cast(DEATH), Cast(TORTURE), Cast(DEATH)], true),
        (
            [Cast(DEATH), Cast(TORTURE), Cast(DEATH), Cast(TORTURE)],
            false,
        ),
        (
            [Cast(TORTURE), Cast(TORTURE), Cast(DEATH), Cast(TORTURE)],
            false,
        ),
    ] {
        let mut g = tyrant(TraceMode::Detailed);
        assert_eq!(settle(&mut g, u64::MAX, plan), vec![P0, P1, P2, P3]);
        let expected = if sacrificed {
            (vec![false; 3], vec![zero.clone(); 3])
        } else {
            (vec![true; 3], vec![four.clone(); 3])
        };
        assert_eq!(outcome(&g), expected);
        let [vote] = votes(&g, P0).try_into().unwrap();
        assert_eq!(unhandled(&g, P1), unhandled(&g, P0));
        assert_eq!((vote.id, vote.turn), (0, 1));
        assert_eq!(vote.options, vec!["death", "torture"]);
        assert_eq!(vote.source.kind, DecisionSourceKind::Spell);
        assert_eq!(
            vote.source.oracle_id.as_deref(),
            Some("ee7d2c2f-e32f-4be6-82ac-ff1e32055376")
        );
        let cast: Vec<_> = [P0, P1, P2, P3]
            .into_iter()
            .zip(plan)
            .map(|(p, b)| match b {
                Cast(choice) => (p, choice),
                Concede => unreachable!(),
            })
            .collect();
        assert_eq!(vote.ballots, ballots(&cast));
        g.checked_recoverable();
    }
}

/// CR 800.4a: a voter who leaves the game while asked casts no ballot and
/// the vote moves on to the next player in turn order. Death wins two to
/// one, so each remaining opponent sacrifices their creature.
#[test]
fn a_voter_who_leaves_while_asked_casts_no_ballot() {
    let mut g = tyrant(TraceMode::Detailed);
    let asked = settle(
        &mut g,
        u64::MAX,
        [Cast(DEATH), Cast(TORTURE), Concede, Cast(DEATH)],
    );
    assert_eq!(asked, vec![P0, P1, P2, P3]);
    assert!(!g.is_live(P2));
    let [vote] = votes(&g, P0).try_into().unwrap();
    assert_eq!(
        vote.ballots,
        ballots(&[(P0, DEATH), (P1, TORTURE), (P3, DEATH)])
    );
    let [bear1, _, bear3] = bears(&g).try_into().unwrap();
    assert!(!bear1 && !bear3);
    assert_eq!([P1, P3].map(|p| g.life(p.0)), [40, 40].map(Quantity::from));
    g.checked_recoverable();
}

/// Orchard Elemental (0) in seat 0's hand with six Forests (1-6).
fn orchard(mode: TraceMode) -> Game {
    let board = board()
        .hand(0, "Orchard Elemental")
        .battlefield_n(0, "Forest", 6);
    let prepared = board.libraries("Forest", 6).prepare();
    let mut g = Game::with_trace(prepared, mode);
    g.play_spell(0).pay(&[1, 2, 3, 4, 5, 6]).to_priority();
    g
}

/// CR 701.38a, 122.1: Orchard Elemental's enters trigger puts two +1/+1
/// counters on it for each sprout vote and gains its controller 3 life for
/// each harvest vote.
#[test]
fn orchard_elemental_counts_each_words_votes() {
    for (plan, sprouts) in [
        ([Cast(SPROUT), Cast(SPROUT), Cast(HARVEST), Cast(SPROUT)], 3),
        ([Cast(HARVEST); 4], 0),
    ] {
        let mut g = orchard(TraceMode::Detailed);
        assert_eq!(settle(&mut g, u64::MAX, plan), vec![P0, P1, P2, P3]);
        let elemental = &g.state.rules.objects[&g.obj(0).card];
        assert_eq!(elemental.plus_one_counters, Quantity::from(2 * sprouts));
        assert_eq!(g.life(P0.0), Quantity::from(40 + 3 * (4 - sprouts)));
        let [vote] = votes(&g, P0).try_into().unwrap();
        assert_eq!(vote.source.kind, DecisionSourceKind::Triggered);
        assert_eq!(vote.options, vec!["sprout", "harvest"]);
        g.checked_recoverable();
    }
}
