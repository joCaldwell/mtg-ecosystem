//! CR 706 and 608.2d: die rolls and random battlefield picks settled by the
//! match's seeded seat sampler, from exact current-cut source on private
//! boards. Each roll instruction is published to every seat as one random
//! outcome entry; a random pick publishes nothing, its result being public
//! through what follows. Every board is checked for state validity, an exact
//! snapshot round trip and journal recovery.
//! Pinned CR: https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::Capability;
use mtg_contracts::kir::LibraryPartitionDestination;
use mtg_core::testkit::*;
use mtg_core::{DecisionSourceKind, RandomOutcome, RolledDie};

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}
const CONTACT_OTHER_PLANE: &str = record!("a352cc67-eae8-4fa5-abba-507821c4cf47");
const ANCIENT_COPPER_DRAGON: &str = record!("48daee9d-ddaf-410f-8c3a-12fa1064ab56");
const LAST_ONE_STANDING: &str = record!("b01465ea-cab9-4a59-81a6-8db4648b89f4");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

/// The witness catalog with the three consumers lowered from pinned source;
/// each asserts the capability its random choice derives.
fn board(seed: u8, step: TurnStep) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for (raw, capability) in [
        (CONTACT_OTHER_PLANE, Capability::DiceRollV1),
        (ANCIENT_COPPER_DRAGON, Capability::DiceRollV1),
        (LAST_ONE_STANDING, Capability::RandomChoiceV1),
    ] {
        let r = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = r else {
            panic!("no lower {r:?}");
        };
        assert!(definition.capabilities.contains(&capability));
        for other in [
            Capability::CoinFlipV1,
            Capability::DiceRollV1,
            Capability::RandomChoiceV1,
        ] {
            assert_eq!(
                definition.capabilities.contains(&other),
                other == capability,
                "{}",
                definition.name
            );
        }
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "dice-and-random-picks")
        .step(step)
        .seats(2)
        .seed([seed; 32])
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

fn outcomes(g: &Game, seat: PlayerId) -> Vec<RandomOutcome> {
    let QueryResult::Complete(QueryValue::Observation(observation)) =
        g.player_session(seat).observe(Budget::unlimited())
    else {
        panic!("expected permitted observation");
    };
    observation.view.random_outcomes
}

/// `seat`'s outcomes without the source handle, which is the seat's own:
/// every seat sees the same entries otherwise.
fn unhandled(g: &Game, seat: PlayerId) -> Vec<RandomOutcome> {
    let mut outcomes = outcomes(g, seat);
    for outcome in &mut outcomes {
        let RandomOutcome::Dice { source, .. } = outcome else {
            panic!("a dice outcome");
        };
        assert!(source.object.take().is_some());
    }
    outcomes
}

/// The one die of a single-die roll entry.
fn the_die(outcome: &RandomOutcome) -> RolledDie {
    let RandomOutcome::Dice { dice, .. } = outcome else {
        panic!("a dice outcome");
    };
    let [die] = dice.as_slice() else {
        panic!("one die: {dice:?}");
    };
    *die
}

fn hand(g: &Game, seat: PlayerId) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Hand { owner: seat })
        .count()
}

