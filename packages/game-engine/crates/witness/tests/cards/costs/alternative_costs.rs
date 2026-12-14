//! Alternative-cost & graveyard keywords: evoke, unearth, retrace, dash, graveyard abilities/triggers.
//! CR 113.6m, 118.9, 400.7, 601.2b/f-h, 603.4, 603.7, 614.1a, 702.74a, 702.81a, 702.84a, 702.109a, 903.9b.
use super::*;
use mtg_witness::{check, exec, run_cases, setup};

const MULLDRIFTER: &str = record!("24d0f5e7-0d9e-4b76-900e-a7274e80312d");
const DREGSCAPE_ZOMBIE: &str = record!("be9d1346-4416-4ade-ae84-7a4121e0bd12");
const GRIPTIDE: &str = record!("5a6bbc45-6cb8-40ff-9f7c-7b2c5713dd78");
const GOD_PHARAOHS_STATUE: &str = record!("183954d2-7b40-4c7e-adfa-d80191ab5ad6");
const FLAME_JAB: &str = record!("05eccdee-84f8-42d5-b79c-36d081656915");
const KOLAGHAN_STORMS_FURY: &str = record!("f6e160c1-b29f-4f3d-ab55-43ffe3ab4acf");
const MARDU_SCOUT: &str = record!("c18ab011-c5e0-4174-b623-d89e4d745ce6");
const TUNNEL_RATS: &str = record!("0a8e5c48-885d-4ea8-9c68-a3e9213d4289");
const SQUEE: &str = record!("0ef760f4-bbec-4735-8d60-fc24d973452a");
const BLOODGHAST: &str = record!("e97f9c2b-b41e-4f36-9245-77c0ac125647");
const SCOURGE: &str = record!("32972d7a-c7c6-437c-8e7c-6c7d56b130e4");
const LIER: &str = record!("f224db3d-cdd2-43f2-b625-4b861efa6449");
const DEMONIC_EMBRACE: &str = record!("d185c829-ef12-403a-a071-7520a0293d4a");

