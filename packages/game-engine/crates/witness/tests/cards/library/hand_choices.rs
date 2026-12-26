//! CR 201.2, 400.7, 402.3, 406.1, 608.2d, 701.9a-b, 701.20a/e: inspected hand choices.
use super::*;
use mtg_core::HistoryFact;

const DISTRESS: &str = record!("7bb1b48b-aa6b-4064-9355-c43b0f509388");
const EXTORTION: &str = record!("8841fdb9-0565-4ef5-814c-293c14242741");
const CASTIGATE: &str = record!("28a972a6-cf67-4ee3-aa91-f7b2549f6c48");
const GRIMOIRE: &str = record!("ef809e99-34a2-4471-8269-f56bf8037686");

const HAND: Zone = Zone::Hand { owner: PlayerId(1) };

fn shown(g: &Game, seat: u8) -> usize {
    g.observe_seat(seat)
        .view
        .objects
        .iter()
        .filter(|o| o.zone == HAND)
        .count()
}

#[test]
fn hand_inspections_and_effect_discard_hide_physical_card_order() {
    for (spell, raw, cost) in [("Distress", DISTRESS, 2), ("Extortion", EXTORTION, 5)] {
        let [mut left, mut right] = [["Forest", "Grizzly Bears", "Sol Ring"], ["Sol Ring", "Forest", "Grizzly Bears"]].map(|[a, b, c]| {
            let mut g = setup(
                &[raw, GRIMOIRE],
                &format!("profile=r4-library-witness; empty; 0H {spell}; 0B Swamp*{cost}; 1H {a}; 1H {b}; 1H {c}; 0B Geth's Grimoire"),
            );
            exec(&mut g, &format!("cast 0; t p1; pay 1..={cost}; choice"));
            g
        });
        let eq = |l: &Game, r: &Game| {
            for s in [0, 2, 3] {
                assert_eq!(l.observe_seat(s), r.observe_seat(s), "{spell} seat {s}");
            }
        };
        eq(&left, &right);
        let is_ext = spell == "Extortion";
        for g in [&mut left, &mut right] {
            exec(
                g,
                if is_ext {
                    "pick 0,1; req; chk reason=Priority; chk stack=2; chk gy 1=2; recover"
                } else {
                    "pick 0; req; chk reason=Priority; chk gy 1=1"
                },
            );
        }
        eq(&left, &right);
    }
}

#[test]
fn distress_reveals_and_discards_castigate_exiles_and_extortion_looks_privately() {
    run_cases(&[
        (
            "Only declining the nonland lets the opponent choose two discards",
            &[record!("b9efd1bd-d82a-43ad-aba7-df172b9751ce")],
            "any; 0H Nightsnare*2; 0B Swamp*8; 1H Forest; 1H Grizzly Bears*2; 1H Plains",
            "cast 0; t p1; pay 2..=5; choice; pickc 11; settle; chk hand 1=3; \
             cast 1; t p1; pay 6..=9; choice; chk offer_objs=12; restore; pickc -; choice; chk reason=1:ResolveDiscard; pickc 10,13; settle",
            "zone 12=H1; gy 1=3",
        ),
        (
            "castigate exiles chosen nonland",
            &[CASTIGATE],
            "profile=r4-library-witness; empty; 0H Castigate; 0B Plains; 0B Swamp; 1H Forest; 1H Grizzly Bears",
            "cast 0; t p1; pay 1,2; choice; chk reason=0:ResolveObjectChoice; pickc 4; settle",
            "zone 4=E; zone 3=H1",
        ),
    ]);

    let mut g = setup(
        &[DISTRESS],
        "profile=r4-library-witness; empty; 0H Distress; 0B Swamp*2; 1H Forest; 1H Grizzly Bears",
    );
    exec(
        &mut g,
        "cast 0; t p1; pay 1,2; choice; chk reason=0:ResolveObjectChoice; chk no_offer=3",
    );
    let d = g.next_test_decision();
    let labels = crate::checked_decision_labels(&g, &d)
        .decision_context
        .unwrap()
        .candidates;
    let [label] = labels.as_slice() else {
        panic!("label")
    };
    let handle = g.handle_for(PlayerId(0), g.obj(4)).unwrap();
    assert!(
        label.text == "Grizzly Bears" && !label.text.contains(&handle.0) && label.source.is_none()
    );
    for seat in 0..4 {
        assert_eq!(shown(&g, seat), 2);
        let mut names: Vec<_> = g
            .observe_seat(seat)
            .view
            .objects
            .into_iter()
            .filter(|o| o.zone == HAND)
            .map(|o| o.names)
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                Some(vec!["Forest".into()]),
                Some(vec!["Grizzly Bears".into()])
            ]
        );
        if seat != 0 {
            assert!(g.observe_seat(seat).decision_context.is_none());
        }
    }
    assert_recoverable_pending(&g);
    g.actual_journal = Some(Box::default());
    exec(&mut g, "pickc 4; settle");
    assert_eq!(
        g.actual_journal
            .take()
            .unwrap()
            .ledger
            .records
            .iter()
            .filter(|r| matches!(r.fact, HistoryFact::Discarded { cycled: false, .. }))
            .count(),
        1
    );
    check(&g, "zone 4=G1; zone 3=H1");
    let restored = Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap();
    for game in [&g, &restored] {
        assert_eq!(shown(game, 1), 1);
        assert!([0, 2, 3].into_iter().all(|s| shown(game, s) == 0));
    }
    assert_recoverable((&g).into());

    let mut g = setup(
        &[EXTORTION],
        "profile=r4-library-witness; empty; 0H Extortion; 0B Swamp*5; 1H Forest; 1H Island; 1H Plains",
    );
    exec(&mut g, "cast 0; t p1; pay 1..=5; pass 4");
    // A private look alone gives no seat a resolution marker.
    let (_, events) = g.fork().advance_with_table_events(Budget::unlimited());
    assert!(!events.iter().flatten().any(|e| matches!(
        e,
        VisibleTableEvent::Batch {
            cause: VisibleBatchCause::Resolution { .. }
        }
    )));
    let looks: Seats<Vec<_>> = g
        .advance_reveals()
        .map(|s| s.iter().map(|r| (r.0, r.2.len(), r.4)).collect());
    assert_eq!(
        looks,
        [vec![(PlayerId(1), 3, true)], vec![], vec![], vec![]]
    );
    exec(
        &mut g,
        "chk reason=0:ChooseInspected; chk offer_count=3; chk offer_slot 0=0..2",
    );
    assert!(shown(&g, 0) == 3 && shown(&g, 2) == 0 && shown(&g, 3) == 0);
    exec(&mut g, "pickc 6,7; settle");
    check(&g, "zone 6=G1; zone 7=G1; zone 8=H1");
}

