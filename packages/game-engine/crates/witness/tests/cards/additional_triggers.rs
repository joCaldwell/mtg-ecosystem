//! Statics that make a permanent's triggered abilities trigger an
//! additional time (CR 603.2d, 603.10).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

use mtg_witness::record;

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
const P1: PlayerId = PlayerId(1);

fn board(cards: &[&str]) -> Board {
    Board::from_catalog(mtg_witness::catalog(cards), "cap77-additional-triggers").seed([77; 32])
}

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
                assert_restorable(g);
                Driver::pass(g);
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
    const FLICKERWISP_CARD: u32 = 0;
    const FOREST: u32 = 6;
    const FLEDGLING: u32 = 5;
    const ISLANDS: [u32; 3] = [7, 8, 9];
    for copies in [1usize, 2] {
        let mut setup = board(&[
            PANHARMONICON,
            FLICKERWISP,
            ESSENCE_WARDEN,
            FEARLESS_FLEDGLING,
        ])
        .hand(0, "Flickerwisp")
        .battlefield_n(0, "Plains", 3)
        .battlefield(0, "Essence Warden")
        .battlefield(0, "Fearless Fledgling")
        .hand(0, "Forest");
        for _ in ISLANDS {
            setup = setup.battlefield(1, "Island");
        }
        setup = setup.battlefield_n(0, "Panharmonicon", copies);
        let mut g = Game::new(setup.libraries("Island", 4).prepare());
        let start = g.life(P0.0);
        let times = 1 + copies;

        Driver::cast(&mut g, CardId(FLICKERWISP_CARD));
        Driver::pay(&mut g, &[1, 2, 3]);
        let mut targets: Vec<_> = ISLANDS.iter().map(|&i| g.obj(i)).collect();
        drive(&mut g, &mut targets, |g, _| g.state.rules.stack.is_empty());
        let mut gained = start.clone();
        gained.add(&Quantity::from(times as i64));
        assert_eq!(g.life(P0.0), gained, "{copies} Panharmonicon");
        let exiled = ISLANDS
            .iter()
            .filter(|&&i| g.card_zone(i) == Some(Zone::Exile))
            .count();
        assert_eq!(exiled, times, "each instance exiles its own target");

        let fledgling = g.obj(FLEDGLING);
        let forest = g.obj(FOREST);
        Driver::action(&mut g, Action::PlayLand { object: forest });
        drive(&mut g, &mut vec![], |g, _| g.state.rules.stack.is_empty());
        assert_eq!(
            g.current(fledgling).unwrap().plus_one_counters,
            Quantity::from(1)
        );

        drive(&mut g, &mut vec![], |g, _| {
            g.state.rules.turn.step == TurnStep::End && !g.state.rules.stack.is_empty()
        });
        assert_eq!(g.state.rules.stack.len(), times, "one delayed return each");
        drive(&mut g, &mut vec![], |g, _| g.state.rules.stack.is_empty());
        for island in ISLANDS {
            assert_eq!(g.card_zone(island), Some(Zone::Battlefield));
        }
    }
}

/// Veyran: magecraft triggers twice when its controller casts an instant
/// and twice again when that player copies one.
#[test]
fn veyran_triggers_magecraft_again_on_cast_and_copy() {
    for veyran in [false, true] {
        let mut setup = board(&[VEYRAN, WITHERBLOOM_APPRENTICE, TWINCAST])
            .hand(0, "Lightning Bolt")
            .hand(0, "Twincast")
            .battlefield(0, "Mountain")
            .battlefield_n(0, "Island", 2)
            .battlefield(0, "Witherbloom Apprentice");
        if veyran {
            setup = setup.battlefield(0, "Veyran, Voice of Duality");
        }
        let mut g = Game::new(setup.libraries("Island", 4).prepare());
        let start = g.life(P1.0);

        Driver::cast(&mut g, CardId(0));
        let d = g.req();
        let answer = d.pick_one(&Candidate::Player { player: P1 }).unwrap();
        g.reply(&d, answer);
        Driver::pay(&mut g, &[2]);
        let bolt = g.state.rules.stack.first().unwrap().id;
        drive(&mut g, &mut vec![], |g, player| {
            player == P0 && g.state.rules.stack.len() > 1
        });
        Driver::cast(&mut g, CardId(1));
        let d = g.req();
        let answer = d.pick_one(&Candidate::Stack { stack: bolt }).unwrap();
        g.reply(&d, answer);
        Driver::pay(&mut g, &[3, 4]);
        drive(&mut g, &mut vec![], |g, _| g.state.rules.stack.is_empty());

        // Cast Bolt, cast Twincast, copy Bolt: three magecraft events.
        let drains = 3 * if veyran { 2 } else { 1 };
        let mut expected = start.clone();
        expected.subtract(&Quantity::from(6 + drains));
        assert_eq!(g.life(P1.0), expected, "Veyran {veyran}");
    }

    // CR 603.2d, 110.1: a spell is not a permanent, so the storm Prismari
    // gives Bolt triggers once with Veyran.
    let mut g = Game::new(
        board(&[VEYRAN, PRISMARI])
            .hand(0, "Lightning Bolt")
            .battlefield(0, "Mountain")
            .battlefield(0, "Prismari, the Inspiration")
            .battlefield(0, "Veyran, Voice of Duality")
            .libraries("Island", 4)
            .prepare(),
    );
    Driver::cast(&mut g, CardId(0));
    let d = g.req();
    let answer = d.pick_one(&Candidate::Player { player: P1 }).unwrap();
    g.reply(&d, answer);
    Driver::pay(&mut g, &[1]);
    drive(&mut g, &mut vec![], |_, player| player == P0);
    // Bolt, its one storm trigger, and Veyran's own magecraft twice.
    assert_eq!(g.state.rules.stack.len(), 4);
}
