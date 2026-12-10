//! CR 701.10a-c: doubling a creature's power or toughness gives it +X/+0
//! or +0/+X, where X is that creature's own value as the effect begins,
//! sign kept (CR 107.1b). One effect captures the whole set (CR 611.2c)
//! with one delta per member, all read before any member changes; a later
//! change to the creature leaves its delta as it was. Each board is checked
//! for state validity, a snapshot round trip and journal recovery.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

/// "At the beginning of each combat, double the power and toughness of
/// each creature you control until end of turn."
const UNNATURAL_GROWTH: &str = record!("7324abaa-48da-439d-9339-b0ea5eea612e");
/// "Double the power of target creature until end of turn."
const UNLEASH_FURY: &str = record!("4eaa100c-f1ef-4a2b-9370-5dad7f3a95f2");
/// "Choose one — • Two-Weapon Fighting — Double target creature's power
/// and toughness until end of turn. • Archery — ..."
const CHOOSE_YOUR_WEAPON: &str = record!("a3acb58d-3fb1-4602-8575-d78b716b0ea5");
/// "Defender" (0/3).
const WALL_OF_WOOD: &str = record!("aa5e6894-8c97-46f8-a0fd-07c6db51e9a7");

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
    // Every seat pairs each member with its own delta, whatever order its
    // handles put the members in.
    let mut held = vec![];
    for e in g.state.rules.effects.iter() {
        if let ResolvedEffectKind::Continuous {
            targets, changes, ..
        } = &e.kind
        {
            for change in changes {
                if let ResolvedChange::PowerToughness { deltas } = change {
                    held.extend(targets.iter().copied().zip(deltas.iter().cloned()));
                }
            }
        }
    }
    held.sort_by_key(|(object, _)| *object);
    for seat in 0..4 {
        let mut shown = vec![];
        for e in g.visible_effects(PlayerId(seat)).unwrap() {
            if let VisibleEffect::Continuous {
                targets, changes, ..
            } = e
            {
                for change in changes {
                    if let ResolvedChange::PowerToughness { deltas } = change {
                        shown.extend(targets.iter().zip(deltas).map(|(target, delta)| {
                            let handle = target.current.as_ref().unwrap();
                            (g.resolve_handle(PlayerId(seat), handle).unwrap(), delta)
                        }));
                    }
                }
            }
        }
        shown.sort_by_key(|(object, _)| *object);
        assert_eq!(shown, held, "seat {seat}");
    }
}

#[test]
fn doubling_reads_each_creatures_own_value() {
    for (cards, board, steps) in [
        (
            &[UNNATURAL_GROWTH][..],
            "any; 0B Unnatural Growth; 0B Glorious Anthem; 0B Grizzly Bears; 0B Forest*7; 0B Storm Crow; 0H Giant Growth",
            &[
                ("to BeginCombat; settle", "pt 2=6/6; pt 10=4/6"),
                ("play 11 t=2 pay=3", "pt 2=9/9; pt 10=4/6"),
            ][..],
        ),
        (
            &[UNLEASH_FURY, WALL_OF_WOOD][..],
            "any; 0H Unleash Fury; 0H Disfigure; 0B Wall of Wood; 0B Swamp; 0B Mountain*2",
            &[
                ("play 1 t=2 pay=3", "pt 2=-2/1"),
                ("play 0 t=2 pay=4,5", "pt 2=-4/1"),
            ],
        ),
        (
            &[CHOOSE_YOUR_WEAPON][..],
            "any; 0H Choose Your Weapon; 0B Grizzly Bears; 0B Forest*3",
            &[("cast 0; mode 0; t 1; pay 2,3,4; settle_stack", "pt 1=4/4")],
        ),
    ] {
        let mut g = setup(cards, board);
        for &(script, expected) in steps {
            exec(&mut g, script);
            check(&g, expected);
            checked(&g);
        }
    }
}
