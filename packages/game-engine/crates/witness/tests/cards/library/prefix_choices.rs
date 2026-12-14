//! CR 401.4, 608.2c-d, 701.20a/e, 702.73a: prefix look/reveal choices and COR-14 observer invariance.
use super::*;
use mtg_core::{ManaAbilityIdentity, VisibleEffect};

const COLLECTED_COMPANY: &str = record!("0bbcb563-09b3-499d-a9cc-3a6d7501dd81");
const KINNAN: &str = record!("8d11aa49-d4cd-48b1-aa0f-8548fa733416");
const CHANGELING_OUTCAST: &str = record!("a61ef0cc-1da9-49f9-b0dc-01cf9f6205be");
const FORBIDDEN_ALCHEMY: &str = record!("66d65cda-e3d1-4a00-8ff3-c6d5ef0ab0c1");
const DIABOLIC_VISION: &str = record!("6b7b1a71-812d-4ff5-b38b-94d1cf634143");
const WARM_WELCOME: &str = record!("53807ded-5bbb-44a1-9c22-ffdd4b8523e0");
const COURT_HUSSAR: &str = record!("74fedfc4-3eb7-4845-9d3e-9d5243a0062a");

fn all_seats(g: &Game) -> Vec<Observation> {
    (0..4).map(|s| g.observe_seat(s)).collect()
}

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
            "court hussar trigger order then bottom order forward",
            &[COURT_HUSSAR],
            "profile=r4-library-witness; empty; 0H Court Hussar; 0B Island*3; 0L Forest; 0L Grizzly Bears; 0L Lightning Bolt; 0L Island",
            "play 0 pay=1..=3 prio; choice; chk reason=0:OrderTriggers; chk offer_count=2; order 0,1; choice; chk reason=0:ChooseInspected; chk offer_count=3; chk offer_slot 0=1..1; chk private 0=3; pickc 5; choice; chk reason=0:OrderLibraryBottom; orderc 4,6; settle",
            "zone 5=H0; lib_order 0=7,4,6",
        ),
        (
            "court hussar trigger order then bottom order reversed",
            &[COURT_HUSSAR],
            "profile=r4-library-witness; empty; 0H Court Hussar; 0B Island*3; 0L Forest; 0L Grizzly Bears; 0L Lightning Bolt; 0L Island",
            "play 0 pay=1..=3 prio; choice; order 0,1; choice; pickc 5; choice; chk reason=0:OrderLibraryBottom; orderc 6,4; settle",
            "zone 5=H0; lib_order 0=7,6,4",
        ),
    ]);
}

#[test]
fn kinnan_and_warm_welcome_random_bottom_and_reveal_contracts() {
    let mut g = setup(
        &[KINNAN, CHANGELING_OUTCAST],
        "profile=r4-library-witness; empty; 0B Kinnan, Bonder Prodigy; 0B Forest*6; 0B Island; 0L Soul's Attendant; 0L Grizzly Bears; 0L Changeling Outcast; 0L Forest; 0L Azure Mage; 0L Island",
    );
    exec(&mut g, "use 0 pay=1..=7 prio");
    inspect_private_prefix(&mut g, 5, 1, 0, 1);
    check(&g, "offer_objs=9");
    exec(&mut g, "pickc 9; settle");
    check(&g, "zone 9=B; shuffles 0=0");
    let after = library(&g, 0);
    assert_eq!(after[0], CardId(13));
    let mut rest = after[1..].to_vec();
    rest.sort();
    assert_eq!(rest, [8, 10, 11, 12].map(CardId));

    let mut g = setup(
        &[WARM_WELCOME],
        "profile=r4-library-witness; empty; 0H Warm Welcome; 0B Forest*3; 0L Forest; 0L Grizzly Bears; 0L Island; 0L Lightning Bolt; 0L Plains; 0L Swamp",
    );
    exec(&mut g, "play 0 pay=1..=3 prio");
    inspect_private_prefix(&mut g, 5, 1, 0, 1);
    exec(&mut g, "chk offer_to=-; pickc 5; settle");
    check(&g, "zone 5=H0; tok 0=1");
    assert_eq!(library(&g, 0)[0], CardId(9));
    for s in 0..4 {
        assert_eq!(
            g.observe_seat(s).view.known_searched_hand,
            [(PlayerId(0), identity("Grizzly Bears"))]
        );
    }
}

