//! Conditional land entry, entry counters, shockland life offers, and hand-reveal lands.
//! CR 614.1c, 614.12, 701.20a, 702.73a, 800.4a.
use super::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const GLACIAL_FORTRESS: &str = record!("027dd013-baa7-4111-b3c9-f4d1414e9c45");
const SEA_OF_CLOUDS: &str = record!("672e190d-8ea0-4a2e-b74f-5d35304631e4");
const SEACHROME_COAST: &str = record!("9e7a240d-dc33-47ac-9f17-77fab4c1c340");
const DESERTED_BEACH: &str = record!("f0ec8681-da50-466b-8cdd-1dc710deccd9");
const FAITHFUL_WATCHDOG: &str = record!("139fb542-89fd-4b9e-87e6-ec925bcca93a");
const HALLOWED_FOUNTAIN: &str = record!("f1750962-a87c-49f6-b731-02ae971ac6ea");
const FLICKERWISP: &str = record!("b23a3d30-6b8e-4aad-890f-db0c3af43ace");
const PORT_TOWN: &str = record!("458d2b12-f578-4392-98d3-c3bc83f316c4");
const GILT_LEAF_PALACE: &str = record!("85573a3d-2993-491a-8f8d-bbdb844fa84e");
const TURBULENT_CRATER: &str = record!("e86a0b64-fe4a-4ea8-99e8-35860dbac765");
const WOODLAND_CHANGELING: &str = record!("338f0ab6-f744-4e5a-a358-05e71b93758d");
const MURMURING_BOSK: &str = record!("42b9d383-3fe2-4fc8-ab86-f80a288d502b");

