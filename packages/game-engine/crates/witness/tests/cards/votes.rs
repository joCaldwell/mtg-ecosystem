//! CR 701.38a-b: votes between two named words, from exact current-cut
//! source on four-seat private boards. Tyrant's Choice reads which word got
//! more votes, or a tie; Orchard Elemental counts each word's votes. Every
//! player still in the game votes once, starting with the controller and
//! proceeding in turn order (CR 101.4b, 800.4a); each ballot is public as it
//! is cast. Every board is checked for state validity, an exact snapshot
//! round trip and journal recovery.
//! Pinned CR: https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::Capability;
use mtg_contracts::kir::ValueKind;
use mtg_core::testkit::*;
use mtg_core::{Ballot, DecisionSourceKind, Vote};

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}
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
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [ORCHARD_ELEMENTAL, TYRANTS_CHOICE] {
        let r = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = r else {
            panic!("no lower {r:?}");
        };
        assert!(
            definition.capabilities.contains(&Capability::VoteV1),
            "{}",
            definition.name
        );
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "votes").step(TurnStep::PrecombatMain)
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    assert_restorable(g);
    assert_recoverable(g.into());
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
                        g.respond(d.player, d.id, answer).unwrap();
                        cast.push((d.player, choice));
                    }
                    Concede => g.concede(d.player).unwrap(),
                }
            }
            _ if !d.candidates.is_empty() => {
                let answer = d.pick_one(&d.candidates[0]).unwrap();
                g.respond(d.player, d.id, answer).unwrap();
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
        .permanent_or_hand("Tyrant's Choice", 0, 0, true)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 2, 2, false)
        .permanent_or_hand("Grizzly Bears", 3, 3, false)
        .libraries("Forest", 6)
        .prepare();
    let mut g = Game::with_trace(prepared, mode);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    g
}

fn life(g: &Game, seat: PlayerId) -> Quantity {
    g.state.rules.players[usize::from(seat.0)].life.clone()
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
                lost.subtract(&life(g, p));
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
        checked(&g);
    }
}

/// CR 800.4a: a ballot cast before its voter leaves the game still counts.
/// Seat 1 votes torture and concedes before seat 2 is asked; with its
/// ballot the vote is a two-two tie, so each remaining opponent loses 4
/// life, where without it death would have won.
#[test]
fn a_ballot_cast_before_its_voter_leaves_still_counts() {
    let mut g = tyrant(TraceMode::Detailed);
    let plan = [Cast(DEATH), Cast(TORTURE), Cast(DEATH), Cast(TORTURE)];
    let mut asked = vec![];
    loop {
        let d = Driver::request(&mut g, u64::MAX);
        match &d.reason {
            Reason::Priority => Driver::pass(&mut g),
            Reason::ChooseValue {
                kind: ValueKind::Vote,
            } if d.player == P2 => break,
            Reason::ChooseValue {
                kind: ValueKind::Vote,
            } => {
                asked.push(d.player);
                let Cast(choice) = plan[usize::from(d.player.0)] else {
                    unreachable!()
                };
                let answer = Answer::Pick {
                    picks: vec![vec![choice]],
                };
                g.respond(d.player, d.id, answer).unwrap();
            }
            reason => panic!("unexpected decision {reason:?}"),
        }
    }
    assert_eq!(asked, vec![P0, P1]);
    g.concede(P1).unwrap();
    asked.extend(settle(&mut g, u64::MAX, plan));
    assert_eq!(asked, vec![P0, P1, P2, P3]);
    assert!(!g.is_live(P1));
    let [vote] = votes(&g, P0).try_into().unwrap();
    assert_eq!(
        vote.ballots,
        ballots(&[(P0, DEATH), (P1, TORTURE), (P2, DEATH), (P3, TORTURE)])
    );
    assert_eq!([P2, P3].map(|p| life(&g, p)), [36, 36].map(Quantity::from));
    assert!(bears(&g).iter().skip(1).all(|alive| *alive));
    checked(&g);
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
    assert_eq!([P1, P3].map(|p| life(&g, p)), [40, 40].map(Quantity::from));
    checked(&g);
}

/// CR 701.38a: the vote starts with its controller and proceeds in turn
/// order, not APNAP order. Seat 2 is forged as the active player while seat
/// 0's Tyrant's Choice is on the stack, so APNAP order would start with
/// seat 2.
#[test]
fn a_vote_starts_with_its_controller_in_turn_order() {
    let mut g = tyrant(TraceMode::Detailed);
    g.state.rules.turn_owner = P2;
    g.state.rules.active = Some(P2);
    g.validate_state().unwrap();
    let asked = settle(
        &mut g,
        u64::MAX,
        [Cast(DEATH), Cast(DEATH), Cast(TORTURE), Cast(TORTURE)],
    );
    assert_eq!(asked, vec![P0, P1, P2, P3]);
}

