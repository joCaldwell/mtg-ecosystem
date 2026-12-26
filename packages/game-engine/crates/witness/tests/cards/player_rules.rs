//! Static player rules: life-change/gain bans and win/lose bans.
//! CR 101.2, 104.2-3, 115.4, 119.7-8, 121.2b, 121.3, 611.2c, 614.17, 702.15b,
//! 704.5a, 704.5j, 800.4a.
use mtg_contracts::kir::Deed;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const PLATINUM_EMPERION: &str = record!("bcd2f70c-36c2-44b2-9d4b-1000e9bb62b6");
const EREBOS: &str = record!("1cfc7b12-a595-492d-81ee-bd100ba7de6a");
const PLATINUM_ANGEL: &str = record!("b148578c-c0bf-4785-b97c-4b6f83028008");
const FELIDAR_SOVEREIGN: &str = record!("5ae3cbb9-9f0c-4077-ae7c-fba660d7fb4b");
const DOOR_TO_NOTHINGNESS: &str = record!("b919cca5-88c0-4104-b54e-49644fbf78a5");
const SWORDS: &str = record!("b1544f21-7e98-461b-aed5-e748b0168c52");
const AMULET: &str = record!(witness_only "55e21534-ec3e-46e1-8faf-59f0c3d48128");
const CAGE: &str = record!(witness_only "753cb2b2-24ce-484f-a2d0-be6fd2c67ebd");
const GALLERY: &str = record!(witness_only "7c9c3060-ca9d-4868-84c6-2a95b0fa8885");
const NARSET: &str = record!(witness_only "ab26fbe2-e808-48b9-8d0d-3fbb6c3d554f");
const NINJA: &str = record!("1f3c2b00-0000-4ae1-9650-9553accac52e");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");
const STRIDER: &str = record!(witness_only "f2074c37-6e76-4460-9666-010c7f38ae66");
const SIGARDA: &str = record!("79b56cf8-d573-40cf-b797-6b4eef2bed23");

fn restrictions(g: &Game) -> Vec<Vec<Deed>> {
    (0..4).map(|s| g.player_restrictions(PlayerId(s))).collect()
}

