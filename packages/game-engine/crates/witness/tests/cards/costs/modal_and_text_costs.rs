//! CR 601.2b/f-h, 700.2, 702.41, 702.42, 702.96, 702.114, 702.120, 702.138, 707.10: escalate, entwine, overload, devoid, escape.
use super::*;
use mtg_witness::{exec, run_cases, setup};

const RAIN: &str = record!("074e467e-f574-4b44-b5a3-798b592a5a87");
const DOZEN_EYES: &str = record!("b1fbf818-6699-4f05-9a91-19aa296526bf");
const GRAB: &str = record!("3ceda405-8175-416a-beda-9a95f5acc60c");
const ODDS: &str = record!("f4a73cde-58bf-4719-8eb0-e039fdde4f62");
const RESISTANCE: &str = record!("bffdfe7b-f17a-41b6-a460-80280fe497d4");
const EFFORT: &str = record!("a97e760a-99c8-47ea-a875-451aca913ee7");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const RIFT: &str = record!("d75b9c82-1b49-4c3e-a1b5-aeef57d6644b");
const HEMORRHAGE: &str = record!("21465dcd-c93a-4a2c-ae10-e22ebd5cae2f");
const HERALD: &str = record!("e1890cbc-b15b-44bc-b1c0-ca3d9fd6028a");
const SENTINELS_EYES: &str = record!("0a7d6489-b239-4ce8-aea3-7b5d0e436f70");
const STRIDER: &str = record!("3adbd963-e85d-4569-963a-4472594f06f9");
const LAVAMANCER: &str = record!("37445e06-88a1-4e2e-a432-383736c9b977");
const LIONS_EYE: &str = record!("ee6099b0-fb1f-42f1-b862-7708c6e36d05");
const TOWER: &str = record!("1861e642-21d5-4232-89f3-b5557f2946c1");
const PETAL: &str = record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5");

