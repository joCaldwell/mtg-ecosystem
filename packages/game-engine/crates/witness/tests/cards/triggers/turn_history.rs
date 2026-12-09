//! current-cut witnesses for trigger ordinals, the once-each-turn limit and
//! the life-gain, draw and sacrifice events counted in the turn ledger
//! (CR 119.9, 121.2, 400.7, 601.2i, 603.2, 603.2c, 603.10a, 701.21a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_core::HistoryFact;

const MONK: &str = record!("2d3998fc-a68a-4923-a456-b3e43ab6decb");
const MORBID_OPPORTUNIST: &str = record!("322f44f0-e6da-4ee0-b474-e7d5e9a461c5");
const MAZIREK: &str = record!("e0420f2c-d578-421e-ae75-e7dc5f70661a");
const FAERIE_MASTERMIND: &str = record!("a984db23-40ea-428d-829f-e944267280f8");

/// Cast Giant Growth `card` on `target`, paid by Forest `land`, and resolve
/// it and anything it triggered.
fn grow(g: &mut Game, card: u32, target: ObjectId, land: u32) {
    g.play_spell(card)
        .target_obj(target)
        .pay(&[land])
        .to_priority();
    settle(g);
}

fn spells_this_turn(g: &Game, seat: usize) -> usize {
    turn_history(g, seat)
        .filter(|fact| matches!(fact, HistoryFact::Cast { .. }))
        .count()
}

/// Monk of the Open Hand: "Whenever you cast your second spell each turn,
/// put a +1/+1 counter on this creature." Only the second spell triggers;
/// the ledger survives a mid-turn snapshot and is reproduced by replay.
#[test]
fn turn_history_second_spell_triggers_once_and_survives_restore() {
    let mut g = mtg_witness::board_executes(&[MONK])
        .battlefield(0, "Monk of the Open Hand")
        .hand(0, "Giant Growth")
        .hand(0, "Giant Growth")
        .hand(0, "Giant Growth")
        .battlefield_n(0, "Forest", 2)
        .battlefield(0, "Forest")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    let monk = g.obj(0);
    let condition = &g.definition(CardId(0)).unwrap().triggered[0].condition;
    let expected = mtg_contracts::kir::HistoryQuery::event_prefix(
        condition.pattern(),
        mtg_contracts::kir::HistoryPlayer::EventPlayer,
    )
    .unwrap()
    .compare(mtg_contracts::kir::Cmp::Exactly, 2.into());
    assert_eq!(condition.match_if(), Some(&expected));
    grow(&mut g, 1, monk, 4);
    assert_eq!(
        g.counters(monk, mtg_contracts::kir::CounterKind::PlusOnePlusOne),
        0.into()
    );
    assert_eq!(spells_this_turn(&g, 0), 1);

    // A mid-turn snapshot keeps the ledger; one that drops it is rejected.
    assert_restorable(&g);
    let mut forged: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
    forged
        .state
        .rules
        .history
        .records
        .retain(|row| row.player != PlayerId(0) || !matches!(row.fact, HistoryFact::Cast { .. }));
    forged.state_sha256 = digest(&forged.state).unwrap();
    let invalid = canonical(&forged).unwrap();
    let error = Game::restore(g.prepared.as_ref().clone(), &invalid)
        .err()
        .expect("removed cast must fail replay");
    assert!(error.contains("snapshot is not reachable"), "{error}");
    let snapshot = g.snapshot().unwrap();
    let mut g = restore_snapshot(&g, &snapshot);

    grow(&mut g, 2, monk, 5);
    assert_eq!(
        g.counters(monk, mtg_contracts::kir::CounterKind::PlusOnePlusOne),
        1.into()
    );
    grow(&mut g, 3, monk, 6);
    assert_eq!(
        g.counters(monk, mtg_contracts::kir::CounterKind::PlusOnePlusOne),
        1.into()
    );
    assert_eq!(spells_this_turn(&g, 0), 3);
}