#[test]
fn forbidden_alchemy_and_diabolic_vision_hide_private_choices() {
    let mut alc = vec![];
    for taken in [4, 5] {
        let mut g = setup(
            &[FORBIDDEN_ALCHEMY],
            "profile=r4-library-witness; empty; 0H Forbidden Alchemy; 0B Island*3; 0L Grizzly Bears*2; 0L Lightning Bolt; 0L Forest; 0L Island",
        );
        exec(&mut g, "play 0 pay=1..=3 prio");
        inspect_private_prefix(&mut g, 4, 4, 1, 1);
        exec(&mut g, &format!("pickc {taken}; settle"));
        check(
            &g,
            &format!(
                "zone {taken}=H0; zone {}=G0; zone 6=G0; zone 7=G0",
                if taken == 4 { 5 } else { 4 }
            ),
        );
        let seen: Vec<_> = (1..4).map(|s| g.observe_seat(s)).collect();
        assert!(
            seen.iter().all(|o| o.view.known_searched_hand.is_empty()
                && o.view.known_library_positions.is_empty())
        );
        alc.push(seen);
    }
    assert_eq!(alc[0], alc[1], "Forbidden Alchemy leaked chosen copy");

    let mut vis = vec![];
    for order in ["3,5,6,7", "7,6,5,3"] {
        let mut g = setup(
            &[DIABOLIC_VISION],
            "profile=r4-library-witness; empty; 0H Diabolic Vision; 0B Island; 0B Swamp; 0L Forest; 0L Grizzly Bears; 0L Island; 0L Lightning Bolt; 0L Plains; 0L Swamp",
        );
        exec(&mut g, "play 0 pay=1,2 prio");
        inspect_private_prefix(&mut g, 5, 5, 1, 1);
        exec(
            &mut g,
            &format!(
                "pickc 4; choice; chk reason=0:OrderLibraryTop; chk private 0=4; orderc {order}; settle"
            ),
        );
        check(&g, &format!("lib_order 0={order},8"));
        vis.push((1..4).map(|s| g.observe_seat(s)).collect::<Vec<_>>());
    }
    assert_eq!(vis[0], vis[1], "Diabolic Vision leaked top order");
}

