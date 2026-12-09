//! Statics that make a permanent's triggered abilities trigger an
//! additional time (CR 603.2d, 603.10).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

use mtg_witness::{check, exec, record, setup};

/// "If an artifact or creature entering the battlefield causes a triggered
/// ability of a permanent you control to trigger, that ability triggers an
/// additional time."
const PANHARMONICON: &str = record!("76678885-3674-443d-b9a2-2a460cf6aac0");
/// "If you casting or copying an instant or sorcery spell causes a
/// triggered ability of a permanent you control to trigger, that ability
/// triggers an additional time."
const VEYRAN: &str = record!("d57a6b19-bd06-4b07-8ee1-0b45612ba9e4");
/// "When this creature enters, exile another target permanent. Return that
/// card to the battlefield under its owner's control at the beginning of
/// the next end step."
const FLICKERWISP: &str = record!("b23a3d30-6b8e-4aad-890f-db0c3af43ace");
/// "Whenever another creature enters, you gain 1 life."
const ESSENCE_WARDEN: &str = record!("6ca2a89e-7032-4864-b4e9-66f3178f90ab");
/// "Landfall — Whenever a land you control enters, put a +1/+1 counter on
/// this creature. ..."
const FEARLESS_FLEDGLING: &str = record!("75ae9b87-7137-47a0-b3e1-8915ccd0edf1");
/// "Magecraft — Whenever you cast or copy an instant or sorcery spell, each
/// opponent loses 1 life and you gain 1 life."
const WITHERBLOOM_APPRENTICE: &str = record!("696f554d-0485-48a5-9273-3f6fb7d16a5d");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
/// "Instant and sorcery spells you cast have storm."
const PRISMARI: &str = record!("258f5045-3aa7-4b95-a15f-3172577294a8");

const P0: PlayerId = PlayerId(0);

/// Answers every ordering and each target with the first of `targets` it
/// offers, until `stop` holds at a priority.
fn drive(g: &mut Game, targets: &mut Vec<ObjectId>, stop: impl Fn(&Game, PlayerId) -> bool) {
    for _ in 0..128 {
        let d = Driver::request(g, 1);
        match d.reason {
            Reason::Priority if stop(g, d.player) => {
                assert_restorable(g);
                assert_recoverable((&*g).into());
                return;
            }
            Reason::Priority => {
                // Snapshots holding the repeated instances restore.
                exec(g, "restore; pass");
            }
            Reason::OrderTriggers => {
                let order = (0..u32::try_from(d.candidates.len()).unwrap()).collect();
                g.reply(&d, Answer::Order { order });
            }
            Reason::Targets { .. } => {
                let at = targets
                    .iter()
                    .position(|t| d.index(&Candidate::Object { object: *t }).is_some())
                    .expect("an offered target");
                let object = targets.remove(at);
                Driver::pick_object(g, object);
            }
            // Twincast's copy keeps the original's target: no new one.
            Reason::ResolveEntityChoice => {
                let answer = Answer::Pick {
                    picks: vec![vec![]],
                };
                g.reply(&d, answer);
            }
            Reason::Attackers => {
                let answer = d.attack(vec![]);
                g.reply(&d, answer);
            }
            Reason::Blockers => {
                let answer = d.block(vec![]);
                g.reply(&d, answer);
            }
            ref other => panic!("unexpected decision {other:?}"),
        }
    }
    panic!("no stop");
}

/// Panharmonicon (one, then two): a creature entering triggers its own
/// enters ability and another permanent's "whenever a creature enters" 1 + n
/// times, and each instance picks its own target. The delayed returns those
/// instances make are one each. A land entering is no artifact or creature,
/// so its landfall triggers once.
#[test]
fn panharmonicon_triggers_enters_abilities_again_but_not_landfall_or_delayed() {
    const ISLANDS: [u32; 3] = [7, 8, 9];
    for copies in [1usize, 2] {
        let mut g = setup(
            &[
                PANHARMONICON,
                FLICKERWISP,
                ESSENCE_WARDEN,
                FEARLESS_FLEDGLING,
            ],
            &format!(
                "any; seed=77; 0H Flickerwisp; 0B Plains*3; 0B Essence Warden; \
                      0B Fearless Fledgling; 0H Forest; 1B Island*3; 0B Panharmonicon*{copies}"
            ),
        );
        let times = 1 + copies;
        exec(&mut g, "cast 0; pay 1,2,3");
        let mut targets: Vec<_> = ISLANDS.iter().map(|&i| g.obj(i)).collect();
        drive(&mut g, &mut targets, |g, _| g.state.rules.stack.is_empty());
        check(
            &g,
            if copies == 1 {
                "life 0=42"
            } else {
                "life 0=43"
            },
        );
        let exiled = ISLANDS
            .iter()
            .filter(|&&i| g.card_zone(i) == Some(Zone::Exile))
            .count();
        assert_eq!(exiled, times, "each instance exiles its own target");

        exec(&mut g, "land 6; settle");
        check(&g, "ctr 5:+1=1");

        drive(&mut g, &mut vec![], |g, _| {
            g.state.rules.turn.step == TurnStep::End && !g.state.rules.stack.is_empty()
        });
        assert_eq!(g.state.rules.stack.len(), times, "one delayed return each");
        drive(&mut g, &mut vec![], |g, _| g.state.rules.stack.is_empty());
        check(&g, "zone 7=B; zone 8=B; zone 9=B");
    }
}

/// Veyran: magecraft triggers twice when its controller casts an instant
/// and twice again when that player copies one.
#[test]
fn veyran_triggers_magecraft_again_on_cast_and_copy() {
    for veyran in [false, true] {
        let voice = if veyran {
            "; 0B Veyran, Voice of Duality"
        } else {
            ""
        };
        let mut g = setup(
            &[VEYRAN, WITHERBLOOM_APPRENTICE, TWINCAST],
            &format!(
                "any; seed=77; 0H Lightning Bolt; 0H Twincast; 0B Mountain; 0B Island*2; \
                      0B Witherbloom Apprentice{voice}"
            ),
        );
        exec(&mut g, "cast 0; t p1; pay 2");
        drive(&mut g, &mut vec![], |g, player| {
            player == P0 && g.state.rules.stack.len() > 1
        });
        exec(&mut g, "cast 1; t s0; pay 3,4");
        drive(&mut g, &mut vec![], |g, _| g.state.rules.stack.is_empty());

        // Cast Bolt, cast Twincast, copy Bolt: three magecraft events.
        check(&g, if veyran { "life 1=28" } else { "life 1=31" });
    }

    // CR 603.2d, 110.1: a spell is not a permanent, so the storm Prismari
    // gives Bolt triggers once with Veyran.
    let mut g = setup(
        &[VEYRAN, PRISMARI],
        "any; profile=cap77-additional-triggers; seed=77; unstarted; 0H Lightning Bolt; 0B Mountain; \
     0B Prismari, the Inspiration; 0B Veyran, Voice of Duality; libs Island*4",
    );
    exec(&mut g, "cast 0; t p1; pay 1");
    drive(&mut g, &mut vec![], |_, player| player == P0);
    // Bolt, its one storm trigger, and Veyran's own magecraft twice.
    check(&g, "stack=4");
}
