//! CAP-54 / CAP-61: chosen color(s), Shifting Sky, and Painter's Servant.
//! CR 105.1-4, 115.1, 514.2, 601.2c, 601.3, 607.2d, 608.2d/h, 611.2a, 611.3a, 613.1e, 613.7, 614.12.
use mtg_contracts::kir::{StaticEffect, ValueKind};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, setup};

const TIDAL_VISIONARY: &str = record!("8fc72080-8d4d-427d-ae30-065bc8ee9a28");
const YARGLE_AND_MULTANI: &str = record!("980e1721-3717-4425-95a4-938dbf2ac661");
const ALCHORS_TOMB: &str = record!("61473d8e-45f1-4753-918d-04918a466031");
const SHIFTING_SKY: &str = record!("4634fd4e-5b38-4cfb-ab73-bf3b14b3bdee");
const OUTPOST_SIEGE: &str = record!("ebb24fc7-dc71-4712-8c2a-b5920f78e55d");
const PAINTERS_SERVANT: &str = record!("baf93873-35e6-4bf2-bdcc-78a5206422fb");
const LLAWAN: &str = record!("55f9a9a2-2842-4555-8b54-03aebc8d6fb8");
const NATURALIZE: &str = record!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728");
const SCUTTLEMUTT: &str = record!("564c785b-c2fb-4857-a5bf-a14ae2cf6c93");
const QUICKCHANGE: &str = record!("77f34281-6f93-4043-a13d-8d83014e7620");
const PRISMATIC_LACE: &str = record!("d4a3c9a5-3c91-4135-a19d-98eb5bcf5e00");
const TERROR: &str = record!("b81f041d-98db-4408-9472-c483e4a502bc");

const FIVE: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];

fn ask_colors(g: &mut Game) -> Decision<Rules> {
    let d = g.next_choice();
    assert_eq!(
        d.reason,
        Reason::ChooseValue {
            kind: ValueKind::Colors
        },
        "{d:?}"
    );
    d
}

/// CR 105.1-3, 115.1, 514.2, 608.2d, 611.2a: single-color setters (EOT vs indefinite)
/// and live color-filter targeting (Terror's "nonblack").
#[test]
fn single_chosen_colour_resolution_duration_and_filters() {
    let cards = &[TIDAL_VISIONARY, YARGLE_AND_MULTANI, TERROR, ALCHORS_TOMB];
    let board = "any; seed=54; 0B Tidal Visionary; 1B Yargle and Multani; 0B Grizzly Bears; \
                 0H Terror; 0B Swamp*2; 0B Alchor's Tomb; libs Island*8";

    // Visionary names one of five colors at resolution after opponent priority, lasts until cleanup.
    let mut g = setup(cards, board);
    exec(&mut g, "act 0; t 1; pass");
    assert_eq!(g.req().player, PlayerId(1));
    check(&g, "stack=1; col 1=B,G");
    let d = ask_colors(&mut g);
    assert_eq!(d.player, PlayerId(0));
    let offered: Vec<_> = d
        .candidates
        .iter()
        .map(|c| match c {
            Candidate::Color { color } => *color,
            other => panic!("not a colour: {other:?}"),
        })
        .collect();
    assert_eq!(offered, FIVE);
    assert!(matches!(&d.shape, Shape::Pick { slots, .. }
        if matches!(slots.as_slice(), [s] if (s.min, s.max) == (1, 1))));
    assert_recoverable_pending(&g);
    exec(&mut g, "col U; settle");
    check(&g, "col 1=U; col 2=G; col 0=U");
    exec(&mut g, "next_turn; restore");
    check(&g, "col 1=B,G");

    // Alchor's Tomb targets only own permanents and lasts indefinitely across turns.
    let mut g = setup(cards, board);
    exec(&mut g, "act 6");
    let d = g.req();
    assert!(
        !d.candidates
            .contains(&Candidate::Object { object: g.obj(1) })
    );
    exec(
        &mut g,
        "t 2; pay 4,5; choice; col W; settle; next_turn; next_turn; restore",
    );
    check(&g, "col 2=W");

    // Terror cannot target black Yargle until Visionary makes it blue.
    let mut g = setup(cards, board);
    exec(&mut g, "cast 3");
    assert!(
        !g.req()
            .candidates
            .contains(&Candidate::Object { object: g.obj(1) })
    );
    run(
        cards,
        board,
        "act 0; t 1; choice; col U; settle; play 3 t=1 pay=4,5 check",
        "zone 1=G1",
    );
}

