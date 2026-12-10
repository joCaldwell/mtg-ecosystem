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
                    "pick 0,1; req; chk reason=OrderTriggers; chk gy 1=2"
                } else {
                    "pick 0; req; chk reason=Priority; chk gy 1=1"
                },
            );
        }
        eq(&left, &right);
        if is_ext {
            for g in [&mut left, &mut right] {
                exec(
                    g,
                    "order 1,0; req; chk reason=Priority; chk stack=2; recover",
                );
            }
            eq(&left, &right);
        }
    }
}

#[test]
fn distress_reveals_and_discards_castigate_exiles_and_extortion_looks_privately() {
    run_cases(&[(
        "castigate exiles chosen nonland",
        &[CASTIGATE],
        "profile=r4-library-witness; empty; 0H Castigate; 0B Plains; 0B Swamp; 1H Forest; 1H Grizzly Bears",
        "cast 0; t p1; pay 1,2; choice; chk reason=0:ResolveObjectChoice; pickc 4; settle",
        "zone 4=E; zone 3=H1",
    )]);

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
            .filter(|r| matches!(r.fact, HistoryFact::Discarded { cycled: false }))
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
    exec(
        &mut g,
        "cast 0; t p1; pay 1..=5; choice; chk reason=0:ChooseInspected; chk offer_count=3; chk offer_slot 0=0..2",
    );
    assert!(shown(&g, 0) == 3 && shown(&g, 2) == 0 && shown(&g, 3) == 0);
    exec(&mut g, "pickc 6,7; settle");
    check(&g, "zone 6=G1; zone 7=G1; zone 8=H1");
}