#[test]
fn alternative_cost_and_graveyard_scenarios() {
    run_cases(&[
        (
            "evoke decline reverses when short on mana",
            &[MULLDRIFTER],
            "0H Mulldrifter; 0B Island*3",
            "cast 0; chk reason=0:AdditionalCosts; chk offer_cost=evoke=2+U; add_cost -; req; restore; chk cost=4+U; pay 1..=3; chk reason=0:Priority",
            "stack=0; zone 0=H0",
        ),
        (
            "unearth haste attack and end-step exile",
            &[DREGSCAPE_ZOMBIE],
            "0G Dregscape Zombie; 0B Swamp; 0H Dregscape Zombie",
            "chk can_act 0=y; chk can_act 2=n; act 0; restore; pay 1; chk zone 0=G0; settle_order; chk zone 0=B; to Attackers; chk has_offer=0; atk 0->1; to End; settle_order",
            "zone 0=E; life 1=38",
        ),
        (
            "a returned creature keeps haste through recovery until end-step sacrifice",
            &[record!("d1a6aa5f-2ad6-4bc7-82f0-4262f66af730")],
            "0B Apprentice Necromancer; 0G Grizzly Bears; 0B Swamp",
            "act 0; t 1; pay 2; settle; chk zone 1=B; recover; to Attackers; chk has_offer=1; atk 1->1; to End; settle_order",
            "zone 1=G0; life 1=38",
        ),
        (
            "graveyard activated ability returns to battlefield tapped once",
            &[TUNNEL_RATS],
            "0G Tunnel Rats; 0B Tunnel Rats; 0B Swamp*10",
            "chk can_act 0=y; chk can_act 1=n; act 0; pay 2..=6; restore; act 0; pay 7..=11; restore; chk stack=2; settle_order",
            "zone 0=B; tap 0=y; inc 0=1",
        ),
        (
            "graveyard permission alternative cost sacrifices instead of the mana cost",
            &[SCOURGE],
            "0G Scourge of Nel Toth; 0B Grizzly Bears*2; 0B Swamp*2",
            "cast 0; req; chk reason=Pay; pay 3,4; req; chk reason=0:SacrificeCost; pickc 1; req; pickc 2; settle",
            "zone 0=B; zone 1=G0; zone 2=G0",
        ),
        (
            "printed and granted flashback show the chosen cost and grantor",
            &[LIER, THINK_TWICE],
            "0B Lier, Disciple of the Drowned; 0G Lightning Bolt; 0B Mountain; 0G Think Twice",
            "chk can_cast 3=Flashback Think Twice=2+U@-; chk can_cast_grant 3=Flashback Think Twice=1+U@Lier, Disciple of the Drowned; cast 1; t p1; pay 2; recover; chk stack_cast 1=flashback@Lier, Disciple of the Drowned; settle",
            "zone 1=E; life 1=37",
        ),
        (
            "graveyard permission added cost pays life and discards",
            &[DEMONIC_EMBRACE],
            "0G Demonic Embrace; 0B Grizzly Bears; 0B Swamp*3; 0H Island",
            "chk can_cast 0=Cast Demonic Embrace from your graveyard=1+B,B=Pay 3 life|Discard a card@Demonic Embrace; cast 0; t 1; pay 2,3,4; req; pickc 5; settle",
            "zone 0=B; zone 5=G0; life 0=37",
        ),
        (
            "squee upkeep graveyard trigger",
            &[SQUEE],
            "0G Squee, Goblin Nabob; 0B Squee, Goblin Nabob; 0H Swamp; libs Island*8",
            "to_choice; chk reason=0:OptionalEffect; chk triggers=1; opt y; settle_order",
            "zone 0=H0; inc 0=1",
        ),
        (
            "bloodghast landfall graveyard trigger",
            &[BLOODGHAST],
            "0G Bloodghast; 0B Bloodghast; 0H Swamp; libs Island*8",
            "land 2; req; chk stack=1; to_choice; chk reason=0:OptionalEffect; opt y; settle_order",
            "zone 0=B; inc 0=1",
        ),
        (
            "flame jab retrace unavailable without land in hand",
            &[FLAME_JAB],
            "0G Flame Jab; 0B Mountain; 0H Lightning Bolt*2",
            "",
            "can_cast 0=n",
        ),
        (
            "flame jab retrace discards only land and returns to graveyard",
            &[FLAME_JAB],
            "0G Flame Jab; 0B Mountain; 0H Lightning Bolt; 0H Forest",
            "chk can_cast 0=y; cast 0; t p1; pay 1; chk reason=0:ChosenObjectCost; chk offer_objs=3; pickc 3; settle_order",
            "zone 0=G0; zone 2=H0; zone 3=G0; life 1=39",
        ),
        (
            "dash replaces cost grants haste and bounces at end step",
            &[MARDU_SCOUT],
            "0H Mardu Scout; 0B Mountain; 0B Forest",
            "cast 0; chk reason=0:AdditionalCosts; chk offer_cost=dash=1+R; add_cost dash; req; restore; pay 1,2; settle_order; to Attackers; chk has_offer=0; atk 0->1; to End; settle_order",
            "zone 0=H0; life 1=37",
        ),
        (
            "declined dash pays printed cost has no haste and stays",
            &[MARDU_SCOUT],
            "0H Mardu Scout; 0B Mountain*2",
            "cast 0; chk offer_cost=dash=1+R; add_cost -; req; restore; pay 1,2; settle_order; to Attackers; chk no_offer=0; atk -; to End; settle_order",
            "zone 0=B; life 1=40",
        ),
        (
            "dash commander return to hand",
            &[KOLAGHAN_STORMS_FURY],
            "profile=r4-cost-witness; unstarted; 0H! Kolaghan, the Storm's Fury; 0B Swamp; 0B Mountain; 0B Forest*3; libs Island*4",
            "cast 0; add_cost dash; req; pay 1..=5; settle_order; to_choice; chk reason=0:CommanderReturn; flag dest; settle_order",
            "zone 0=H0",
        ),
        (
            "dash commander return to command zone",
            &[KOLAGHAN_STORMS_FURY],
            "profile=r4-cost-witness; unstarted; 0H! Kolaghan, the Storm's Fury; 0B Swamp; 0B Mountain; 0B Forest*3; libs Island*4",
            "cast 0; add_cost dash; req; pay 1..=5; settle_order; to_choice; chk reason=0:CommanderReturn; flag cmd; settle_order",
            "zone 0=C0",
        ),
    ]);
}

#[test]
fn mulldrifter_evoke_checks_intervening_if_at_match_and_resolution() {
    for (evoke, lands, script, ending) in [
        (
            true,
            3,
            "add_cost evoke; req; restore; chk cost=2+U; pay 1..=3",
            "hand 0=2; zone 0=G0",
        ),
        (
            false,
            5,
            "add_cost -; req; restore; chk cost=4+U; pay 1..=5",
            "hand 0=2; zone 0=B",
        ),
    ] {
        let mut g = setup(
            &[MULLDRIFTER],
            &format!("0H Mulldrifter; 0B Island*{lands}"),
        );
        assert_eq!(
            g.definition(CardId(0))
                .unwrap()
                .characteristics
                .mana_cost
                .generic,
            4.into()
        );
        exec(
            &mut g,
            &format!("cast 0; chk offer_cost=evoke=2+U; {script}"),
        );
        let card = g.state.rules.stack.last().unwrap().source.unwrap().card;
        exec(&mut g, "settle_order");
        check(&g, ending);
        let checks: Vec<_> = g
            .trace()
            .diagnostics()
            .filter_map(|e| match e {
                Event::TriggerConditionChecked {
                    source,
                    stage,
                    check,
                    ..
                } if source.card == card => Some((
                    matches!(stage, InterveningStage::Match { .. }),
                    check.passed,
                )),
                _ => None,
            })
            .collect();
        assert_eq!(
            checks,
            if evoke {
                vec![(true, true), (false, true)]
            } else {
                vec![(true, false)]
            }
        );
    }
}