/// CR 101.2, 104.2-3, 119.7-8, 702.15b, 704.5a, 800.4a: Platinum Emperion, Erebos, Platinum Angel,
/// Felidar Sovereign win, and Door to Nothingness loss (self/opponent/last player).
#[test]
fn player_life_win_and_loss_restrictions() {
    for emp in [false, true] {
        let mut cat = mtg_witness::catalog(&[PLATINUM_EMPERION, SWORDS]);
        Driver::add_damage_activation(
            cat.definitions
                .iter_mut()
                .find(|d| d.name == "Vampire Nighthawk")
                .unwrap(),
            1.into(),
        );
        let mut b = Board::from_catalog(cat, "player-rules")
            .battlefield(0, "Mountain")
            .battlefield(0, "Plains")
            .battlefield_n(0, "Swamp", 2)
            .hand(0, "Lightning Bolt")
            .hand(0, "Swords to Plowshares")
            .hand(0, "Sign in Blood")
            .battlefield(0, "Grizzly Bears")
            .battlefield(0, "Vampire Nighthawk");
        if emp {
            b = b
                .battlefield(0, "Platinum Emperion")
                .battlefield(0, "Plains")
                .hand(0, "Swords to Plowshares");
        }
        let mut g = b.libraries("Island", 4).start();
        let mut view_cache = PublicViewCache::default();
        let blk = if emp {
            vec![Deed::GainLife, Deed::LoseLife]
        } else {
            vec![]
        };
        assert_eq!(restrictions(&g), [blk, vec![], vec![], vec![]]);
        if emp {
            let obs = g
                .observe_for_policy(PlayerId(0), Budget::new(100_000), &mut view_cache)
                .unwrap()
                .unwrap();
            assert!(obs.view.players[0].cant_lose_life);
        }
        exec(
            &mut g,
            "play 4 t=p0 pay=0 check; play 5 t=7 pay=1 check; play 6 t=p0 pay=2,3 check; use 8 t=p1 check",
        );
        check(
            &g,
            if emp {
                "life 0=40; life 1=39; hand 0=3"
            } else {
                "life 0=38; life 1=39; hand 0=2"
            },
        );
        if emp {
            exec(&mut g, "play 11 t=9 pay=10 check");
            let obs = g
                .observe_for_policy(PlayerId(0), Budget::new(100_000), &mut view_cache)
                .unwrap()
                .unwrap();
            assert!(!obs.view.players[0].cant_lose_life);
        }
    }

    for erebos in [false, true] {
        let mut g = setup(
            &[EREBOS, SWORDS],
            &format!(
                "any; 0B Plains*2; 0H Swords to Plowshares*2; 1B Grizzly Bears; 0B Grizzly Bears{}",
                if erebos {
                    "; 0B Erebos, God of the Dead"
                } else {
                    ""
                }
            ),
        );
        let blk = if erebos { vec![Deed::GainLife] } else { vec![] };
        assert_eq!(restrictions(&g), [vec![], blk.clone(), blk.clone(), blk]);
        exec(&mut g, "play 2 t=4 pay=0 check; play 3 t=5 pay=1 check");
        check(
            &g,
            &format!("life 1={}; life 0=42", if erebos { 40 } else { 42 }),
        );
    }

    for angel in [false, true] {
        let mut g = setup(
            &[PLATINUM_ANGEL],
            &format!(
                "life 0=2; 0B Mountain; 0B Swamp*3; 0H Lightning Bolt; 0H Murder{}",
                if angel { "; 0B Platinum Angel" } else { "" }
            ),
        );
        if angel {
            assert_eq!(
                restrictions(&g),
                [
                    vec![Deed::LoseGame],
                    vec![Deed::WinGame],
                    vec![Deed::WinGame],
                    vec![Deed::WinGame]
                ]
            );
        }
        let lands: Vec<Vec<_>> = (1..4)
            .map(|s| {
                (0..4)
                    .map(|i| g.handle_for(PlayerId(s), g.obj(i)).unwrap())
                    .collect()
            })
            .collect();
        // Even when seat 0 loses, play must continue for the other three seats.
        let target = TargetEntity::Player {
            player: PlayerId(0),
        };
        let events = g.capture_table_events(|g| {
            g.play_spell(4)
                .targets(vec![target])
                .pay(&[0])
                .resolve_checked();
        });
        // CR 800.4a, 104.5: every other seat reads the life loss, then one
        // departure naming the four lands, and no move of them.
        for (seat, lands) in events[1..].iter().zip(&lands).filter(|_| !angel) {
            use VisibleTableEvent::{LifeChanged, Moved, PlayerLeft};
            let life = seat.iter().position(|e| {
                matches!(
                    e,
                    LifeChanged {
                        player: PlayerId(0),
                        ..
                    }
                )
            });
            let left = seat.iter().position(|e| {
                matches!(e, PlayerLeft { player: PlayerId(0), objects, permanents: 4 }
                if lands.iter().all(|h| objects.contains(h)))
            });
            assert!(life.is_some() && life < left, "{seat:?}");
            assert!(
                !seat
                    .iter()
                    .any(|e| matches!(e, Moved { previous: Some(h), .. } if lands.contains(h)))
            );
        }
        check(
            &g,
            &format!("life 0=-1; live 0={}", if angel { "y" } else { "n" }),
        );
        if angel {
            exec(&mut g, "play 5 t=6 pay=1,2,3 check");
            check(&g, "live 0=n; live 1=y; live 2=y");
        }
    }

    for angel in [false, true] {
        let mut g = setup(
            &[FELIDAR_SOVEREIGN, PLATINUM_ANGEL],
            &format!(
                "life 1=40; 1B Felidar Sovereign{}",
                if angel { "; 2B Platinum Angel" } else { "" }
            ),
        );
        exec(&mut g, "to Draw");
        if angel {
            assert_eq!(g.state.rules.active, Some(PlayerId(1)));
            check(&g, "step=Draw; reason=Priority");
        } else {
            let winner = PlayerId(1);
            assert_eq!(Driver::settle(&mut g, 1), Advance::Finished { winner });
        }
        check(
            &g,
            &format!(
                "live 0=y; live 1=y; live 2=y; live 3=y; stack={}",
                usize::from(!angel)
            ),
        );
    }

    let door =
        "0B Door to Nothingness; 0B Plains*2; 0B Island*2; 0B Swamp*2; 0B Mountain*2; 0B Forest*2";
    for angel in [false, true] {
        let mut g = setup(
            &[DOOR_TO_NOTHINGNESS, PLATINUM_ANGEL],
            &format!("{door}{}", if angel { "; 1B Platinum Angel" } else { "" }),
        );
        exec(&mut g, "use 0 t=p1 pay=1,2,3,4,5,6,7,8,9,10 prio");
        exec(&mut g, "settle_stack; chk stack=0; chk reason=Priority");
        check(
            &g,
            &format!(
                "live 1={}; live 0=y; live 2=y; live 3=y; zone 0=G0",
                if angel { "y" } else { "n" }
            ),
        );
    }

    let mut g = setup(
        &[DOOR_TO_NOTHINGNESS],
        &format!("{door}; 1B Mountain; 1H Lightning Bolt"),
    );
    exec(
        &mut g,
        "pass; play 12 t=p2 pay=11 prio; pass 3; use 0 t=p0 pay=1,2,3,4,5,6,7,8,9,10 prio",
    );
    check(&g, "stack=2");
    exec(&mut g, "settle_stack; chk stack=0; chk reason=Priority");
    check(&g, "live 0=n; live 1=y; live 2=y; live 3=y; life 2=37");

    let mut g = setup(&[DOOR_TO_NOTHINGNESS], door);
    exec(
        &mut g,
        "concede 2; concede 3; use 0 t=p1 pay=1,2,3,4,5,6,7,8,9,10 prio; settle_stack; recover",
    );
    let winner = PlayerId(0);
    assert_eq!(Driver::settle(&mut g, 1), Advance::Finished { winner });
    check(&g, "live 1=n");
    let players = serde_json::to_value(g.observe_seat(0).view.players).unwrap();
    let lost = [0, 1, 2, 3].map(|seat| players[seat]["lost"].as_str());
    let conceded = Some("conceded");
    assert_eq!(lost, [None, Some("effect"), conceded, conceded]);

    let mut g = setup(&[], "players=3; 0H Grizzly Bears; 0B Forest*2");
    exec(&mut g, "cast 0; req; concede 0; concede 1");
    let winner = PlayerId(2);
    assert_eq!(Driver::settle(&mut g, 1), Advance::Finished { winner });
}