/// CR 614.1c/12, 701.20a, 702.73a, 800.4a: check/fast/slow/crowd/opponents-lands, Watchdog entry
/// counters, Hallowed Fountain shockland offer, and Port Town / Gilt-Leaf Palace private reveals.
#[test]
fn conditional_entry_counters_shockland_and_hand_reveals() {
    let two = "concede 3; concede 2; land 0; req";
    let three = "concede 3; land 0; req";
    for (rec, board, script, tap) in [
        (GLACIAL_FORTRESS, "0H Glacial Fortress", two, "y"),
        (GLACIAL_FORTRESS, "0H Glacial Fortress; 0B Plains", two, "n"),
        (SEACHROME_COAST, "0H Seachrome Coast; 0B Forest*2", two, "n"),
        (SEACHROME_COAST, "0H Seachrome Coast; 0B Forest*3", two, "y"),
        (DESERTED_BEACH, "0H Deserted Beach; 0B Forest", two, "y"),
        (DESERTED_BEACH, "0H Deserted Beach; 0B Forest*2", two, "n"),
        (SEA_OF_CLOUDS, "0H Sea of Clouds", two, "y"),
        (SEA_OF_CLOUDS, "0H Sea of Clouds", three, "n"),
        (
            TURBULENT_CRATER,
            "0H Turbulent Crater; 1B Swamp*4; 2B Swamp*4",
            three,
            "n",
        ),
        (
            TURBULENT_CRATER,
            "0H Turbulent Crater; 1B Swamp*4; 2B Swamp*3",
            three,
            "y",
        ),
        (
            TURBULENT_CRATER,
            "0H Turbulent Crater; 0B Forest*8; 1B Swamp*3",
            three,
            "y",
        ),
    ] {
        let mut g = setup(&[rec], board);
        exec(&mut g, script);
        check(&g, &format!("tap 0={tap}"));
        g.checked_recoverable();
    }

    run_cases(&[(
        "Faithful Watchdog enters as 3/3 with three +1/+1 counters",
        &[FAITHFUL_WATCHDOG],
        "0H Faithful Watchdog; 0B Forest; 0B Plains",
        "play 0 pay=1,2 check",
        "zone 0=B; ctr 0:+1=3; pt 0=3/3",
    )]);

    for (life, flag, tap, fin) in [
        (20, Some("accept"), "n", 18),
        (20, Some("decline"), "y", 20),
        (1, None, "y", 1),
    ] {
        let mut g = setup(
            &[HALLOWED_FOUNTAIN],
            &format!("life 0={life}; 0H Hallowed Fountain"),
        );
        let hand = g.obj(0);
        exec(&mut g, "land 0");
        if let Some(f) = flag {
            assert_eq!(g.req().reason, Reason::OptionalEffect);
            check(&g, "zone 0=H0");
            exec(&mut g, "restore; recover; concede 3");
            assert_eq!(g.req().reason, Reason::OptionalEffect);
            exec(&mut g, &format!("flag {f}; req"));
        } else {
            assert_ne!(g.req().reason, Reason::OptionalEffect);
        }
        assert_ne!(g.obj(0), hand);
        check(&g, &format!("tap 0={tap}; life 0={fin}"));
        g.checked_recoverable();
    }

    // CR 603.7c: a delayed return pauses for the offer with the land it took.
    run_cases(&[(
        "a returning shockland is still the one Flickerwisp exiled",
        &[HALLOWED_FOUNTAIN, FLICKERWISP],
        "0H Flickerwisp; 0B Plains*3; 0B Hallowed Fountain",
        "cast 0; pay 1..=3; to_choice; t 4; settle; chk zone 4=E; to End; to_choice; chk reason=OptionalEffect; recover; flag accept; settle",
        "zone 4=B; tap 4=n; life 0=38",
    )]);

    // Hand-reveal lands: private ask (Decline, subject, matches); 701.20a reveal at each seat's land.
    for (rec, land, hand, offered, reveal) in [
        (
            PORT_TOWN,
            "Port Town",
            &["Plains", "Island", "Forest"][..],
            &["Plains", "Island"][..],
            true,
        ),
        (PORT_TOWN, "Port Town", &["Forest"][..], &[][..], false),
        (
            GILT_LEAF_PALACE,
            "Gilt-Leaf Palace",
            &["Llanowar Elves"][..],
            &["Llanowar Elves"][..],
            false,
        ),
        (
            MURMURING_BOSK,
            "Murmuring Bosk",
            &["Woodland Changeling"][..],
            &["Woodland Changeling"][..],
            true,
        ),
    ] {
        let extra: String = hand.iter().map(|c| format!("; 0H {c}")).collect();
        let mut g = setup(
            &[rec, WOODLAND_CHANGELING],
            &format!("any; 0H {land}{extra}"),
        );
        let obj = g.obj(0);
        exec(&mut g, "land 0");
        let d = g.req();
        assert_eq!(d.reason, Reason::OptionalEffect);
        let cards: Vec<_> = offered
            .iter()
            .map(|n| g.obj(1 + hand.iter().position(|c| c == n).unwrap() as u32))
            .collect();
        let mut want = vec![
            Candidate::Flag {
                flag: Flag::Decline,
            },
            Candidate::Object { object: obj },
        ];
        want.extend(cards.iter().map(|&object| Candidate::Object { object }));
        assert_eq!(d.candidates, want);
        let Shape::Pick { slots, .. } = &d.shape else {
            panic!()
        };
        let view = crate::checked_decision_labels(&g, &d)
            .decision_context
            .unwrap();
        assert!(view.empty.is_none() && view.candidates[1].verb.is_none());
        assert!(view.candidates[2..].iter().all(|card| card.verb.is_some()));
        assert!(g.observe_seat(1).decision_context.is_none());
        let allowed: Vec<u32> = std::iter::once(0).chain(2..want.len() as u32).collect();
        assert!(
            slots[0].subject == Some(1)
                && slots[0].allowed == allowed
                && g.observe_seat(1).decision.is_none()
        );
        check(&g, "zone 0=H0");
        exec(&mut g, "restore; recover");
        let pick = if reveal {
            Candidate::Object {
                object: *cards.last().unwrap(),
            }
        } else {
            Candidate::Flag {
                flag: Flag::Decline,
            }
        };
        g.reply(&d, d.pick_one(&pick).unwrap());
        let reveals = g.advance_reveals();
        assert!(g.obj(0) != obj && g.state.rules.turn.lands_played == 1);
        check(
            &g,
            &format!("zone 0=B; tap 0={}", if reveal { "n" } else { "y" }),
        );
        let known: Vec<_> = offered
            .last()
            .filter(|_| reveal)
            .map(|n| (PlayerId(0), oracle_id(&g.prepared.catalog, n).to_owned()))
            .into_iter()
            .collect();
        assert_eq!(g.observe_seat(1).view.known_searched_hand, known);
        for (seat, got) in reveals.into_iter().enumerate() {
            let mut view = g.observe_seat(seat as u8).view.objects.into_iter();
            let on_table = view.find(|o| o.zone == Zone::Battlefield).map(|o| o.handle);
            let hand = Zone::Hand { owner: PlayerId(0) };
            let want = known
                .iter()
                .map(|(p, id)| (*p, hand, vec![id.clone()], on_table.clone(), false));
            assert!(got.into_iter().eq(want), "{seat}");
        }
        g.checked_recoverable();
    }
    let mut g = setup(&[MURMURING_BOSK], "0B Murmuring Bosk*2");
    exec(
        &mut g,
        "mana 0; pick 0; req; chk mana 0=G:1; chk life 0=40; mana 1; pick 1; col W; req; chk mana 0=W:1,G:1; chk life 0=39",
    );
}

