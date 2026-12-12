//! CR 608.2d, 701.8a, 706.1–3: die rolls published to every seat and private seeded random picks.
use mtg_contracts::Capability;
use mtg_contracts::kir::LibraryPartitionDestination;
use mtg_core::testkit::*;
use mtg_core::{DecisionSourceKind, RandomOutcome, RolledDie};
use mtg_witness::{exec, record, run, setup};
use std::collections::BTreeSet;

const CONTACT_OTHER_PLANE: &str = record!("a352cc67-eae8-4fa5-abba-507821c4cf47");
const ANCIENT_COPPER_DRAGON: &str = record!("48daee9d-ddaf-410f-8c3a-12fa1064ab56");
const LAST_ONE_STANDING: &str = record!("b01465ea-cab9-4a59-81a6-8db4648b89f4");

fn check_cap(raw: &str, cap: Capability) {
    let def = mtg_witness::lower(raw);
    for c in [
        Capability::CoinFlipV1,
        Capability::DiceRollV1,
        Capability::RandomChoiceV1,
    ] {
        assert_eq!(def.capabilities.contains(&c), c == cap, "{}", def.name);
    }
}

fn outcomes(g: &Game, seat: u8) -> Vec<RandomOutcome> {
    g.observe_seat(seat).view.random_outcomes
}

fn unhandled(g: &Game, seat: u8) -> Vec<RandomOutcome> {
    let mut out = outcomes(g, seat);
    for o in &mut out {
        let RandomOutcome::Dice { source, .. } = o else {
            panic!("dice")
        };
        assert!(source.object.take().is_some());
    }
    out
}

fn the_die(o: &RandomOutcome) -> RolledDie {
    let RandomOutcome::Dice { dice, .. } = o else {
        panic!("dice")
    };
    let [die] = dice.as_slice() else {
        panic!("one die: {dice:?}")
    };
    *die
}