/// CR 119.7, 119.8, 701.12a: a life total that can't change can't be set, and
/// an exchange that would change it does nothing at all.
#[test]
fn life_total_that_cannot_change_is_neither_set_nor_exchanged() {
    run_cases(&[(
        "platinum emperion",
        &[
            PLATINUM_EMPERION,
            super::per_player_amounts::SPHINX,
            super::characteristic_pt::REDEMPTION,
        ],
        "0B Platinum Emperion; 0B Tree of Redemption; 0H Magister Sphinx; 0B Plains*5; 0B Island; 0B Swamp; libs Forest*6",
        "play 2 pay=3..=9 prio; choice; t p0; settle; chk life 0=40; act 1; settle",
        "life 0=40; pt 1=0/13; tap 1=y",
    )]);
}

/// CR 702.11c: every seat sees the controller's hexproof until its last source leaves.
#[test]
fn player_keywords_are_public() {
    const LEYLINE: &str = record!("492e0e6c-8c27-4376-938b-f8a8b6205810");
    const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
    let mut g = setup(
        &[LEYLINE, DISENCHANT],
        "any; 1B Leyline of Sanctity*2; 0H Disenchant*2; 0B Plains*4; libs Forest*4",
    );
    for seat in 0..4 {
        let players = serde_json::to_value(g.observe_seat(seat).view.players).unwrap();
        assert_eq!(players[1]["keywords"], serde_json::json!(["hexproof"]));
        assert!(players[0].get("keywords").is_none());
    }
    exec(&mut g, "play 2 t=0 pay=4,5; play 3 t=1 pay=6,7; restore");
    let players = serde_json::to_value(g.observe_seat(0).view.players).unwrap();
    assert!(players[1].get("keywords").is_none());
}

/// CR 702.11c: Sigarda's controller has hexproof, so their own spell can
/// target them and an opponent's can't.
#[test]
fn player_hexproof_blocks_only_opponents() {
    run_cases(&[(
        "sigarda player hexproof",
        &[SIGARDA],
        "any; 0B Sigarda, Heron's Grace; 0H Lightning Bolt; 0B Mountain; 1H Lightning Bolt; 1B Mountain; libs Forest*8",
        "cast 1; req; chk reason=Targets; chk has_offer=p0; t p1; pay 2; pass; cast 3; req; chk reason=Targets; chk no_offer=p0; chk has_offer=p1",
        "stack=2",
    )]);
}