/// Morbid Opportunist: "Whenever one or more other creatures die, draw a
/// card. This ability triggers only once each turn." Infest kills two
/// creatures at once and the ability triggers once (CR 603.2c); a later
/// death the same turn does not trigger it again.
#[test]
fn turn_history_once_each_turn_limits_simultaneous_and_later_deaths() {
    let mut g = mtg_witness::board_executes(&[MORBID_OPPORTUNIST])
        .battlefield(0, "Morbid Opportunist")
        .battlefield_n(1, "Grizzly Bears", 2)
        .battlefield(1, "Vampire Nighthawk")
        .hand(0, "Infest")
        .hand(0, "Lightning Bolt")
        .battlefield_n(0, "Swamp", 3)
        .battlefield(0, "Mountain")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    assert!(
        g.definition(CardId(0)).unwrap().triggered[0]
            .condition
            .once_each_turn()
    );
    let nighthawk = g.obj(3);
    let before = g.hand_cards(0).len();
    g.play_spell(4).pay(&[6, 7, 8]).to_priority();
    drive(&mut g, &[], triggered);
    assert_eq!(g.state.rules.stack.len(), 1);
    assert_eq!(g.state.rules.trigger_uses.len(), 1);
    assert_restorable(&g);
    settle(&mut g);
    // Infest left the hand and the trigger drew one card.
    assert_eq!(g.hand_cards(0).len(), before);
    assert_eq!(g.current(nighthawk).unwrap().zone, Zone::Battlefield);

    g.play_spell(5)
        .target_obj(nighthawk)
        .pay(&[9])
        .to_priority();
    settle(&mut g);
    assert!(g.current(nighthawk).is_err());
    assert_eq!(g.hand_cards(0).len(), before - 1);
    assert_recoverable((&g).into());
}

/// Faerie Mastermind: "Whenever an opponent draws their second card each
/// turn, you draw a card." Sign in Blood makes the opponent draw two; only
/// the second draw triggers, and the controller's own draw counts in their
/// own row.
#[test]
fn turn_history_opponent_second_draw_triggers() {
    let mut g = mtg_witness::board_executes(&[FAERIE_MASTERMIND])
        .battlefield(0, "Faerie Mastermind")
        .hand(0, "Sign in Blood")
        .battlefield(0, "Swamp")
        .battlefield(0, "Swamp")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    let (mine, theirs) = (g.hand_cards(0).len(), g.hand_cards(1).len());
    Driver::cast(&mut g, CardId(1));
    let d = g.req();
    let answer = d
        .pick_one(&Candidate::Player {
            player: PlayerId(1),
        })
        .unwrap();
    g.reply(&d, answer);
    Driver::pay(&mut g, &[2, 3]);
    settle(&mut g);
    assert_eq!(g.hand_cards(1).len(), theirs + 2);
    assert_eq!(g.hand_cards(0).len(), mine);
    assert_eq!(
        u32::try_from(
            turn_history(&g, 1)
                .filter(|fact| matches!(fact, HistoryFact::Drew {}))
                .count()
        )
        .unwrap(),
        2
    );
    assert_eq!(
        u32::try_from(
            turn_history(&g, 0)
                .filter(|fact| matches!(fact, HistoryFact::Drew {}))
                .count()
        )
        .unwrap(),
        1
    );
    assert_recoverable((&g).into());
}

/// Mazirek: "Whenever a player sacrifices another permanent, put a +1/+1
/// counter on each creature you control." Innocent Blood's two sacrifices
/// are two events, each matched as the permanent last existed on the
/// battlefield (CR 603.10a).
#[test]
fn turn_history_each_sacrifice_triggers() {
    let mut g = mtg_witness::board_executes(&[MAZIREK])
        .battlefield(0, "Mazirek, Kraul Death Priest")
        .battlefield(0, "Grizzly Bears")
        .battlefield(1, "Grizzly Bears")
        .hand(0, "Innocent Blood")
        .battlefield(0, "Swamp")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    let mazirek = g.obj(0);
    let bears = g.obj(1);
    g.play_spell(3).pay(&[4]).to_priority();
    for _ in 0..64 {
        let d = g.req();
        if g.state.rules.stack.len() == 2 && triggered(&g) {
            break;
        }
        let answer = match &d.reason {
            Reason::Priority => default_answer(&d),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            // Each player's forced choice: the controller keeps Mazirek.
            _ => {
                let bears = Candidate::Object { object: bears };
                let pick = if d.candidates.contains(&bears) {
                    bears
                } else {
                    d.candidates[0].clone()
                };
                d.pick_one(&pick).unwrap()
            }
        };
        g.reply(&d, answer);
    }
    assert_eq!(g.state.rules.stack.len(), 2);
    assert_restorable(&g);
    settle(&mut g);
    assert_eq!(
        g.counters(mazirek, mtg_contracts::kir::CounterKind::PlusOnePlusOne),
        2.into()
    );
    assert_recoverable((&g).into());
}
