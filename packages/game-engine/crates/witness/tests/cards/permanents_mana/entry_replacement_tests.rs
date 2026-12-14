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
const PORT_TOWN: &str = record!("458d2b12-f578-4392-98d3-c3bc83f316c4");
const GILT_LEAF_PALACE: &str = record!("85573a3d-2993-491a-8f8d-bbdb844fa84e");
const TURBULENT_CRATER: &str = record!("e86a0b64-fe4a-4ea8-99e8-35860dbac765");
const WOODLAND_CHANGELING: &str = record!("338f0ab6-f744-4e5a-a358-05e71b93758d");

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

    // Hand-reveal lands: always ask privately, offer Decline + subject + matching cards, publish only reveal.
    for (rec, land, hand, offered, reveal) in [
        (
            PORT_TOWN,
            "Port Town",
            &["Island", "Forest"][..],
            &["Island"][..],
            true,
        ),
        (
            PORT_TOWN,
            "Port Town",
            &["Plains", "Island"][..],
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
            GILT_LEAF_PALACE,
            "Gilt-Leaf Palace",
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
        let (_, events) = g.advance_with_table_events(Budget::unlimited());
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
        // CR 701.20a: every seat sees the reveal, sourced at its own battlefield handle.
        for (seat, events) in events.iter().enumerate() {
            let mut view = g.observe_seat(seat as u8).view.objects.into_iter();
            let source = view.find(|o| o.zone == Zone::Battlefield).map(|o| o.handle);
            let want = known
                .iter()
                .map(|(player, id)| VisibleTableEvent::Revealed {
                    player: *player,
                    from: Zone::Hand { owner: *player },
                    cards: vec![id.clone()],
                    source: source.clone(),
                });
            let got = events
                .iter()
                .filter(|e| matches!(e, VisibleTableEvent::Revealed { .. }));
            assert!(got.cloned().eq(want), "{seat}: {events:?}");
        }
        g.checked_recoverable();
    }
}
