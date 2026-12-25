//! Payment advice planning, execution and refusal checks.

use super::{
    BIOMASS_MUTATION, COUNTED_SIZES, DRUDGE_SKELETONS, GLORIOUS_ANTHEM, MANA_LEAK, THINK_TWICE,
    activate, advice, answer, assert_no_advice, mana_run, part, read, staged, step,
};
use PayAnswer::{Finish, Spend};
use mtg_contracts::HybridPayment;
use mtg_core::ManaUse;
use mtg_core::mana_advice::{PaymentAdvice, advice_around, hybrid_plan, plan_for, surely_made};
use mtg_core::testkit::*;
use mtg_witness::{exec, record, setup};

/// CR 601.2g-h, 602.2b, 605.3, 608.2d: payment advice plans and executes spell, ability, and unless-pays costs.
#[test]
fn payment_advice_plans_spells_abilities_and_resolving_costs() {
    let mut g = setup(
        &[BIOMASS_MUTATION],
        "any; empty; 0H Biomass Mutation; 0B Forest*2; 0B Island; 0B Gilded Lotus",
    );
    let o = read(&mut g, 0);
    assert_eq!(advice(&g, &o), None);
    exec(&mut g, "cast 0; x 4; hyb G,U");
    let mut view = read(&mut g, 0);
    let Some(PaymentAdvice::Plan {
        anchor: PaymentAnchor::Stack { stack },
        activations,
        taps,
        ..
    }) = advice(&g, &view)
    else {
        panic!("expected plan")
    };
    assert!(taps.is_empty() && activations.len() == 4);
    let plan: Vec<_> = activations.into_iter().map(Into::into).collect();
    let mut run = mana_run(&g, &view, &plan, &taps);
    for step in &plan {
        (view, _) = activate(&mut g, &view, step, &mut run);
    }
    for expect_finish in [true, false] {
        let Some(PaymentAdvice::Answer {
            anchor: PaymentAnchor::Stack { stack: bound },
            answer: next,
        }) = advice(&g, &view)
        else {
            panic!("expected answer")
        };
        assert_eq!(bound, stack);
        if expect_finish {
            assert_eq!(
                next,
                Answer::Pay {
                    pay: Finish {
                        undo_on_failure: true,
                    }
                }
            );
        } else {
            assert!(matches!(next, Answer::Pay { pay: Spend { .. } }));
        }
        answer(&mut g, &view, next);
        view = read(&mut g, 0);
    }
    assert!(
        view.view
            .stack
            .iter()
            .any(|r| r.handle.as_ref() == Some(&stack) && r.cast_complete)
    );

    let top = |cards: &[&str], table: &str, steps: &str| {
        let mut g = setup(
            cards,
            &format!("any; profile=r4-counter-regeneration; {table}"),
        );
        exec(&mut g, steps);
        let view = read(&mut g, 0);
        let top = view.view.stack.last().unwrap();
        let (PaymentAdvice::Plan {
            anchor: PaymentAnchor::Stack { stack },
            ..
        }
        | PaymentAdvice::Answer {
            anchor: PaymentAnchor::Stack { stack },
            ..
        }) = advice(&g, &view).expect("advice")
        else {
            panic!("expected a stack anchor")
        };
        assert_eq!(top.handle.as_ref(), Some(&stack));
        (top.ability.is_some(), top.cast_complete)
    };
    assert_eq!(
        [
            top(
                &[DRUDGE_SKELETONS],
                "0B Drudge Skeletons; 0B Swamp",
                "act 0"
            ),
            top(
                &[THINK_TWICE, MANA_LEAK],
                "0H Think Twice; 1H Mana Leak; 0B Island*5; 1B Island*2",
                "cast 0; pay 2,3; pass; cast 1; t s0; pay 7,8; pass 4; req; opt y",
            ),
        ],
        [(true, false), (false, true)]
    );
}