#[test]
fn entwine_escalate_overload_and_escape_scenarios() {
    run_cases(&[
        (
            "entwine single mode pays printed cost",
            &[DOZEN_EYES],
            "any; 0H One Dozen Eyes; 0B Forest*6; libs Forest*4",
            "cast 0; chk reason=0:ChooseModes; chk offer_modes=3; mode 0; pay 1..=6; chk paid=5+G; settle",
            "tok 0=1",
        ),
        (
            "entwine all modes adds colored cost once",
            &[DOZEN_EYES],
            "any; 0H One Dozen Eyes; 0B Forest*9; libs Forest*4",
            "cast 0; chk reason=0:ChooseModes; chk offer_slot 0=0..1; chk offer_slot 1=0..1; mode 0,1; pay 1..=9; chk paid=5+G,G,G,G; settle",
            "tok 0=6",
        ),
        (
            "entwine sacrifices the creature the first mode took",
            &[GRAB],
            "any; 0H Grab the Reins; 0B Llanowar Elves; 1B Grizzly Bears; 0B Mountain*7",
            "cast 0; mode 0,1; t 2 | p1; pay 3..=9; pass 4; req; chk ctrl 2=0; recover; pickc 2; settle",
            "zone 1=B; zone 2=G1; life 1=38",
        ),
        (
            "entwine still sacrifices with the damage target gone",
            &[GRAB],
            "any; 0H Grab the Reins; 0B Llanowar Elves; 1B Grizzly Bears*2; 1H Lightning Bolt; 1B Mountain; 0B Mountain*7",
            "cast 0; mode 0,1; t 2 | 3; pay 6..=12; pass; cast 4; t 3; pay 5; pass 8; req; chk ctrl 2=0; chk zone 3=G1; recover; pickc 2; settle",
            "zone 1=B; zone 2=G1; life 0=40; life 1=40",
        ),
        (
            "a mode of several steps loses its target and the other mode still acts",
            &[ODDS],
            "any; 0H Against All Odds; 0B Grizzly Bears; 0G Llanowar Elves; 1H Lightning Bolt; 1B Mountain; 0B Plains*4",
            "cast 0; mode 0,1; t 1 | 2; pay 5..=8; pass; cast 3; t 1; pay 4; pass 4; recover; settle",
            "zone 1=G0; zone 2=B; exile=0",
        ),
        (
            "escalate single mode charges no extra",
            &[RESISTANCE],
            "any; 0H Collective Resistance; 1B Sol Ring; 1B Glorious Anthem; 0B Grizzly Bears; 0B Forest*4; libs Forest*4",
            "cast 0; chk offer_modes=7; mode 0; t 1; pay 4,5; chk paid=1+G; settle",
            "zone 1=G1; zone 2=B",
        ),
        (
            "escalate three modes charges G per extra mode",
            &[RESISTANCE],
            "any; 0H Collective Resistance; 1B Sol Ring; 1B Glorious Anthem; 0B Grizzly Bears; 0B Forest*4; libs Forest*4",
            "cast 0; mode 0,1,2; t 1 | 2 | 3; pay 4..=7; chk paid=1+G,G,G; settle",
            "zone 1=G1; zone 2=G1",
        ),
        (
            "overloaded cyclonic rift bounces opponent-controlled nonlands to owners",
            &[RIFT],
            "any; 0H Cyclonic Rift; 0>1B Sol Ring; 1>0B Grizzly Bears; 1B Forest; 0B Island*7; libs Forest*4",
            "cast 0; chk reason=0:AdditionalCosts; chk offer_cost=overload=6+U; chk offer_slot 0=0..1; recover; add_cost overload; chk chosen_costs 1=Overload; pay 4..=10; chk paid=6+U; settle",
            "zone 1=H0; zone 2=B; zone 3=B",
        ),
        (
            "escape exiles only other own graveyard cards (W)",
            &[SENTINELS_EYES],
            "any; 0G Sentinel's Eyes; 0B Grizzly Bears; 0G Forest; 0G Island; 1G Forest; 0B Plains*2; libs Forest*4",
            "cast 0; t 1; pay 5; chk reason=0:ChosenObjectCost; chk offer_count=2; chk no_offer=4; recover; pickc 2,3; settle",
            "zone 0=B; zone 2=E; zone 3=E; zone 4=G1",
        ),
        (
            "an escape one card short is offered once an artifact sacrificed for mana can be that card",
            &[SENTINELS_EYES, PETAL],
            "any; 0G Sentinel's Eyes; 0B Grizzly Bears; 0H Lotus Petal; 0G Forest; 0B Plains; libs Forest*4",
            "chk can_cast 0=n; play 2; chk can_cast 0=y; cast 0; t 1; mana 2; col W; finish; req; pickc 2,3; settle",
            "zone 0=B; zone 2=E; zone 3=E",
        ),
        (
            "so is an ability one card short",
            &[LAVAMANCER, PETAL],
            "any; 0B Grim Lavamancer; 1B Grizzly Bears; 0H Lotus Petal; 0G Forest; 0B Mountain; libs Forest*4",
            "chk can_act 0=n; play 2; chk can_act 0=y; act 0; t 1; mana 2; col R; finish; req; pickc 2,3; settle",
            "zone 1=G1; zone 2=E; zone 3=E",
        ),
        // CR 602.5, 605.1a: the Diamond waits for priority, and the Tower taps
        // for one creature only.
        (
            "but not by a mana ability that no payment can use, or use often enough",
            &[LAVAMANCER, LIONS_EYE, TOWER],
            "any; 0B Grim Lavamancer; 0B Lion's Eye Diamond; 0H Forest*3; 0B Phyrexian Tower; 0B Grizzly Bears*2; 0B Mountain; libs Forest*4",
            "chk can_act 0=n",
            "",
        ),
        (
            "escaped creature enters with its escape counters",
            &[STRIDER],
            "any; 0G Woe Strider; 0G Forest*4; 0B Swamp*5; libs Forest*4",
            "chk can_cast 0=Escape Woe Strider=3+B,B; cast 0; pay 5..=9; chk reason=0:ChosenObjectCost; chk no_offer=0; recover; pickc 4,3,2,1; settle",
            "zone 0=B; ctr 0:+1=2; zone 1=E",
        ),
    ]);
}

