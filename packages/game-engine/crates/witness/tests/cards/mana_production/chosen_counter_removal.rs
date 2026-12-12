//! CR 106.12a, 118.3, 601.2b/h, 602.2b, 605.3, 734.1: chosen counter removal cost in mana abilities.
use super::*;
use mtg_contracts::kir::CounterKind;
use serde_json::{Value, json};

const FOUNTAIN: &str = record!("0799df10-b489-4f79-bf98-7a0c500b46a1");
const WHITE_KNIGHT: &str = record!("ddb021df-ae4a-4ac1-8353-d0b375761714");
const RASPUTIN: &str = record!("c16fd2b9-9147-43bc-aa08-6d1bddf1d3e8");

fn named(s: &str) -> CounterKind {
    CounterKind::Named { name: s.into() }
}

fn fountain(count: i64, aura: bool, floating_w: bool) -> Game {
    let mut g = setup(
        &[FOUNTAIN, WHITE_KNIGHT, WILD_GROWTH],
        &format!(
            "any; profile=mana-production; 0H Fountain of Cho; 0H White Knight; 0H Wild Growth; 0B Forest{}; 0L Plains*12; 1L Island*12; 2L Swamp*12; 3L Mountain*12",
            if floating_w { "; 0B Plains" } else { "" }
        ),
    );
    exec(
        &mut g,
        "land 0; req; chk tap 0=y; chk ctr 0:storage=0; to_main 0",
    );
    for n in 1..=count {
        exec(&mut g, &format!("use 0; chk ctr 0:storage={n}; to_main 0"));
    }
    if aura {
        exec(&mut g, "play 2 t=0 pay=3");
    }
    check(&g, "mana 0=-; tap 0=n");
    if floating_w {
        exec(&mut g, "mana 4; req; chk reason=Priority; chk mana 0=W:1");
    }
    g
}

fn check_counter_prompt(
    g: &mut Game,
    counter: &str,
    min: i64,
    max: i64,
    oracle: &str,
    text: &str,
) -> Decision<Rules> {
    exec(g, "mana 0");
    let d = Driver::request(g, 1);
    assert_eq!(
        (d.player, &d.reason),
        (
            PlayerId(0),
            &Reason::CounterRemovalCost {
                source: g.obj(0),
                counter: named(counter)
            }
        )
    );
    assert_eq!(
        d.shape,
        Shape::Number {
            min: min.into(),
            max: Some(max.into())
        }
    );
    let own = g.observe_seat(0);
    let proj = own.decision.as_ref().unwrap();
    let Reason::CounterRemovalCost { source, .. } = &proj.reason else {
        panic!("projected")
    };
    let ctx = own
        .decision_context
        .as_ref()
        .unwrap()
        .source
        .as_ref()
        .unwrap();
    assert_eq!(
        (
            ctx.object.as_ref(),
            ctx.oracle_id.as_str(),
            ctx.text.as_str()
        ),
        (Some(source), oracle, text)
    );
    assert!(
        (1..4).all(|s| g.observe_seat(s).decision.is_none()
            && g.observe_seat(s).decision_context.is_none())
    );
    d
}

#[test]
fn rasputin_offers_and_pays_one_to_its_dream_counter_balance() {
    let mut g = setup(
        &[RASPUTIN],
        "any; profile=mana-production; 0H Rasputin, the Oneiromancer; 0B Plains; 0B Island; 0B Mountain; 0L Plains*12; 1L Island*12; 2L Swamp*12; 3L Mountain*12",
    );
    exec(
        &mut g,
        "play 0 pay=1..=3 prio; pass 4; req; chk stack=1; settle_stack; to_main 0",
    );
    let d = check_counter_prompt(
        &mut g,
        "dream",
        1,
        3,
        "c16fd2b9-9147-43bc-aa08-6d1bddf1d3e8",
        "{T}, Remove one or more dream counters from ~: Add that much {C}.",
    );
    let g = restore_snapshot(&g, &g.snapshot().unwrap());
    assert_eq!(Driver::request(&mut g.fork(), 1), d);
    assert_recoverable_pending(&g);
    for bad in [0, 4] {
        assert!(
            g.fork()
                .respond(PlayerId(0), d.id, Answer::Number { value: bad.into() })
                .is_err()
        );
    }
    for count in 1..=3 {
        let mut paid = g.fork();
        exec(
            &mut paid,
            &format!(
                "num {count}; req; chk reason=OrderCosts; chk offer_count=2; pick 0; req; chk reason=Priority; chk tap 0=y; chk ctr 0:dream={}; chk mana 0=C:{count}; recover",
                3 - count
            ),
        );
        if count == 3 {
            exec(
                &mut paid,
                "to_main 0; chk tap 0=n; chk ctr 0:dream=0; chk can_mana 0=n",
            );
            let prio = paid.req();
            assert!(
                paid.respond(PlayerId(0), prio.id, prio.activate_mana(paid.obj(0)))
                    .is_err()
            );
        }
    }
}

