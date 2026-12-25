//! CR 401.4, 608.2c-d, 701.20a/e: prefix look/reveal choices and private top/bottom order.
use super::*;

const COLLECTED_COMPANY: &str = record!("0bbcb563-09b3-499d-a9cc-3a6d7501dd81");
const FORBIDDEN_ALCHEMY: &str = record!("66d65cda-e3d1-4a00-8ff3-c6d5ef0ab0c1");
const DIABOLIC_VISION: &str = record!("6b7b1a71-812d-4ff5-b38b-94d1cf634143");
const COURT_HUSSAR: &str = record!("74fedfc4-3eb7-4845-9d3e-9d5243a0062a");
const NESSIAN_WANDERER: &str = record!("45703364-660a-4e73-a467-5ee47d936c1a");
const SEAL_OF_PRIMORDIUM: &str = record!("f14dbb39-c9f9-4f64-b22a-38dba28f5b1e");
const URZAS_ARMOR: &str = record!("e5fa232a-c8f2-4532-88bf-60d1223181b0");
const IZZET_SIGNET: &str = record!("2fda4fe7-8b0c-489c-a000-6d358e614e34");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
const MUZZIO: &str = record!("fc2768a5-621b-48de-9160-4dbaeddb3de1");
const ICON_OF_ANCESTRY: &str = record!("2b4973cc-83b0-4986-a19e-b4252706527e");
const GENESIS_ULTIMATUM: &str = record!("06f42f49-32f0-413b-8437-b8efa4d647c2");
const AETHERWORKS_MARVEL: &str = record!("470ec98e-120c-446d-ade6-7d80aa836b55");
const AETHERTIDE_WHALE: &str = record!("53b2c8f2-db9a-4ab0-a4e8-17385b2fa3bd");
const EXPRESSIVE_ITERATION: &str = record!("c7aecca5-2f67-4245-ab2d-e723d8b23a67");
const KAALIA: &str = record!("6307ec34-bef6-4ac6-a363-f9bef0d03b3b");
const WOODLAND_CHANGELING: &str = record!("338f0ab6-f744-4e5a-a358-05e71b93758d");
const SUDDEN_RECLAMATION: &str = record!("c34dec60-031a-4cd3-b2e5-db7a02a34d96");

