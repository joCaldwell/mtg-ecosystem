//! Spell total cost counting announced targets, variable target bounds, and KIR rejections.
//! CR 115.3, 115.6, 400.7, 601.2b/c/f, 608.2b/d, 611.2c, 118.7.
use super::*;
use mtg_contracts::kir::{Amount, SpellCostChange, StaticEffect, StaticRule};
use mtg_witness::{check, exec, run_cases, setup};

const KIORAS_DISMISSAL: &str = record!("6f866b14-dcdd-4c7d-b935-6db431d83b86");
const CONSIGN_TO_DUST: &str = record!("8ac493f2-9519-44d7-b6ac-8c020ad2cede");
const SPHERE_OF_RESISTANCE: &str = record!("09c96077-3804-4f12-a613-5bebc5e0413f");
const HINATA_DAWN_CROWNED: &str = record!("aee473c7-c659-421c-96b5-05f57ca2ed97");
const AGONY_WARP: &str = record!("377c217b-ddad-4e1a-9122-f347113d3dfa");
const SHATTERING_BLOW: &str = record!("dc9374df-134d-4d32-842e-991e2bfb2dc1");
const SWAY_OF_ILLUSION: &str = record!("9a7e2298-8855-43a7-8cb1-4b31e4058c3f");
const PHALANX_FORMATION: &str = record!("799e7bb4-b03c-4568-b321-7810868bdcd7");
const DWARVEN_SONG: &str = record!("29b7a220-cfcf-4b44-a5fb-737fd47d46cb");
const HEARTS_ON_FIRE: &str = record!("c7502366-1a13-473a-b952-a26ce2e21cf2");
const WAVE_OF_INDIFFERENCE: &str = record!("932a47fa-9b78-4c7b-8df8-65e0309d663c");
const BLINDING_FLARE: &str = record!("3c8b0a8a-8f80-4c3e-8f27-fb1df94aa0d4");
const RUNED_ARCH: &str = record!("32717625-46c6-45c5-ad0a-fb6a91f9878c");

fn mana(generic: i64, colored: &[Color]) -> ManaCost {
    ManaCost {
        generic: generic.into(),
        colored: colored.to_vec(),
    }
}
fn hand_handle(g: &Game, seat: u8) -> ObjectHandle {
    g.observe_seat(seat)
        .view
        .objects
        .into_iter()
        .find(|o| {
            o.zone
                == Zone::Hand {
                    owner: PlayerId(seat),
                }
        })
        .unwrap()
        .handle
}

#[test]
fn target_count_cost_locking_and_variable_target_set_scenarios() {
    run_cases(&[
        (
            "consign to dust locks 4GG and paid stays unchanged if a target dies in response",
            &[CONSIGN_TO_DUST],
            "any; 0H Consign to Dust; 0B Forest*6; 1B Sol Ring; 2B Glorious Anthem; 1H Shatter; 1B Mountain*2; libs Island*2",
            "cast 0; t 7,8; req; chk cost=4+G,G; pay 1..=6; pass; cast 9; t 7; pay 10,11; settle",
            "zone 7=G1; zone 8=G2; zone 0=G0",
        ),
        (
            "sway of illusion zero targets resolves and draws",
            &[SWAY_OF_ILLUSION],
            "any; 0H Sway of Illusion; 0B Island*5; 0B Grizzly Bears; 1B Llanowar Elves; 2B Storm Crow; 3B Grizzly Bears; libs Island*2",
            "cast 0; t -; pay 1,2; choice; col W; settle",
            "hand 0=1; zone 0=G0; col 6=G; col 7=G; col 8=U; col 9=G",
        ),
        (
            "sway of illusion partial bounce skips departed member",
            &[SWAY_OF_ILLUSION],
            "any; 0H Sway of Illusion; 0B Island*5; 0B Grizzly Bears; 1B Llanowar Elves; 2B Storm Crow; 3B Grizzly Bears; 1H Unsummon; 1B Island; libs Island*2",
            "cast 0; t 6,7,8; pay 1,2; pass; cast 10; t 7; pay 11; choice; col W; settle",
            "hand 0=1; zone 0=G0; zone 7=H1; col 6=W; col 8=W; col 9=G",
        ),
        (
            "sway of illusion fizzles when sole target leaves and draws nothing",
            &[SWAY_OF_ILLUSION],
            "any; 0H Sway of Illusion; 0B Island*5; 0B Grizzly Bears; 1B Llanowar Elves; 2B Storm Crow; 3B Grizzly Bears; 1H Unsummon; 1B Island; libs Island*2",
            "cast 0; t 7; pay 1,2; pass; cast 10; t 7; pay 11; settle",
            "hand 0=0; zone 0=G0; zone 7=H1; col 6=G",
        ),
        (
            "phalanx formation strive grants double strike to chosen subset",
            &[PHALANX_FORMATION],
            "any; 0H Phalanx Formation; 0B Plains*5; 0B Grizzly Bears; 1B Llanowar Elves; 2B Storm Crow; 3B Grizzly Bears; libs Island*2",
            "cast 0; t 6,8; req; chk cost=3+W,W; pay 1..=5; settle",
            "zone 0=G0; has_kw 6=double strike; no_kw 7=double strike; has_kw 8=double strike; no_kw 9=double strike",
        ),
        (
            "dwarven song uncastable without creatures",
            &[DWARVEN_SONG],
            "any; 0H Dwarven Song; 0B Mountain*2; libs Island*2",
            "",
            "can_cast 0=n",
        ),
        (
            "hearts on fire uncastable without creatures",
            &[HEARTS_ON_FIRE],
            "any; 0H Hearts on Fire; 0B Mountain*2; libs Island*2",
            "",
            "can_cast 0=n",
        ),
    ]);
}

