//! Mana-spent conditions (CR 601.2h) and mana-ability delayed triggers (CR 106.6, 603.7a/e).
use mtg_contracts::kir::LibraryPartitionDestination;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};
use std::collections::BTreeMap;

const PATH_OF_ANCESTRY: &str = record!("b473e293-59e3-4e04-acf2-622604aeb25f");
const LAPIS_ORB: &str = record!("c61ab8e1-ef23-465d-bcd3-f771434988b2");
const SCALED_NURTURER: &str = record!("13b96709-0e88-476b-9485-956e682bb818");
const EZURI: &str = record!("6734497c-16f0-4c4b-ba24-337333511fc6");
const UNIVERSAL_AUTOMATON: &str = record!("d50b1d2e-1825-432a-ab73-068fdc356f50");
const DRAGON_HATCHLING: &str = record!("3f48f6a7-906d-4287-8440-06bfabc93b89");
const RIBBONS: &str = record!("f074c0d0-8455-484d-ae75-820fdfbc4740");
const VISIONARY: &str = record!("c6a3a882-a127-4590-93d7-679ef4313efe");

fn spend_restricted(g: &mut Game, unrestricted: BTreeMap<Color, Quantity>, limit: Option<i64>) {
    let d = g.req();
    g.reply(
        &d,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    let d = g.req();
    let Shape::Pay { mut pool, .. } = d.shape.clone() else {
        panic!("{d:?}")
    };
    if let Some(n) = limit {
        pool.restricted[0].amount = n.into();
    }
    g.reply(
        &d,
        Answer::Pay {
            pay: PayAnswer::SpendRestricted {
                unrestricted,
                restricted: pool.restricted,
            },
        },
    );
    g.req();
}

/// Triggered abilities from `src` on the stack or waiting to be put there.
pub(super) fn triggers_from(g: &Game, src: ObjectId) -> usize {
    let r = &g.state.rules;
    r.stack
        .iter()
        .filter(|s| s.source == Some(src) && matches!(s.kind, StackKind::Triggered { .. }))
        .count()
        + r.pending_triggers
            .iter()
            .filter(|t| t.source == Some(src))
            .count()
}

fn settle_scries(g: &mut Game) -> Vec<usize> {
    let mut scries = vec![];
    g.resolve_with(|_, d| match &d.reason {
        Reason::LibraryPartition {
            destination: LibraryPartitionDestination::Bottom,
        } => {
            assert_eq!(d.player, PlayerId(0));
            scries.push(d.candidates.len());
            Answer::Pick {
                picks: vec![vec![]],
            }
        }
        Reason::OrderTriggers | Reason::OrderLibraryTop => Answer::Order {
            order: (0..d.candidates.len() as u32).collect(),
        },
        r => panic!("{r:?}"),
    });
    g.checked_recoverable();
    scries
}

/// CR 106.6, 601.2h, 603.7a/e: Ribbons of Night, Path of Ancestry (commander type, changeling,
/// Mana Reflection multiplication), Lapis Orb (Dragon), and stolen Scaled Nurturer trigger owner.
#[test]
fn mana_spent_conditions_scry_triggers_and_stolen_producer() {
    run_cases(&[
        (
            "Ribbons of Night without blue mana",
            &[RIBBONS],
            "0H Ribbons of Night; 1B Colossal Dreadmaw; 0B Swamp*5; 0B Island; libs Forest*4",
            "play 0 t=1 pay=2,3,4,5,6 check",
            "dmg 1=4; life 0=44; hand 0=0",
        ),
        (
            "Ribbons of Night with blue mana",
            &[RIBBONS],
            "0H Ribbons of Night; 1B Colossal Dreadmaw; 0B Swamp*5; 0B Island; libs Forest*4",
            "play 0 t=1 pay=2,3,4,5,7 check",
            "dmg 1=4; life 0=44; hand 0=1",
        ),
    ]);

    for (spell, forest, want) in [
        ("Llanowar Elves", false, 1),
        ("Grizzly Bears", true, 0),
        ("Giant Growth", false, 0),
        ("Universal Automaton", false, 1),
    ] {
        let mut g = setup(
            &[PATH_OF_ANCESTRY, EZURI, UNIVERSAL_AUTOMATON],
            &format!(
                "any; 0C! Ezuri, Renegade Leader; 0B Path of Ancestry; 0B Forest; 0H {spell}; 0B Grizzly Bears; libs Forest*4"
            ),
        );
        let path = g.obj(1);
        exec(&mut g, "mana 1; req; restore");
        assert_eq!(g.state.rules.players[0].restricted_mana.len(), 1);
        let mut un = BTreeMap::new();
        if forest {
            exec(&mut g, "mana 2; req");
            un.insert(Color::G, 1.into());
        }
        exec(
            &mut g,
            if spell == "Giant Growth" {
                "cast 3; t 4"
            } else {
                "cast 3"
            },
        );
        spend_restricted(&mut g, un, None);
        assert!(
            g.state.rules.players[0].restricted_mana.is_empty() && triggers_from(&g, path) == want
        );
        exec(&mut g, "restore");
        assert_eq!(settle_scries(&mut g), vec![1; want]);
    }

    for (spell, spent) in [("Llanowar Elves", 1), ("Elvish Visionary", 2)] {
        let mut g = setup(
            &[
                PATH_OF_ANCESTRY,
                EZURI,
                VISIONARY,
                super::mana_production::MANA_REFLECTION,
            ],
            &format!(
                "any; 0C! Ezuri, Renegade Leader; 0B Path of Ancestry; 0B Mana Reflection; 0H {spell}; libs Forest*5"
            ),
        );
        let path = g.obj(1);
        exec(&mut g, "mana 1; req; restore");
        assert!(
            g.state.rules.players[0].restricted_mana.len() == 1
                && g.state.rules.players[0].restricted_mana[0].amount == 2.into()
        );
        exec(&mut g, "cast 3");
        spend_restricted(&mut g, BTreeMap::new(), Some(spent as i64));
        let pool = &g.state.rules.players[0].restricted_mana;
        assert!(
            pool.len() == usize::from(spent == 1)
                && (spent != 1 || pool[0].amount == 1.into())
                && triggers_from(&g, path) == spent
        );
        exec(&mut g, "restore");
        assert_eq!(settle_scries(&mut g), vec![1; spent]);
    }

    for (spell, land, col, want) in [
        ("Dragon Hatchling", "Mountain", Color::R, 1),
        ("Grizzly Bears", "Forest", Color::G, 0),
    ] {
        let mut g = setup(
            &[LAPIS_ORB, DRAGON_HATCHLING],
            &format!("any; 0B Lapis Orb of Dragonkind; 0B {land}; 0H {spell}; libs Forest*4"),
        );
        let orb = g.obj(0);
        exec(&mut g, "mana 0; req; mana 1; req; cast 2");
        spend_restricted(&mut g, BTreeMap::from([(col, 1.into())]), None);
        assert_eq!(triggers_from(&g, orb), want);
        exec(&mut g, "restore");
        assert_eq!(settle_scries(&mut g), vec![2; want]);
    }

    let mut g = setup(
        &[
            SCALED_NURTURER,
            DRAGON_HATCHLING,
            crate::token_controllers::ACT_OF_AGGRESSION,
        ],
        "any; 0B Scaled Nurturer; 0H Dragon Hatchling; 0B Mountain; 1H Act of Aggression; 1B Mountain*5; libs Forest*4",
    );
    let nurt = g.obj(0);
    exec(&mut g, "mana 0; req; pass");
    crate::token_controllers::aggression(&mut g, 3, nurt, &[4, 5, 6, 7, 8]);
    exec(&mut g, "settle");
    check(&g, "ctrl 0=1");
    assert_eq!(g.state.rules.players[0].restricted_mana.len(), 1);
    exec(&mut g, "mana 2; req; cast 1");
    spend_restricted(&mut g, BTreeMap::from([(Color::R, 1.into())]), None);
    assert_eq!(triggers_from(&g, nurt), 1);
    exec(&mut g, "settle");
    check(&g, "life 0=42");
}

const FORUM: &str = record!("ace6403d-9fac-4d0f-a6ea-eb2ff3da259d");
const OPAL_PALACE: &str = record!("aa6723a2-75da-49f5-a1ba-cbfa82c55301");

/// CR 106.6a, 614.1c: each Guildmages' Forum unit spent on a multicolored creature spell adds
/// its own counter; Opal Palace counts command casts including this one (CR 614.12, 903.8).
#[test]
fn spent_mana_adds_entry_counters() {
    for (spell, island, want) in [("Trygon Predator", true, 2), ("Grizzly Bears", false, 0)] {
        let mut g = setup(
            &[FORUM, super::filter_terms::TRYGON_PREDATOR],
            &format!(
                "any; 0B Guildmages' Forum*2; 0B Forest*2; 0B Island; 0H {spell}; libs Forest*4"
            ),
        );
        exec(
            &mut g,
            "mana 0; pick 1; pay 2; col G; mana 1; pick 1; pay 3; col G",
        );
        let mut un = BTreeMap::new();
        if island {
            exec(&mut g, "mana 4; req");
            un.insert(Color::U, 1.into());
        }
        exec(&mut g, "cast 5");
        spend_restricted(&mut g, un, None);
        exec(&mut g, "settle");
        check(&g, &format!("ctr 5:+1={want}"));
    }

    let mut g = setup(
        &[OPAL_PALACE, super::planeswalker::FREYALISE],
        "any; 0C! Freyalise, Llanowar's Fury; 0B Opal Palace; 0B Forest*5; libs Forest*4",
    );
    exec(
        &mut g,
        "mana 1; pick 1; pay 2; mana 3; mana 4; mana 5; mana 6; cast 0",
    );
    spend_restricted(&mut g, BTreeMap::from([(Color::G, 4.into())]), None);
    g.checked_recoverable();
    exec(&mut g, "settle");
    check(&g, "ctr 0:+1=1; ctr 0:loyalty=3");
}

const STUDY_HALL: &str = record!("eb735501-19e7-4910-aa6a-6667fff6f4e5");
const GOGGLES: &str = record!("f76bcbfe-483f-4e63-8425-76feca1abf3e");
const GILANRA: &str = record!("4bda947d-493f-47a0-b0d2-516a6ef6b2c0");

/// CR 106.6, 701.22b, 903.8: Study Hall counts the event commander's casts from the command zone,
/// this one included; a cast from hand counts none, and another spell makes no trigger.
#[test]
fn study_hall_scries_by_command_zone_casts_of_the_spell() {
    let recast =
        "play 0 pay=2 check; play 7 t=0 pay=6 prio; choice; flag cmd; settle; mana 4; mana 5; req";
    for (zone, before, cast, white, triggers, scries) in [
        ("C", recast, "cast 0", Some(2), 1, vec![2]),
        ("H", "req", "cast 0", None, 1, vec![]),
        ("C", "req", "cast 8", None, 0, vec![]),
    ] {
        let mut g = setup(
            &[STUDY_HALL],
            &format!(
                "0{zone}! Isamaru, Hound of Konda; 0B Study Hall; 0B Plains*4; 0B Mountain; 0H Lightning Bolt; 0H Soul's Attendant; libs Forest*6"
            ),
        );
        let hall = g.obj(1);
        exec(&mut g, before);
        exec(&mut g, "mana 1; pick 1; pay 3; col W");
        exec(&mut g, cast);
        let un = white.map(|n: i64| (Color::W, n.into()));
        spend_restricted(&mut g, un.into_iter().collect(), None);
        assert_eq!(triggers_from(&g, hall), triggers);
        exec(&mut g, "restore");
        assert_eq!(settle_scries(&mut g), scries);
    }
}

/// CR 603.7c, 608.2h, 707.10c: Pyromancer's Goggles copies the spell its mana paid for, even after
/// that spell was countered.
#[test]
fn goggles_copy_a_spell_countered_under_the_trigger() {
    let mut g = setup(
        &[GOGGLES, super::colour_counts::COUNTERSPELL],
        "0B Pyromancer's Goggles; 0H Lightning Bolt; 1H Counterspell; 1B Island*2",
    );
    exec(&mut g, "mana 0; req; cast 1; t p1");
    spend_restricted(&mut g, BTreeMap::new(), None);
    exec(
        &mut g,
        "chk stack=2; chk reads 1=stack:1; restore; pass; cast 2; t s0; pay 3,4; pass 4; req; chk zone 1=G0; chk stack=1; chk reads 1=stack:!; restore; pass 4; t p2; settle",
    );
    check(&g, "life 1=40; life 2=37");
}

/// CR 702.26d, 603.7e: a producer that phases out hasn't left, so its mana
/// still reads the permanent itself.
#[test]
fn spent_mana_draws_while_its_producer_is_phased_out() {
    mtg_witness::run(
        &[GILANRA, record!("82506e51-3fe1-446f-83c9-69e67583cefc")],
        "0B Gilanra, Caller of Wirewood; 0H Colossal Dreadmaw; 0H Slip Out the Back; 0B Island; 0B Forest*5; libs Forest*4",
        "mana 0; req; cast 2; t 0; pay 3; pass 4; req; chk phased 0=y; recover; cast 1; pay 4..=8; settle",
        "hand 0=1",
    );
}

/// CR 605.1a: Gilanra's delayed draw is no part of the mana ability, which uses no stack.
#[test]
fn gilanra_draws_for_a_spell_of_mana_value_six() {
    for (spell, green, drawn) in [("Colossal Dreadmaw", 5, 1), ("Gilded Lotus", 4, 0)] {
        let board =
            format!("0B Gilanra, Caller of Wirewood; 0H {spell}; 0B Forest*5; libs Forest*4");
        let mut g = setup(&[GILANRA], &board);
        exec(&mut g, "mana 0; req; chk stack=0; mana 2; mana 3; mana 4");
        exec(&mut g, "mana 5; mana 6; req; cast 1");
        spend_restricted(&mut g, BTreeMap::from([(Color::G, green.into())]), None);
        exec(&mut g, "restore; settle");
        check(&g, &format!("hand 0={drawn}"));
    }
}
