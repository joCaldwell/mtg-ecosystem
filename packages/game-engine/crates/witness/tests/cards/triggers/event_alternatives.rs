//! current-cut witnesses for disjoint trigger alternatives and same-kind
//! departures (CR 119.9, 506.4, 509.1a, 509.3a, 603.2c, 603.6c, 603.10a,
//! 700.7).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const SAVVY_HUNTER: &str = record!("602132c2-8ee8-41f8-bfac-cb17d32203f5");
const BRANDYWINE_FARMER: &str = record!("0fea3406-e5c7-4d5c-9890-6f1bc04a7cb8");
const ZULAPORT_CUTTHROAT: &str = record!("76b003e0-15af-4f22-bdf2-1ade5430964a");

fn tokens(g: &Game, seat: u8) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && o.controller == PlayerId(seat)
                && g.state.rules.tokens.contains_key(&o.id.card)
        })
        .count()
}

/// Triggers collected so far from `source`.
fn collected(g: &Game, source: ObjectId) -> usize {
    g.trace()
        .diagnostics()
        .filter(|e| matches!(e, Event::TriggerCollected { source: s, .. } if *s == Some(source)))
        .count()
}

/// Savvy Hunter: "Whenever this creature attacks or blocks, create a Food
/// token." One Hunter attacks and the other blocks it: each declaration
/// triggers its own Hunter once (CR 508.3a, 509.3a).
#[test]
fn event_alternatives_attack_or_block_trigger_once_each() {
    let mut g = Game::with_trace(
        prepare(
            board(&[SAVVY_HUNTER], TurnStep::BeginningCombat)
                .permanent_or_hand("Savvy Hunter", 0, 0, false)
                .permanent_or_hand("Savvy Hunter", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    let (attacker, blocker) = (Driver::object(&g, 0), Driver::object(&g, 1));
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0].condition.pattern(),
        EventPattern::AnyOf { first, second }
            if matches!(**first, EventPattern::Attacks { .. })
                && matches!(**second, EventPattern::Blocks { .. })
    ));
    for _ in 0..64 {
        let d = Driver::request(&mut g, u64::MAX);
        if tokens(&g, 1) == 1 {
            break;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(vec![(attacker, PlayerId(1))]),
            Reason::Blockers => {
                // The attack trigger resolved before blockers.
                assert_eq!(tokens(&g, 0), 1);
                d.block(vec![(blocker, attacker)])
            }
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
        if triggered(&g) {
            checked(&g);
        }
    }
    assert_eq!((tokens(&g, 0), tokens(&g, 1)), (1, 1));
    assert_eq!((collected(&g, attacker), collected(&g, blocker)), (1, 1));
    settle(&mut g);
    assert_recoverable((&g).into());
}

/// Zulaport Cutthroat: "Whenever this creature or another creature you
/// control dies, each opponent loses 1 life and you gain 1 life." An
/// opponent's creature dying does not trigger it; your Grizzly Bears and
/// then the Cutthroat itself each do, the source matched by identity
/// (CR 603.2c, 603.10a, 700.7).
#[test]
fn event_alternatives_self_or_another_creature_you_control_dies() {
    let mut g = Game::with_trace(
        prepare(
            board_with(
                compiled(&[ZULAPORT_CUTTHROAT], false),
                TurnStep::PrecombatMain,
            )
            .permanent_or_hand("Zulaport Cutthroat", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Lightning Bolt", 1, 1, true)
            .permanent_or_hand("Lightning Bolt", 1, 1, true)
            .permanent_or_hand("Lightning Bolt", 1, 1, true)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0].condition.pattern(),
        EventPattern::Dies { object } if matches!(object.0.as_slice(), [kir::Atom::AnyOf { .. }])
    ));
    let (cutthroat, ours, theirs) = (
        Driver::object(&g, 0),
        Driver::object(&g, 1),
        Driver::object(&g, 2),
    );
    let before = life(&g, 1);
    for (bolt, mountain, victim, lost) in
        [(3, 6, theirs, 0), (4, 7, ours, -1), (5, 8, cutthroat, -2)]
    {
        drive(&mut g, &[], |g| g.state.rules.priority == PlayerId(1));
        Driver::cast(&mut g, CardId(bolt));
        Driver::pick_object(&mut g, victim);
        Driver::pay(&mut g, &[mountain]);
        drive(&mut g, &[], |g| triggered(g) || g.current(victim).is_err());
        if triggered(&g) {
            checked(&g);
        }
        settle(&mut g);
        assert!(g.current(victim).is_err());
        assert_eq!(life(&g, 1), plus(&before, lost));
    }
    assert_eq!(collected(&g, cutthroat), 2);
    assert_recoverable((&g).into());
}

/// Brandywine Farmer: "When this creature enters or leaves the battlefield,
/// create a Food token." Casting it and then returning it to hand each
/// trigger the one ability (CR 603.2c, 603.6a, 603.6c).
#[test]
fn event_alternatives_enters_or_leaves() {
    let mut g = Game::with_trace(
        prepare(
            board(&[BRANDYWINE_FARMER], TurnStep::PrecombatMain)
                .permanent_or_hand("Brandywine Farmer", 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Unsummon", 1, 1, true)
                .permanent_or_hand("Island", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    drive(&mut g, &[], triggered);
    checked(&g);
    settle(&mut g);
    assert_eq!(tokens(&g, 0), 1);
    let farmer = g
        .state
        .rules
        .objects
        .values()
        .find(|o| o.id.card == CardId(0) && o.zone == Zone::Battlefield)
        .unwrap()
        .id;
    drive(&mut g, &[], |g| g.state.rules.priority == PlayerId(1));
    Driver::cast(&mut g, CardId(4));
    Driver::pick_object(&mut g, farmer);
    Driver::pay(&mut g, &[5]);
    drive(&mut g, &[], triggered);
    checked(&g);
    settle(&mut g);
    assert_eq!(hand(&g, 0), 1);
    assert_eq!(tokens(&g, 0), 2);
    assert_recoverable((&g).into());
}

const CAVE_TIGER: &str = record!("d3bac8b8-0b2a-4c67-b087-7a0bf1359468");

/// Declare `attackers` against seat 1 and `blocks`, then stop with every
/// trigger of the declaration on the stack.
fn declare(g: &mut Game, attackers: &[ObjectId], blocks: &[(ObjectId, ObjectId)], stack: usize) {
    for _ in 0..64 {
        let d = Driver::request(g, u64::MAX);
        if g.state.rules.stack.len() == stack {
            return;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(attackers.iter().map(|a| (*a, PlayerId(1))).collect()),
            Reason::Blockers => d.block(blocks.to_vec()),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("the declaration never triggered");
}

/// Cave Tiger: "Whenever this creature becomes blocked by a creature, this
/// creature gets +1/+1 until end of turn." Two blockers trigger it twice,
/// once per blocking creature (CR 509.3d).
#[test]
fn event_alternatives_becomes_blocked_by_a_creature_triggers_per_blocker() {
    let mut g = Game::with_trace(
        prepare(
            board(&[CAVE_TIGER], TurnStep::BeginningCombat)
                .permanent_or_hand("Cave Tiger", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    let (tiger, a, b) = (
        Driver::object(&g, 0),
        Driver::object(&g, 1),
        Driver::object(&g, 2),
    );
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0]
            .condition
            .pattern(),
        EventPattern::BlockingPair {
            subject: mtg_contracts::kir::BlockingSubject::Attacker,
            ..
        }
    ));
    declare(&mut g, &[tiger], &[(a, tiger), (b, tiger)], 2);
    checked(&g);
    assert_eq!(collected(&g, tiger), 2);
    settle(&mut g);
    assert_recoverable((&g).into());
}

const MOCKINGBIRD: &str = record!("1fd00656-83ba-4feb-b089-224007936b99");
const REHEARSED_DEBATER: &str = record!("e30ccf07-0969-4e81-ba43-c50a2ff9c040");

/// Mockingbird, Ace Agent: "Whenever you cast a spell that targets a
/// creature you control, put a +1/+1 counter on Mockingbird." Rehearsed
/// Debater: "Repartee — Whenever you cast an instant or sorcery spell that
/// targets a creature, this creature gets +1/+1 until end of turn." Giant
/// Growth on your Grizzly Bears triggers both; Lightning Bolt on the
/// opponent's triggers only the Debater. Targets are read as the spell
/// becomes cast (CR 115.1, 601.2c, 601.2i).
#[test]
fn event_alternatives_cast_spell_targeting_a_filtered_creature() {
    let mut g = Game::with_trace(
        prepare(
            board(&[MOCKINGBIRD, REHEARSED_DEBATER], TurnStep::PrecombatMain)
                .permanent_or_hand("Mockingbird, Ace Agent", 0, 0, false)
                .permanent_or_hand("Rehearsed Debater", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Giant Growth", 0, 0, true)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let (mockingbird, debater, mine, theirs) = (
        Driver::object(&g, 0),
        Driver::object(&g, 1),
        Driver::object(&g, 2),
        Driver::object(&g, 3),
    );
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0].condition.pattern(),
        EventPattern::Cast { target, .. } if target.reads_characteristics()
    ));
    for (card, target, land, expected) in [(4, mine, 6, (1, 1)), (5, theirs, 7, (1, 2))] {
        Driver::cast(&mut g, CardId(card));
        Driver::pick_object(&mut g, target);
        Driver::pay(&mut g, &[land]);
        drive(&mut g, &[], triggered);
        // The pending trigger retains the targeted permanents' facts.
        checked(&g);
        settle(&mut g);
        assert_eq!(
            (collected(&g, mockingbird), collected(&g, debater)),
            expected
        );
    }
    assert_eq!(g.current(mockingbird).unwrap().plus_one_counters, 1.into());
    assert!(g.current(theirs).is_err());
    assert_recoverable((&g).into());
}