/// Answer every decision until priority returns on an empty stack: scry
/// keeps every card on top in order, combat attacks with `attacker`.
/// Returns the size of each scry asked.
fn settle(g: &mut Game, quantum: u64, attacker: Option<ObjectId>) -> Vec<usize> {
    let mut scries = vec![];
    for _ in 0..256 {
        let d = Driver::request(g, quantum);
        match &d.reason {
            Reason::Priority
                if g.state.rules.stack.is_empty()
                    && g.state.rules.pending_triggers.is_empty()
                    && (attacker.is_none() || !outcomes(g, P0).is_empty()) =>
            {
                return scries;
            }
            Reason::Priority => Driver::pass(g),
            Reason::Attackers => {
                let attack = attacker.map(|a| vec![(a, P1)]).unwrap_or_default();
                g.respond(d.player, d.id, d.attack(attack)).unwrap();
            }
            Reason::Blockers => g.respond(d.player, d.id, d.block(vec![])).unwrap(),
            Reason::LibraryPartition {
                destination: LibraryPartitionDestination::Bottom,
            } => {
                scries.push(d.candidates.len());
                let keep = Answer::Pick {
                    picks: vec![vec![]],
                };
                g.respond(d.player, d.id, keep).unwrap();
            }
            Reason::OrderLibraryTop | Reason::OrderTriggers => {
                let order = (0..u32::try_from(d.candidates.len()).unwrap()).collect();
                g.respond(d.player, d.id, Answer::Order { order }).unwrap();
            }
            reason => panic!("unexpected decision {reason:?}"),
        }
    }
    panic!("no empty-stack priority");
}