#[test]
fn kioras_dismissal_and_hinata_quotes_and_locked_totals() {
    use Color::{B, G, R, U};
    let def = mtg_witness::lower(KIORAS_DISMISSAL);
    definition_tiers(&def).unwrap();
    assert!(def.static_abilities.iter().any(|a| matches!(
        &a.effect,
        StaticEffect::Rule { rule: StaticRule::SpellCost { change: SpellCostChange::Increase { mana: m }, multiplier: Some(Amount::SpellTargets { beyond: 1 }), .. }, .. }
        if *m == mana(0, &[U])
    )));
    for (chosen, taxed, total, pay, want) in [
        ("-", false, "0+U", "1", "zone 5=B; zone 6=B; zone 7=B"),
        ("5", false, "0+U", "1", "zone 5=H1; zone 6=B; zone 7=B"),
        (
            "5,6,7",
            false,
            "0+U,U,U",
            "1..=3",
            "zone 5=H1; zone 6=H2; zone 7=H3",
        ),
        (
            "5,6,7",
            true,
            "1+U,U,U",
            "1..=4",
            "zone 5=H1; zone 6=H2; zone 7=H3",
        ),
    ] {
        let tax = if taxed {
            "; 1B Sphere of Resistance"
        } else {
            ""
        };
        let mut g = setup(
            &[KIORAS_DISMISSAL, SPHERE_OF_RESISTANCE],
            &format!(
                "any; 0H Kiora's Dismissal; 0B Island*4; 1B Glorious Anthem; 2B Dega Sanctuary; 3B Glorious Anthem{tax}; libs Island*2"
            ),
        );
        let h = hand_handle(&g, 0);
        assert_eq!(
            g.quote_cast_cost(PlayerId(0), &h, None).unwrap(),
            mana(i64::from(taxed), &[U])
        );
        assert!(
            !g.cast_cost_reduced_by_targets(PlayerId(0), &h, CardFace::Front)
                .unwrap()
        );
        exec(&mut g, "cast 0; req; chk reason=Targets");
        for n in 0..4u32 {
            assert_eq!(
                g.quote_announced_targets_cost(PlayerId(0), n).unwrap(),
                mana(i64::from(taxed), &vec![U; n.max(1) as usize])
            );
        }
        assert!(g.quote_announced_targets_cost(PlayerId(1), 1).is_err());
        exec(
            &mut g,
            &format!("t {chosen}; req; chk cost={total}; recover"),
        );
        assert!(g.quote_announced_targets_cost(PlayerId(0), 0).is_err());
        exec(&mut g, &format!("pay {pay}; settle"));
        check(&g, &format!("{want}; zone 0=G0"));
    }

    for (caster, spell, target_cmd, cost) in [
        (0u8, "Consign to Dust", "t 4,5; ", "2+G,G"),
        (0, "Kiora's Dismissal", "t 5,6; ", "0+U,U"),
        (0, "Shatter", "t 4; ", "0+R"),
        (0, "Sol Ring", "", "1"),
        (1, "Shatter", "t 4; ", "2+R"),
        (1, "Agony Warp", "t 3 | 3; ", "2+U,B"),
    ] {
        let mut g = setup(
            &[
                HINATA_DAWN_CROWNED,
                CONSIGN_TO_DUST,
                KIORAS_DISMISSAL,
                AGONY_WARP,
            ],
            &format!(
                "any; {caster}H {spell}; 0B Hinata, Dawn-Crowned; 0B Island; 2B Grizzly Bears; 2B Sol Ring; 2B Glorious Anthem; 3B Dega Sanctuary; libs Island*2"
            ),
        );
        if caster == 1 {
            exec(&mut g, "pass");
        }
        assert_eq!(
            g.cast_cost_reduced_by_targets(
                PlayerId(caster),
                &hand_handle(&g, caster),
                CardFace::Front
            )
            .unwrap(),
            caster == 0
        );
        exec(
            &mut g,
            &format!("cast 0; {target_cmd}req; chk reason=Pay; chk cost={cost}; recover"),
        );
    }
    let _ = (B, G, R);
}

