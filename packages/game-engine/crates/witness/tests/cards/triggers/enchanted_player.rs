//! CR 303.4m, 603.2, 113.7a: the Aura's player at observation and during continuous effects.
use super::*;
use mtg_sim::policy::{Policy, Strategy};

#[test]
fn enchanted_player() {
    const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
    const TOME: &str = record!(witness_only "5480f855-80b7-45c7-94a9-071c7b5d5ccf");
    const TRESPASS: &str = record!(witness_only "2769751d-ca67-4d6e-93c9-9587367ae8ab");
    const PREY: &str = record!(witness_only "7971a2a6-f89f-46a5-9008-96cfa49de41a");
    const HOLD: &str = record!(witness_only "7194cf15-69fc-46f0-987a-2cea8b498f50");
    const HUNT: &str = record!(witness_only "cc6f2b79-8fcd-4542-904b-943c7493b8ad");
    const VERBOSITY: &str = record!("c6f76fa7-095e-4bfe-a38c-5c4531880880");

    for (cards, board, script, expected) in [
        (
            &[TOME][..],
            "0H Curse of the Bloody Tome; 0B Island*3",
            "play 0 t=p1 pay=1,2,3; to_main 1; chk gy 1=2; to_main 2",
            "gy 1=2; gy 2=0",
        ),
        (
            &[TRESPASS, DISENCHANT],
            "0H Trespasser's Curse; 0B Swamp*2; 0H Disenchant; 0B Plains*2; 1H Grizzly Bears; 1B Forest*2; 2H Grizzly Bears; 2B Forest*2",
            "play 0 t=p1 pay=1,2; to_main 2; play 9 pay=10,11; chk life 2=40; chk life 0=40; to_main 1; play 6 pay=7,8 prio; pass 4; req; pass 3; play 3 t=0 pay=4,5 prio; pass 4; req; chk zone 0=G0; chk stack=1; chk reads 2=controller_of_event_object:p1; recover; settle",
            "life 0=41; life 1=39",
        ),
        (
            &[PREY],
            "0H Curse of Stalked Prey; 0B Mountain*2; 0B Grizzly Bears*2",
            "play 0 t=p1 pay=1,2; atk 3->1,4->2; to CombatDamage; req; chk reads 1=dealt_damage:3; to EndCombat",
            "ctr 3:+1=1; ctr 4:+1=0",
        ),
        (
            &[VERBOSITY],
            "0H Curse of Verbosity; 0B Island*3; 2B Grizzly Bears",
            "play 0 t=p1 pay=1,2,3; to_main 2; chk hand 2=1; atk 4->1; settle",
            "hand 0=1; hand 2=2",
        ),
        // CR 101.4, 508.3b: each opponent attacking that player.
        (
            &[record!(witness_only "b6689782-08d8-48e1-a05d-cd040dfe85bc")],
            "0H Curse of Bounty; 0B Forest*2; 2B Grizzly Bears",
            "play 0 t=p1 pay=1,2; to_main 2; atk 3->1; settle",
            "tap 3=n; tap 1=y",
        ),
        (
            &[HOLD, HUNT, DISENCHANT],
            "0H Curse of Death's Hold; 0H Curse of the Nightly Hunt; 1B Grizzly Bears; 2B Grizzly Bears; 0B Swamp*5; 0B Mountain*3; 0H Disenchant*2; 0B Plains*4",
            "play 0 t=p1 pay=4..=8; play 1 t=p1 pay=9,10,11; to_main 1; to Attackers; chk offer_slot 0=1..1; atk 2->3; to_main 2; to Attackers; chk offer_slot 0=0..1",
            "pt 2=1/1; pt 3=2/2",
        ),
    ] {
        let mut g = setup(cards, board);
        let visible_power = |g: &Game| {
            g.observe_seat(0)
                .view
                .objects
                .into_iter()
                .find(|o| o.zone == Zone::Battlefield && o.controller == PlayerId(1))
                .unwrap()
                .characteristics
                .unwrap()
                .power
                .unwrap()
        };
        if cards.contains(&HOLD) {
            assert_eq!(visible_power(&g), 2.into());
        }
        exec(&mut g, script);
        check(&g, expected);
        if cards.contains(&HOLD) {
            assert_eq!(visible_power(&g), 1.into());
            exec(
                &mut g,
                "atk -; to_main 0; play 12 t=0 pay=14,15; play 13 t=1 pay=16,17; to_main 1; to Attackers",
            );
            check(&g, "offer_slot 0=0..1");
            assert_eq!(visible_power(&g), 2.into());
        }
        g.checked_recoverable();
    }
}

/// A Curse that only helps whoever attacks its player goes to an opponent.
#[test]
fn a_bot_curses_an_opponent() {
    let mut g = setup(
        &[record!("dc66dbed-f979-4ad1-b5f9-08538886167f")],
        "0H Curse of Shallow Graves; 0B Swamp*3",
    );
    exec(&mut g, "cast 0");
    let d = g.req();
    assert!(matches!(d.reason, Reason::Targets { .. }));
    let prepared = g.prepared.clone();
    let answer = Strategy::new(&prepared.catalog, Policy::Develop)
        .choose_with_game(&g.observe_seat(0), &g)
        .unwrap();
    let own = Candidate::Player {
        player: PlayerId(0),
    };
    assert_ne!(answer, d.pick_one(&own).unwrap());
}