#[test]
fn cor14_simultaneous_grants_keep_observer_order_independent_of_physical_ids() {
    let catalog = mtg_witness::catalog_executes(&[
        COLLECTED_COMPANY,
        record!("2bc3d5b2-076f-4e01-87be-28d7eb70a2db"),
        record!("2c09ca09-8e62-4fe3-9b3d-61573dd2ffbc"),
        record!("bd47398d-da35-4a09-8754-771af91b14f4"),
    ]);
    let [gemhide, manaweft] =
        ["Gemhide Sliver", "Manaweft Sliver"].map(|n| oracle_id(&catalog, n).to_owned());
    let run_one = |rev: bool| {
        let e = if rev {
            ["Manaweft Sliver", "Gemhide Sliver"]
        } else {
            ["Gemhide Sliver", "Manaweft Sliver"]
        };
        let mut cfg = Board::from_catalog(catalog.clone(), "cor14-grants")
            .hand(0, "Collected Company")
            .battlefield_n(0, "Forest", 4)
            .battlefield(0, "Dormant Sliver")
            .library_card(e[0], 0)
            .library_card(e[1], 0)
            .library_card("Island", 0)
            .library_card("Island", 0)
            .empty_libraries()
            .prepare()
            .config
            .clone();
        if rev {
            cfg.initial
                .libraries
                .get_mut(&PlayerId(0))
                .unwrap()
                .swap(0, 1);
        }
        let mut g = Game::new(witness_scenario(catalog.clone(), cfg));
        let initial = all_seats(&g);
        exec(
            &mut g,
            "play 0 pay=1..=4 prio; choice; pickc 6,7; choice; chk reason=OrderLibraryBottom; order 0,1; choice; chk reason=OrderTriggers; order 0,1; settle",
        );
        let obs = g.observe_seat(1);
        let grant_orders: Vec<_> = obs
            .view
            .objects
            .iter()
            .filter(|r| r.oracle_id == gemhide || r.oracle_id == manaweft)
            .map(|r| {
                (
                    r.oracle_id.clone(),
                    r.granted_abilities
                        .iter()
                        .map(|a| {
                            obs.view
                                .objects
                                .iter()
                                .find(|o| Some(&o.handle) == a.id.grantor())
                                .unwrap()
                                .oracle_id
                                .clone()
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        let priority = all_seats(&g);
        let mut g = restore_snapshot(&g, &g.snapshot().unwrap());
        assert_eq!(all_seats(&g), priority);
        exec(&mut g, "mana 5");
        let choice = Driver::request(&mut g, 1);
        assert!(
            matches!(choice.reason, Reason::ManaAbility { .. }) && choice.candidates.len() == 2
        );
        let offered = all_seats(&g);
        let restored = restore_snapshot(&g, &g.snapshot().unwrap());
        assert_eq!(all_seats(&restored), offered);
        let results: Vec<_> = choice
            .candidates
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let Candidate::ManaAbility {
                    ability: ManaAbilityIdentity::Granted { grant },
                } = c
                else {
                    panic!("grant")
                };
                let grantor = g
                    .handle_for(choice.player, *grant.grantor().unwrap())
                    .unwrap();
                let mut f = restored.fork();
                exec(&mut f, &format!("pick {i}; col G; req"));
                let res = all_seats(&f);
                assert_eq!(res[0].view.players[0].mana[&Color::G], 1.into());
                (grantor, res)
            })
            .collect();
        (initial, priority, grant_orders, offered, results)
    };
    let (l, r) = (run_one(false), run_one(true));
    assert!(
        l.2.len() == 2 && l == r,
        "paired Sliver observations differ"
    );
}

#[test]
fn cor14_effect_list_and_target_order_across_hidden_ids() {
    let catalog = mtg_witness::catalog_executes(&[
        COLLECTED_COMPANY,
        record!("2c09ca09-8e62-4fe3-9b3d-61573dd2ffbc"),
        record!("204f9afe-c20b-4933-b5cd-aa572784762a"),
    ]);
    let gemhide_id = oracle_id(&catalog, "Gemhide Sliver").to_owned();
    let run_one = |rev: bool, diff_turns: bool| {
        let e = if rev {
            ["Grizzly Bears", "Gemhide Sliver"]
        } else {
            ["Gemhide Sliver", "Grizzly Bears"]
        };
        let mut b = Board::from_catalog(catalog.clone(), "cor14-effect-list")
            .hand(0, "Collected Company")
            .battlefield_n(0, "Forest", 9)
            .hand(0, "Overrun")
            .hand(0, "Unsummon")
            .battlefield(0, "Island")
            .library_card(e[0], 0)
            .library_card(e[1], 0);
        if diff_turns {
            b = b.hand(0, "Grizzly Bears").libraries("Island", 2);
        }
        let mut cfg = b.empty_libraries().prepare().config.clone();
        if rev {
            cfg.initial
                .libraries
                .get_mut(&PlayerId(0))
                .unwrap()
                .swap(0, 1);
        }
        if diff_turns {
            let lib = cfg.initial.libraries.get_mut(&PlayerId(0)).unwrap();
            let draw = lib.pop().unwrap();
            lib.insert(0, draw);
        }
        let mut g = Game::new(witness_scenario(catalog.clone(), cfg));
        let before = all_seats(&g);
        if diff_turns {
            exec(
                &mut g,
                "play 15 pay=1,2 prio; settle; to_main 0; chk turn=5; chk step=Main",
            );
        }
        exec(&mut g, "play 0 pay=1..=4 prio; choice");
        let gem_card = if rev { 14 } else { 13 };
        if diff_turns {
            exec(
                &mut g,
                &format!(
                    "pickc {gem_card}; choice; chk reason=OrderLibraryBottom; order 0,1; settle"
                ),
            );
        } else {
            exec(&mut g, "pickc 13,14; settle");
        }
        let after_entry = all_seats(&g);
        exec(&mut g, "play 10 pay=5..=9 prio; settle");
        let installed = all_seats(&g);
        assert_eq!(
            g.definition(CardId(gem_card)).unwrap().name,
            "Gemhide Sliver"
        );
        exec(&mut g, &format!("play 11 t={gem_card} pay=12 check"));
        let after = all_seats(&g);
        assert_eq!(
            all_seats(&restore_snapshot(&g, &g.snapshot().unwrap())),
            after
        );
        for (prior, cur) in installed.iter().zip(&after) {
            assert_eq!(prior.view.effects.len(), 2);
            for (old, new) in prior.view.effects.iter().zip(&cur.view.effects) {
                let (
                    VisibleEffect::Continuous { targets: old, .. },
                    VisibleEffect::Continuous { targets: new, .. },
                ) = (old, new)
                else {
                    panic!("continuous")
                };
                assert_eq!(old.len(), 2);
                let former = old
                    .iter()
                    .position(|t| {
                        prior.view.objects.iter().any(|o| {
                            Some(&o.handle) == t.current.as_ref() && o.oracle_id == gemhide_id
                        })
                    })
                    .unwrap();
                for (i, (l, r)) in old.iter().zip(new).enumerate() {
                    assert!(l.announced == r.announced && r.current.is_none() == (i == former));
                }
            }
        }
        (before, after_entry, installed, after)
    };
    for diff_turns in [false, true] {
        assert!(
            run_one(false, diff_turns) == run_one(true, diff_turns),
            "diff_turns={diff_turns}"
        );
    }
}
