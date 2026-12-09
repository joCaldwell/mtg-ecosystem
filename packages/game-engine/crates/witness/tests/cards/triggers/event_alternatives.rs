//! current-cut witnesses for disjoint trigger alternatives and same-kind
//! departures (CR 119.9, 506.4, 509.1a, 509.3a, 603.2c, 603.6c, 603.10a,
//! 700.7).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

const SAVVY_HUNTER: &str = record!("602132c2-8ee8-41f8-bfac-cb17d32203f5");
const BRANDYWINE_FARMER: &str = record!("0fea3406-e5c7-4d5c-9890-6f1bc04a7cb8");
const ZULAPORT_CUTTHROAT: &str = record!("76b003e0-15af-4f22-bdf2-1ade5430964a");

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
    let mut g = mtg_witness::board_executes(&[SAVVY_HUNTER])
        .step(TurnStep::BeginningCombat)
        .battlefield(0, "Savvy Hunter")
        .battlefield(1, "Savvy Hunter")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    let (attacker, blocker) = (g.obj(0), g.obj(1));
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0].condition.pattern(),
        EventPattern::AnyOf { first, second }
            if matches!(**first, EventPattern::Attacks { .. })
                && matches!(**second, EventPattern::Blocks { .. })
    ));
    for _ in 0..64 {
        let d = g.req();
        if g.tokens(1, None).len() == 1 {
            break;
        }
        let answer = match &d.reason {
            Reason::Priority => default_answer(&d),
            Reason::Attackers => d.attack(vec![(attacker, PlayerId(1))]),
            Reason::Blockers => {
                // The attack trigger resolved before blockers.
                assert_eq!(g.tokens(0, None).len(), 1);
                d.block(vec![(blocker, attacker)])
            }
            other => panic!("unexpected decision {other:?}"),
        };
        g.reply(&d, answer);
        if triggered(&g) {
            assert_restorable(&g);
        }
    }
    assert_eq!((g.tokens(0, None).len(), g.tokens(1, None).len()), (1, 1));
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
    let mut g = mtg_witness::board_defs(compiled(&[ZULAPORT_CUTTHROAT], false))
        .step(TurnStep::PrecombatMain)
        .battlefield(0, "Zulaport Cutthroat")
        .battlefield(0, "Grizzly Bears")
        .battlefield(1, "Grizzly Bears")
        .hand(1, "Lightning Bolt")
        .hand(1, "Lightning Bolt")
        .hand(1, "Lightning Bolt")
        .battlefield_n(1, "Mountain", 2)
        .battlefield(1, "Mountain")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0].condition.pattern(),
        EventPattern::Dies { object } if matches!(object.0.as_slice(), [kir::Atom::AnyOf { .. }])
    ));
    let (cutthroat, ours, theirs) = (g.obj(0), g.obj(1), g.obj(2));
    let before = g.life(1);
    for (bolt, mountain, victim, lost) in
        [(3, 6, theirs, 0), (4, 7, ours, -1), (5, 8, cutthroat, -2)]
    {
        drive(&mut g, &[], |g| g.state.rules.priority == PlayerId(1));
        g.play_spell(bolt)
            .target_obj(victim)
            .pay(&[mountain])
            .to_priority();
        drive(&mut g, &[], |g| triggered(g) || g.current(victim).is_err());
        if triggered(&g) {
            assert_restorable(&g);
        }
        settle(&mut g);
        assert!(g.current(victim).is_err());
        assert_eq!(g.life(1), plus(&before, lost));
    }
    assert_eq!(collected(&g, cutthroat), 2);
    assert_recoverable((&g).into());
}

/// Brandywine Farmer: "When this creature enters or leaves the battlefield,
/// create a Food token." Casting it and then returning it to hand each
/// trigger the one ability (CR 603.2c, 603.6a, 603.6c).
#[test]
fn event_alternatives_enters_or_leaves() {
    let mut g = mtg_witness::board_executes(&[BRANDYWINE_FARMER])
        .hand(0, "Brandywine Farmer")
        .battlefield_n(0, "Forest", 3)
        .hand(1, "Unsummon")
        .battlefield(1, "Island")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    g.play_spell(0).pay(&[1, 2, 3]).to_priority();
    drive(&mut g, &[], triggered);
    assert_restorable(&g);
    settle(&mut g);
    assert_eq!(g.tokens(0, None).len(), 1);
    let farmer = g
        .state
        .rules
        .objects
        .values()
        .find(|o| o.id.card == CardId(0) && o.zone == Zone::Battlefield)
        .unwrap()
        .id;
    drive(&mut g, &[], |g| g.state.rules.priority == PlayerId(1));
    g.play_spell(4).target_obj(farmer).pay(&[5]).to_priority();
    drive(&mut g, &[], triggered);
    assert_restorable(&g);
    settle(&mut g);
    assert_eq!(g.hand_cards(0).len(), 1);
    assert_eq!(g.tokens(0, None).len(), 2);
    assert_recoverable((&g).into());
}

const CAVE_TIGER: &str = record!("d3bac8b8-0b2a-4c67-b087-7a0bf1359468");

/// Declare `attackers` against seat 1 and `blocks`, then stop with every
/// trigger of the declaration on the stack.
fn declare(g: &mut Game, attackers: &[ObjectId], blocks: &[(ObjectId, ObjectId)], stack: usize) {
    for _ in 0..64 {
        let d = g.req();
        if g.state.rules.stack.len() == stack {
            return;
        }
        let answer = match &d.reason {
            Reason::Priority => default_answer(&d),
            Reason::Attackers => d.attack(attackers.iter().map(|a| (*a, PlayerId(1))).collect()),
            Reason::Blockers => d.block(blocks.to_vec()),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            other => panic!("unexpected decision {other:?}"),
        };
        g.reply(&d, answer);
    }
    panic!("the declaration never triggered");
}

/// Cave Tiger: "Whenever this creature becomes blocked by a creature, this
/// creature gets +1/+1 until end of turn." Two blockers trigger it twice,
/// once per blocking creature (CR 509.3d).
#[test]
fn event_alternatives_becomes_blocked_by_a_creature_triggers_per_blocker() {
    let mut g = mtg_witness::board_executes(&[CAVE_TIGER])
        .step(TurnStep::BeginningCombat)
        .battlefield(0, "Cave Tiger")
        .battlefield(1, "Grizzly Bears")
        .battlefield(1, "Grizzly Bears")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    let (tiger, a, b) = (g.obj(0), g.obj(1), g.obj(2));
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
    assert_restorable(&g);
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
    let mut g = mtg_witness::board_executes(&[MOCKINGBIRD, REHEARSED_DEBATER])
        .battlefield(0, "Mockingbird, Ace Agent")
        .battlefield(0, "Rehearsed Debater")
        .battlefield(0, "Grizzly Bears")
        .battlefield(1, "Grizzly Bears")
        .hand(0, "Giant Growth")
        .hand(0, "Lightning Bolt")
        .battlefield(0, "Forest")
        .battlefield(0, "Mountain")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    let (mockingbird, debater, mine, theirs) = (g.obj(0), g.obj(1), g.obj(2), g.obj(3));
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0].condition.pattern(),
        EventPattern::Cast { target, .. } if target.reads_characteristics()
    ));
    for (card, target, land, expected) in [(4, mine, 6, (1, 1)), (5, theirs, 7, (1, 2))] {
        g.play_spell(card)
            .target_obj(target)
            .pay(&[land])
            .to_priority();
        drive(&mut g, &[], triggered);
        // The pending trigger retains the targeted permanents' facts.
        assert_restorable(&g);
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