#[test]
fn fountain_zero_positive_policy_and_white_knight_reversal() {
    use mtg_sim::policy::{Policy, PolicyMemory};
    const F_ID: &str = "0799df10-b489-4f79-bf98-7a0c500b46a1";
    const F_TXT: &str = "{T}, Remove any number of storage counters from this land: Add {W} for each storage counter removed this way.";

    // Zero vs positive storage counter removal at priority + trace counter_changes.
    for (bal, count) in [(0, 0), (2, 1)] {
        let mut g = fountain(bal, true, false);
        let start = g.trace().occurrences().count();
        let turn = g.turn().number;
        let d = check_counter_prompt(&mut g, "storage", 0, bal, F_ID, F_TXT);
        assert!(
            mtg_core::mana_advice::payment_advice(&g.prepared.catalog, &g.observe_seat(0))
                .is_none()
        );
        assert_eq!(g.quote_mana_counter_removal(PlayerId(0)).unwrap(), None);
        for (id, v) in [(d.id + 1, 0), (d.id, -1), (d.id, bal + 1)] {
            assert!(
                g.respond(PlayerId(0), id, Answer::Number { value: v.into() })
                    .is_err()
            );
        }
        exec(
            &mut g,
            &format!(
                "num {count}; {}req; chk reason=Priority; chk tap 0=y; chk ctr 0:storage={}",
                if count > 0 {
                    "req; chk reason=OrderCosts; pick 0; "
                } else {
                    ""
                },
                bal - count
            ),
        );
        assert_eq!(
            (g.turn().number, g.active_player()),
            (turn, Some(PlayerId(0)))
        );
        check(
            &g,
            if count > 0 {
                "mana 0=W:1,G:1"
            } else {
                "mana 0=-"
            },
        );
        let changes: Vec<_> = g
            .trace()
            .occurrences()
            .skip(start)
            .flat_map(|r| &r.counter_changes)
            .collect();
        assert_eq!(changes.len(), usize::from(count > 0));
        if let [ch] = changes.as_slice() {
            assert!(
                ch.counter == named("storage")
                    && ch.previous == bal.into()
                    && ch.current == (bal - count).into()
                    && ch.placed_by.is_empty()
            );
            assert_recoverable((&g).into());
        }
    }

    // PolicyMemory uses enclosing payable deficit.
    for (bal, w, paying, quote, want) in [
        (3, false, false, None, 0),
        (3, true, true, Some(1), 1),
        (1, false, true, Some(2), 1),
        (0, false, true, Some(2), 0),
    ] {
        let mut g = fountain(bal, false, w);
        if paying {
            exec(&mut g, "cast 1; req; chk reason=Pay");
        }
        check_counter_prompt(&mut g, "storage", 0, bal, F_ID, F_TXT);
        assert_eq!(
            g.quote_mana_counter_removal(PlayerId(0)).unwrap(),
            quote.map(Into::into)
        );
        let ans = PolicyMemory::default()
            .choose_with_game(&g.prepared.catalog, Policy::Develop, &g.observe_seat(0), &g)
            .unwrap();
        assert!(matches!(ans, Answer::Number { value } if value == want.into()));
    }

    // White Knight payment: snapshot restore, 3 forged rejections, zero-count receipt, underpaid reversal vs exact pay.
    let mut g = fountain(2, true, false);
    let (turn, old_hist) = (g.turn().number, g.state.rules.history.clone());
    exec(&mut g, "cast 1; req; chk reason=Pay");
    assert!(
        mtg_core::mana_advice::payment_advice(&g.prepared.catalog, &g.observe_seat(0)).is_none()
    );
    check_counter_prompt(&mut g, "storage", 0, 2, F_ID, F_TXT);
    assert_eq!(
        g.quote_mana_counter_removal(PlayerId(0)).unwrap(),
        Some(2.into())
    );
    g = restore_snapshot(&g, &g.snapshot().unwrap());
    assert_eq!(
        g.quote_mana_counter_removal(PlayerId(0)).unwrap(),
        Some(2.into())
    );
    reject_forged(
        &g,
        |s| s["frame"]["activation"]["stage"] = json!("payment"),
        "",
    );

    let mut zero = g.fork();
    exec(&mut zero, "num 0; req; chk reason=Pay");
    let snap: Value = serde_json::from_str(&zero.snapshot().unwrap()).unwrap();
    let rec = &snap["state"]["frame"]["cast"]["mana_activations"][0];
    assert!(
        rec["counter_removal"] == json!({"count": "0", "event": null})
            && rec["cost_events"].as_array().unwrap().len() == 1
            && rec["credits"] == json!([])
    );
    exec(
        &mut zero,
        "pay -; req; chk reason=Priority; chk tap 0=n; chk ctr 0:storage=2",
    );
    assert_eq!(zero.state.rules.history, old_hist);

    let mut underpaid = g.fork();
    for (idx, (br, cnt)) in [(&mut underpaid, 1), (&mut g, 2)].into_iter().enumerate() {
        exec(br, &format!("num {cnt}; req; chk reason=OrderCosts"));
        if idx == 0 {
            reject_forged(
                br,
                |s| s["frame"]["activation"]["counter_count"] = json!("0"),
                "",
            );
        }
        exec(
            br,
            &format!("pick 0; req; chk reason=Pay; chk mana 0=W:{cnt},G:1"),
        );
        if idx == 0 {
            reject_forged(
                br,
                |s| {
                    s["frame"]["cast"]["mana_activations"][0]["counter_removal"]["count"] =
                        json!("3")
                },
                "",
            );
        }
        exec(br, "pay -; req; chk reason=Priority");
        assert_eq!(
            (br.turn().number, br.active_player()),
            (turn, Some(PlayerId(0)))
        );
    }
    exec(
        &mut g,
        "chk stack=1; pass 4; req; chk zone 1=B; chk ctr 0:storage=0; chk mana 0=G:1",
    );
    check(
        &underpaid,
        "stack=0; zone 1=H0; tap 0=n; ctr 0:storage=2; mana 0=-",
    );
    assert!(
        underpaid.state.rules.history == old_hist
            && underpaid.state.rules.pending_triggers.is_empty()
    );
    assert_recoverable((&underpaid).into());
}

