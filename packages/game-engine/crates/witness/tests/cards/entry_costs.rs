//! CR 400.7d, 603.4, 607.2i, 702.33d–e, 702.74a, 707.2, 707.10: own-entry intervening condition reads completing spell.
use crate::entry_x::permanent_spell_copier;
use history_query::{CompletedSpell, HistoryFact};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, reject_forged, setup};

const RELIC: &str = record!("eb44b65d-6b56-4f20-a4fb-c5dd147a54c4");
const JIN: &str = record!("f5daadc1-98ff-480a-82bb-fe7bfaa7b60e");
const WOODREADERS: &str = record!("a4555bd2-be42-442a-8ead-3398318e91c5");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");
const MULLDRIFTER: &str = record!("24d0f5e7-0d9e-4b76-900e-a7274e80312d");

const WOLFBRIAR: &str = record!("2f8872fe-84dc-4cda-a253-e7503a5c96a3");
const GARY: &str = record!("d9af0da0-5e10-40c5-afb2-3f44c016b927");
const MARSHALS_ANTHEM: &str = record!("41fb2b0e-d0a0-4e47-a6f3-fc9860ade65a");
const MOGIS: &str = record!("7a8bfc6b-0a24-42ad-a2c5-ac8d29d4c1b9");

/// CR 400.7d, 607.2i, 608.2h, 702.33c, 702.157, 707.2.
#[test]
fn linked_payments() {
    for (cards, board, actions, expected) in [
        // CR 601.2c: the devotion bound holds after Nighthawk dies.
        (
            &[MOGIS][..],
            "0H Mogis's Marauder; 0H Lightning Bolt; 0B Swamp*3; 0B Mountain; 0B Vampire Nighthawk; 1B Grizzly Bears",
            "cast 0; pay 2..=4; to_choice; t 0,7; cast 1; t 6; pay 5; settle_stack",
            "has_kw 0=haste; has_kw 7=haste; zone 6=G0",
        ),
        (
            &[GARY],
            "0H Gary Clone; 0B Plains*2",
            "cast 0; add_cost -; pay 1,2; pass 4; req",
            "zone 0=B; stack=0; tok 0=0",
        ),
        (
            &[GARY, record!("b1544f21-7e98-461b-aed5-e748b0168c52")],
            "any; 0H Gary Clone; 0H Swords to Plowshares; 0B Plains*7",
            "cast 0; add_cost squad,squad; pay 2..=7; pass 4; req; cast 1; t 0; pay 8; settle_stack",
            "zone 0=E; tok 0:Gary Clone=2; stack=0",
        ),
    ] {
        let mut g = setup(cards, board);
        exec(&mut g, actions);
        check(&g, expected);
    }
    // CR 601.2c, 603.3d, 608.2f: "up to X", X the kicks, caps the pick as
    // the trigger is put on the stack; the cards enter together.
    let mut g = setup(
        &[MARSHALS_ANTHEM],
        "0H Marshal's Anthem; 0B Plains*8; 0G Grizzly Bears; 0G Storm Crow; 0G Isamaru, Hound of Konda",
    );
    exec(
        &mut g,
        "cast 0; add_cost kicker,kicker; pay 1..=8; to_choice",
    );
    assert!(
        matches!(&g.next_test_decision().shape, Shape::Pick { slots, .. } if slots[0].max == 2)
    );
    exec(&mut g, "t 9,10; settle_stack");
    check(&g, "zone 9=B; zone 10=B; zone 11=G0");

    // Give the kicked source Mirage Mirror's activation. Its pending
    // count reads the new printed owner, which has no linked payment.
    let mut source = mtg_witness::lower(WOLFBRIAR);
    source.activated =
        mtg_witness::lower(record!("6a84eda1-7e72-4b5a-849f-b6e177565aeb")).activated;
    source.source_labels = None;
    source.capabilities = source.requirements();
    let mut g = mtg_witness::board_defs([source])
        .hand(0, "Wolfbriar Elemental")
        .battlefield(0, "Grizzly Bears")
        .battlefield_n(0, "Forest", 7)
        .libraries("Forest", 4)
        .start();
    exec(
        &mut g,
        "cast 0; add_cost kicker; pay 2..=6; pass 4; req; act 0; t 1; pay 7,8; settle_stack",
    );
    check(&g, "pt 0=2/2; tok 0=0");
}

fn completions(g: &Game) -> Vec<(&CompletedSpell, Option<StackId>)> {
    g.state
        .rules
        .history
        .records
        .iter()
        .filter_map(|r| match &r.fact {
            HistoryFact::Moved {
                completing_spell: Some(s),
                completed_cast,
                ..
            } => Some((s, *completed_cast)),
            _ => None,
        })
        .collect()
}

fn draws(g: &Game, seat: usize) -> usize {
    turn_history(g, seat)
        .filter(|f| matches!(f, HistoryFact::Drew {}))
        .count()
}