#[test]
fn dice_rolls_publish_results_and_random_picks_stay_private() {
    // CR 706.2: only the Bear put there this turn contributes. A natural
    // 14 reaches the 15+ row and returns that same card to the battlefield.
    let g = run(
        &[record!("55eb3c21-6834-4c62-8ab9-54b901531fed")],
        "seed=3; 0H Revivify; 0B Plains*3; 0B Grizzly Bears; 0G Grizzly Bears; 0H Lightning Bolt; 0B Mountain; libs Plains*5",
        "play 6 t=4 pay=7; play 0 pay=1..=3 check",
        "zone 4=B; zone 5=G0",
    );
    assert_eq!(the_die(&outcomes(&g, 0)[0]).natural, 14);

    // Contact Other Plane: seeds hit all 3 d20 rows (1-9 draw 2, 10-19 scry 2 draw 2, 20 scry 3 draw 3).
    check_cap(CONTACT_OTHER_PLANE, Capability::DiceRollV1);
    let mut seen = [false; 3];
    for seed in 0..=u8::MAX {
        let mut g = setup(
            &[CONTACT_OTHER_PLANE],
            &format!("any; seed={seed}; 0H Contact Other Plane; 0B Island*4; libs Island*12"),
        );
        exec(&mut g, "play 0 pay=1..=4 prio");
        let mut scries = vec![];
        g.resolve_with(|_, d| match d.reason {
            Reason::LibraryPartition {
                destination: LibraryPartitionDestination::Bottom,
            } => {
                scries.push(d.candidates.len());
                Answer::Pick {
                    picks: vec![vec![]],
                }
            }
            Reason::OrderLibraryTop | Reason::OrderTriggers => Answer::Order {
                order: (0..d.candidates.len() as u32).collect(),
            },
            _ => panic!("unexpected {d:?}"),
        });
        let [entry] = outcomes(&g, 0).try_into().unwrap();
        assert_eq!(unhandled(&g, 1), unhandled(&g, 0));
        let RandomOutcome::Dice {
            id,
            turn,
            player,
            source,
            ..
        } = &entry
        else {
            panic!("dice")
        };
        assert!(
            id == &0
                && turn == &1
                && player == &PlayerId(0)
                && source.kind == DecisionSourceKind::Spell
                && source.oracle_id.as_deref() == Some("a352cc67-eae8-4fa5-abba-507821c4cf47")
        );
        let die = the_die(&entry);
        let (row, scry, draws) = match die.natural {
            1..=9 => (0, vec![], 2),
            10..=19 => (1, vec![2], 2),
            20 => (2, vec![3], 3),
            o => panic!("d20={o}"),
        };
        assert!(die.sides == 20 && scries == scry && g.hand_cards(0).len() == draws);
        if !seen[row] {
            g.checked_recoverable();
        }
        seen[row] = true;
        if seen == [true; 3] {
            break;
        }
    }
    assert_eq!(seen, [true; 3]);

    // Ancient Copper Dragon: d20 result creates exact Treasure count; published Triggered source; seeds vary.
    check_cap(ANCIENT_COPPER_DRAGON, Capability::DiceRollV1);
    let mut rolls = BTreeSet::new();
    for seed in 0..4 {
        let mut g = setup(
            &[ANCIENT_COPPER_DRAGON],
            &format!(
                "any; seed={seed}; step=BeginCombat; 0B Ancient Copper Dragon; libs Forest*12"
            ),
        );
        exec(&mut g, "atk 0->1; to CombatDamage; settle_stack");
        let [entry] = outcomes(&g, 0).try_into().unwrap();
        assert_eq!(unhandled(&g, 1), unhandled(&g, 0));
        let RandomOutcome::Dice { source, .. } = &entry else {
            panic!("dice")
        };
        let die = the_die(&entry);
        assert!(
            source.kind == DecisionSourceKind::Triggered
                && source.object.is_some()
                && !source.gone
                && die.sides == 20
        );
        assert!(
            g.tokens(0, Some("Treasure Token")).len() == die.natural as usize
                && g.tokens(1, Some("Treasure Token")).is_empty()
        );
        rolls.insert(die.natural);
        if seed == 0 {
            g.checked_recoverable();
        }
    }
    assert!(rolls.len() > 1);

    // Last One Standing: random survivor across 0/1/4 creatures, noncreatures untouched, no published outcome, sampler ordinal.
    check_cap(LAST_ONE_STANDING, Capability::RandomChoiceV1);
    let mut survivors = BTreeSet::new();
    for (seed, n) in [(0, 0), (0, 1), (0, 4), (1, 4), (2, 4), (3, 4), (4, 4)] {
        let bears = ["0B Grizzly Bears", "1B Grizzly Bears"]
            .into_iter()
            .cycle()
            .take(n)
            .collect::<Vec<_>>()
            .join("; ");
        let g = run(
            &[LAST_ONE_STANDING],
            &format!(
                "any; seed={seed}; 0H Last One Standing; 0B Swamp; 0B Mountain*2; 1B Sol Ring; {bears}; libs Forest*6"
            ),
            "play 0 pay=1..=3",
            "zone 0=G0",
        );
        let alive: Vec<u32> = (5..5 + n as u32)
            .filter(|c| g.card_zone(*c) == Some(Zone::Battlefield))
            .collect();
        assert!(
            alive.len() == n.min(1)
                && (1..=4).all(|c| g.card_zone(c) == Some(Zone::Battlefield))
                && outcomes(&g, 0).is_empty()
        );
        assert_eq!(
            g.state
                .rules
                .match_state
                .as_ref()
                .unwrap()
                .random
                .seat_random[0],
            u64::from(n > 1)
        );
        if n == 4 {
            survivors.extend(alive);
        }
        if seed == 0 {
            g.checked_recoverable();
        }
    }
    assert!(survivors.len() > 1);
}