#[test]
fn unearth_exile_replacement_redirects_graveyard_and_library_moves() {
    mtg_witness::lower_tiers(DREGSCAPE_ZOMBIE, Tiers::EXECUTES);
    for (cards, board, kill, proposed) in [
        (
            &[DREGSCAPE_ZOMBIE][..],
            "any; 0G Dregscape Zombie; 0B Swamp; 0H Lightning Bolt; 0B Mountain",
            "cast 2; t 0; pay 3; settle_order",
            Zone::Graveyard { owner: PlayerId(0) },
        ),
        (
            &[DREGSCAPE_ZOMBIE, GRIPTIDE][..],
            "any; 0G Dregscape Zombie; 0B Swamp; 1H Griptide; 1B Island*4",
            "pass; cast 2; t 0; pay 3..=6; settle_order",
            Zone::Library { owner: PlayerId(0) },
        ),
    ] {
        let mut g = setup(cards, board);
        exec(&mut g, "act 0; pay 1; settle_order; chk zone 0=B");
        let zombie = g.obj(0);
        let lib_before = g.state.rules.libraries[&PlayerId(0)].clone();
        g.actual_journal = Some(Box::default());
        exec(&mut g, kill);
        check(&g, "zone 0=E");
        let journal = g.actual_journal.take().unwrap();
        let (actual, mv) = journal
            .actuals
            .iter()
            .find_map(|a| {
                a.zone_change()
                    .filter(|m| m.previous == zombie)
                    .map(|m| (a, m))
            })
            .expect("replaced move");
        assert_eq!(
            mv.redirect,
            Some(ZoneRedirect {
                proposed_destination: proposed,
                destination: Zone::Exile,
                applied: vec![MoveReplacementKey::ExileOnLeave],
            })
        );
        assert!(actual.lineage.is_some() && actual.produced_by_effect());
        assert_eq!(g.state.rules.libraries[&PlayerId(0)], lib_before);
        exec(&mut g, "to End; settle_order; recover");
    }
}

#[test]
fn simulator_plans_graveyard_casts_and_dash_only_from_the_engine_quote() {
    use mtg_sim::policy::{Policy, Strategy};
    for (raw, board, graveyard, generic) in [
        (FLAME_JAB, "0G Flame Jab; 0H Plains*2; 0B Mountain", true, 0),
        (
            MARDU_SCOUT,
            "0H Mardu Scout; 0H Plains*2; 0B Mountain; 0B Forest",
            false,
            1,
        ),
    ] {
        for statue in [false, true] {
            let tax = if statue {
                "; 1B God-Pharaoh's Statue"
            } else {
                ""
            };
            let mut g = setup(
                &[raw, GOD_PHARAOHS_STATUE],
                &format!("any; {board}; 0G Swamp*5{tax}"),
            );
            let cat = g.prepared.catalog.clone();
            let mut strat = Strategy::new(&cat, Policy::Develop, [0; 4]);
            let pass = Candidate::Action {
                action: Action::Pass,
            };
            let (ans, d) = loop {
                let req = g.req();
                let o = g.observe_seat(0);
                let d = o.decision.clone().unwrap();
                let ans = strat.choose_with_game(&o, &g).unwrap();
                let is_land = |a: &Answer| matches!(a, Answer::Pick { picks } if matches!(d.candidate(picks[0][0]), Ok(Candidate::Action { action: Action::PlayLand { .. } })));
                if is_land(&ans) {
                    g.reply(&req, ans);
                    continue;
                }
                let guess = Strategy::new(&cat, Policy::Develop, [0; 4])
                    .choose(&o)
                    .unwrap();
                assert!(is_land(&guess) || guess == d.pick_one(&pass).unwrap());
                break (ans, d);
            };
            let cast = d
                .candidates
                .iter()
                .find(|c| {
                    matches!(
                        c,
                        Candidate::Action {
                            action: Action::Cast { .. }
                        }
                    )
                })
                .unwrap()
                .clone();
            let Candidate::Action {
                action: Action::Cast { card },
            } = &cast
            else {
                unreachable!()
            };
            let quote = if graveyard {
                g.quote_cast_cost(PlayerId(0), card, None).unwrap()
            } else {
                g.quote_alternative_cast_cost(PlayerId(0), card)
                    .unwrap()
                    .unwrap()
                    .1
            };
            assert_eq!(
                quote.generic,
                Quantity::from(generic + if statue { 2 } else { 0 })
            );
            assert_eq!(ans, d.pick_one(if statue { &pass } else { &cast }).unwrap());
        }
    }
}