/// Orchard Elemental (0) in seat 0's hand with six Forests (1-6).
fn orchard(mode: TraceMode) -> Game {
    let mut board = board().permanent_or_hand("Orchard Elemental", 0, 0, true);
    for _ in 0..6 {
        board = board.permanent_or_hand("Forest", 0, 0, false);
    }
    let prepared = board.libraries("Forest", 6).prepare();
    let mut g = Game::with_trace(prepared, mode);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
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
        let elemental = &g.state.rules.objects[&Driver::object(&g, 0).card];
        assert_eq!(elemental.plus_one_counters, Quantity::from(2 * sprouts));
        assert_eq!(life(&g, P0), Quantity::from(40 + 3 * (4 - sprouts)));
        let [vote] = votes(&g, P0).try_into().unwrap();
        assert_eq!(vote.source.kind, DecisionSourceKind::Triggered);
        assert_eq!(vote.options, vec!["sprout", "harvest"]);
        checked(&g);
    }
}

/// A vote suspended after its first ballot validates, round-trips its
/// snapshot, recovers from its journal in every trace mode, and settles to
/// the same state at quanta 1 and `u64::MAX`.
#[test]
fn a_vote_in_progress_recovers_identically() {
    let plan = [Cast(DEATH), Cast(TORTURE), Cast(DEATH), Cast(TORTURE)];
    let mut settled = None;
    for mode in [
        TraceMode::Off,
        TraceMode::Compact,
        TraceMode::Stream,
        TraceMode::Detailed,
    ] {
        let mut g = tyrant(mode);
        // Answer through seat 0's ballot; stop at seat 1's request.
        loop {
            let d = Driver::request(&mut g, u64::MAX);
            match &d.reason {
                Reason::Priority => Driver::pass(&mut g),
                Reason::ChooseValue { .. } if d.player == P0 => {
                    let answer = Answer::Pick {
                        picks: vec![vec![DEATH]],
                    };
                    g.respond(d.player, d.id, answer).unwrap();
                }
                Reason::ChooseValue { .. } => break,
                reason => panic!("unexpected decision {reason:?}"),
            }
        }
        let [vote] = votes(&g, P2).try_into().unwrap();
        assert_eq!(vote.ballots, ballots(&[(P0, DEATH)]));
        checked(&g);
        let results = [1, u64::MAX].map(|quantum| {
            let mut g = g.fork();
            settle(&mut g, quantum, plan);
            (unhandled(&g, P0), outcome(&g), g.state_digest().unwrap())
        });
        let [fine, coarse] = &results;
        assert_eq!(fine, coarse);
        let summary = (fine.0.clone(), fine.1.clone());
        assert_eq!(*settled.get_or_insert(summary.clone()), summary);
    }
}

/// Applies `edit` to every JSON object under `value` that `pick` selects
/// and returns how many it edited.
fn edit_objects(
    value: &mut serde_json::Value,
    pick: &dyn Fn(&serde_json::Map<String, serde_json::Value>) -> bool,
    edit: &dyn Fn(&mut serde_json::Value),
) -> usize {
    match value {
        serde_json::Value::Object(fields) if pick(fields) => {
            edit(value);
            1
        }
        serde_json::Value::Object(fields) => fields
            .values_mut()
            .map(|child| edit_objects(child, pick, edit))
            .sum(),
        serde_json::Value::Array(items) => items
            .iter_mut()
            .map(|item| edit_objects(item, pick, edit))
            .sum(),
        _ => 0,
    }
}

/// `g`'s state validation after editing each saved kernel stage or binding
/// that `pick` selects; returns the count edited with the result.
fn with_frames(
    g: &Game,
    pick: &dyn Fn(&serde_json::Map<String, serde_json::Value>) -> bool,
    edit: &dyn Fn(&mut serde_json::Value),
) -> (usize, Result<(), String>) {
    let mut g = g.fork();
    let mut frame = serde_json::to_value(&g.state.rules.frame).unwrap();
    let mut frames = serde_json::to_value(&g.state.rules.frames).unwrap();
    let edited = edit_objects(&mut frame, pick, edit) + edit_objects(&mut frames, pick, edit);
    g.state.rules.frame = serde_json::from_value(frame).unwrap();
    g.state.rules.frames = serde_json::from_value(frames).unwrap();
    (edited, g.validate_state())
}