/// CR 701.36a, 707.2, 709.5: a populated Soldier or a Room with one
/// unlocked door leaves the next spell's mana plan available. CR 116.2b,
/// 709.5e: a payable unlock, a special action, gets its own plan.
/// CR 302.6: a haste grant changes no land. CR 605.3a: a Signet is paid with
/// mana the cost's coloured symbols don't need, whichever colour the fixed
/// rule spends first. CR 601.2h: a plan leaves the other costs payable and
/// the seat's to choose.
/// CR 118.3, 122.1: a land's counter is spent only when nothing else pays.
/// CR 106.12a-b, 702.140e: extra mana is counted only when it is sure, and an
/// opponent's doubler or a merged creature stops no plan. Creatures are
/// tapped only when nothing else pays, those without mana of their own last.
#[test]
fn payment_advice_pays_what_it_names() {
    let signet = record!("2fda4fe7-8b0c-489c-a000-6d358e614e34");
    let vivid = &[record!("20b32052-f66f-4eb8-b56e-00d531907f19")][..];
    let flare = record!("97159138-c34b-416e-b079-5c952383a243");
    let heron = record!("1cadb1e1-19b6-4ce5-8eb5-7851cec7dfa3");
    let rite = record!("043f869d-b11c-4c0d-9591-2bf0df7bde55");
    let confluence = record!("d0ee5bdc-2b69-4b73-9a20-ffcc18783b29");
    let doubled = [
        record!("33de01e9-ce5a-42d4-afcb-343cd54a6d80"),
        record!("5b2364d7-a811-4595-a1b4-224c70555ffa"),
        record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
        record!("3d960d33-623a-4415-ae00-f8cffbc15f5a"),
    ];
    let manabarbs = record!("0f1afedd-c60f-454f-b84a-c8117aec0128");
    let brass = record!("f25351e3-539b-4bbc-b92d-6480acf4d722");
    let hub = record!("61c89b11-65c9-4fda-bbcd-d84de25df801");
    let tomb = [
        confluence,
        record!("23467047-6dba-4498-b783-1ebc4f74b8c2"),
        record!("5b2364d7-a811-4595-a1b4-224c70555ffa"),
    ];
    let vernal = record!("bf30b8ae-0125-4a00-bae8-ac1aa7703a08");
    let reads_power = [
        record!("1d725121-e50c-42f0-9128-56802f07c89e"),
        record!("75564721-e4e9-463a-b49e-f0c7cd6f53a7"),
    ];
    let chosen_tap = [
        rite,
        record!("4a2fea39-99d6-4766-9f2c-0a63925349cb"),
        record!("6ad8011d-3471-4369-9d68-b264cc027487"),
        record!("a97e760a-99c8-47ea-a875-451aca913ee7"),
        record!("24472823-d33c-4d96-add1-233116f6f4f7"),
        record!("90b540ab-b05a-4d29-b896-7ff5da0b101d"),
        record!("338f0ab6-f744-4e5a-a358-05e71b93758d"),
    ];
    let ring = [
        record!("ca4d3d27-ea3a-44ac-96e9-b52b563129f8"),
        record!("a32b8502-7427-48a5-a880-14516ff2fe77"),
        record!("91d01119-9b3e-4629-8cf0-bbca2c19a7cc"),
        record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
        record!("6ad8011d-3471-4369-9d68-b264cc027487"),
        record!("a972630e-651e-439d-9412-5be50da9b934"),
        record!("a5ec7ccd-d1fe-4ca6-b019-d4616c233771"),
        record!("2fda4fe7-8b0c-489c-a000-6d358e614e34"),
        THINK_TWICE,
    ];
    let shocks = [
        record!("22c044ad-77d7-4c93-953d-e2daa9686ff7"),
        record!("20283c4a-f1f0-42f0-bc08-6da87474426b"),
        record!("f1750962-a87c-49f6-b731-02ae971ac6ea"),
        record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
    ];
    let thief = "cast 0; mana 3.0=1; mana 4.0=1; mana 5.0=1; mana 6.0=1; finish; choice; t 10; settle; act 2; \
        t 0; mana 7.0=0; mana 8.0=0; mana 9.0=0; finish; settle; chk ctrl 10=0; to_turn 0; to_main 0; cast 1";
    let asked = [
        record!("cf14d4e5-5965-45ad-97f7-26facf2884b5"),
        record!("bf71c210-8fef-4eda-a943-8c52cbae6159"),
        record!("8b755881-a72d-4e21-a369-d2924eb4585a"),
        record!(witness_only "38538aff-b6f9-4c30-992e-7fd78da3c44a"),
    ];
    let grow = "cast 0; t 2; pay 2,3; settle; to_main 1; to_main 0; cast 1";
    let tested = [
        record!("5607bc18-f3b7-40b0-b97d-2e06affa99ac"),
        record!("8de3eabe-9a8f-4865-beef-a4888c081d39"),
        record!("5b2460a5-6ae5-4cad-ba94-1a9e98e6e4c0"),
        record!("43dac6fa-4cdf-49ec-9e11-2e5e8f9f928b"),
    ];
    for (cards, board, steps, after) in [
        (
            &[
                record!("5b2364d7-a811-4595-a1b4-224c70555ffa"),
                record!(witness_only "04046ae4-5c51-434b-930c-f3b1d348bf4b"),
            ][..],
            "any; 0H Raise the Alarm; 0H Rootborn Defenses; 0H Grizzly Bears; 0B Plains*5; 0B Forest*2",
            "play 0 pay=3,4; cast 1; pay 5,6,7; choice; pickc T0; settle_stack; chk tok 0=3; recover; cast 2",
            "",
        ),
        (
            &[record!(witness_only "b9ac4856-5cdb-479f-b0f5-7fa0b232a5ff")][..],
            "any; 0B Bottomless Pool; 0B Island*5",
            "unlock_right 0",
            "",
        ),
        (
            // CR 601.2h, 702.153a: the owed creature is chosen by its power,
            // which no tap changes; one that also makes mana is still there.
            &[record!("1167fe30-32b8-4381-8067-a05cd345977b")][..],
            "any; 0H A Little Chat; 0B Island*2; 0B Llanowar Elves; 0B Grizzly Bears",
            "cast 0; add_cost casualty",
            "pickc 3",
        ),
        (
            // CR 702.66a: lands alone pay.
            &[record!("5b6bdf5a-2742-4851-92cd-a857a3852836")][..],
            "any; 0H Treasure Cruise; 0B Island*8; 0G Forest*2; libs Forest*6",
            "cast 0",
            "",
        ),
        (
            // CR 119.4, 601.2h: the damage changes no creature that is owed.
            &[record!("0c936582-d4c0-4da8-bc7e-49da5a433939"), doubled[0]][..],
            "any; 0H Bone Splinters; 0B Caves of Koilos; 0B Grizzly Bears; 1B Grizzly Bears",
            "cast 0; t 3",
            "chk life 0=39; pickc 2",
        ),
        (
            // CR 702.153a: nor any power.
            &[
                record!("1167fe30-32b8-4381-8067-a05cd345977b"),
                record!("40b36bc6-c185-4bda-99e7-0118953c2c97"),
            ][..],
            "any; 0H A Little Chat; 0B Yavimaya Coast; 0B Forest; 0B Grizzly Bears",
            "cast 0; add_cost casualty",
            "chk life 0=39; pickc 3",
        ),
        (
            // CR 603.4, 605.4a: the tapped Gremlin adds to every land's mana.
            &[record!("bd7accec-ca8a-49c7-9ae4-fe97d99b4a34")][..],
            "any; 0H Grizzly Bears; 0B Barbflare Gremlin; 0B Forest*2",
            "atk 1->1; to PostcombatMain; cast 0",
            "chk tap 3=n",
        ),
        (
            // CR 605.3a: two lands stay, where six lands would strand both Signets.
            &[signet, record!("77637eff-2963-4402-88f3-ca346f762fc8")][..],
            "any; 0H Capsize; 0B Izzet Signet*2; 0B Island*6; 1B Forest",
            "cast 0; add_cost buyback; t 9",
            "chk tap 1=y; chk tap 2=y; chk tap 7=n; chk tap 8=n",
        ),
        (
            // CR 702.78a: two creatures that share a color with the spell.
            &[
                record!("d6b67c7e-3b24-4f60-8e3a-c6ca45229d7f"),
                record!("05eccdee-84f8-42d5-b79c-36d081656915"),
                record!("50608184-90d3-43d2-a221-deb186c78323"),
            ][..],
            "any; 0H Flame Jab; 0B Wort, the Raidmother; 0B Goblin Piker*2; 0B Mountain",
            "cast 0; add_cost 0; t p1",
            "pickc 2,3",
        ),
        (
            // CR 601.2h: a card that asks which mana was spent is paid for too.
            &[record!("d4c13349-2faa-46ec-bd8e-80a4e59ef407")][..],
            "any; 0H Henge Walker; 0B Island*2; 0B Swamp",
            "cast 0",
            "",
        ),
        (
            // CR 106.7: what an opponent's land could produce stays the same.
            &[
                record!("27b047e3-0d41-45e2-98e9-9391d7923a1e"),
                record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
            ][..],
            "any; 0H Grizzly Bears; 0B Exotic Orchard; 0B Lotus Petal; 1B Forest",
            "cast 0",
            "",
        ),
        // CR 605.3a: a converter without a tap makes each missing colour.
        (
            &[record!("3c9535a2-7995-42de-a56f-0a445f2dd697")][..],
            "any; 0H Infest; 0B Manaforge Cinder; 0B Island*3",
            "cast 0",
            "",
        ),
        (
            &[record!("24227761-b50e-4b9e-93a2-e82d053b3e3d")][..],
            "any; 0H Fling; 0B Grizzly Bears; 0B Mountain*2",
            "cast 0; t p1",
            "chk reason=0:SacrificeCost; pickc 1",
        ),
        (
            vivid,
            "any; 0H Vivid Marsh; 0H Grizzly Bears; 0B Forest",
            "land 0; to_main 1; to_main 0; cast 1",
            "chk tap 0=y; chk ctr 0:charge=2",
        ),
        (
            // CR 609.4b, 702.51a: {1}{W} takes one green creature, then red mana pays the {W}.
            &[
                record!("6807167a-e290-4259-940e-3cbbfa75d0a1"),
                record!("e938ee4c-d5df-4d93-bd61-9e518fb1dc30"),
                record!("c1aba8c7-d940-4d5d-a176-68cc226906de"),
            ][..],
            "any; step=Untap; 0B Stolen Strategy; 0B Savvy Trader*2; 0B Mountain; 1B Sol Ring; \
             1L Conclave Tribunal; libs Island*6",
            "to Main; cast 5",
            "chk tap 3=y",
        ),
        (
            &[
                record!("69fd4ddf-9ed8-4c56-bef3-9944daf05e4f"),
                record!("dc974eb4-72b9-4213-887b-8ee684b93420"),
            ][..],
            "any; 0H Coiling Oracle; 0B Island; 0B Flooded Grove",
            "cast 0",
            "",
        ),
        (
            &[record!("7a5dae5f-29ab-4996-b236-c754de8769bc")][..],
            "any; 0H Ainok Survivalist; 0B Mountain*3",
            "cast_down 0", // CR 702.37c: {3}, not the hidden card's cost.
            "",
        ),
        (
            &[
                record!("a3a8a044-283d-443e-bc40-c2f826d70c22"),
                record!("dbf0ad03-ab31-49d2-89b1-05b45948a61f"),
                heron,
            ][..],
            "any; 0H Grizzly Bears; 0B Forest*2; 1H Dreamtail Heron; 1B Colossal Dreadmaw; 1B Island*4; \
             1B Mana Reflection; 1B Vorinclex, Voice of Hunger; libs Forest*6",
            "to_main 1; cast 3; add_cost mutate; t 4; pay 5..=8; choice; inst 0; settle_order; to_main 0; cast 0",
            "",
        ),
        (
            // One Forest makes {G}, then {G} from each trigger.
            &[
                flare,
                record!("706ae742-1807-44b7-a4fa-f2e26f61519a"),
                record!("666af637-9282-4121-962a-048e528f9221"),
            ][..],
            "any; 0H Wild Growth; 0H Steel Leaf Champion; 0B Forest; 0B Mana Flare; libs Forest*6",
            "cast 0; t 2; pay 2; settle; to_main 1; to_main 0; cast 1",
            "",
        ),
        (
            // CR 605.4a: the enchanted Forest asks for a color as it is tapped.
            &asked[..],
            "any; 0H Fertile Ground; 0H Grizzly Bears; 0B Forest*2; libs Forest*6",
            grow,
            "",
        ),
        (
            // CR 107.14: one energy, so only one Hub makes {B}.
            &[hub, record!("feb244f8-bcb1-44cf-9940-2719221a7309")][..],
            "any; 0H Aether Hub; 0H Vampire Nighthawk; 0B Aether Hub; 0B Swamp",
            "land 0; settle; cast 1",
            "",
        ),
        (
            // One land too few: the creature with mana of its own pays.
            &[rite][..],
            "any; 0H Grizzly Bears; 0B Cryptolith Rite; 0B Grizzly Bears*2; 0B Llanowar Elves; 0B Forest",
            "cast 0",
            "chk tap 2=n; chk tap 3=n; chk tap 4=y; chk tap 5=y",
        ),
        (
            // CR 611.3a: haste while you control a Mountain, which the Petal isn't.
            &[
                record!("eaabd151-2160-4bff-82c0-3fa88659be98"),
                record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
            ][..],
            "any; 0G Anger; 0H Llanowar Elves; 0H Grizzly Bears; 0B Forest; 0B Mountain; 0B Lotus Petal",
            "play 1 pay=3; cast 2",
            "chk tap 1=y; chk zone 5=B",
        ),
        (
            &doubled[..],
            "any; life 0=3; 0H Raise the Alarm; 0B Caves of Koilos; 0B Swamp; 1B Dictate of the Twin Gods",
            "cast 0",
            "chk life 0=1",
        ),
        (
            &reads_power[..],
            "any; 0H Grizzly Bears; 0B Forest*2; 0B Selvala, Heart of the Wilds; 1B Cranial Plating",
            "cast 0",
            "chk tap 3=n",
        ),
        (
            // CR 118.3, 601.2g-h: a creature the cost may tap makes no mana.
            &chosen_tap[..],
            "any; 0B Selesnya Evangel; 0B Llanowar Elves; 0B Sol Ring",
            "act 0",
            "chk reason=0:Things; chk tap 1=n; pickc 1",
        ),
        (
            // CR 601.2g-h: what makes the mana is then sacrificed with the rest.
            &[
                record!("7d69be1e-701a-4bcb-a83e-38b4174f7828"),
                record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
            ][..],
            "any; 0H Kaervek's Spite; 0H Forest; 0B Swamp*2; 0B Lotus Petal",
            "cast 0; t p1",
            "chk hand 0=0; chk zone 2=G0; chk zone 4=G0",
        ),
        (
            // CR 611.2b: the stolen Sol Ring goes home once the Thief is sacrificed.
            &ring[..],
            "any; 0H Master Thief; 0H Rampaging Ceratops; 0B Lotus Ring; 0B Lotus Petal*7; 1B Sol Ring",
            thief,
            "",
        ),
        (
            // The Tomb and a Confluence would cost all 3 life.
            &tomb[..],
            "any; life 0=3; 0H Raise the Alarm; 0B Ancient Tomb; 0B Mana Confluence*2",
            "cast 0",
            "chk life 0=1",
        ),
        (
            &shocks[..],
            "any; 0H Kiora's Follower; 0B Breeding Pool; 0B Hallowed Fountain; 0B Lotus Petal",
            "cast 0",
            "chk tap 1=y; chk tap 2=y; chk zone 3=B",
        ),
        (
            // CR 611.3a: each tap shrinks Maraxus, so only {T}: Add {G} is sure.
            &COUNTED_SIZES[..],
            "any; 0H Selvala, Heart of the Wilds; 0B Fanatic of Rhonas; 0B Maraxus of Keld; 0B Forest; 0B Island",
            "cast 0",
            "",
        ),
        (
            // CR 107.4h: the snow lands are held for {S}{S}.
            &tested[..],
            "any; 0B Chillerpillar; 0B Training Grounds; 0B Snow-Covered Island*2; 0B Island*2",
            "act 0",
            "",
        ),
        (
            &tested[..],
            "any; 0H Myr Superion; 0B Swamp*2; 0B Llanowar Elves*2",
            "cast 0",
            "",
        ),
        (
            // The Forest leaves nothing over.
            &[record!("7c427c3d-ecd8-45ef-bebd-8f10f4a311db")][..],
            "any; 0H Llanowar Elves; 0B Gaea's Cradle; 0B Grizzly Bears*4; 0B Forest*2",
            "cast 0",
            "chk tap 1=n",
        ),
    ] {
        let mut g = setup(cards, board);
        exec(&mut g, steps);
        let mut view = read(&mut g, 0);
        let Some(PaymentAdvice::Plan { anchor, .. }) = advice(&g, &view) else {
            panic!("{board}")
        };
        // Following the advice completes the payment it names.
        while let Some(next) = advice(&g, &view) {
            match next {
                PaymentAdvice::Plan {
                    activations, taps, ..
                } => {
                    // The preview counts the plan's mana as the advice does.
                    let plan: Vec<_> = activations.into_iter().map(Into::into).collect();
                    let mut run = mana_run(&g, &view, &plan, &taps);
                    let staged = staged(&g, &view, &plan, &[], &taps);
                    let after = staged.projected.unwrap_or(staged.paid);
                    assert!(after.covered, "{board}: {after:?}");
                    if !taps.is_empty() {
                        let pay = PayAnswer::Tap { picks: taps };
                        answer(&mut g, &view, Answer::Pay { pay });
                        view = read(&mut g, 0);
                    }
                    for step in &plan {
                        (view, _) = activate(&mut g, &view, step, &mut run);
                    }
                }
                PaymentAdvice::Answer { answer: next, .. } => {
                    answer(&mut g, &view, next);
                    view = read(&mut g, 0);
                }
            }
        }
        exec(&mut g, after);
        view = read(&mut g, 0);
        let done = match anchor {
            PaymentAnchor::Stack { stack } => (view.view.stack.iter())
                .any(|row| row.handle.as_ref() == Some(&stack) && row.cast_complete),
            PaymentAnchor::Object { object } => (view.view.objects.iter()).any(|o| {
                o.handle == object && o.marks.halves().any(|half| half == SplitHalf::Right)
            }),
            PaymentAnchor::Declaration => false,
        };
        assert!(done, "{board}");
    }
    // After a land is staged by hand, the fill first drops a second payment of
    // life, then the creature, then a Forest.
    for (other, kept) in [("Forest", 2), ("Mana Confluence", 1)] {
        let mut g = setup(
            &[confluence],
            &format!("any; 0H Grizzly Bears; 0B Llanowar Elves; 0B {other}; 0B Mana Confluence"),
        );
        exec(&mut g, "cast 0");
        let view = read(&mut g, 0);
        let Some(PaymentAdvice::Plan {
            activations, taps, ..
        }) = advice(&g, &view)
        else {
            panic!("expected plan")
        };
        let handle = |n| g.handle_for(PlayerId(0), g.obj(n)).unwrap();
        let advised: Vec<PlannedMana> =
            activations.iter().map(|step| step.clone().into()).collect();
        for n in [1, 2] {
            assert!(advised.iter().any(|row| row.source == handle(n)), "{other}");
        }
        // It makes {G}, so either advised source can pay the rest.
        let hand = [step(handle(3), 0, Some(4))];
        let staged = staged(&g, &view, &hand, &advised, &taps);
        assert!(staged.projected.is_some_and(|after| after.covered));
        assert_eq!(staged.fill, [step(handle(kept), 0, Some(0))], "{other}");
    }
    // CR 107.4b, 605.4a: the lands tapped where a tap asks for a color, and
    // whether the seat is asked.
    let mut enchanted = asked.to_vec();
    enchanted.extend([
        flare,
        record!("58a2d15f-1b4b-4303-b524-8cc0d1b3e7d2"),
        record!("8dc067bf-f78f-4ac4-b6e7-b305c42cf0bc"),
        record!("43a86d36-9653-4498-a533-8b30b919cdbf"),
    ]);
    let flared = [
        flare,
        record!("046f5783-cc7b-416a-8cf6-2bcef9c2cc1a"),
        asked[2],
        record!("00ef1c55-dea1-4564-bd57-66de86cba4df"),
        record!(witness_only "0cd28580-d718-4d0b-96e3-a836c2911c27"),
    ];
    let stone = [
        record!("b5cd9c55-34ad-4e1f-92b2-527c9babc4d4"),
        record!("c97361b5-af16-4a7b-af85-a429dbaf4ad2"),
        asked[3],
    ];
    let initiate = [
        asked[0],
        record!("feb244f8-bcb1-44cf-9940-2719221a7309"),
        record!("23f93411-f83c-4ed2-abed-99cf905f7d7f"),
    ];
    // Dawn's Reflection: "an additional two mana in any combination of colors".
    let reflected = [flare, record!("362b7838-3b70-4a00-8c26-1c8b8a3b6acf")];
    let filtered = [
        brass,
        record!("514179c0-a50b-4565-8e71-9dad256edd85"),
        record!("b473e293-59e3-4e04-acf2-622604aeb25f"),
        record!("861fa80d-99e0-4332-a2b8-5aa959fd41a4"),
        record!("42bf259d-4bb9-49c3-b4ec-223dca62f4d6"),
        record!("1861e642-21d5-4232-89f3-b5557f2946c1"),
        record!("f413a83d-a40d-434c-b20a-4c707c0527fa"),
        record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
    ];
    let adamant = [record!("d4c13349-2faa-46ec-bd8e-80a4e59ef407"), stone[1]];
    let nethroi = [record!("16da72a3-d980-4dd8-99f2-8191cce00978"), stone[0]];
    let mirrored = [
        stone[1],
        record!("08aaafc7-5fc0-4c28-a361-2a22536ec080"),
        record!("05d24b0c-904a-46b6-b42a-96a4d91a0dd4"),
        signet,
    ];
    let truths = &[record!("58a2d15f-1b4b-4303-b524-8cc0d1b3e7d2")][..];
    let dead = &[record!("03259490-a789-4f96-8c5b-b410425bdd02")][..];
    for (cards, board, steps, tapped) in [
        // CR 106.1a: a split names each of its mana, for generic and colored.
        (
            &reflected[..],
            "0H Dawn's Reflection; 0H Mana Flare; 0B Forest*5",
            "cast 0; t 2; pay 3..=6; settle; cast 1",
            Some((&[2][..], false)),
        ),
        // CR 106.6: Path of Ancestry's mana, though it carries a rider, takes the
        // color that the others leave, so City of Brass deals no damage.
        (
            &filtered[..],
            "0C! Zedruu the Greathearted; 0B Path of Ancestry; 0B Mountain; 0B Swamp; 0B City of Brass; \
             0B Fetid Heath",
            "cast 0",
            Some((&[1, 2, 3, 5], false)),
        ),
        // CR 107.4h: a filter land makes the black that X takes, so no Petal goes.
        (
            &filtered[..],
            "0H Consume Spirit; 0B Fetid Heath; 0B Phyrexian Tower; 0B Swamp*2; 0B Temple Garden; 0B Lotus Petal",
            "cast 0; x 3; t p1",
            Some((&[1, 2, 3, 4, 5], false)),
        ),
        // Any color pays the generic mana that the Mountain leaves.
        (
            &enchanted[..],
            "0H Mana Flare; 0B Forest*2; 0B Mountain",
            grow,
            Some((&[2, 4], false)),
        ),
        // The spell counts the colors spent, so each is the seat's to name.
        (
            &enchanted[..],
            "0H Painful Truths; 0B Forest*2; 0B Swamp",
            grow,
            Some((&[2, 4], true)),
        ),
        // No color is {C}.
        (
            &enchanted[..],
            "0H Matter Reshaper; 0B Forest*2; 0B Mountain",
            grow,
            None,
        ),
        // An Aura that gives the land an ability of its own, for two of one
        // color: all three lands for {3}{R}, two of them for {2}{R}.
        // The land that awaken makes a creature is tapped last.
        (
            &[record!("7b4aa101-3c8a-44b3-9d87-91a4fe4fbae4")],
            "0H Ruinous Path; 0B Swamp*8; 1B Grizzly Bears",
            "cast 0; add_cost awaken; t 9,1; req",
            Some((&[2, 3, 4, 5, 6, 7, 8], false)),
        ),
        // CR 107.4f: a symbol paid with life leaves no mana to plan for.
        (
            &[record!("b33d2b77-f068-4fdc-a1a8-0353a35e3973")],
            "0H Tezzeret's Gambit; 0B Island*6",
            "cast 0; hyb life; req",
            Some((&[1, 2, 3], false)),
        ),
        // Generic mana takes {C} first, unless the hand asks for {C}.
        (
            &stone[..],
            "0H Steel Golem; 0B Island*3; 0B Mind Stone",
            "cast 0; req",
            Some((&[1, 2, 4], false)),
        ),
        // CR 601.2h, 702.44a: the mana that the spell's own text asks about:
        // three of one color, and {G} and {W}.
        (
            &adamant[..],
            "0H Henge Walker; 0B Island*3; 0B Mind Stone",
            "cast 0; req",
            Some((&[1, 2, 3], false)),
        ),
        (
            &nethroi[..],
            "0H Mythos of Nethroi; 0B Swamp*3; 0B Forest; 0B Plains; 1B Steel Golem",
            "cast 0; t 6; req",
            Some((&[1, 4, 5], false)),
        ),
        // CR 605.3a: only the Signet makes the colored mana that saves it.
        (
            &mirrored[..],
            "0H Mind Stone; 1B Void Mirror; 0B Wastes*2; 0B Izzet Signet",
            "cast 0; req",
            Some((&[2, 4], false)),
        ),
        // CR 119.3: three colors would be the last three life.
        (
            truths,
            "life 0=3; 0H Painful Truths; 0B Swamp*3; 0B Island; 0B Plains",
            "cast 0; req",
            Some((&[1, 2, 3], false)),
        ),
        // CR 113.6: the other Haunted Dead's ability wants {B} too.
        (
            dead,
            "0G Haunted Dead*2; 0H Forest*4; 0B Swamp*2; 0B Island*2",
            "act 0; req",
            Some((&[6, 8], false)),
        ),
        // Mana Flare gives {G} or {U} for the Chamber's {G}{U}.
        // Both lands could give the third {G}, but only one the second {W}.
        (
            &flared[..],
            "0H Titanic Ultimatum; 0B Selesnya Sanctuary; 0B Simic Growth Chamber; 0B Mountain; 1B Mana Flare",
            "cast 0",
            Some((&[1, 2, 3], false)),
        ),
    ] {
        let aura = if steps == grow {
            "0H Fertile Ground; "
        } else {
            ""
        };
        let mut g = setup(cards, &format!("any; {aura}{board}; libs Forest*6"));
        exec(&mut g, steps);
        let mut view = read(&mut g, 0);
        let plan = advice(&g, &view).map(|advice| match advice {
            PaymentAdvice::Plan { activations, .. } => activations,
            PaymentAdvice::Answer { .. } => panic!("{board}"),
        });
        let plan: Option<Vec<PlannedMana>> =
            plan.map(|plan| plan.into_iter().map(Into::into).collect());
        assert_eq!(plan.is_some(), tapped.is_some(), "{board}");
        let (Some(plan), Some((lands, asks))) = (plan, tapped) else {
            continue;
        };
        let mut lands: Vec<_> = (lands.iter())
            .map(|n| g.handle_for(PlayerId(0), g.obj(*n)).unwrap())
            .collect();
        let mut sources: Vec<_> = plan.iter().map(|step| step.source.clone()).collect();
        lands.sort();
        sources.sort();
        assert_eq!(sources, lands, "{board}");
        assert_eq!(staged(&g, &view, &[], &plan, &[]).fill.len(), lands.len());
        let (mut run, mut asked) = (mana_run(&g, &view, &plan, &[]), false);
        for step in &plan {
            let seat;
            (view, seat) = activate(&mut g, &view, step, &mut run);
            asked |= seat;
        }
        assert_eq!(asked, asks, "{board}");
        assert!(
            matches!(advice(&g, &view), Some(PaymentAdvice::Answer { .. })),
            "{board}"
        );
    }
    // CR 605.3a: with {C}{C} floating, one conversion pays beside the land. The
    // second, which the plan drops, doesn't count against it.
    let board = "any; 0H Fertile Ground; 0H Vampire Nighthawk; 0B Forest; 0B Sol Ring; 0B Bog Initiate; libs Forest*6";
    let mut g = setup(&initiate, board);
    let steps = "cast 0; t 2; pay 2,3; settle; to_main 1; to_main 0; mana 3; cast 1";
    exec(&mut g, steps);
    let view = read(&mut g, 0);
    let Some(PaymentAdvice::Plan { activations, .. }) = advice(&g, &view) else {
        panic!("expected plan")
    };
    let sources = activations.into_iter().map(|row| row.source);
    let kept = [4, 2].map(|n| g.handle_for(PlayerId(0), g.obj(n)).unwrap());
    assert!(sources.eq(kept));
    // Picked by hand for generic mana, the land that asks makes the red too.
    // With {C} paid by hand, whatever that land asks for pays generic.
    let flare_board = "0H Fertile Ground; 0H Mana Flare; 0B Forest*2";
    let reshaper = "0H Fertile Ground; 0H Matter Reshaper; 0B Forest; 0B Darksteel Citadel";
    // CR 118.3, 601.2h: a land pays the rest around what the seat's source takes.
    let takers = [
        record!("8d02b297-97c4-4379-9862-0a462400f66f"),
        record!("bdeb440d-a714-40e8-9038-f651e6ae45fb"),
        record!("24472823-d33c-4d96-add1-233116f6f4f7"),
        record!("a97e760a-99c8-47ea-a875-451aca913ee7"),
        record!("7c427c3d-ecd8-45ef-bebd-8f10f4a311db"),
        record!("2f5bf099-2e01-4e1c-9ebf-0ce0ac66939e"),
        record!("08c7db90-c0cf-4482-b7ee-bb033e5996d2"),
        GLORIOUS_ANTHEM,
    ];
    let altar = "0H Grizzly Bears; 0B Phyrexian Altar; 0B Grizzly Bears; 0B Forest";
    let drum = "0H Grizzly Bears; 0B Springleaf Drum; 0B Grizzly Bears; 0B Forest";
    // A creature tapped for the Drum can still be sacrificed, and the other
    // one is left for escalate.
    let cantor = "0H Grizzly Bears; 0B Springleaf Drum; 0B Wild Cantor";
    let effort = "0H Collective Effort; 0B Springleaf Drum; 0B Grizzly Bears*2; 0B Plains*2; \
         1B Colossal Dreadmaw; 1B Glorious Anthem";
    let escalate = "cast 0; mode 0,1; t 6 | 7";
    let (generic, colorless) = (part(CostPart::Generic), part(CostPart::Color(Color::C)));
    for (cards, board, steps, n, pays, takes, count) in [
        (
            &enchanted[..],
            flare_board,
            grow,
            2,
            generic.clone(),
            None,
            1,
        ),
        (&enchanted, reshaper, grow, 3, colorless, None, 1),
        (&takers, altar, "cast 0", 1, generic.clone(), Some(2), 1),
        (&takers, cantor, "cast 0", 1, generic, Some(2), 1),
        (&takers, effort, escalate, 1, None, Some(2), 2),
        (&takers, drum, "cast 0", 1, None, Some(2), 1),
    ] {
        let mut g = setup(cards, &format!("any; {board}; libs Forest*6"));
        exec(&mut g, steps);
        let view = read(&mut g, 0);
        let handle = |n| g.handle_for(PlayerId(0), g.obj(n)).unwrap();
        let mut pick = step(handle(n), 0, Some(0));
        pick.pays = pays;
        pick.takes = takes.map(handle).into_iter().collect();
        let made = surely_made(&g.prepared.catalog, &view);
        let (d, picks) = (view.decision.as_ref().unwrap(), [pick]);
        let staging = mtg_core::Staging::new(d, &picks, &[], None, &made).unwrap();
        assert!(staging.picked());
        let Some(PaymentAdvice::Plan { activations, .. }) =
            advice_around(&g.prepared.catalog, &view, &staging)
        else {
            panic!("expected plan")
        };
        let rest: Vec<_> = activations.into_iter().map(Into::into).collect();
        assert_eq!(rest.len(), count, "{board}");
        let judged = staging.judge(&rest, &[]).unwrap();
        assert!(judged.projected.unwrap().covered, "{board}");
    }
    // CR 118.3, 601.2h: the one creature that can pay is tapped for the Drum,
    // but never one of two, nor the one that escalate needs.
    let alone = "0H Collective Effort; 0B Springleaf Drum; 0B Grizzly Bears; 0B Plains*2; \
         1B Colossal Dreadmaw; 1B Glorious Anthem";
    let two =
        "0H Centaur Courser; 0B Springleaf Drum; 0B Grizzly Bears; 0B Forest*2; 0B Wild Cantor";
    let lone = "0H Centaur Courser; 0B Sol Ring; 0B Springleaf Drum; 0B Grizzly Bears";
    let drummers = [
        &takers[..],
        &[record!("6ad8011d-3471-4369-9d68-b264cc027487")],
    ]
    .concat();
    for (board, steps, taken) in [
        (lone, "cast 0", Some(3)),
        (two, "cast 0", None),
        (alone, "cast 0; mode 0,1; t 5 | 6", None),
    ] {
        let mut g = setup(&drummers, &format!("any; {board}; libs Forest*6"));
        exec(&mut g, steps);
        let mut view = read(&mut g, 0);
        let plan = match advice(&g, &view) {
            Some(PaymentAdvice::Plan { activations, .. }) => activations,
            _ => vec![],
        };
        let takes: Vec<_> = plan.iter().flat_map(|row| row.takes.clone()).collect();
        let helper = taken.map(|n| g.handle_for(PlayerId(0), g.obj(n)).unwrap());
        assert_eq!(takes, Vec::from_iter(helper), "{board}");
        let plan: Vec<_> = plan.into_iter().map(Into::into).collect();
        let mut run = mana_run(&g, &view, &plan, &[]);
        for step in &plan {
            (view, _) = activate(&mut g, &view, step, &mut run);
        }
        if let Some(n) = taken {
            exec(&mut g, &format!("pay; chk zone 0=S; chk tap {n}=y"));
        }
    }
    // CR 605.3b, 611.2b: what the Altar takes leaves the Cradle nothing to
    // count, also beside delve, or sends a stolen Sol Ring home.
    let gives_up = [
        &takers[..],
        &[
            record!("5b6bdf5a-2742-4851-92cd-a857a3852836"),
            record!("a32b8502-7427-48a5-a880-14516ff2fe77"),
            record!("67f43ac6-2a58-4b53-b5d7-0330e2a252e2"),
            record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba"),
            record!("6ad8011d-3471-4369-9d68-b264cc027487"),
        ],
    ]
    .concat();
    let steal = "cast 0; pay 2..=5; choice; t 10; settle; chk ctrl 10=0; cast 1";
    // The first pick and what it takes, the second and what it takes, and
    // whether a Forest pays the rest. Only the Cantor takes nothing the Pool reads.
    for (board, steps, first, second, pays) in [
        (
            "0H Centaur Courser; 0B Phyrexian Altar; 0B Grizzly Bears; 0B Gaea's Cradle; 0B Forest",
            "cast 0",
            (1, Some(2)),
            (3, None),
            false,
        ),
        (
            "0H Treasure Cruise; 0B Phyrexian Altar; 0B Grizzly Bears; 0B Gaea's Cradle; 0G Forest*6",
            "cast 0",
            (1, Some(2)),
            (3, None),
            false,
        ),
        (
            "0H Master Thief; 0H Colossal Dreadmaw; 0B Island*4; 0B Phyrexian Altar; 0B Forest*3; 1B Sol Ring",
            steal,
            (6, Some(0)),
            (10, None),
            false,
        ),
        (
            "0H Master Thief; 0H Centaur Courser; 0B Island*4; 0B Phyrexian Altar; 0B Forest*2; \
             0B Springleaf Drum; 1B Ornithopter",
            steal,
            (6, Some(0)),
            (9, Some(10)),
            false,
        ),
        (
            "0H Centaur Courser; 0B Wild Cantor; 0B Reflecting Pool; 0B Forest",
            "cast 0",
            (1, None),
            (2, None),
            true,
        ),
    ] {
        let mut g = setup(&gives_up, &format!("any; {board}"));
        exec(&mut g, steps);
        let view = read(&mut g, 0);
        let handle = |n| g.handle_for(PlayerId(0), g.obj(n)).unwrap();
        let mut picks = [
            step(handle(first.0), 0, Some(1)),
            step(handle(second.0), 0, Some(0)),
        ];
        picks[0].takes = first.1.map(handle).into_iter().collect();
        picks[1].takes = second.1.map(handle).into_iter().collect();
        picks[1].pays = part(CostPart::Generic);
        let (d, made) = (view.decision.as_ref().unwrap(), Default::default());
        let staging = mtg_core::Staging::new(d, &picks, &[], None, &made).unwrap();
        let advice = advice_around(&g.prepared.catalog, &view, &staging);
        assert_eq!(advice.is_some(), pays, "{board}");
    }
    // CR 107.4e: the last counter would take the Mine along, so {R/W} is {W}.
    let mine = &[
        record!("0c828f10-4775-492f-9224-1e2814ad2cad"),
        GLORIOUS_ANTHEM,
    ];
    let mut g = setup(
        mine,
        "any; 0H Gemstone Mine; 0B Plains; 1B Glorious Anthem; libs Forest*8",
    );
    let twice = "land 0; req; mana 0; col B; req; to_main 0; mana 0; col B; req; to_main 0";
    exec(&mut g, twice);
    let view = read(&mut g, 0);
    let colors = [Color::R, Color::W].map(HybridPayment::Mana).to_vec();
    let symbols = [mtg_contracts::ColorHybridSymbol { colors }];
    let (_, plan) = hybrid_plan(
        &g.prepared.catalog,
        &view.view,
        ManaCost::default(),
        &symbols,
    )
    .unwrap();
    let plains = g.handle_for(PlayerId(0), g.obj(1)).unwrap();
    assert!(plan.len() == 1 && plan[0].source == plains);
    let black = ManaCost::new(Quantity::zero(), vec![Color::B]);
    assert!(plan_for(&g.prepared.catalog, &view.view, &black, None).is_some());
    // CR 118.3, 601.2h: both Bears tapped for mana leave escalate nothing to tap.
    let board = "any; 0H Collective Effort; 0B Grizzly Bears*2; 0B Cryptolith Rite; 0B Plains*3; 1B Colossal Dreadmaw; 1B Glorious Anthem";
    let mut g = setup(&chosen_tap, board);
    exec(&mut g, "cast 0; mode 0,1; t 7 | 8");
    let view = read(&mut g, 0);
    for (sources, starved) in [([1, 2, 4], true), ([1, 4, 5], false)] {
        let picks = sources.map(|n| step(g.handle_for(PlayerId(0), g.obj(n)).unwrap(), 0, Some(0)));
        assert!(staged(&g, &view, &picks, &[], &[]).paid.covered);
        let short = mtg_core::mana_advice::starves_taps(&g.prepared.catalog, &view, &picks);
        assert_eq!(short, Some(starved));
    }
    for (cards, board, steps, n, part) in [
        // CR 118.3: what a picked sacrifice changes may leave escalate nothing to tap.
        (
            &chosen_tap[..],
            "any; 0H Collective Effort; 0B Grizzly Bears; 0B Wild Cantor; 0B Plains*2; 1B Colossal Dreadmaw; 1B Glorious Anthem",
            "cast 0; mode 0,1; t 5 | 6",
            2,
            mtg_core::CostPart::Generic,
        ),
        // CR 611.2b: the Thief can't be sacrificed to fund the Signet it holds.
        (
            &ring[..],
            "any; 0H Master Thief; 0H Think Twice; 0B Lotus Ring; 0B Lotus Petal*7; 1B Izzet Signet",
            thief,
            10,
            mtg_core::CostPart::Color(Color::U),
        ),
    ] {
        let mut g = setup(cards, board);
        exec(&mut g, steps);
        let view = read(&mut g, 0);
        let mut pick = step(g.handle_for(PlayerId(0), g.obj(n)).unwrap(), 0, Some(0));
        pick.pays = Some(ManaUse::Part { part });
        let (d, made) = (view.decision.as_ref().unwrap(), Default::default());
        let staging =
            mtg_core::Staging::new(d, std::slice::from_ref(&pick), &[], None, &made).unwrap();
        let advice = advice_around(&g.prepared.catalog, &view, &staging);
        assert_eq!(advice, None, "{board}");
    }
    // CR 119.4, 704.5a: sources that cost the last life, or more, are the
    // seat's to pick, by their own ability or a trigger on the tap.
    let mut g = setup(
        &[confluence],
        "any; life 0=2; 0H Grizzly Bears; 0B Mana Confluence*2",
    );
    exec(&mut g, "cast 0; req");
    assert_no_advice(&g, PlayerId(0));
    // CR 107.14: energy is no permanent, so a Forest pays the rest.
    let mut g = setup(&[hub], "any; 0H Aether Hub; 0H Grizzly Bears; 0B Forest");
    exec(&mut g, "land 0; settle; cast 1");
    let view = read(&mut g, 0);
    let handle = |n| g.handle_for(PlayerId(0), g.obj(n)).unwrap();
    let picks = [step(handle(0), 1, Some(4))];
    let (d, made) = (view.decision.as_ref().unwrap(), Default::default());
    let staging = mtg_core::Staging::new(d, &picks, &[], None, &made).unwrap();
    let Some(PaymentAdvice::Plan { activations, .. }) =
        advice_around(&g.prepared.catalog, &view, &staging)
    else {
        panic!("expected plan")
    };
    assert!(matches!(&activations[..], [forest] if forest.source == handle(2)));
    // CR 614.1a: the Caves deal the doubled damage.
    let board = "any; life 0=2; 0H Raise the Alarm; 0B Caves of Koilos; 0B Swamp; 1B Dictate of the Twin Gods";
    let mut g = setup(&doubled, board);
    exec(&mut g, "cast 0; req");
    assert_no_advice(&g, PlayerId(0));
    // CR 605.3b, 611.3a: power that may move, a token's or a card's, leaves
    // out the creature whose mana reads it. The Caves' damage shrinks the Soul.
    for (cards, board, steps) in [
        (
            &[vernal, record!("5f2be3c2-060a-43e1-b63b-9cd3c78ffcb0")][..],
            "any; 0H Vernal Sovereign; 0H Grizzly Bears; 0B Forest*4; 0B Plains*3; 0B Ilysian Caryatid",
            "play 0 pay=2,3,4,6,7,8; chk tok 0=1; cast 1; req",
        ),
        (
            // CR 302.6: the Steward would take the Elves' haste along.
            &ring[..],
            "any; 0B Bloodsworn Steward; 0C! Llanowar Elves; 0B Lotus Ring; 0B Forest*5; 0H Rampaging Ceratops",
            "play 1 pay=6; use 2 t=0 pay=3,4,5; cast 8; req",
        ),
        (
            &COUNTED_SIZES[..],
            "any; 0H Colossal Dreadmaw; 0B Fanatic of Rhonas; 0B Maraxus of Keld; 0B Forest*4",
            "cast 0; req",
        ),
        // CR 118.3: only a creature could pay, or the last one made mana.
        (
            &chosen_tap[..],
            "any; 0B Selesnya Evangel; 0B Grizzly Bears; 0B Llanowar Elves",
            "act 0; req",
        ),
        // CR 603.3, 704.5a: the damage of an earlier tap still waits for the
        // spell, or is on the stack.
        (
            &[manabarbs][..],
            "any; life 0=2; 0H Grizzly Bears; 0B Forest*2; 1B Manabarbs",
            "cast 0; mana 1; req",
        ),
        (
            &[manabarbs, doubled[1]][..],
            "any; life 0=2; 0H Raise the Alarm; 0B Plains*2; 1B Manabarbs",
            "mana 1; req; cast 0; req",
        ),
        (
            // CR 707.2: a Clone of the merged Vorinclex shows only the Heron
            // on top, but taps lands for more all the same.
            &[
                heron,
                record!("42226b87-0746-4ebf-9fd0-108d508462af"),
                record!("dbf0ad03-ab31-49d2-89b1-05b45948a61f"),
            ][..],
            "any; 0H Clone; 0H Grizzly Bears; 0B Island*4; 0B Forest*2; 1H Dreamtail Heron; \
             1B Vorinclex, Voice of Hunger; 1B Island*4; libs Forest*6",
            "to_main 1; cast 8; add_cost mutate; t 9; pay 10..=13; choice; inst 0; settle_order; to_main 0; \
             play 0 pay=2..=5 prio; choice; pickc 9; settle_order; cast 1; req",
        ),
    ] {
        let mut g = setup(cards, board);
        exec(&mut g, steps);
        assert_no_advice(&g, PlayerId(0));
    }
}