/// CR 608.2g, 701.20e: only Oni's controller sees the hand it casts from.
#[test]
fn silent_blade_oni_casts_from_the_hand_it_looked_at() {
    let mut g = setup(
        &[record!("4f515250-0f1f-4fb7-aa75-b703b81ccd4a")],
        "any; step=BeginCombat; 0B Silent-Blade Oni; 1H Lightning Bolt; 1H Grizzly Bears; 1H Forest; libs Island*4",
    );
    exec(
        &mut g,
        "atk 0->1; choice; blk -; choice; chk reason=0:OptionalEffect; chk offer_count=3; recover",
    );
    assert_eq!([0, 2, 3].map(|seat| shown(&g, seat)), [3, 0, 0]);
    exec(&mut g, "cast 1; t p1; settle");
    check(&g, "life 1=31; zone 1=G1; zone 2=H1; zone 3=H1");
}

/// CR 400.7, 401.4, 609.3: only the chooser knows the cards and their order.
#[test]
fn ordered_hand_to_library() {
    let mut g = mtg_witness::run(
        &[record!("36cd2364-d113-47d1-b2c4-b088d9eb88dd"), OPT],
        "empty; 0H Brainstorm; 0B Island*2; 0H Opt; 0L Forest; 0L Swamp; 0L Grizzly Bears; 0L Plains",
        "cast 0; pay 1; choice",
        "reason=0:OrderLibraryTop; offer_count=4; private 0=0",
    );
    let old = g.handle_for(PlayerId(0), g.obj(6)).unwrap();
    let mut other = Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap();
    exec(&mut other, "orderc 4,5; settle");
    exec(&mut g, "orderc 6,4; settle; chk lib_order 0=6,4,7");
    for seat in 1..4 {
        let obs = g.observe_seat(seat);
        let p = &obs.view.players[0];
        assert_eq!((p.hand_count, p.library_count), (2, 3));
        assert_eq!(obs, other.observe_seat(seat));
    }
    exec(&mut g, "cast 3; pay 2; choice; pickc -; settle");
    check(&g, "zone 6=H0; lib_order 0=4,7; shuffles 0=0");
    assert_ne!(g.handle_for(PlayerId(0), g.obj(6)).unwrap(), old);

    // Platinum Angel keeps the player in the game after the empty draws.
    mtg_witness::run(
        &[
            record!("eac79f15-3b63-457a-b6a8-f9237439c93c"),
            record!("b148578c-c0bf-4785-b97c-4b6f83028008"),
        ],
        "empty; 0H Riverwise Augur; 0B Island*4; 0H Forest; 0B Platinum Angel",
        "play 0 pay=1..=4",
        "hand 0=0; lib_order 0=5; zone 0=B",
    );
}