#[test]
fn jin_copies_skyclave_relic_and_forged_completing_spell_rejected() {
    for kicked in [false, true] {
        let mut g = setup(
            &[RELIC, JIN, WOODREADERS],
            "any; 0H Skyclave Relic; 0B Jin-Gitaxias, Progress Tyrant; 0B Island*6; libs Island*20",
        );
        exec(
            &mut g,
            if kicked {
                "cast 0; add_cost kicker; req"
            } else {
                "cast 0; add_cost -; req"
            },
        );
        let original = g.top().unwrap().id;
        exec(&mut g, if kicked { "pay 2..=7" } else { "pay 2..=4" });
        if kicked {
            g.pass_until(|g, d| {
                d.reason == Reason::Priority
                    && matches!(g.top().map(|e| &e.kind), Ok(StackKind::Triggered { .. }))
                    && !completions(g).is_empty()
            });
            let [(copy, joined)] = completions(&g)[..] else {
                panic!("only spell copy entered")
            };
            assert!(
                copy.stack_id != original
                    && joined.is_none()
                    && copy.costs.selected == [KICKER_COST]
            );
            exec(&mut g, "recover");
            let wood = oracle_id(&g.prepared.catalog, "Citanul Woodreaders").to_owned();
            for (field, val, err) in [
                (
                    "selected",
                    serde_json::json!(["foreign"]),
                    "completing spell movement invariant",
                ),
                (
                    "selected",
                    serde_json::json!([KICKER_COST, KICKER_COST]),
                    "completing spell movement invariant",
                ),
                (
                    "selected",
                    serde_json::json!([]),
                    "completing spell movement invariant",
                ),
                (
                    "oracle_id",
                    serde_json::json!(wood),
                    "completing spell movement invariant",
                ),
            ] {
                reject_forged(
                    &g,
                    |s| {
                        let row = s["history"]["records"]
                            .as_array_mut()
                            .unwrap()
                            .iter_mut()
                            .find(|r| r["fact"]["completing_spell"].is_object())
                            .unwrap();
                        row["fact"]["completing_spell"]["costs"][field] = val;
                    },
                    err,
                );
            }
            reject_forged(
                &g,
                |s| {
                    let row = s["history"]["records"]
                        .as_array_mut()
                        .unwrap()
                        .iter_mut()
                        .find(|r| r["fact"]["completing_spell"].is_object())
                        .unwrap();
                    row["fact"]
                        .as_object_mut()
                        .unwrap()
                        .remove("completing_spell");
                },
                "completing spell movement invariant",
            );
        }
        g.pass_until(|g, d| d.reason == Reason::Priority && g.state.rules.stack.is_empty());
        let toks: Vec<_> = g
            .state
            .rules
            .objects
            .values()
            .filter(|o| {
                o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card)
            })
            .collect();
        assert_eq!(
            (toks.len(), toks.iter().filter(|o| o.tapped).count()),
            if kicked { (5, 4) } else { (1, 0) }
        );
        let receipts = completions(&g);
        assert!(
            receipts.len() == 2
                && receipts[1].1 == Some(original)
                && receipts
                    .iter()
                    .all(|(s, _)| s.costs.selected.len() == usize::from(kicked))
        );
        if kicked {
            reject_forged(
                &g,
                |s| {
                    let mut rows = s["history"]["records"]
                        .as_array_mut()
                        .unwrap()
                        .iter_mut()
                        .filter(|r| r["fact"]["completing_spell"].is_object());
                    std::mem::swap(
                        &mut rows.next().unwrap()["fact"]["completing_spell"],
                        &mut rows.next().unwrap()["fact"]["completing_spell"],
                    );
                },
                "completing spell movement invariant",
            );
        }
        exec(&mut g, "recover");
    }
}

#[test]
fn reanimated_woodreaders_and_copied_evoked_mulldrifter() {
    let mut g = setup(
        &[WOODREADERS, REANIMATE],
        "any; 0G Citanul Woodreaders; 0H Reanimate; 0B Swamp; libs Island*20",
    );
    exec(
        &mut g,
        "play 1 t=0 pay=2 prio; settle_order; recover; chk zone 0=B",
    );
    assert!(draws(&g, 0) == 0 && completions(&g).is_empty());

    let mut g =
        mtg_witness::board_defs([mtg_witness::lower(MULLDRIFTER), permanent_spell_copier()])
            .hand(0, "Mulldrifter")
            .hand(0, "Synthetic Permanent Spell Copier")
            .battlefield_n(0, "Island", 5)
            .libraries("Island", 20)
            .game(TraceMode::Detailed);
    exec(
        &mut g,
        "cast 0; add_cost evoke; pay 2..=4; cast 1; t s0; pay 5..=6",
    );
    g.pass_until(|g, d| {
        d.reason == Reason::Priority
            && matches!(g.top().map(|e| &e.kind), Ok(StackKind::Triggered { .. }))
            && !completions(g).is_empty()
    });
    exec(&mut g, "recover");
    g.pass_until(|g, d| d.reason == Reason::Priority && g.state.rules.stack.is_empty());
    check(&g, "zone 0=G0");
    assert!(
        draws(&g, 0) == 4
            && g.state.rules.objects.values().all(|o| !g
                .state
                .rules
                .tokens
                .contains_key(&o.id.card))
    );
    assert_eq!(
        completions(&g)
            .iter()
            .filter(|(s, _)| s.costs.selected == [EVOKE_COST])
            .count(),
        2
    );
    exec(&mut g, "recover");
}
