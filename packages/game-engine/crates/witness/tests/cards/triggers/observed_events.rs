//! Observed trigger events: Warstorm Surge departure power + forgeries, Sheoldred draws,
//! becoming-target on completed/reversed cast + forgeries, the targeting player (Thunderbreak),
//! the activating player (Harsh Mentor), untaps of your permanents and of the source
//! (Wake Thrasher, Servant of Tymaret), an opponent's mill (Lo and Li), surveils
//! (Dimir Spybug on an empty library, Whispering Snitch's first each turn),
//! Worthy Knight/Staff, Loyal Warhound per-opponent land count + departure, and Surrak
//! ferocious recheck. CR 115.1, 121.2, 603.2e, 605.1a, 701.17a, 701.25c-d, 701.26b, 509.3g, 601.2c, 603.4, 608.2h, 800.4a.
use super::*;
use mtg_witness::{check, exec, record, setup};

const WARSTORM_SURGE: &str = record!("42fb1a1c-ab3d-4cdc-a6ff-a591f7481583");
const SHEOLDRED: &str = record!("34f34409-326d-4994-a0ea-1a69aa278f03");
const THORN_LIEUTENANT: &str = record!("2b761ce6-4fb1-4f22-b51c-d9f25f62b39a");
const STORMCHASER_DRAKE: &str = record!("a9530416-d5fb-4ddd-ae6f-0eefb9f276c5");
const THUNDERBREAK_REGENT: &str = record!("bb04f927-0348-4a14-9e74-381f18083f6a");
const HARSH_MENTOR: &str = record!("168336e2-d795-4b75-bf21-ce128b0dd7b0");
const SCAVENGING_OOZE: &str = record!("1ff25f67-36a7-4cfa-a2b1-2135b5b6fb67");
const WAKE_THRASHER: &str = record!("f2d1e991-e13a-43c7-85aa-d53dd14822e6");
const SERVANT_OF_TYMARET: &str = record!("1ea5a8c2-d8c4-4028-b1fe-9951514ea882");
const LO_AND_LI: &str = record!("b5018037-cf4e-46d2-86c3-fb8eec6e44d1");
const DIMIR_SPYBUG: &str = record!("3bb7041c-4f3e-4123-9181-3442ea0c98e8");
const WHISPERING_SNITCH: &str = record!("b6836023-4475-415e-9671-980d9eb6e762");
const GALLIFREY_COUNCIL_CHAMBER: &str = record!("26e4b49e-77e7-41d9-94c5-924669a82591");
const CONSIDER: &str = record!("4c9bcba6-87b5-4fb3-97ee-6fe5b739337d");
const WORTHY_KNIGHT: &str = record!("37733e29-3ade-4bfd-89c9-efd13b548a53");
const STAFF: &str = record!("fc71710a-8294-4370-89da-7ab1c2b38d19");
const LOYAL_WARHOUND: &str = record!("cc6a83c7-e645-4a53-9550-be79b42cd851");
const SURRAK: &str = record!("fa56a5fa-ef96-404c-8fb6-d1f5fcebb52e");
const RUNIC_ARMASAUR: &str = record!("48e8ae59-a234-498e-9dae-bac8d1424ea5");
const FLOURISHING_FOX: &str = record!("44add927-4e6b-408e-907f-6a665add8b16");

