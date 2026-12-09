//! CR 706 and 608.2d: die rolls and random battlefield picks settled by the
//! match's seeded seat sampler, from exact current-cut source on private
//! boards. Each roll instruction is published to every seat as one random
//! outcome entry; a random pick publishes nothing, its result being public
//! through what follows. Every board is checked for state validity, an exact
//! snapshot round trip and journal recovery.
//! Pinned CR: https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::Capability;
use mtg_contracts::kir::LibraryPartitionDestination;
use mtg_core::testkit::*;
use mtg_core::{DecisionSourceKind, RandomOutcome, RolledDie};
use mtg_witness::{exec, record, run, setup};

const CONTACT_OTHER_PLANE: &str = record!("a352cc67-eae8-4fa5-abba-507821c4cf47");
const ANCIENT_COPPER_DRAGON: &str = record!("48daee9d-ddaf-410f-8c3a-12fa1064ab56");
const LAST_ONE_STANDING: &str = record!("b01465ea-cab9-4a59-81a6-8db4648b89f4");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn random_card(raw: &str, capability: Capability) -> &str {
    let def = mtg_witness::lower(raw);
    for candidate in [
        Capability::CoinFlipV1,
        Capability::DiceRollV1,
        Capability::RandomChoiceV1,
    ] {
        assert_eq!(
            def.capabilities.contains(&candidate),
            candidate == capability,
            "{}",
            def.name
        );
    }
    raw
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

fn settle_scries(g: &mut Game) -> Vec<usize> {
    let mut sizes = Vec::new();
    g.resolve_with(|_, d| match d.reason {
        Reason::LibraryPartition {
            destination: LibraryPartitionDestination::Bottom,
        } => {
            sizes.push(d.candidates.len());
            Answer::Pick {
                picks: vec![vec![]],
            }
        }
        Reason::OrderLibraryTop | Reason::OrderTriggers => Answer::Order {
            order: (0..d.candidates.len() as u32).collect(),
        },
        _ => panic!("unexpected decision {d:?}"),
    });
    sizes
}

/// CR 706.1-706.3a: Contact Other Plane rolls one d20 and performs the
/// row its result lands in: 1-9 draws two cards, 10-19 scries 2 then
/// draws two, 20 scries 3 then draws three. Seeds reach every row; the
/// roll is published alike to both seats with the spell as its source.
#[test]
fn contact_other_plane_performs_the_row_its_roll_lands_in() {
    let card = random_card(CONTACT_OTHER_PLANE, Capability::DiceRollV1);
    let mut seen = [false; 3];
    for seed in 0..=u8::MAX {
        let mut g = setup(
            &[card],
            &format!("any; seed={seed}; 0H Contact Other Plane; 0B Island*4; libs Island*12"),
        );
        exec(&mut g, "play 0 pay=1,2,3,4 prio");
        let scries = settle_scries(&mut g);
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
        assert_eq!(
            (scries, g.hand_cards(P0.0).len()),
            (scry, draws),
            "{}",
            die.natural
        );
        if !seen[row] {
            g.checked_recoverable();
        }
        seen[row] = true;
        if seen == [true; 3] {
            return;
        }
    }
    panic!("seeds never reached every row: {seen:?}");
}

/// CR 706.2, 111.10a: Ancient Copper Dragon's combat damage trigger rolls
/// a d20, and the next sentence's "the result" reads that roll: its
/// controller creates exactly that many Treasure tokens.
#[test]
fn ancient_copper_dragon_creates_treasures_equal_to_its_roll() {
    let card = random_card(ANCIENT_COPPER_DRAGON, Capability::DiceRollV1);
    let mut results = std::collections::BTreeSet::new();
    for seed in 0..4 {
        let mut g = setup(
            &[card],
            &format!(
                "any; seed={seed}; step=BeginCombat; 0B Ancient Copper Dragon; libs Forest*12"
            ),
        );
        exec(&mut g, "atk 0->1; to CombatDamage; settle_stack");

        let [entry] = outcomes(&g, P0).try_into().unwrap();
        assert_eq!(unhandled(&g, P1), unhandled(&g, P0));
        let RandomOutcome::Dice { source, .. } = &entry else {
            panic!("a dice outcome");
        };
        assert_eq!(source.kind, DecisionSourceKind::Triggered);
        assert!(source.object.is_some() && !source.gone);
        let die = the_die(&entry);
        assert_eq!(die.sides, 20);
        assert_eq!(
            g.tokens(P0.0, Some("Treasure Token")).len(),
            die.natural as usize
        );
        assert_eq!(g.tokens(P1.0, Some("Treasure Token")).len(), 0);
        results.insert(die.natural);
        if seed == 0 {
            g.checked_recoverable();
        }
    }
    assert!(results.len() > 1, "{results:?}");
}

fn on_battlefield(g: &Game, card: u32) -> bool {
    g.card_zone(card) == Some(Zone::Battlefield)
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
    let card = random_card(LAST_ONE_STANDING, Capability::RandomChoiceV1);
    let mut survivors = std::collections::BTreeSet::new();
    for (seed, creatures) in [(0, 0), (0, 1), (0, 4), (1, 4), (2, 4), (3, 4), (4, 4)] {
        let bears = ["0B Grizzly Bears", "1B Grizzly Bears"]
            .into_iter()
            .cycle()
            .take(creatures)
            .collect::<Vec<_>>()
            .join("; ");
        let board = format!(
            "any; seed={seed}; 0H Last One Standing; 0B Swamp; 0B Mountain*2; 1B Sol Ring; {bears}; libs Forest*6"
        );
        let g = run(&[card], &board, "play 0 pay=1,2,3", "zone 0=G0");
        let alive: Vec<u32> = (5..5 + creatures as u32)
            .filter(|card| on_battlefield(&g, *card))
            .collect();
        assert_eq!(alive.len(), creatures.min(1), "{creatures}");
        assert!((1..=4).all(|card| on_battlefield(&g, card)));
        assert!(outcomes(&g, P0).is_empty());
        assert_eq!(ordinal(&g), u64::from(creatures > 1), "{creatures}");
        if creatures == 4 {
            survivors.extend(alive);
        }
        if seed == 0 {
            g.checked_recoverable();
        }
    }
    assert!(survivors.len() > 1, "{survivors:?}");
}
