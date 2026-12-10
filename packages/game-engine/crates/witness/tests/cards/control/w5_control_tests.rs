//! CR 118.12, 603.3, 608.2c–d, 614.15: optional triggers, unless-pays, pay-if-you-do, and conditional replacements.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, setup};

#[test]
fn optional_triggers_unless_pays_and_conditional_replacements() {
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

    // Thirst for Knowledge: discard artifact Darksteel Relic or decline & discard 2 other cards.
    for pay in [true, false] {
        let mut g = setup(
            &[],
            "life 0=20; life 1=20; 0H Thirst for Knowledge; 0B Island*3; 0H Darksteel Relic; libs Forest*4",
        );
        exec(
            &mut g,
            "cast 0; pay 1..=3; to_choice; chk reason=0:OptionalEffect; recover",
        );
        if pay {
            exec(&mut g, "pickc 4; settle_stack; recover; chk hand 0=3");
        } else {
            exec(&mut g, "flag n; to_choice; restore");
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
        }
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
