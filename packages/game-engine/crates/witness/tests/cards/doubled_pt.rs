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
/// "Double the power of each other creature you control until end of turn.
/// Those creatures gain vigilance until end of turn."
const RHONAS: &str = record!("fc4f2cdb-966c-4576-8b37-b3d138f5710e");
/// "Defender" (0/3).
const WALL_OF_WOOD: &str = record!("aa5e6894-8c97-46f8-a0fd-07c6db51e9a7");

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
    // Every seat sees each member of each effect, whatever order its handles
    // put the members in.
    let mut want = vec![];
    for e in g.state.rules.effects.iter() {
        if let ResolvedEffectKind::Continuous { targets, .. } = &e.kind {
            want.extend(targets.iter().copied());
        }
    }
    want.sort();
    for seat in 0..4 {
        let mut shown = vec![];
        for e in g.visible_effects(PlayerId(seat)).unwrap() {
            if e.kind == VisibleEffectKind::Continuous {
                assert!(!e.text.is_empty(), "seat {seat}");
                for handle in &e.cards {
                    shown.push(g.resolve_handle(PlayerId(seat), handle).unwrap());
                }
            }
        }
        shown.sort();
        assert_eq!(shown, want, "seat {seat}");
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
            &[RHONAS, record!("650bf82e-7f83-470c-bf4a-34281bfe9341")][..],
            "any; 0H God-Eternal Rhonas; 0H Battlegrowth; 0B Grizzly Bears; 0B Storm Crow; 0B Forest*6; 1B Grizzly Bears",
            &[
                ("play 1 t=2 pay=4", "ctr 2:+1=1; pt 2=3/3"),
                (
                    "play 0 pay=5..=9; settle",
                    "pt 0=5/5; pt 2=6/3; pt 3=2/2; pt 10=2/2; has_kw 2=vigilance; has_kw 3=vigilance; no_kw 0=vigilance",
                ),
                ("next_turn", "pt 2=3/3; pt 3=1/2; no_kw 2=vigilance"),
            ],
        ),
        (
            &[UNLEASH_FURY, WALL_OF_WOOD][..],
            "any; 0H Unleash Fury; 0H Disfigure; 0B Wall of Wood; 0B Swamp; 0B Mountain*2",
            &[
                ("play 1 t=2 pay=3", "pt 2=-2/1"),
                ("play 0 t=2 pay=4,5", "pt 2=-4/1"),
            ],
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