/// CR 614.12c, 607.2m: Outpost Siege's chosen anchor word keeps only its own
/// trigger: Khans exiles at the next upkeep; Dragons does not.
#[test]
fn outpost_siege_anchor_word_keeps_its_trigger() {
    let board = "any; seed=7; 0H Outpost Siege; 0B Mountain*4; libs Island*8";
    for (word, exiled) in [("0", "1"), ("1", "0")] {
        run(
            &[OUTPOST_SIEGE],
            board,
            &format!("cast 0; pay 1,2,3,4; choice; inst {word}; settle; to_turn 0"),
            &format!("exile={exiled}"),
        );
    }
}

/// CR 607.2d, 611.3a, 613.1e, 613.7, 614.12: Shifting Sky colors all nonlands (incl. later
/// entries), restores on departure, orders timestamps with resolved setters, does nothing without
/// an entry choice, and unlocks Terror on its own.
#[test]
fn shifting_sky_entry_choice_timestamps_and_filters() {
    let cards = &[
        SHIFTING_SKY,
        TIDAL_VISIONARY,
        YARGLE_AND_MULTANI,
        NATURALIZE,
    ];
    let board = "any; seed=54; 0H Shifting Sky; 1B Yargle and Multani; 0B Grizzly Bears; \
                 0B Sol Ring; 0B Tidal Visionary; 0B Island*3; 0H Grizzly Bears; \
                 0B Forest*4; 0H Naturalize; libs Island*8";

    // Entry choice offers 5 colors (never colorless), colors all nonlands (not lands) & later entries.
    let mut g = setup(cards, board);
    exec(&mut g, "cast 0; pay 5,6,7; choice");
    assert!(
        !g.req()
            .candidates
            .contains(&Candidate::Color { color: Color::C })
    );
    assert_recoverable_pending(&g);
    exec(&mut g, "col U; settle");
    check(
        &g,
        "col 0=U; col 1=U; col 2=U; col 3=U; col 4=U; col 5=-; col 9=-",
    );
    exec(&mut g, "play 8 pay=9,10 check");
    check(&g, "col 8=U");
    exec(&mut g, "play 13 t=0 pay=11,12 check");
    check(&g, "zone 0=G0; col 1=B,G; col 2=G; col 8=G; col 3=-");

    // Timestamp order: Sky then Visionary -> Visionary wins; Visionary then Sky -> Sky wins.
    run(
        cards,
        board,
        "cast 0; pay 5,6,7; choice; col U; settle; act 4; t 1; choice; col R; settle",
        "col 1=R; col 2=U",
    );
    run(
        cards,
        board,
        "act 4; t 1; choice; col R; settle; cast 0; pay 5,6,7; choice; col W; settle",
        "col 1=W",
    );

    // Without an entry choice (already on battlefield), Shifting Sky changes nothing.
    run(
        cards,
        "any; seed=54; 0B Shifting Sky; 1B Yargle and Multani; 0B Grizzly Bears; 0B Sol Ring; libs Island*8",
        "",
        "col 0=U; col 1=B,G; col 2=G; col 3=-",
    );

    // Shifting Sky alone unlocks Terror's nonblack filter on Yargle.
    run(
        &[SHIFTING_SKY, YARGLE_AND_MULTANI, TERROR],
        "any; seed=54; 0H Shifting Sky; 1B Yargle and Multani; 0H Terror; 0B Swamp*2; 0B Island*3; libs Island*8",
        "cast 0; pay 5,6,7; choice; col U; settle; play 2 t=1 pay=3,4 check",
        "zone 1=G1",
    );
}