#[test]
fn observed_events_warstorm_forgeries_draws_becoming_target_warhound_and_surrak() {
    let mut g = setup(
        &[WARSTORM_SURGE],
        "0B Warstorm Surge; 0H Grizzly Bears; 0H Giant Growth; 0B Forest*3; 1H Regress; 1B Island*3; 0B Grizzly Bears; libs Island*6",
    );
    exec(&mut g, "play 1 pay=3,4 prio; choice; t p1; req");
    let ent = g.obj(1);
    assert!(triggered(&g));
    assert_forgery_rejected(
        &g,
        dup_trigger(&g, g.state.rules.stack.len() - 1),
        "duplicate trigger occurrence",
    );

    let mut bad_c = snap(&g);
    bad_c.state.rules.stack.last_mut().unwrap().controller = PlayerId(1);
    assert_forgery_rejected(&g, bad_c, "snapshot trigger event witness invariant");

    let mut bad_s = snap(&g);
    let StackKind::Triggered { binding, .. } =
        &mut bad_s.state.rules.stack.last_mut().unwrap().kind
    else {
        unreachable!()
    };
    let mut w = serde_json::to_value(&*binding).unwrap();
    w["objects"]["subject"]["facts"]["object"] = serde_json::to_value(g.obj(10)).unwrap();
    *binding = serde_json::from_value(w).unwrap();
    assert_forgery_rejected(&g, bad_s, "invalid triggered event object facts");

    exec(&mut g, "play 2 t=1 pay=5 prio");
    drive(&mut g, &[], |g| {
        g.state.rules.stack.len() == 1 && triggered(g)
    });
    exec(&mut g, "pass; play 6 t=1 pay=7,8,9 prio");
    drive(&mut g, &[], |g| {
        g.state.rules.stack.len() == 1 && triggered(g)
    });
    assert_ne!(g.obj(1), ent);
    exec(&mut g, "restore; settle");
    check(&g, "life 1=35");

    for (seat, life) in [(0, 42), (1, 34)] {
        let mut g = setup(
            &[SHEOLDRED],
            "0B Sheoldred, the Apocalypse; 0H Sign in Blood; 0B Swamp*2; libs Island*6",
        );
        exec(&mut g, &format!("play 1 t=p{seat} pay=2,3 prio"));
        drive(&mut g, &[], |g| {
            g.state.rules.stack.len() == 2 && triggered(g)
        });
        exec(&mut g, "restore; settle");
        check(&g, &format!("life {seat}={life}; hand {seat}=2"));
    }

    for complete in [false, true] {
        let mut g = setup(
            &[THORN_LIEUTENANT, STORMCHASER_DRAKE],
            "1B Thorn Lieutenant; 0B Stormchaser Drake; 0H Lightning Bolt; 0H Giant Growth; 0B Mountain; 0B Forest; libs Island*6",
        );
        exec(&mut g, "cast 2; t 0; req; restore");
        for (fld, val, err) in [
            (
                "source/controller",
                serde_json::json!(0),
                "target announcement witness invariant",
            ),
            (
                "deed/proof/target/is_spell",
                serde_json::json!(false),
                "target announcement witness invariant",
            ),
        ] {
            let mut f = snap(&g);
            let top = f.state.rules.stack.last_mut().unwrap();
            let mut w = serde_json::to_value(&*top).unwrap();
            *w.pointer_mut(&format!("/target_triggers/0/{fld}")).unwrap() = val;
            *top = serde_json::from_value(w).unwrap();
            assert_forgery_rejected(&g, f, err);
        }
        exec(
            &mut g,
            if complete {
                "pay 4; settle"
            } else {
                "pay -; settle"
            },
        );
        check(&g, &format!("tok 1={}", usize::from(complete)));
        let h0 = g.hand_cards(0).len();
        exec(&mut g, "play 3 t=1 pay=5 check");
        assert_eq!(g.hand_cards(0).len(), h0);
    }

    mtg_witness::run(
        &[STAFF, WORTHY_KNIGHT],
        "0B Staff of the Flame Magus; 0B Worthy Knight; 0H Worthy Knight; 0H Lightning Bolt; 0B Plains*2; 0B Mountain; 0H Mountain; libs Island*6",
        "play 2 pay=4,5 check; play 3 t=p1 pay=6 check; land 7; settle",
        "tok 0=1; life 0=42",
    );
    mtg_witness::run(
        &[THUNDERBREAK_REGENT],
        "0B Thunderbreak Regent; 1H Lightning Bolt; 1B Mountain; libs Island*6",
        "pass; play 1 t=0 pay=2 prio; restore; settle",
        "life 1=37; life 0=40; dmg 0=3",
    );
    // An opponent's non-mana activation of a permanent, paid with a mana
    // ability, triggers once and binds the activating player (CR 605.1a).
    mtg_witness::run(
        &[HARSH_MENTOR, SCAVENGING_OOZE],
        "0B Harsh Mentor; 1B Scavenging Ooze; 1B Forest; 0G Grizzly Bears; libs Island*6",
        "pass; act 1; t 3; pay 2; restore; settle",
        "life 1=39; life 0=40; zone 3=E",
    );
    // A typed source names a permanent (CR 109.2): cycling a creature card
    // from hand is not an ability of a creature; the Ooze's is.
    mtg_witness::run(
        &[RUNIC_ARMASAUR, FLOURISHING_FOX, SCAVENGING_OOZE],
        "0B Runic Armasaur; 1H Flourishing Fox; 1B Plains; 1B Scavenging Ooze; 1B Forest; 0G Grizzly Bears; libs Island*6",
        "pass; use 1 pay=2 check; settle; pass; act 3; t 5; pay 4; to_choice; flag y; settle",
        "hand 0=1; zone 5=E",
    );
    // Each permanent you control that untaps is its own event; one that
    // entered untapped never became untapped (CR 603.2e, 701.26b).
    mtg_witness::run(
        &[WAKE_THRASHER],
        "0B Wake Thrasher; 0H Grizzly Bears; 0B Forest*2; libs Island*6",
        "play 1 pay=2,3; settle; to_main 1; to_main 0",
        "pt 0=3/3; tap 2=n; tap 3=n",
    );
    // The source's own untap after it attacked.
    mtg_witness::run(
        &[SERVANT_OF_TYMARET],
        "0B Servant of Tymaret; libs Island*6",
        "atk 0->1; to_main 1; to_main 0",
        "life 1=38; life 2=39; life 3=39; life 0=43",
    );
    // An opponent's mill of four cards is one event.
    mtg_witness::run(
        &[LO_AND_LI],
        "0B Lo and Li, Royal Advisors; 0B Swamp*3; libs Island*6",
        "act 0; hyb B; t p1; pay 1,2,3; settle; restore",
        "ctr 0:+1=1; gy 1=4; lib 1=2",
    );
    // Surveil 1 of an empty library still completes.
    mtg_witness::run(
        &[DIMIR_SPYBUG, GALLIFREY_COUNCIL_CHAMBER],
        "empty; 0B Dimir Spybug; 0H Gallifrey Council Chamber; 1L Island",
        "land 1; settle",
        "ctr 0:+1=1",
    );
    // Only the first surveil each turn, counted across a recovery.
    mtg_witness::run(
        &[WHISPERING_SNITCH, CONSIDER],
        "0B Whispering Snitch; 0H Consider*2; 0B Island*2; libs Island*6",
        "cast 1; pay 3; choice; pickc -; settle; recover; cast 2; pay 4; choice; pickc -; settle",
        "life 1=39; life 2=39; life 3=39; life 0=41",
    );

    for (extra, ahead) in [("", false), ("; 1B Island", true)] {
        let mut g = setup(
            &[LOYAL_WARHOUND],
            &format!(
                "seed=8; 0H Loyal Warhound; 0B Plains*2; 1B Island*2; 2B Island*2; 0L Plains{extra}"
            ),
        );
        exec(&mut g, "play 0 pay=1,2 prio");
        drive(&mut g, &[], |g| {
            triggered(g) || g.state.rules.stack.is_empty()
        });
        let src = g.obj(0);
        assert_eq!(triggered(&g), ahead);
        if ahead {
            assert_restorable(&g);
            let mut f = snap(&g);
            let StackKind::Triggered {
                match_condition, ..
            } = &mut f.state.rules.stack[0].kind
            else {
                unreachable!()
            };
            // Each opponent's count below the bound it is compared with.
            for (at, o) in (0..).zip(&mut match_condition.as_mut().unwrap().observed) {
                if let Observed::Value(n) = o {
                    *n = at.into();
                }
            }
            assert_forgery_rejected(&g, f, "invalid trigger match condition proof");
            let mut left = g.fork();
            exec(&mut left, "concede 1; restore; settle");
            check(&left, "zone 7=L0");
            assert_eq!(intervening(&left, src), [(true, true), (false, false)]);
            exec(&mut g, "choice; pickc 7; settle");
            check(&g, "zone 7=B; tap 7=y");
            assert_eq!(intervening(&g, src), [(true, true), (false, true)]);
        } else {
            check(&g, "zone 7=L0");
            assert_eq!(intervening(&g, src), [(true, false)]);
        }
        g.checked_recoverable();
    }

    for (extra, ok) in [("", false), ("; 0B Grizzly Bears", true)] {
        let mut g = setup(
            &[SURRAK],
            &format!(
                "any; 0B Surrak, the Hunt Caller; 0B Grizzly Bears; 0H Unsummon; 0B Island; 1B Grizzly Bears{extra}; libs Island*6"
            ),
        );
        let surrak = g.obj(0);
        if ok {
            exec(
                &mut g,
                "to_choice; chk step=BeginCombat; t 1; restore; play 2 t=5 pay=3 check",
            );
        } else {
            exec(&mut g, "to BeginCombat");
        }
        assert_eq!(
            intervening(&g, surrak),
            if ok {
                vec![(true, true), (false, false)]
            } else {
                vec![(true, false)]
            }
        );
        g.checked_recoverable();
    }
}