const REEF: &str = record!("130a8cf5-1354-4d17-91c8-c073642eb3db");
const BAKU: &str = record!("f73f8eca-55fe-418f-a244-29ef82cfc47c");
const EXECUTIONER: &str = record!("6ff4ff67-ad08-447f-a112-1a071c1474a4");

#[test]
fn dreadship_reef_pays_one_after_announcing_x_and_splits_the_mana() {
    let mut g = setup(
        &[REEF],
        "any; profile=mana-production; 0B Dreadship Reef; 0B Swamp*3; 0L Plains*12; 1L Island*12; 2L Swamp*12; 3L Mountain*12",
    );
    exec(
        &mut g,
        "use 0 pay=1; to_main 0; use 0 pay=2; to_main 0; chk ctr 0:storage=2; mana 0; req; pick 1; req; chk reason=CounterRemovalCost; num 2; req; chk reason=Mana; restore; recover; mana 1; pay -; req; chk reason=ManaColor; cols U,B; req; chk reason=Priority; chk mana 0=U:1,B:1; chk ctr 0:storage=0; chk tap 0=n; chk tap 1=y",
    );
}

#[test]
fn petalmane_baku_adds_x_mana_of_one_color() {
    let mut g = setup(
        &[BAKU, EXECUTIONER],
        "any; profile=mana-production; 0B Petalmane Baku; 0H Hanged Executioner; 0B Plains*5; 0L Plains*12; 1L Island*12; 2L Swamp*12; 3L Mountain*12",
    );
    exec(
        &mut g,
        "play 1 pay=2..=4 prio; pass 4; opt y; settle_stack; chk ctr 0:ki=1",
    );
    // CR 106.1a: X = 0 adds no mana, so no color is chosen.
    for (x, color, mana) in [
        (0, "", "-"),
        (1, "req; chk reason=ManaColor; col G; ", "G:1"),
    ] {
        exec(
            &mut g.fork(),
            &format!(
                "mana 0; req; chk reason=CounterRemovalCost; num {x}; req; chk reason=Mana; mana 5; pay -; {color}req; chk reason=Priority; chk mana 0={mana}; chk ctr 0:ki={}",
                1 - x
            ),
        );
    }
}