/// Contact Other Plane (0) in seat 0's hand with four Islands (1-4).
fn contact(seed: u8, mode: TraceMode) -> Game {
    let prepared = board(seed, TurnStep::PrecombatMain)
        .permanent_or_hand("Contact Other Plane", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .libraries("Island", 12)
        .prepare();
    let mut g = Game::with_trace(prepared, mode);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    g
}

/// CR 706.1-706.3a: Contact Other Plane rolls one d20 and performs the
/// row its result lands in: 1-9 draws two cards, 10-19 scries 2 then
/// draws two, 20 scries 3 then draws three. Seeds reach every row; the
/// roll is published alike to both seats with the spell as its source.
#[test]
fn contact_other_plane_performs_the_row_its_roll_lands_in() {
    let mut seen = [false; 3];
    for seed in 0..=u8::MAX {
        let mut g = contact(seed, TraceMode::Detailed);
        let scries = settle(&mut g, u64::MAX, None);
        let [entry] = outcomes(&g, P0).try_into().unwrap();
        assert_eq!(unhandled(&g, P1), unhandled(&g, P0));
        let RandomOutcome::Dice {
            id,
            turn,
            player,
            source,
            ..
        } = &entry
        else {
            panic!("a dice outcome");
        };
        assert_eq!((*id, *turn, *player), (0, 1, P0));
        assert_eq!(source.kind, DecisionSourceKind::Spell);
        assert_eq!(
            source.oracle_id.as_deref(),
            Some("a352cc67-eae8-4fa5-abba-507821c4cf47")
        );
        let die = the_die(&entry);
        assert_eq!(die.sides, 20);
        let (row, scry, draws) = match die.natural {
            1..=9 => (0, vec![], 2),
            10..=19 => (1, vec![2], 2),
            20 => (2, vec![3], 3),
            other => panic!("a d20 landed on {other}"),
        };
        assert_eq!((scries, hand(&g, P0)), (scry, draws), "{}", die.natural);
        if !seen[row] {
            checked(&g);
        }
        seen[row] = true;
        if seen == [true; 3] {
            return;
        }
    }
    panic!("seeds never reached every row: {seen:?}");
}

/// The roll takes the same words of the same seeded stream however finely
/// the engine is stepped.
#[test]
fn a_roll_replays_identically_at_every_quantum() {
    for seed in [0, 1, 2, 3] {
        let mut coarse = contact(seed, TraceMode::Detailed);
        let mut fine = contact(seed, TraceMode::Detailed);
        settle(&mut coarse, u64::MAX, None);
        settle(&mut fine, 1, None);
        assert_eq!(outcomes(&coarse, P0), outcomes(&fine, P0));
        assert_eq!(coarse.state_digest().unwrap(), fine.state_digest().unwrap());
    }
}

/// A d20 draw rejects a word about once in 2^28 (20 does not divide 2^32),
/// so no seed reaches a suspended roll: one is forged at the roll's first
/// draw, as if its first word had been rejected. In every trace mode it
/// validates, round-trips its snapshot exactly, and settles from the
/// stream's next word to the same result, outcome entry and state at
/// quanta 1 and `u64::MAX`. An open stream under any other stage is
/// refused.
#[test]
fn a_forged_suspended_roll_settles_identically() {
    const SEAT_RANDOM: u64 = 2;
    let mut settled = None;
    for mode in [
        TraceMode::Off,
        TraceMode::Compact,
        TraceMode::Stream,
        TraceMode::Detailed,
    ] {
        let mut g = contact(0, mode);
        // Step to the random choice's first draw.
        let before = loop {
            let before = g.fork();
            match g.advance(Budget::new(1)) {
                Advance::Suspended { .. } => {}
                Advance::AwaitingDecision(d) if d.reason == Reason::Priority => {
                    Driver::pass(&mut g)
                }
                other => panic!("unexpected progress before the roll: {other:?}"),
            }
            if !outcomes(&g, P0).is_empty() {
                break before;
            }
        };
        let mut forged: serde_json::Value = strict_read(&before.snapshot().unwrap()).unwrap();
        let random = &mut forged["state"]["match_state"]["random"];
        let ordinal = random["seat_random"][0].as_u64().unwrap();
        random["seat_random"][0] = (ordinal + 1).into();
        let stream = SEAT_RANDOM << 56 | ordinal;
        random["open"] = serde_json::json!({ "stream": stream, "word": 1 });
        forged["state"]["frame"]["task"]["stage"] = serde_json::json!({
            "stage": "step",
            "progress": "random_choice",
            "player": P0,
            "pool": { "die": { "sides": 20 } },
            "sampling": { "stream": stream, "selected": [] },
        });
        let forged: Snapshot = serde_json::from_value(forged).unwrap();
        let mut suspended = before.fork();
        suspended.state = forged.state;
        suspended.validate_state().unwrap();
        let snapshot = suspended.snapshot().unwrap();
        let decoded: Snapshot = strict_read(&snapshot).unwrap();
        assert_eq!(canonical(&decoded).unwrap(), snapshot);
        assert!(outcomes(&suspended, P0).is_empty());

        let mut results = [1, u64::MAX].map(|quantum| {
            let mut g = suspended.fork();
            let scries = settle(&mut g, quantum, None);
            (
                unhandled(&g, P0),
                unhandled(&g, P1),
                scries,
                g.state_digest().unwrap(),
            )
        });
        let [fine, coarse] = &mut results;
        assert_eq!(fine, coarse);
        let [entry] = fine.0.clone().try_into().unwrap();
        assert_eq!(fine.1, fine.0);
        let die = the_die(&entry);
        assert!((1..=20).contains(&die.natural));
        let summary = (fine.0.clone(), fine.2.clone());
        assert_eq!(*settled.get_or_insert(summary.clone()), summary);
    }

    // A forged open stream under any other stage is refused.
    let g = contact(0, TraceMode::Detailed);
    let mut forged: serde_json::Value = strict_read(&g.snapshot().unwrap()).unwrap();
    let random = &mut forged["state"]["match_state"]["random"];
    let ordinal = random["seat_random"][0].as_u64().unwrap();
    random["seat_random"][0] = (ordinal + 1).into();
    random["open"] = serde_json::json!({ "stream": SEAT_RANDOM << 56 | ordinal, "word": 1 });
    let forged: Snapshot = serde_json::from_value(forged).unwrap();
    let mut branch = g.fork();
    branch.state = forged.state;
    assert!(branch.validate_state().is_err());
}

/// Ancient Copper Dragon (0) attacking seat 1, with seat 1's life above
/// its combat damage.
fn dragon(seed: u8) -> Game {
    let prepared = board(seed, TurnStep::BeginningCombat)
        .permanent_or_hand("Ancient Copper Dragon", 0, 0, false)
        .libraries("Forest", 12)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let dragon = Driver::object(&g, 0);
    settle(&mut g, u64::MAX, Some(dragon));
    g
}

fn tokens(g: &Game, player: PlayerId, name: &str) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && o.controller == player
                && g.state.rules.tokens.contains_key(&o.id.card)
                && g.copiable_definition(o.id).is_ok_and(|d| d.name == name)
        })
        .count()
}