/// CR 614.12, 702.33d: what a permanent asks as it enters is read off the
/// board before it, without anything that enters with it.
#[test]
fn what_an_entering_permanent_asks_is_read_before_it_enters() {
    run_cases(&[
        (
            "Two lands that enter together do not count each other",
            &[
                record!(witness_only "f451b8f0-1ff5-4e8d-9f30-9352d83ed687"), // Den of the Bugbear
                record!(witness_only "08cb8a30-9cb4-4517-bee5-8848aa60d1a2"), // Zuran Orb
                record!("2fbb6703-3517-4117-9ca4-45e90a6216ce"),              // Faith's Reward
                record!("d3a0b660-358c-41bd-9cd2-41fbf3491b1a"),              // Birds of Paradise
            ],
            "any; 0B Den of the Bugbear*2; 0B Zuran Orb; 0B Forest; 0B Birds of Paradise; 0B Sol Ring*2; 0H Faith's Reward; 0H Den of the Bugbear",
            "act 2; pickc 0; act 2; pickc 1; settle_stack; chk zone 0=G0; chk zone 1=G0; cast 7; mana 4; col W; pay 5,6; settle_stack; chk zone 7=G0; chk zone 0=B; chk zone 1=B; chk tap 0=n; chk tap 1=n; land 8; req; chk zone 8=B",
            "tap 8=y",
        ),
        (
            "A kicked one counts the opponents' nonbasic lands",
            &[
                record!(witness_only "f54111c8-9c20-4a73-a7c4-24d216e7de07"), // Myriad Construct
                SEACHROME_COAST,
            ],
            "any; 0H Myriad Construct*2; 0B Forest*11; 0B Seachrome Coast; 1B Seachrome Coast*2; 1B Forest; 2B Seachrome Coast",
            "cast 0; add_cost kicker; pay 2..=8; settle_stack; cast 1; add_cost -; pay 9..=12; settle_stack",
            "pt 0=7/7; pt 1=4/4",
        ),
        (
            "Eternity Vessel enters with its controller's life total",
            &[record!(witness_only "c8fa1319-6623-4999-acb5-a5e15e6d868c")],
            "any; 0H Eternity Vessel; 0B Forest*6",
            "cast 0; pay 1..=6; settle_stack",
            "ctr 0:charge=40",
        ),
    ]);
}
