//! CR 301.7, 302.6, 702.122: Vehicles crew total power, stack timing, summoning sickness, and cleanup reversion.
use super::*;
use mtg_witness::{check, exec, record, setup};

const FERRY: &str = record!("09726c3d-f700-4bf4-a9e7-326fe41b0a4a");

#[test]
fn crew_checks_total_power_uses_stack_and_obeys_summoning_sickness() {
    let reason = Reason::ChosenObjectCost {
        action: CostChoiceAction::Tap,
    };
    // The Bears enter before the lower-id Ornithopter. Their weights
    // must follow the published order, including the zero-power choice.
    let mut g = setup(
        &[FERRY, record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba")],
        "any; 0B Skybox Ferry; 0H Ornithopter; 0H Grizzly Bears; 0B Forest*2; libs Forest*4",
    );
    exec(
        &mut g,
        "play 2 pay=3,4; cast 1; settle; act 0; req; recover",
    );
    let d = g.expect_decision(0, reason.clone());
    assert_eq!(d.objects_offered(), [g.obj(2), g.obj(1)]);
    assert!(g.respond(d.player, d.id, d.pick_object(g.obj(1))).is_err());
    exec(
        &mut g,
        "pickc 2; settle; chk tap 1=n; chk tap 2=y; chk pt 0=4/4",
    );
    for (crew, casts, count, ferry_lands, enough) in [
        (
            "0H Llanowar Elves",
            &["cast 1; pay 2; settle"][..],
            1,
            "3..=7",
            false,
        ),
        (
            "0H Grizzly Bears",
            &["cast 1; pay 2..=3; settle"],
            1,
            "4..=8",
            true,
        ),
        (
            "0H Llanowar Elves*2",
            &["cast 1; pay 3; settle", "cast 2; pay 4; settle"],
            2,
            "5..=9",
            true,
        ),
    ] {
        for sick in [false, true] {
            let mut g = setup(
                &[FERRY],
                &format!(
                    "0{} Skybox Ferry; {crew}; 0B Forest*7; libs Island*8",
                    if sick { 'H' } else { 'B' }
                ),
            );
            let members: Vec<_> = (1..=count)
                .zip(casts)
                .map(|(c, step)| {
                    check(&g, &format!("can_cast {c}=y"));
                    exec(&mut g, step);
                    let m = g.obj(c);
                    assert!(!g.current(m).unwrap().attack_ready);
                    m
                })
                .collect();
            if sick {
                exec(
                    &mut g,
                    &format!("chk pt 0=4/4; cast 0; pay {ferry_lands}; settle"),
                );
            }
            check(
                &g,
                if enough {
                    "no_pt 0=y; can_act 0=y"
                } else {
                    "no_pt 0=y; can_act 0=n"
                },
            );
            if !enough {
                continue;
            }
            exec(&mut g, "act 0");
            let d = g.expect_decision(0, reason.clone());
            let short = d.pick_objects(members[1..].to_vec());
            assert!(g.respond(d.player, d.id, short).is_err());
            g.reply(&d, d.pick_objects(members.iter().rev().copied().collect()));
            g.expect_decision(0, Reason::Priority);
            assert!(
                members.iter().all(|id| g.current(*id).unwrap().tapped)
                    && g.characteristics(g.obj(0)).unwrap().power.is_none()
            );
            exec(
                &mut g,
                "settle; chk has_type 0=Creature; chk has_type 0=Artifact; chk pt 0=4/4; to Attackers",
            );
            let vehicle = g.obj(0);
            assert_eq!(g.req().subjects().contains(&vehicle), !sick);
            exec(
                &mut g,
                if sick {
                    "atk -; next_turn; restore; chk life 1=40; chk no_pt 0=y"
                } else {
                    "atk 0->1; blk -; next_turn; restore; chk life 1=36; chk no_pt 0=y"
                },
            );
            assert!(
                g.turn().number > 1
                    && !g
                        .characteristics(vehicle)
                        .unwrap()
                        .has_type(CardKind::Creature)
            );
        }
    }

    // CR 208.3: power-4 filter matches Skybox Ferry in graveyard, excludes instant & uncrewed Ferry.
    let g = setup(
        &[FERRY],
        "0G Skybox Ferry; 0G Lightning Bolt; 0B Skybox Ferry; libs Island*6",
    );
    let power4 = mtg_contracts::kir::Pred(vec![mtg_contracts::kir::Atom::Power {
        cmp: mtg_contracts::kir::Cmp::Exactly,
        value: mtg_contracts::kir::Amount::fixed(4),
        base: false,
    }]);
    let view = g.observe_seat(0).view;
    let matched: Vec<_> = (0..3)
        .map(|i| {
            let id = g.obj(i);
            let got = query::matches_pred(
                &g.object_facts(g.current(id).unwrap()),
                PlayerId(0),
                &power4,
            );
            let h = g.handle_for(PlayerId(0), id).unwrap();
            let vis = view.objects.iter().find(|o| o.handle == h).unwrap();
            assert_eq!(
                query::matches_pred(&query::in_view(&view, vis), PlayerId(0), &power4),
                got
            );
            got
        })
        .collect();
    assert_eq!(matched, [query::Tri::Yes, query::Tri::No, query::Tri::No]);
}

const BATTLEWAGON: &str = record!("cdfcfd2b-966a-4e03-8ed5-4fa7fab423d0");
const COLOSSUS: &str = record!("f89f7c7d-6eb3-4335-b9df-0ccaa9c50558");
const CARAVAN: &str = record!("c1eb530c-dd36-40ae-8617-6bb6969565e1");

#[test]
fn animated_vehicles_have_their_printed_stats() {
    mtg_witness::run_cases(&[
        (
            "power bonus",
            &[CARAVAN, record!("8576201b-186d-4e28-97d4-deb344f14436")],
            "any; 0B Cultivator's Caravan; 0B Hotshot Mechanic; libs Forest*8",
            "act 0; pickc 1; req; recover; settle",
            "tap 1=y; pt 0=5/5; pt 1=2/1",
        ),
        (
            "activation survives a change to its source before departure",
            &[
                CARAVAN,
                record!("8576201b-186d-4e28-97d4-deb344f14436"),
                record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a"),
            ],
            "any; 0B Cultivator's Caravan; 0B Hotshot Mechanic; 0H Disenchant; 0B Plains; libs Forest*8",
            "act 0; pickc 1; req; mana 0; col W; cast 2; t 0; pay 3; pass 4; req; recover; settle",
            "zone 0=G0; tap 1=y; stack=0",
        ),
        (
            "toughness instead of power",
            &[CARAVAN, record!("b42bdf54-9055-405c-87e6-0912dbe2bd68")],
            "any; 0B Cultivator's Caravan; 0B Giant Ox; libs Forest*8",
            "act 0; pickc 1; req; recover; settle",
            "tap 1=y; pt 0=5/5; pt 1=0/6",
        ),
        (
            "energy, then another Vehicle",
            &[BATTLEWAGON, COLOSSUS],
            "any; 0B Bespoke Battlewagon; 0B Peacewalker Colossus; 1B Bespoke Battlewagon; 0B Plains*2; libs Forest*8",
            "use 0.0; to_main 1; to_main 0; use 0.0; chk energy 0=4; use 0.3; restore; chk energy 0=0; chk pt 0=5/6; next_turn; chk no_pt 0=y; \
             to_main 0; act 1; req; chk offer_objs=0; t 0; pay 3,4; restore; settle; chk pt 0=5/6; chk no_pt 1=y; next_turn",
            "no_pt 0=y",
        ),
    ]);
}

#[test]
fn crew_tap_triggers_affect_the_vehicle_before_animation() {
    mtg_witness::run_cases(&[
        (
            "power and toughness",
            &[CARAVAN, record!("3e6f51ae-7239-4fcc-919f-aa2437e8ef15")],
            "any; 0B Cultivator's Caravan; 0B Veteran Motorist; libs Forest*8",
            "act 0; pickc 1; req; chk stack=2; recover; pass 2; req; chk no_pt 0=y; settle",
            "tap 1=y; pt 0=6/6",
        ),
        (
            "a crew copy keeps both contributors without another haste trigger",
            &[
                CARAVAN,
                record!("5e7e1b23-ac4b-4f95-9388-feb099d6779f"),
                record!("10777360-c046-43e3-ab44-9d0b926fbbf8"),
            ],
            "any; 0B Cultivator's Caravan; 0B Speedway Fanatic; 0B Grizzly Bears; 0H Peter Parker's Camera; 0B Island*3; libs Forest*8",
            "play 3 pay=4; act 0; pickc 2,1; req; chk stack=2; act 3; t s0; pay 5,6; pass 4; req; chk stack=3; recover; settle_stack",
            "tap 1=y; tap 2=y; pt 0=5/5; has_kw 0=Haste",
        ),
    ]);
}

#[test]
fn a_vehicle_copy_of_a_creature_keeps_its_size_for_crewing() {
    mtg_witness::run_cases(&[(
        "CR 208.3, 301.7b, 707.3, 707.9b: the copy, and a copy of that copy, crew as 2/2s",
        &[
            record!(witness_only "f434e266-d9d6-4058-96ff-a1bd4029d8dc"),
            record!("6c85271c-c711-49b0-a72e-9e576c33714d"), // Sculpting Steel
        ],
        "any; 0H Imposter Mech; 0H Sculpting Steel; 1B Grizzly Bears; 0B Colossal Dreadmaw*2; 0B Island*5; libs Forest*8",
        "play 0 pay=5,6 prio; choice; pickc 2; settle; play 1 pay=7..=9 prio; choice; pickc 0; settle; \
         chk no_pt 0=y; chk no_pt 1=y; act 0.g0; pickc 3; settle; chk pt 0=2/2; act 1.g0; pickc 4; settle",
        "pt 0=2/2; pt 1=2/2",
    )]);
}
