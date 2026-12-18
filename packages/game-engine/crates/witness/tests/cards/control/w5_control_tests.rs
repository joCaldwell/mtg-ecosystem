//! CR 118.12, 603.3, 608.2c–d, 614.15: optional triggers, unless-pays, pay-if-you-do, and conditional replacements.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const CORAL_ATOLL: &str = record!("3f347ebf-e0d2-4ae0-ad84-df7a460404e0");
const TOMB_BLADE: &str = record!("c857de66-f4e0-4e97-ad01-fac623af8225");
const QUICKLING: &str = record!("109899e1-abd7-4582-8b67-b0852755bf75");
const COMPULSIVE_RESEARCH: &str = record!("f947808c-a1cc-41ea-9d06-e1279a0da527");
const RAISE_THE_ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const ASHNODS_ALTAR: &str = record!("4d18bcba-a346-445e-a182-6cc30b7e066d");

#[test]
fn optional_triggers_unless_pays_and_conditional_replacements() {
    // The opponent declines damage, but the caster draws.
    let mut g = setup(
        &[record!(witness_only "7f61a2a6-2fe2-48ec-8e2e-74d147be0a0a")],
        "any; 0H Risk Factor; 0B Mountain*3; libs Island*6",
    );
    exec(&mut g, "play 0 t=p1 pay=1..=3 prio; choice");
    let labels = g.observe_seat(1).decision_context.unwrap().candidates;
    assert_eq!(labels[1].text, "Skip damage");
    exec(&mut g, "flag n; settle; chk hand 0=3; chk hand 1=0");

    // Rhystic Study: caster decides payment first; only unpaid does controller choose to draw.
    for (pay, draw) in [(false, true), (false, false), (true, false)] {
        let mut g = setup(
            &[],
            "life 0=20; life 1=20; 0H Grizzly Bears; 0B Forest*2; 1B Rhystic Study; 0B Forest; libs Forest*4",
        );
        exec(
            &mut g,
            "play 0 pay=1..=2 prio; to_choice; chk reason=0:OptionalEffect; restore; recover",
        );
        if pay {
            exec(&mut g, "flag y; pay 4; settle_stack; recover; chk hand 1=0");
        } else {
            exec(
                &mut g,
                &format!(
                    "flag n; to_choice; chk reason=1:OptionalEffect; restore; {}; settle_stack; recover; chk hand 1={}",
                    if draw { "flag y" } else { "flag n" },
                    usize::from(draw)
                ),
            );
        }
    }

    // CR 605.3a, 608.2g: Ashnod's Altar's mana paying the trigger reads under it,
    // its sacrifice marked (CR 701.21a); made to cast a spell, it reads `other`.
    let mut g = setup(
        &[ASHNODS_ALTAR],
        "life 0=20; life 1=20; 0H Grizzly Bears; 0B Forest*2; 1B Rhystic Study; 0B Ashnod's Altar; 0B Grizzly Bears; libs Forest*4",
    );
    exec(
        &mut g,
        "play 0 pay=1..=2 prio; to_choice; restore; recover; flag y",
    );
    let paid = g.capture_table_events(|g| exec(g, "mana 4; pickc 5; recover; pay; settle_stack"));
    let mut g = setup(
        &[ASHNODS_ALTAR],
        "0H Grizzly Bears; 0B Forest; 0B Ashnod's Altar; 0B Grizzly Bears",
    );
    let cast = g.capture_table_events(|g| exec(g, "cast 0; mana 2; pickc 3; pay 1"));
    for (paid, cast) in paid.iter().zip(&cast) {
        use {VisibleBatchCause::*, VisibleTableEvent::*};
        assert!(
            matches!(
                &paid[..],
                [
                    Batch { cause: Resolution { stack } },
                    Moved { sacrificed: true, .. },
                    OptionalAnswered { accepted: true, player: PlayerId(0), source: Some(s), .. },
                    Departed { handle, .. },
                    ..
                ] if s == stack && stack == handle
            ),
            "{paid:?}"
        );
        assert!(
            matches!(
                &cast[1..],
                [
                    Batch { cause: Other },
                    Moved {
                        sacrificed: true,
                        ..
                    }
                ]
            ),
            "{cast:?}"
        );
    }

    // Soul's Attendant: gains 1 life only when accepted.
    for accept in [true, false] {
        let mut g = setup(
            &[],
            "life 0=20; life 1=20; 0H Grizzly Bears; 0B Forest*2; 1B Soul's Attendant; libs Forest*4",
        );
        exec(
            &mut g,
            &format!(
                "play 0 pay=1..=2 prio; to_choice; chk reason=1:OptionalEffect; restore; {}; settle_stack; chk life 1={}",
                if accept { "flag y" } else { "flag n" },
                20 + i64::from(accept)
            ),
        );
    }

    // Wooden Sphere: declining pays nothing and gains no life.
    let mut g = setup(
        &[],
        "life 0=20; life 1=20; 0H Grizzly Bears; 0B Forest*2; 1B Wooden Sphere; 1B Forest; libs Forest*4",
    );
    exec(
        &mut g,
        "play 0 pay=1..=2 prio; to_choice; chk reason=1:OptionalEffect; restore; flag n; settle_stack; chk life 1=20; chk tap 4=n",
    );

    // Thirst for Knowledge: declining the artifact discard discards 2 other cards.
    let mut g = setup(
        &[],
        "life 0=20; life 1=20; 0H Thirst for Knowledge; 0B Island*3; 0H Darksteel Relic; libs Forest*4",
    );
    exec(
        &mut g,
        "cast 0; pay 1..=3; to_choice; chk reason=0:OptionalEffect; recover; flag n; to_choice; restore",
    );
    let d = g.next_test_decision();
    let picks: Vec<_> = d
        .candidates
        .iter()
        .filter_map(|c| match c {
            Candidate::Object { object } if object.card != CardId(4) => d.index(c),
            _ => None,
        })
        .take(2)
        .collect();
    g.reply(&d, Answer::Pick { picks: vec![picks] });
    exec(&mut g, "settle_stack; recover; chk hand 0=2");

    // CR 118.12a: the payer may pay the specified cost to skip the effect.
    const TYRANNIZE: &str = record!("27da0af7-85d3-42aa-9426-b86c5e464f81");
    let tyrannize = "empty; 0H Tyrannize; 0B Swamp*5; 1H Forest*2; libs Island*4";
    run_cases(&[
        (
            "Eldrazi Monument sacrifices itself only on the upkeep without a creature",
            &[record!(witness_only "c7ee1b21-d02e-49ef-95d6-d6dbf2f886ae")],
            "step=Untap; 0B Eldrazi Monument; 0B Grizzly Bears; libs Forest*4",
            "to Upkeep; to_choice; chk offer_count=1; recover; pickc 1; settle_stack; chk zone 1=G0; chk zone 0=B; to_turn 0",
            "zone 0=G0",
        ),
        (
            "a land returns an untapped Island, not a tapped one",
            &[CORAL_ATOLL],
            "empty; 0H Coral Atoll; 0B Island*2; libs Island*4",
            "mana 2; land 0; to_choice; chk reason=0:OptionalEffect; chk offer_objs=1; pickc 1; settle",
            "zone 1=H0; zone 0=B; zone 2=B",
        ),
        (
            "the target player pays with a land from their own hand",
            &[COMPULSIVE_RESEARCH],
            "empty; 0H Compulsive Research; 0B Island*3; 1H Forest; 1H Grizzly Bears; libs Grizzly Bears*4",
            "play 0 t=p1 pay=1..=3 prio; to_choice; chk reason=1:OptionalEffect; chk offer_objs=4; pickc 4; settle",
            "zone 4=G1; hand 1=4",
        ),
        (
            "the target pays seven life to keep their hand",
            &[TYRANNIZE],
            tyrannize,
            "cast 0; hyb B,B; t p1; pay 1..=5; to_choice; chk reason=1:OptionalEffect; flag y; settle",
            "life 1=33; hand 1=2",
        ),
        (
            "a token pays a return and ceases to exist",
            &[QUICKLING, RAISE_THE_ALARM],
            "any; empty; 0H Raise the Alarm; 0H Quickling; 0B Plains*2; 0B Island*2; libs Island*4",
            "cast 0; pay 2..=3; settle; cast 1; pay 4..=5; to_choice; chk offer_objs=T0,T1; pickc T0; settle",
            "zone 1=B; tok 0=1",
        ),
    ]);

    for (card, board, script, decline, after) in [
        (
            TOMB_BLADE,
            "empty; life 1=20; 0B Tomb Blade; 1B Grizzly Bears*2; libs Island*4",
            "atk 0->1; blk -; to_choice; chk reason=1:OptionalEffect; recover",
            "Lose life",
            "life 1=13; zone 1=B; zone 2=B",
        ),
        (
            TYRANNIZE,
            tyrannize,
            "cast 0; hyb B,B; t p1; pay 1..=5; to_choice",
            "Discard your hand",
            "life 1=40; hand 1=0; zone 6=G1; zone 7=G1",
        ),
    ] {
        let mut g = setup(&[card], board);
        exec(&mut g, script);
        let d = g.req();
        let i = d
            .index(&Candidate::Flag {
                flag: Flag::Decline,
            })
            .unwrap();
        let ctx = crate::checked_decision_labels(&g, &d)
            .decision_context
            .unwrap();
        assert_eq!(ctx.candidates[i as usize].text, decline);
        exec(&mut g, "flag n; settle");
        check(&g, after);
    }

    // Dega Sanctuary: upkeep outer if (black) and inner replacement (black + red -> 4 life).
    for (black, red, gain) in [(false, false, 0), (true, false, 2), (true, true, 4)] {
        let mut spec =
            "step=Untap; life 0=20; 0B Dega Sanctuary; 1B Kamahl, Pit Fighter".to_string();
        if black {
            spec.push_str("; 0B Royal Assassin");
        }
        if red {
            spec.push_str("; 0B Kamahl, Pit Fighter");
        }
        let mut g = setup(&[], &format!("{spec}; libs Forest*4"));
        exec(
            &mut g,
            &format!(
                "to Upkeep; chk stack={}; recover; settle_stack; recover; chk life 0={}",
                usize::from(black),
                20 + gain
            ),
        );
        check(&g, "step=Upkeep");
    }
}