#[test]
fn prefix_choice_table_scenarios() {
    run_cases(&[
        (
            "collected company filters mv<=3 and orders rest on bottom",
            &[COLLECTED_COMPANY],
            "profile=r4-library-witness; empty; 0H Collected Company; 0B Forest*4; 0L Grizzly Bears; 0L Colossal Dreadmaw; 0L Llanowar Elves; 0L Forest; 0L Storm Crow; 0L Lightning Bolt; 0L Island",
            "play 0 pay=1..=4 prio; choice; chk reason=0:ChooseInspected; chk offer_objs=5,7,9; chk offer_to=battlefield; chk offer_slot 0=0..2; chk private 0=6; recover; pickc 5,9; choice; chk reason=0:OrderLibraryBottom; chk private 0=4; recover; orderc 10,8,6,7; settle",
            "zone 5=B; zone 9=B; lib_order 0=11,10,8,6,7",
        ),
        (
            "court hussar trigger order then bottom order",
            &[COURT_HUSSAR],
            "profile=r4-library-witness; empty; 0H Court Hussar; 0B Island*3; 0L Forest; 0L Grizzly Bears; 0L Lightning Bolt; 0L Island",
            "play 0 pay=1..=3 prio; choice; chk reason=0:OrderTriggers; chk offer_count=2; order 0,1; choice; chk reason=0:ChooseInspected; chk offer_count=3; chk offer_slot 0=1..1; chk private 0=3; pickc 5; choice; chk reason=0:OrderLibraryBottom; orderc 4,6; settle",
            "zone 5=H0; lib_order 0=7,4,6",
        ),
        (
            "nessian wanderer puts the land it picked into hand",
            &[NESSIAN_WANDERER, SEAL_OF_PRIMORDIUM],
            "empty; 0H Seal of Primordium; 0B Nessian Wanderer; 0B Forest*2; 0L Grizzly Bears; 0L Island; 0L Storm Crow; 0L Plains",
            "play 0 pay=2,3 prio; choice; chk reason=0:ChooseInspected; chk offer_objs=5; chk offer_slot 0=0..1; chk private 0=3; recover; pickc 5; settle",
            "zone 5=H0; lib_order 0=7,4,6",
        ),
        (
            "expressive iteration offers each card once and lets the exiled land be played this turn",
            &[EXPRESSIVE_ITERATION],
            "0H Expressive Iteration; 0B Island; 0B Mountain; 0L Storm Crow; 0L Grizzly Bears; 0L Forest; 0L Plains",
            "play 0 pay=1,2 prio; choice; chk offer_objs=3,4,5; chk offer_to=hand; chk private 0=3; pickc 3; choice; chk offer_objs=4,5; chk private 0=2; pickc 4; choice; chk offer_objs=5; pickc 5; settle; chk zone 3=H0; chk lib_order 0=6,4; chk zone 5=E; chk can_land 5=y; to_turn 1; to_turn 0; to_main 0",
            "zone 5=E; can_land 5=n",
        ),
        (
            "expressive iteration on two cards exiles nothing",
            &[EXPRESSIVE_ITERATION],
            "0H Expressive Iteration; 0B Island; 0B Mountain; 0L Storm Crow; 0L Grizzly Bears",
            "play 0 pay=1,2 prio; choice; pickc 3; choice; chk offer_objs=4; pickc 4; settle",
            "zone 3=H0; lib_order 0=4; exile=0",
        ),
        (
            // CR 608.2d: a changeling fills whichever slot is left, and the
            // others see neither what was picked nor that nothing more fits.
            "two filters in one pick each take a card of their own",
            &[KAALIA, WOODLAND_CHANGELING],
            "any; empty; 0H Kaalia, Zenith Seeker; 0B Plains; 0B Mountain; 0B Swamp; 0L Woodland Changeling*2; 0L Forest*4; 1L Forest",
            "cast 0; pay 1,2,3; pass 8; req; chk reason=0:ChooseInspected; chk offer_objs=4,5; chk offer_slot 0=0..1; chk private 0=6; recover; \
             pickc 4; req; chk offer_objs=5; chk choosing 1=0,0,0; recover; pickc 5; req; chk offer_count=0; chk private 0=6; pick -; settle",
            "zone 4=H0; zone 5=H0; hand 0=2; lib 0=4",
        ),
        (
            // CR 609.3: a required pick goes on while a card still fits.
            "a required pick of two filters takes both when it can",
            &[SUDDEN_RECLAMATION],
            "any; empty; 0H Sudden Reclamation; 0B Forest*4; 0L Forest*2; 0L Storm Crow*2; 1L Forest",
            "cast 0; pay 1..=4; to_choice; chk offer_slot 0=1..1; pickc 7; req; chk offer_objs=5,6; chk offer_slot 0=1..1; recover; pickc 5; settle",
            "zone 7=H0; zone 5=H0; zone 6=G0; zone 8=G0",
        ),
        (
            "muzzio counts your artifacts as the ability resolves, once",
            &[
                MUZZIO,
                SEAL_OF_PRIMORDIUM,
                URZAS_ARMOR,
                IZZET_SIGNET,
                ORNITHOPTER,
            ],
            "any; empty; 0B Muzzio, Visionary Architect; 0B Seal of Primordium; 0B Island*4; 0B Urza's Armor; 0B Izzet Signet; 0L Storm Crow; 0L Ornithopter; 0L Ornithopter; 0L Island",
            "act 0; pay 2..=5; use 1 t=6 prio; choice; chk zone 6=G0; chk reason=0:ChooseInspected; chk private 0=2; chk offer_objs=9; chk offer_slot 0=0..1; recover; pickc 9; settle",
            "zone 9=B; lib_order 0=10,11,8",
        ),
        (
            "icon of ancestry offers its chosen type and shows only the pick",
            &[ICON_OF_ANCESTRY],
            "empty; 0H Icon of Ancestry; 0B Forest*6; 0L Storm Crow; 0L Grizzly Bears; 0L Island; 0L Llanowar Elves",
            "play 0 pay=1..=3 prio; choice; ctype Bear; settle; use 0 pay=4..=6 prio; choice; chk private 0=3; chk offer_objs=8; recover; pickc 8; settle",
            "zone 8=H0; known 1=1/; known 3=1/; lib 0=3",
        ),
        (
            "genesis ultimatum puts any number onto the battlefield and the rest into hand",
            &[GENESIS_ULTIMATUM],
            "empty; 0H Genesis Ultimatum; 0B Forest*2; 0B Island*3; 0B Mountain*2; 0L Grizzly Bears; 0L Lightning Bolt; 0L Forest; 0L Storm Crow; 0L Llanowar Elves; 0L Island",
            "play 0 pay=1..=7 prio; choice; chk private 0=5; chk offer_objs=8,10,11,12; chk offer_slot 0=0..4; pickc 8,10; settle",
            "zone 0=E; zone 8=B; zone 10=B; zone 9=H0; zone 11=H0; zone 12=H0; lib_order 0=13",
        ),
        (
            "aetherworks marvel casts one card it saw and puts the rest on the bottom",
            &[AETHERWORKS_MARVEL, AETHERTIDE_WHALE],
            "any; 0H Aethertide Whale; 0B Aetherworks Marvel; 0B Island*6; 0L Grizzly Bears; 0L Forest; 0L Sol Ring; 0L Storm Crow; 0L Island; 0L Colossal Dreadmaw; 0L Plains",
            "play 0 pay=2..=7; settle_stack; use 1 prio; choice; chk reason=0:OptionalEffect; chk private 0=6; chk offer_count=5; chk can_cast 9=n; recover; cast 10; settle; chk zone 10=B; chk zone 8=L0; chk lib 0=6; to_turn 1; to_turn 0; to_main 0",
            "zone 14=H0",
        ),
    ]);
}