/// `g`'s state validation after editing its vote record `id`.
fn with_record(g: &Game, id: u64, edit: &dyn Fn(&mut serde_json::Value)) -> Result<(), String> {
    let mut g = g.fork();
    let mut records = serde_json::to_value(&g.state.rules.votes).unwrap();
    let edited = edit_objects(
        &mut records,
        &|fields| fields.get("id") == Some(&serde_json::json!(id)),
        edit,
    );
    assert_eq!(edited, 1);
    g.state.rules.votes = serde_json::from_value(records).unwrap();
    g.validate_state()
}

fn is_vote_stage(fields: &serde_json::Map<String, serde_json::Value>) -> bool {
    fields.get("stage") == Some(&serde_json::json!("vote"))
}

/// Answer votes as `plan` says until `stop` is asked; returns the voters
/// asked before it.
fn vote_until(g: &mut Game, plan: [u32; 4], stop: PlayerId) -> Vec<PlayerId> {
    let mut asked = vec![];
    loop {
        let d = Driver::request(g, u64::MAX);
        match &d.reason {
            Reason::Priority => Driver::pass(g),
            Reason::ChooseValue {
                kind: ValueKind::Vote,
            } if d.player == stop => return asked,
            Reason::ChooseValue {
                kind: ValueKind::Vote,
            } => {
                asked.push(d.player);
                let answer = Answer::Pick {
                    picks: vec![vec![plan[usize::from(d.player.0)]]],
                };
                g.respond(d.player, d.id, answer).unwrap();
            }
            reason => panic!("unexpected decision {reason:?}"),
        }
    }
}

/// CR 701.38a, 800.4a: restore admits a vote in progress only when it is
/// whole. Seats 0 and 1 have voted and seat 2 is asked. Dropping seat 3
/// from the voters left, or seat 1's ballot, leaves a live player who would
/// never vote, though the rest still follow turn order; changing the
/// record's words breaks its tie to the node. Then two players really leave:
/// seat 1, who has voted, and seat 3, who has not. Seat 1's ballot stays,
/// the vote resumes at seat 2 and skips seat 3; death wins two to one, so
/// seat 2, the one opponent left, sacrifices its Grizzly Bears. The same in
/// every trace mode and at quanta 1 and `u64::MAX`.
#[test]
fn a_vote_in_progress_is_whole() {
    let mut settled = None;
    for mode in [
        TraceMode::Off,
        TraceMode::Compact,
        TraceMode::Stream,
        TraceMode::Detailed,
    ] {
        let mut g = tyrant(mode);
        let turn = g.state.rules.turn.number;
        let asked = vote_until(&mut g, [DEATH, TORTURE, DEATH, DEATH], P2);
        assert_eq!(asked, vec![P0, P1]);
        assert_eq!(g.state.rules.turn.number, turn);
        checked(&g);
        let refusal = |edit: &dyn Fn(&mut serde_json::Value)| {
            let (edited, result) = with_frames(&g, &is_vote_stage, edit);
            assert_eq!(edited, 1);
            result.unwrap_err()
        };
        // The old subsequence check admits both: the rest are in order.
        assert!(
            refusal(&|stage| stage["remaining"] = serde_json::json!([P2]))
                .contains("a live seat is missing from its vote")
        );
        assert!(
            with_record(&g, 0, &|record| {
                record["ballots"].as_array_mut().unwrap().pop();
            })
            .unwrap_err()
            .contains("a live seat is missing from its vote")
        );
        assert!(
            with_record(&g, 0, &|record| {
                record["options"] = serde_json::json!(["death", "exile"]);
            })
            .unwrap_err()
            .contains("vote record words differ from its node")
        );
        // Seat 1 has voted and leaves; seat 3 leaves before it is asked.
        g.concede(P1).unwrap();
        checked(&g);
        g.concede(P3).unwrap();
        checked(&g);
        let results = [1, u64::MAX].map(|quantum| {
            let mut g = g.fork();
            let asked = settle(
                &mut g,
                quantum,
                [Cast(DEATH), Cast(TORTURE), Cast(DEATH), Cast(DEATH)],
            );
            assert_eq!(g.state.rules.turn.number, turn);
            checked(&g);
            (
                asked,
                unhandled(&g, P0),
                outcome(&g),
                g.state_digest().unwrap(),
            )
        });
        let [fine, coarse] = &results;
        assert_eq!(fine, coarse);
        let (asked, votes, (bears, _), _) = fine.clone();
        assert_eq!(asked, vec![P2]);
        assert_eq!(
            votes[0].ballots,
            ballots(&[(P0, DEATH), (P1, TORTURE), (P2, DEATH)])
        );
        assert!(!bears[1]);
        let summary = (fine.1.clone(), fine.2.clone());
        assert_eq!(*settled.get_or_insert(summary.clone()), summary);
    }
}