/// CR 706.2, 111.10a: Ancient Copper Dragon's combat damage trigger rolls
/// a d20, and the next sentence's "the result" reads that roll: its
/// controller creates exactly that many Treasure tokens.
#[test]
fn ancient_copper_dragon_creates_treasures_equal_to_its_roll() {
    let mut results = std::collections::BTreeSet::new();
    for seed in 0..4 {
        let g = dragon(seed);
        let [entry] = outcomes(&g, P0).try_into().unwrap();
        assert_eq!(unhandled(&g, P1), unhandled(&g, P0));
        let RandomOutcome::Dice { source, .. } = &entry else {
            panic!("a dice outcome");
        };
        assert_eq!(source.kind, DecisionSourceKind::Triggered);
        assert!(source.object.is_some() && !source.gone);
        let die = the_die(&entry);
        assert_eq!(die.sides, 20);
        assert_eq!(tokens(&g, P0, "Treasure Token"), die.natural as usize);
        assert_eq!(tokens(&g, P1, "Treasure Token"), 0);
        results.insert(die.natural);
        if seed == 0 {
            checked(&g);
        }
    }
    assert!(results.len() > 1, "{results:?}");
}

/// Last One Standing (0) in seat 0's hand with a Swamp and two Mountains
/// (1-3), Sol Ring (4), then `creatures` split across both seats from 5.
fn last_one_standing(seed: u8, creatures: usize) -> Game {
    let mut board = board(seed, TurnStep::PrecombatMain)
        .permanent_or_hand("Last One Standing", 0, 0, true)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Sol Ring", 1, 1, false);
    for index in 0..creatures {
        let seat = u8::try_from(index % 2).unwrap();
        board = board.permanent_or_hand("Grizzly Bears", seat, seat, false);
    }
    let prepared = board.libraries("Forest", 6).prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    settle(&mut g, u64::MAX, None);
    g
}

fn on_battlefield(g: &Game, card: u32) -> bool {
    g.zone(Driver::object(g, card)) == Some(Zone::Battlefield)
}

/// CR 608.2d, 701.8a: Last One Standing picks one creature at random and
/// destroys every other creature; the noncreature artifact and the lands
/// are untouched. With one creature nothing else is destroyed and no
/// sampler word is drawn, with none nothing is chosen or destroyed;
/// nothing is published either way. Seeds pick different survivors.
#[test]
fn last_one_standing_keeps_one_creature_at_random() {
    let ordinal = |g: &Game| {
        g.state
            .rules
            .match_state
            .as_ref()
            .unwrap()
            .random
            .seat_random[0]
    };
    let mut survivors = std::collections::BTreeSet::new();
    for (seed, creatures) in [(0, 0), (0, 1), (0, 4), (1, 4), (2, 4), (3, 4), (4, 4)] {
        let g = last_one_standing(seed, creatures);
        let alive: Vec<u32> = (5..5 + creatures as u32)
            .filter(|card| on_battlefield(&g, *card))
            .collect();
        assert_eq!(alive.len(), creatures.min(1), "{creatures}");
        assert!((1..=4).all(|card| on_battlefield(&g, card)));
        assert_eq!(
            g.zone(Driver::object(&g, 0)),
            Some(Zone::Graveyard { owner: P0 })
        );
        assert!(outcomes(&g, P0).is_empty());
        assert_eq!(ordinal(&g), u64::from(creatures > 1), "{creatures}");
        if creatures == 4 {
            survivors.extend(alive);
        }
        if seed == 0 {
            checked(&g);
        }
    }
    assert!(survivors.len() > 1, "{survivors:?}");
}