#[test]
fn escalate_taps_distinct_creatures_copied_entwine_and_devoid_reduction() {
    // Collective Effort: tap distinct creatures for escalate, which leaves mana advice, abandoned payment reverses.
    let mut start = setup(
        &[EFFORT],
        "any; 0H Collective Effort; 0H Colossal Dreadmaw; 0B Llanowar Elves; 1B Glorious Anthem; 0B Plains*3; 0B Forest*6; libs Forest*4",
    );
    exec(&mut start, "play 1 pay=7..=12 prio; settle");
    assert!(!start.current(start.obj(1)).unwrap().attack_ready);
    for (mask, modes, count) in [(1, "0", 0), (3, "0,1", 1), (7, "0,1,2", 2)] {
        let mut g = start.fork();
        exec(
            &mut g,
            &format!("cast 0; chk reason=0:ChooseModes; chk offer_modes=7; recover; mode {modes}"),
        );
        if mask == 7 {
            exec(&mut g, "t 1 | 3 | p0; req; chk can_mana 2=n");
            let mut ab = g.fork();
            exec(
                &mut ab,
                "mana 4; finish_undo; req; chk reason=0:Priority; chk zone 0=H0; chk tap 4=n; recover",
            );
        } else {
            exec(&mut g, if mask == 1 { "t 1" } else { "t 1 | 3" });
        }
        exec(&mut g, "mana 4; mana 5; mana 6");
        if count > 0 {
            let d = g.req();
            assert!(
                matches!(d.reason, Reason::Mana { source: None })
                    && mtg_core::mana_advice::payment_advice(
                        &g.prepared.catalog,
                        &g.observe_seat(0)
                    )
                    .is_some()
            );
            exec(&mut g, "recover");
        }
        exec(&mut g, "finish_undo");
        if count > 0 {
            exec(
                &mut g,
                &format!("req; chk reason=0:ChosenObjectCost; recover; pickc 1..={count}"),
            );
        }
        exec(
            &mut g,
            &format!(
                "req; chk reason=0:Priority; chk tap 1={}; chk tap 2={}; recover; settle; chk zone 1=G0; chk zone 3={}",
                if count >= 1 { "y" } else { "n" },
                if count >= 2 { "y" } else { "n" },
                if mask == 1 { "B" } else { "G1" }
            ),
        );
    }

    // Copied entwined Rain of Rust keeps mode_mask == Some(3), paid == None, and per-mode retargeting.
    let mut g = setup(
        &[RAIN, TWINCAST],
        "any; 0H Rain of Rust; 0H Twincast; 1B Sol Ring; 1B Forest; 1B Sol Ring; 1B Forest; 0B Mountain*9; 0B Island*2; libs Forest*4",
    );
    exec(
        &mut g,
        "cast 0; chk reason=0:ChooseModes; chk offer_modes=3; recover; mode 0,1; t 2 | 3; pay 6..=14",
    );
    let orig = g.state.rules.stack.last().unwrap().id;
    exec(
        &mut g,
        "cast 1; t s0; pay 15,16; pass 4; req; chk reason=ResolveEntityChoice; chk slot_modes 0=Destroy target artifact.; pickc 4; req; chk reason=ResolveEntityChoice; chk slot_modes 0=Destroy target land.; pickc 5; req; chk reason=Priority",
    );
    let copy = g.state.rules.stack.last().unwrap();
    assert!(copy.id != orig && copy.declaration.modes == Some(3) && copy.payment.paid.is_none());
    exec(
        &mut g,
        "recover; settle; chk zone 2=G1; chk zone 3=G1; chk zone 4=G1; chk zone 5=G1",
    );

    // Devoid: colors empty, color_identity [R, U], Herald of Kozilek reduces Reality Hemorrhage to {R} with MV 2.
    let herald = mtg_witness::lower(HERALD);
    assert!(
        herald.characteristics.colors.is_empty()
            && herald.characteristics.color_identity == [Color::R, Color::U]
    );
    let mut g = setup(
        &[HERALD, HEMORRHAGE],
        "any; 0H Reality Hemorrhage; 0B Herald of Kozilek; 0B Mountain; libs Forest*4",
    );
    exec(&mut g, "cast 0; t p1; pay 2; chk paid=0+R");
    assert_eq!(
        g.stack_mana_value(g.state.rules.stack.last().unwrap())
            .unwrap(),
        2.into()
    );
    exec(&mut g, "settle; chk life 1=38");
}