/// Two Tyrant's Choices (0-1) in seat 0's hand with four Swamps (2-5);
/// each opponent controls a Grizzly Bears (6-8). The first is cast.
fn two_tyrants(mode: TraceMode) -> Game {
    let mut board = board()
        .permanent_or_hand("Tyrant's Choice", 0, 0, true)
        .permanent_or_hand("Tyrant's Choice", 0, 0, true);
    for _ in 0..4 {
        board = board.permanent_or_hand("Swamp", 0, 0, false);
    }
    let prepared = board
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 2, 2, false)
        .permanent_or_hand("Grizzly Bears", 3, 3, false)
        .libraries("Forest", 6)
        .prepare();
    let mut g = Game::with_trace(prepared, mode);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[2, 3]);
    g
}

fn is_vote_binding(fields: &serde_json::Map<String, serde_json::Value>) -> bool {
    fields
        .get("ballots")
        .is_some_and(|ballots| ballots.get("record").is_some())
}

/// CR 701.38a: a finished vote's binding is its own record's. Seat 0
/// resolves two Tyrant's Choices in one turn: torture wins the first (vote
/// 0) and death the second (vote 1), which pauses at seat 1's sacrifice
/// with the second vote bound. Pointing the binding at the first vote, with
/// or without the first vote's ballots, or editing one ballot, is refused.
#[test]
fn a_finished_vote_binds_its_own_record() {
    let mut g = two_tyrants(TraceMode::Detailed);
    let turn = g.state.rules.turn.number;
    assert_eq!(
        settle(
            &mut g,
            u64::MAX,
            [Cast(TORTURE), Cast(TORTURE), Cast(DEATH), Cast(TORTURE)]
        ),
        vec![P0, P1, P2, P3]
    );
    assert_eq!(g.state.rules.turn.number, turn);
    assert_eq!(bears_from(&g, 6), vec![true; 3]);
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[4, 5]);
    let second = [DEATH, DEATH, TORTURE, DEATH];
    let mut asked = vec![];
    let sacrifice = loop {
        assert_eq!(g.state.rules.turn.number, turn);
        let d = Driver::request(&mut g, u64::MAX);
        match &d.reason {
            Reason::Priority => Driver::pass(&mut g),
            Reason::ChooseValue {
                kind: ValueKind::Vote,
            } => {
                asked.push(d.player);
                let answer = Answer::Pick {
                    picks: vec![vec![second[usize::from(d.player.0)]]],
                };
                g.respond(d.player, d.id, answer).unwrap();
            }
            _ if !d.candidates.is_empty() => break d,
            reason => panic!("unexpected decision {reason:?}"),
        }
    };
    assert_eq!(asked, vec![P0, P1, P2, P3]);
    assert_eq!(sacrifice.player, P1);
    assert_eq!(g.state.rules.turn.number, turn);
    let [first, vote] = votes(&g, P0).try_into().unwrap();
    assert_eq!((first.id, vote.id), (0, 1));
    assert_eq!(first.options, vote.options);
    assert_ne!(first.ballots, vote.ballots);
    checked(&g);
    let pair = |ballot: &Ballot| serde_json::json!([ballot.voter, ballot.choice]);
    let first_ballots: Vec<_> = first.ballots.iter().map(pair).collect();
    let refusal = |edit: &dyn Fn(&mut serde_json::Value)| {
        let (edited, result) = with_frames(&g, &is_vote_binding, edit);
        assert!(edited >= 1);
        result.unwrap_err()
    };
    assert!(
        refusal(&|binding| binding["ballots"]["record"] = serde_json::json!(0))
            .contains("vote record of another resolution")
    );
    assert!(
        refusal(&|binding| {
            binding["ballots"]["record"] = serde_json::json!(0);
            binding["ballots"]["ballots"] = serde_json::json!(first_ballots);
        })
        .contains("vote record of another resolution")
    );
    assert!(
        refusal(&|binding| binding["ballots"]["ballots"][1][1] = serde_json::json!(TORTURE))
            .contains("vote binding differs from its record")
    );
    // Untouched, the sacrifice completes: death won three to one.
    g.respond(
        sacrifice.player,
        sacrifice.id,
        sacrifice.pick_one(&sacrifice.candidates[0]).unwrap(),
    )
    .unwrap();
    settle(&mut g, u64::MAX, [Cast(DEATH); 4]);
    assert_eq!(g.state.rules.turn.number, turn);
    assert_eq!(bears_from(&g, 6), vec![false; 3]);
    checked(&g);
}