#[test]
fn what_a_rule_says_cant_be_done() {
    run_cases(&[
        (
            "CR 614.17d: check the prohibition again after copying the creature",
            &[
                CAGE,
                record!(witness_only "1e9c473e-bd65-4e1f-b2ab-cac58dc581c9"),
                record!("6c85271c-c711-49b0-a72e-9e576c33714d"),
                record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba"),
            ],
            "any; 0B Grafdigger's Cage; 0G Sculpting Steel; 0B Ornithopter; 0H Open the Vaults; 0B Plains*6; libs Forest*8",
            "cast 3; pay 4..=9; choice; pickc 2; settle; recover",
            "zone 1=G0",
        ),
        (
            "CR 614.17c: no payment or reveal for an impossible entry",
            &[
                record!(witness_only "7866ab01-22f3-4d87-bdb0-c0ae0e91ffc9"),
                record!(witness_only "08cb8a30-9cb4-4517-bee5-8848aa60d1a2"),
                record!("2fbb6703-3517-4117-9ca4-45e90a6216ce"),
                record!("20283c4a-f1f0-42f0-bc08-6da87474426b"),
                record!("458d2b12-f578-4392-98d3-c3bc83f316c4"),
            ],
            "any; 0B Soulless Jailer; 0B Zuran Orb; 0B Breeding Pool; 0B Port Town; 0H Faith's Reward; 0H Island; 0B Plains*4; libs Forest*8",
            "act 1; pickc 2; act 1; pickc 3; settle; play 4 pay=6..=9; recover",
            "zone 2=G0; zone 3=G0; life 0=44; seen 1,0=0",
        ),
        (
            "CR 502.3: the named step excludes creatures even when they join another player’s untap",
            &[
                record!(witness_only "0766cf02-ea55-4271-8c73-213c93b0baac"),
                record!("463865bc-087e-477b-9e86-84e77f1ad931"),
                record!(witness_only "5e961d15-5972-4e4b-9385-1cd7cd7c6bbe"),
            ],
            "any; 0B Seedborn Muse; 0B Prodigal Sorcerer; 0H Blinding Beam; 0B Plains*3; libs Forest*12",
            "use 1 t=p2; cast 2; mode 1; t p1; pay 3..=5; settle; to_main 1",
            "tap 1=y; tap 3=n",
        ),
        (
            "CR 608.2b: the departed source last belonged to an opponent",
            &[
                record!(witness_only "789b7af5-ac15-40b6-b5b7-f3fcdcfb52e1"),
                record!(witness_only "5e961d15-5972-4e4b-9385-1cd7cd7c6bbe"),
                record!("9d7624ea-ffff-470b-928b-bbac66ddbd1c"),
                record!("edad60c6-80de-4033-af1b-a703ac332983"),
            ],
            "any; players=2; 0B Thrun, Breaker of Silence; 0B Prodigal Sorcerer; 1H Act of Aggression; 1B Mountain*5; 1B Goblin Bombardment; libs Forest*12",
            "use 1 t=0 prio; pass; cast 2; hyb R,R; t 1; pay 3..=7; pass 2; pass; act 8; t p0; pickc 1; settle",
            "zone 1=G0; dmg 0=0",
        ),
        (
            "a black spell can't target what a red one can",
            &[STRIDER],
            "1B Karplusan Strider; 1B Grizzly Bears; 0H Murder; 0H Lightning Bolt; 0B Swamp*3; 0B Mountain; libs Forest*8",
            "cast 2; req; chk no_offer=0; chk has_offer=1; t 1; pay 4,5,6; settle; cast 3; req; chk has_offer=0; t 0; pay 7; settle; recover",
            "zone 1=G1; dmg 0=3",
        ),
        (
            "two draws are done in part, and a draw nobody can make isn't offered",
            &[NARSET, NINJA],
            "any; 1B Narset, Parter of Veils; 0B Ninja of the Deep Hours; 0H Sign in Blood; 0B Swamp*2; libs Forest*8",
            "play 2 t=p0 pay=3,4; chk hand 0=1; restore; atk 1->2; to PostcombatMain; recover",
            "hand 0=1; life 0=38; life 2=38",
        ),
        (
            "a creature card that can't enter stays in the graveyard",
            &[CAGE, REANIMATE],
            "any; 1B Grafdigger's Cage; 0G Grizzly Bears; 0H Reanimate; 0H Storm Crow; 0B Swamp; 0B Island*2; libs Forest*8",
            "play 2 t=1 pay=4; chk zone 1=G0; play 3 pay=5,6; recover",
            "zone 3=B",
        ),
        (
            "the legend rule is off while the Gallery is there",
            &[GALLERY],
            "any; 0B Mirror Gallery; 0B Isamaru, Hound of Konda; 0H Isamaru, Hound of Konda; 0B Plains; 0H Shatter; 0B Mountain*2; libs Forest*8",
            "play 2 pay=3; chk zone 1=B; chk zone 2=B; restore; cast 4; t 0; pay 5,6; choice; pickc 2; settle; recover",
            "zone 1=G0; zone 2=B",
        ),
        (
            "a rule a trigger made reaches a creature that enters later",
            &[AMULET],
            "any; 0B Veilstone Amulet; 0H Grizzly Bears; 0B Forest*2; 1H Lightning Bolt; 1B Mountain; 1B Grizzly Bears; libs Forest*8",
            "play 1 pay=2,3; restore; pass; cast 4; req; chk no_offer=1; chk has_offer=6",
            "zone 1=B",
        ),
    ]);
}