#[test]
fn simulator_target_count_reduction_and_hybrid_bound() {
    use mtg_sim::policy::{Policy, Strategy};
    let sim_pay = |g: &mut Game, total: ManaCost| {
        let cat = g.prepared.catalog.clone();
        let mut strat = Strategy::new(&cat, Policy::Develop, [0; 4]);
        for _ in 0..24 {
            let d = g.req();
            if d.reason == Reason::Priority && !g.state.rules.stack.is_empty() {
                break;
            }
            let ans = strat.choose_with_game(&g.observe_seat(0), g).unwrap();
            g.reply(&d, ans);
            assert_restorable(g);
        }
        let e = g.state.rules.stack.last().unwrap();
        assert_eq!((&e.total_cost, &e.paid), (&total, &Some(total.clone())));
        g.settle_and_recover();
    };

    let mut def = mtg_witness::lower(KIORAS_DISMISSAL);
    def.characteristics.mana_cost = mana(3, &[Color::U]);
    let Some(StaticEffect::Rule {
        rule: StaticRule::SpellCost {
            change, multiplier, ..
        },
        ..
    }) = def.static_abilities.iter_mut().find_map(|a| {
        matches!(
            a.effect,
            StaticEffect::Rule {
                rule: StaticRule::SpellCost { .. },
                ..
            }
        )
        .then_some(&mut a.effect)
    })
    else {
        panic!("spell cost")
    };
    *change = SpellCostChange::Reduce {
        mana: mana(1, &[]),
        floor: false,
    };
    *multiplier = Some(Amount::SpellTargets { beyond: 0 });
    assert!(definition_tiers(&def).is_ok());
    let mut g = mtg_witness::board_defs([def])
        .hand(0, "Kiora's Dismissal")
        .battlefield_n(0, "Island", 2)
        .battlefield(1, "Glorious Anthem")
        .battlefield(2, "Dega Sanctuary")
        .libraries("Island", 2)
        .game(TraceMode::Detailed);
    let h = hand_handle(&g, 0);
    assert_eq!(
        g.quote_cast_cost(PlayerId(0), &h, None).unwrap(),
        mana(3, &[Color::U])
    );
    assert!(
        g.cast_cost_reduced_by_targets(PlayerId(0), &h, CardFace::Front)
            .unwrap()
    );
    sim_pay(&mut g, mana(1, &[Color::U]));
    check(&g, "zone 3=H1; zone 4=H2");

    let mut g = setup(
        &[HINATA_DAWN_CROWNED, SHATTERING_BLOW],
        "any; 0H Shattering Blow; 0B Hinata, Dawn-Crowned; 0B Mountain; 1B Sol Ring; libs Island*2",
    );
    assert!(
        g.cast_cost_reduced_by_targets(PlayerId(0), &hand_handle(&g, 0), CardFace::Front)
            .unwrap()
    );
    sim_pay(&mut g, mana(0, &[Color::R]));
    check(&g, "zone 3=E");
}

