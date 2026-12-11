//! Trigger ordinals, once-each-turn limit, and turn-ledger draw/sacrifice counting: Monk of the
//! Open Hand (+ forged history drop), Morbid Opportunist, Faerie Mastermind, and Mazirek.
//! CR 119.9, 121.2, 400.7, 601.2i, 603.2, 603.2c, 603.10a, 701.21a.
use super::*;
use mtg_witness::{check, exec, record, setup};

const MONK: &str = record!("2d3998fc-a68a-4923-a456-b3e43ab6decb");
const MORBID_OPPORTUNIST: &str = record!("322f44f0-e6da-4ee0-b474-e7d5e9a461c5");
const MAZIREK: &str = record!("e0420f2c-d578-421e-ae75-e7dc5f70661a");
const FAERIE_MASTERMIND: &str = record!("a984db23-40ea-428d-829f-e944267280f8");

#[test]
fn trigger_turn_history_ordinals_once_per_turn_draws_and_sacrifices() {
    // Monk of the Open Hand: only 2nd spell triggers; forged snapshot dropping cast history rejected.
    let mut g = setup(
        &[MONK],
        "0B Monk of the Open Hand; 0H Giant Growth*3; 0B Forest*3; libs Island*6",
    );
    let cond = &g.definition(CardId(0)).unwrap().triggered[0].condition;
    let want = mtg_contracts::kir::HistoryQuery::event_prefix(
        cond.pattern(),
        mtg_contracts::kir::HistoryPlayer::EventPlayer,
    )
    .unwrap()
    .compare(mtg_contracts::kir::Cmp::Exactly, 2.into());
    assert_eq!(cond.match_if(), Some(&want));
    exec(&mut g, "play 1 t=0 pay=4 check");
    check(&g, "ctr 0:+1=0");
    assert_eq!(
        turn_history(&g, 0)
            .filter(|f| matches!(f, HistoryFact::Cast { .. }))
            .count(),
        1
    );
    let mut forged: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
    forged
        .state
        .rules
        .history
        .records
        .retain(|r| r.player != PlayerId(0) || !matches!(r.fact, HistoryFact::Cast { .. }));
    forged.state_sha256 = digest(&forged.state).unwrap();
    assert!(
        Game::restore(g.prepared.as_ref().clone(), &canonical(&forged).unwrap())
            .err()
            .unwrap()
            .contains("snapshot is not reachable")
    );
    g = restore_snapshot(&g, &g.snapshot().unwrap());
    exec(&mut g, "play 2 t=0 pay=5 check; play 3 t=0 pay=6 check");
    check(&g, "ctr 0:+1=1");
    assert_eq!(
        turn_history(&g, 0)
            .filter(|f| matches!(f, HistoryFact::Cast { .. }))
            .count(),
        3
    );

    // Morbid Opportunist (once_each_turn): Infest kills 2 Bears -> 1 trigger; later Bolt on Nighthawk -> 0.
    let mut g = setup(
        &[MORBID_OPPORTUNIST],
        "0B Morbid Opportunist; 1B Grizzly Bears*2; 1B Vampire Nighthawk; 0H Infest; \
         0H Lightning Bolt; 0B Swamp*3; 0B Mountain; libs Island*6",
    );
    assert!(
        g.definition(CardId(0)).unwrap().triggered[0]
            .condition
            .once_each_turn()
    );
    let h0 = g.hand_cards(0).len();
    exec(&mut g, "play 4 pay=6,7,8 prio");
    drive(&mut g, &[], triggered);
    assert_eq!(
        (g.state.rules.stack.len(), g.state.rules.trigger_uses.len()),
        (1, 1)
    );
    exec(&mut g, "restore; settle");
    check(&g, &format!("hand 0={h0}; zone 3=B"));
    exec(&mut g, "play 5 t=3 pay=9 check");
    check(&g, &format!("zone 3=G1; hand 0={}", h0 - 1));
    // CR 603.10a: dying beside a Bears, it still looks back and draws once.
    mtg_witness::run(
        &[
            MORBID_OPPORTUNIST,
            record!("0230de18-8d15-4cfa-9d42-7ccddd9f9570"),
        ],
        "0B Morbid Opportunist; 1B Grizzly Bears; 0H Supreme Verdict; 0B Plains*2; 0B Island*2; \
         libs Island*6",
        "play 2 pay=3,4,5,6 prio; settle",
        "zone 0=G0; zone 1=G1; hand 0=1",
    );

    // Faerie Mastermind: opponent's 2nd draw via Sign in Blood triggers once (opponent 2, controller 1).
    let g = mtg_witness::run(
        &[FAERIE_MASTERMIND],
        "0B Faerie Mastermind; 0H Sign in Blood; 0B Swamp*2; libs Island*6",
        "play 1 t=p1 pay=2,3 check",
        "hand 1=2; hand 0=1",
    );
    assert_eq!(
        turn_history(&g, 1)
            .filter(|f| matches!(f, HistoryFact::Drew {}))
            .count(),
        2
    );
    assert_eq!(
        turn_history(&g, 0)
            .filter(|f| matches!(f, HistoryFact::Drew {}))
            .count(),
        1
    );

    // Mazirek: Innocent Blood causes 2 sacrifices -> 2 triggers -> +2/+2 counters on surviving Mazirek.
    let mut g = setup(
        &[MAZIREK],
        "0B Mazirek, Kraul Death Priest; 0B Grizzly Bears; 1B Grizzly Bears; \
         0H Innocent Blood; 0B Swamp; libs Island*6",
    );
    exec(
        &mut g,
        "play 3 pay=4 prio; choice; pickc 1; choice; pickc 2; req",
    );
    check(&g, "stack=2");
    exec(&mut g, "restore; settle");
    check(&g, "ctr 0:+1=2");
}