/// CR 607.2d: source-chosen color validation requires a matching entry choice and a static ability.
#[test]
fn a_source_chosen_colour_needs_its_entry_choice_and_a_static() {
    let sky = mtg_witness::lower(SHIFTING_SKY);
    let mut unchosen = sky.clone();
    for ability in &mut unchosen.static_abilities {
        if let StaticEffect::ChooseOnEntry { choice } = &mut ability.effect {
            *choice = mtg_contracts::kir::EntryChoiceSpec::CreatureType;
        }
    }
    assert_eq!(
        unchosen.validate().unwrap_err(),
        "cell:static:continuous-change"
    );

    let mut visionary = mtg_witness::lower(TIDAL_VISIONARY);
    let program = serde_json::to_string(&visionary.activated[0]).unwrap();
    let start = program.find(r#"{"value":"chosen","var":"#).unwrap();
    let end = start + program[start..].find('}').unwrap() + 1;
    let edited = format!(
        "{}{}{}",
        &program[..start],
        r#"{"value":"source_chosen"}"#,
        &program[end..]
    );
    visionary.activated[0] = serde_json::from_str(&edited).unwrap();
    assert!(
        visionary
            .validate()
            .unwrap_err()
            .contains("source-chosen colors outside a static")
    );
}

/// CR 105.4, 514.2, 608.2d, 611.2a: multi-color choice (1..=5, 0 rejected, public to all seats),
/// covering EOT spell, EOT ability, and indefinite noncreature artifact target.
#[test]
fn the_color_or_colors_of_your_choice() {
    let cards = &[SCUTTLEMUTT, QUICKCHANGE, PRISMATIC_LACE, YARGLE_AND_MULTANI];
    let board = "any; seed=54; 0B Scuttlemutt; 1B Yargle and Multani; 0B Sol Ring; \
                 0H Quickchange; 0H Prismatic Lace; 0B Island*2; libs Island*8";
    for (start, target, name, chosen, chosen_str, before, after) in [
        (
            "cast 3; t 1; pay 5,6",
            1,
            "Yargle and Multani",
            &[Color::U, Color::R][..],
            "U,R",
            "B,G",
            "B,G",
        ),
        (
            "act 0; t 1",
            1,
            "Yargle and Multani",
            &FIVE[..],
            "W,U,B,R,G",
            "B,G",
            "B,G",
        ),
        (
            "cast 4; t 2; pay 5",
            2,
            "Sol Ring",
            &[Color::W, Color::G][..],
            "W,G",
            "-",
            "W,G",
        ),
    ] {
        let mut g = setup(cards, board);
        exec(&mut g, start);
        let d = ask_colors(&mut g);
        assert!(matches!(&d.shape, Shape::Pick { slots, .. }
            if matches!(slots.as_slice(), [s] if (s.min, s.max) == (1, 5))));
        check(&g, &format!("col {target}={before}"));
        assert!(
            g.respond(
                d.player,
                d.id,
                Answer::Pick {
                    picks: vec![vec![]]
                }
            )
            .is_err()
        );
        assert_recoverable_pending(&g);
        exec(&mut g, &format!("cols {chosen_str}; settle"));
        check(&g, &format!("col {target}={chosen_str}"));
        for seat in [0, 1] {
            let seen = g.observe_seat(seat).view.objects.into_iter().find(|o| {
                o.names
                    .as_ref()
                    .is_some_and(|n| n.iter().any(|x| x == name))
            });
            assert_eq!(
                seen.and_then(|o| o.characteristics).map(|c| c.colors),
                Some(chosen.to_vec())
            );
        }
        exec(&mut g, "next_turn");
        check(&g, &format!("col {target}={after}"));
    }
}

/// CR 105.3, 601.3, 611.3a, 613.1e, 613.7: Painter's Servant adds its chosen color in every zone
/// without leaking hidden hand info, triggers Llawan's cast ban, and yields to a later setter.
#[test]
fn painters_servant_adds_its_colour_everywhere() {
    let mut g = setup(
        &[
            PAINTERS_SERVANT,
            LLAWAN,
            TIDAL_VISIONARY,
            YARGLE_AND_MULTANI,
        ],
        "any; seed=61; 0H Painter's Servant; 1B Yargle and Multani; 0B Tidal Visionary; \
         0H Grizzly Bears; 0G Grizzly Bears; 0B Island*2; 0B Forest*2; \
         1B Llawan, Cephalid Empress; 0H Lightning Bolt; 0B Mountain; libs Island*8",
    );
    exec(&mut g, "cast 0; pay 5,6; choice; col U; settle");
    check(
        &g,
        "col 0=U; col 1=U,B,G; col 2=U; col 3=U,G; col 4=U,G; col 7=U; can_cast 10=y; can_cast 3=n",
    );
    assert!(g.observe_seat(1).view.objects.iter().all(|o| {
        o.zone != Zone::Hand { owner: PlayerId(0) }
            || (o.characteristics.is_none() && o.names.is_none())
    }));
    exec(&mut g, "cast 10; t 1; pay 11");
    check(&g, "col 10=U,R");
    exec(&mut g, "settle; act 2; t 1; choice; col R; settle");
    check(&g, "col 1=R; col 3=U,G");
}