/// CR 608.2c-d, 701.20a-b: the condition reads the public card before it moves.
/// A guarded may can fall back on a decline as well as a failed condition.
#[test]
fn conditional_moves_after_reveal() {
    const PREDATORS: &[&str] = &[record!(witness_only "15fbb7b1-c62d-4f82-9f35-2c10299779f4")];
    const RESHAPER: &[&str] = &[record!(witness_only "38538aff-b6f9-4c30-992e-7fd78da3c44a")];
    let land = "any; 0H Grizzly Bears; 0B Forest*2; 1B Lurking Predators; 1L Plains; 1L Island";
    let artifact = "any; 0H Lightning Bolt; 0B Mountain; 0B Matter Reshaper; 0L Sol Ring";
    run_cases(&[
        (
            "creature enters without a choice",
            PREDATORS,
            "any; 0H Grizzly Bears; 0B Forest*2; 1B Lurking Predators; 1L Grizzly Bears",
            "play 0 pay=1,2 prio; settle_stack",
            "zone 4=B; ctrl 4=1",
        ),
        (
            "leave the land on top",
            PREDATORS,
            land,
            "play 0 pay=1,2 prio; to_choice; recover; flag n; settle_stack",
            "lib_order 1=4,5",
        ),
        (
            "accept entry",
            RESHAPER,
            artifact,
            "play 0 t=2 pay=1 prio; to_choice; chk reason=0:OptionalEffect; recover; flag y; settle_stack",
            "zone 3=B",
        ),
        (
            "decline entry",
            RESHAPER,
            artifact,
            "play 0 t=2 pay=1 prio; to_choice; recover; flag n; settle_stack",
            "zone 3=H0",
        ),
        (
            "mana value four skips the offer",
            RESHAPER,
            "any; 0H Lightning Bolt; 0B Mountain; 0B Matter Reshaper; 0L Icy Manipulator",
            "play 0 t=2 pay=1 prio; settle_stack",
            "zone 3=H0",
        ),
    ]);

    // CR 110.2a, 608.2h: the target's owner shuffles, reveals and puts,
    // even though a third player controlled the permanent.
    for (top, expected) in [
        ("Sol Ring", "zone 5=B; ctrl 5=1; lib_order 1=4"),
        ("Lightning Bolt", "lib_order 1=5,4; known 0=0/1:1"),
    ] {
        mtg_witness::run(
            &[record!(witness_only "07a0cba9-8768-4fd9-a3d5-b0f83b4bf8e8")],
            &format!("any; 0H Chaos Warp; 0B Mountain*3; 1>2B Grizzly Bears; 1L {top}"),
            "play 0 t=4 pay=1..=3 prio; settle_stack; chk shuffles 1=1",
            expected,
        );
    }
}
