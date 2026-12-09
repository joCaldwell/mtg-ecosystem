//! Statics that make a permanent's triggered abilities trigger an
//! additional time (CR 603.2d, 603.10).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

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
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for &raw in cards {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("additional-triggers witness failed: {result:?}");
        };
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "cap77-additional-triggers")
        .step(TurnStep::PrecombatMain)
        .seed([77; 32])
}

fn life(g: &Game, player: PlayerId) -> Quantity {
    g.state.rules.players[player.0 as usize].life.clone()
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
                g.respond(d.player, d.id, Answer::Order { order }).unwrap();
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
                g.respond(d.player, d.id, answer).unwrap();
            }
            Reason::Attackers => {
                let answer = d.attack(vec![]);
                g.respond(d.player, d.id, answer).unwrap();
            }
            Reason::Blockers => {
                let answer = d.block(vec![]);
                g.respond(d.player, d.id, answer).unwrap();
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
        .permanent_or_hand("Flickerwisp", 0, 0, true)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Essence Warden", 0, 0, false)
        .permanent_or_hand("Fearless Fledgling", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, true);
        for _ in ISLANDS {
            setup = setup.permanent_or_hand("Island", 1, 1, false);
        }
        for _ in 0..copies {
            setup = setup.permanent_or_hand("Panharmonicon", 0, 0, false);
        }
        let mut g = Game::new(setup.libraries("Island", 4).prepare());
        let start = life(&g, P0);
        let times = 1 + copies;

        Driver::cast(&mut g, CardId(FLICKERWISP_CARD));
        Driver::pay(&mut g, &[1, 2, 3]);
        let mut targets: Vec<_> = ISLANDS.iter().map(|&i| Driver::object(&g, i)).collect();
        drive(&mut g, &mut targets, |g, _| g.state.rules.stack.is_empty());
        let mut gained = start.clone();
        gained.add(&Quantity::from(times as i64));
        assert_eq!(life(&g, P0), gained, "{copies} Panharmonicon");
        let exiled = ISLANDS
            .iter()
            .filter(|&&i| g.zone(Driver::object(&g, i)) == Some(Zone::Exile))
            .count();
        assert_eq!(exiled, times, "each instance exiles its own target");

        let fledgling = Driver::object(&g, FLEDGLING);
        let forest = Driver::object(&g, FOREST);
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
            assert_eq!(g.zone(Driver::object(&g, island)), Some(Zone::Battlefield));
        }
    }
}

/// Veyran: magecraft triggers twice when its controller casts an instant
/// and twice again when that player copies one.
#[test]
fn veyran_triggers_magecraft_again_on_cast_and_copy() {
    for veyran in [false, true] {
        let mut setup = board(&[VEYRAN, WITHERBLOOM_APPRENTICE, TWINCAST])
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Twincast", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Witherbloom Apprentice", 0, 0, false);
        if veyran {
            setup = setup.permanent_or_hand("Veyran, Voice of Duality", 0, 0, false);
        }
        let mut g = Game::new(setup.libraries("Island", 4).prepare());
        let start = life(&g, P1);

        Driver::cast(&mut g, CardId(0));
        let d = Driver::request(&mut g, u64::MAX);
        let answer = d.pick_one(&Candidate::Player { player: P1 }).unwrap();
        g.respond(d.player, d.id, answer).unwrap();
        Driver::pay(&mut g, &[2]);
        let bolt = g.state.rules.stack.first().unwrap().id;
        drive(&mut g, &mut vec![], |g, player| {
            player == P0 && g.state.rules.stack.len() > 1
        });
        Driver::cast(&mut g, CardId(1));
        let d = Driver::request(&mut g, u64::MAX);
        let answer = d.pick_one(&Candidate::Stack { stack: bolt }).unwrap();
        g.respond(d.player, d.id, answer).unwrap();
        Driver::pay(&mut g, &[3, 4]);
        drive(&mut g, &mut vec![], |g, _| g.state.rules.stack.is_empty());

        // Cast Bolt, cast Twincast, copy Bolt: three magecraft events.
        let drains = 3 * if veyran { 2 } else { 1 };
        let mut expected = start.clone();
        expected.subtract(&Quantity::from(6 + drains));
        assert_eq!(life(&g, P1), expected, "Veyran {veyran}");
    }

    // CR 603.2d, 110.1: a spell is not a permanent, so the storm Prismari
    // gives Bolt triggers once with Veyran.
    let mut g = Game::new(
        board(&[VEYRAN, PRISMARI])
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Prismari, the Inspiration", 0, 0, false)
            .permanent_or_hand("Veyran, Voice of Duality", 0, 0, false)
            .libraries("Island", 4)
            .prepare(),
    );
    Driver::cast(&mut g, CardId(0));
    let d = Driver::request(&mut g, u64::MAX);
    let answer = d.pick_one(&Candidate::Player { player: P1 }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    Driver::pay(&mut g, &[1]);
    drive(&mut g, &mut vec![], |_, player| player == P0);
    // Bolt, its one storm trigger, and Veyran's own magecraft twice.
    assert_eq!(g.state.rules.stack.len(), 4);
}