#[test]
fn target_bounds_combat_restrictions_and_kir_rejections() {
    for (spell, refused, accepted, bounds, pay, expected) in [
        (
            "Dwarven Song",
            &[&[][..]][..],
            "3,4,5",
            "1..3",
            "1",
            "col 3=R; col 4=R; col 5=R",
        ),
        (
            "Hearts on Fire",
            &[&[][..], &[3, 4, 5][..]][..],
            "3",
            "1..2",
            "1,2",
            "pt 3=4/3; pt 4=1/1; pt 5=1/2",
        ),
    ] {
        let mut g = setup(
            &[DWARVEN_SONG, HEARTS_ON_FIRE],
            &format!(
                "any; 0H {spell}; 0B Mountain*2; 0B Grizzly Bears; 1B Llanowar Elves; 2B Storm Crow; libs Island*2"
            ),
        );
        exec(
            &mut g,
            &format!("chk can_cast 0=y; cast 0; chk offer_slot 0={bounds}"),
        );
        let d = g.next_test_decision();
        let before = g.snapshot().unwrap();
        for ids in refused {
            let picks = vec![
                ids.iter()
                    .map(|i| d.index(&Candidate::Object { object: g.obj(*i) }).unwrap())
                    .collect(),
            ];
            assert!(g.respond(d.player, d.id, Answer::Pick { picks }).is_err());
            assert_eq!(g.snapshot().unwrap(), before);
        }
        exec(
            &mut g,
            &format!("t {accepted}; pay {pay}; settle_stack; restore"),
        );
        check(&g, expected);
    }

    for (source, script, want) in [
        (
            "0H Wave of Indifference",
            "cast 0; x 2; t 7,8; pay 1..=3",
            &[][..],
        ),
        (
            "0H Wave of Indifference",
            "cast 0; x 0; t -; pay 1",
            &[(7, &[5, 6][..]), (8, &[5, 6][..])][..],
        ),
        (
            "0H Blinding Flare",
            "cast 0; t 7; pay 1",
            &[(8, &[5, 6][..])][..],
        ),
        (
            "0B Runed Arch",
            "act 0; x 1; t 5; pay 1",
            &[(7, &[6][..]), (8, &[6][..])][..],
        ),
    ] {
        let mut g = setup(
            &[WAVE_OF_INDIFFERENCE, BLINDING_FLARE, RUNED_ARCH],
            &format!(
                "any; {source}; 0B Mountain*4; 0B Grizzly Bears; 0B Llanowar Elves; 1B Grizzly Bears; 1B Storm Crow; libs Island*2"
            ),
        );
        exec(&mut g, &format!("{script}; settle_stack; restore"));
        let d = crate::evasion::attack(&mut g, &[5, 6]);
        let got: Vec<_> = crate::evasion::offered(&g, &d)
            .into_iter()
            .filter(|(_, a)| !a.is_empty())
            .collect();
        assert_eq!(
            got,
            want.iter()
                .map(|(b, a)| (*b, a.to_vec()))
                .collect::<Vec<_>>()
        );
    }

    let count = Some(Amount::SpellTargets { beyond: 0 });
    let mut stone = mtg_witness::lower(record!("28a21e56-b97f-487d-9a89-61c248192cec"));
    stone.activated[0].cost_changes[0].multiplier = count.clone();
    assert!(definition_tiers(&stone).is_err());
    let mut prop = mtg_witness::lower(record!("ea9709b6-4c37-4d5a-b04d-cd4c42e4f9dd"));
    for a in &mut prop.static_abilities {
        if let StaticEffect::Rule {
            rule: StaticRule::DeclarationCost { multiplier, .. },
            ..
        } = &mut a.effect
        {
            *multiplier = count.clone();
        }
    }
    assert!(definition_tiers(&prop).is_err());
}