/// CR 701.20e: a look whose handles cross from 9 to 10 is listed in library order, top first.
#[test]
fn looked_cards_are_listed_top_first() {
    let mut g = setup(
        &[GENESIS_ULTIMATUM],
        "empty; 0H Genesis Ultimatum; 0B Forest*2; 0B Island*3; 0B Mountain*2; 0L Grizzly Bears; 0L Lightning Bolt; 0L Forest; 0L Storm Crow; 0L Llanowar Elves; 0L Island",
    );
    exec(&mut g, "play 0 pay=1..=7 prio; choice; chk private 0=5");
    let top_first = [8, 9, 10, 11, 12].map(|id| g.handle_for(PlayerId(0), g.obj(id)).unwrap());
    assert!(top_first[0].0.len() < top_first[4].0.len());
    let mut listed = g.observe_seat(0).view.objects;
    listed.retain(|o| matches!(o.zone, Zone::Library { .. }));
    let listed: Vec<_> = listed.into_iter().map(|o| o.handle).collect();
    assert_eq!(listed, top_first);
}

#[test]
fn forbidden_alchemy_and_diabolic_vision_hide_private_choices() {
    let mut g = setup(
        &[FORBIDDEN_ALCHEMY],
        "profile=r4-library-witness; empty; 0H Forbidden Alchemy; 0B Island*3; 0L Forest; 0L Grizzly Bears; 0L Storm Crow; 0L Lightning Bolt; 0L Island",
    );
    exec(
        &mut g,
        "play 0 pay=1..=3 prio; choice; chk reason=0:ChooseInspected; chk offer_count=4; chk offer_to=hand; chk private 0=4; recover",
    );
    assert!((1..4).all(|s| g.observe_seat(s).view.known_searched_hand.is_empty()));
    exec(
        &mut g,
        "pickc 5; settle; chk zone 5=H0; chk zone 4=G0; chk zone 6=G0; chk zone 7=G0; chk lib_order 0=8",
    );

    let mut vis = Vec::new();
    for order in ["3,5,6,7", "7,6,5,3"] {
        let mut g = setup(
            &[DIABOLIC_VISION],
            "profile=r4-library-witness; empty; 0H Diabolic Vision; 0B Island; 0B Swamp; 0L Forest; 0L Grizzly Bears; 0L Storm Crow; 0L Lightning Bolt; 0L Plains; 0L Island",
        );
        exec(
            &mut g,
            &format!(
                "play 0 pay=1,2 prio; choice; pickc 4; choice; chk reason=0:OrderLibraryTop; chk private 0=4; orderc {order}; settle"
            ),
        );
        check(&g, &format!("lib_order 0={order},8"));
        vis.push((1..4).map(|s| g.observe_seat(s)).collect::<Vec<_>>());
    }
    assert_eq!(vis[0], vis[1], "Diabolic Vision leaked top order");

    // CR 701.20e: seat 0 is asked whatever Marvel shows, so nobody learns whether it could cast.
    crate::assert_pool_hidden(
        &[AETHERWORKS_MARVEL, AETHERTIDE_WHALE],
        [("Forest", 1), ("Grizzly Bears", 7)].map(|(top, offers)| {
            (format!("any; empty; 0H Aethertide Whale; 0B Aetherworks Marvel; 0B Island*6; 0L {top}*6; 0L Plains"), offers)
        }),
        "play 0 pay=2..=7; settle_stack; use 1 prio; choice; chk private 0=6",
        "lib 0=7",
    );
}
