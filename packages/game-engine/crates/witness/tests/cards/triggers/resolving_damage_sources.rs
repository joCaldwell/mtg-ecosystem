//! CR 113.7a, 603.10, 608.2h: a resolving ability can deal damage after
//! its source leaves. A trigger that filters the dealer reads its last
//! battlefield appearance, including the controller of that appearance.
//! A source that phased out is read as it phased out (CR 702.26b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{Change, CounterKind, StaticEffect};
use mtg_core::{ActivatedAbilityIdentity, GrantedAbilityId};

const THING: &str = record!("d566d5f1-5abd-405b-8553-d267ecbe72ab");
const ESSENCE: &str = record!("1f35f5e3-ddd1-4293-96f8-1181bbda77eb");
const PSIONIC: &str = record!("ea79d4ee-c7b5-4687-9e33-22f98e46e8ec");
const AUTOMATON: &str = record!("d50b1d2e-1825-432a-ab73-068fdc356f50");
const UNSUMMON: &str = record!("837182db-1bf3-4a2c-bd01-1af9d9873561");
const BLIND_WITH_ANGER: &str = record!("97913c3c-eec0-4510-921a-d70c022f7961");
const REALITY_RIPPLE: &str = record!("504d5c29-7c37-4c31-8549-2a49eeef74c8");

const YOU: PlayerId = PlayerId(0);
const THIEF: PlayerId = PlayerId(1);
const VICTIM: PlayerId = PlayerId(2);

fn game(observer: &str, record: &str) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for definition in compiled(
        &[
            record,
            PSIONIC,
            AUTOMATON,
            UNSUMMON,
            BLIND_WITH_ANGER,
            REALITY_RIPPLE,
        ],
        false,
    ) {
        if let Some(existing) = catalog.definition_by_oracle_id(&definition.oracle_id) {
            assert_eq!(existing, &definition);
        } else {
            catalog.definitions.push(definition);
        }
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Game::with_trace(
        Board::new(catalog, "resolving-damage-sources")
            .step(TurnStep::PrecombatMain)
            .seed([3; 32])
            .permanent_or_hand(observer, 0, 0, false)
            .permanent_or_hand("Universal Automaton", 0, 0, false)
            .permanent_or_hand("Psionic Sliver", 0, 0, false)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Blind with Anger", 1, 1, true)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Reality Ripple", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .libraries("Forest", 6)
            .prepare(),
        TraceMode::Detailed,
    )
}

fn activate(g: &mut Game, hero: ObjectId) -> StackId {
    let grantor = Driver::object(g, 2);
    let (static_ability, change) = g
        .definition(grantor.card)
        .unwrap()
        .static_abilities
        .iter()
        .enumerate()
        .find_map(|(ability, row)| match &row.effect {
            StaticEffect::Continuous { changes, .. } => changes
                .iter()
                .position(|change| matches!(change, Change::GrantAbility { .. }))
                .map(|change| (ability as u32, change as u32)),
            _ => None,
        })
        .expect("Psionic Sliver grants the activation");
    Driver::action(
        g,
        Action::ActivateAbility {
            object: hero,
            ability: ActivatedAbilityIdentity::Granted {
                grant: GrantedAbilityId {
                    grantor,
                    static_ability,
                    change,
                },
            },
        },
    );
    let request = Driver::request(g, u64::MAX);
    let answer = request.entity_targets(vec![TargetEntity::Player { player: VICTIM }]);
    Driver::answer(g, u64::MAX, answer);
    assert_eq!(Driver::request(g, u64::MAX).player, YOU);
    let activation = g.top().unwrap();
    assert_eq!(activation.source, Some(hero));
    assert_eq!(activation.controller, YOU);
    activation.id
}

fn resolve_top(g: &mut Game) {
    let top = g.top().unwrap().id;
    for _ in 0..4 {
        Driver::pass(g);
    }
    assert_eq!(Driver::request(g, u64::MAX).reason, Reason::Priority);
    assert!(g.state.rules.stack.iter().all(|entry| entry.id != top));
}

fn steal(g: &mut Game, object: ObjectId) {
    Driver::pass(g);
    assert_eq!(Driver::request(g, u64::MAX).player, THIEF);
    Driver::cast(g, CardId(5));
    Driver::pick_object(g, object);
    Driver::pay(g, &[6, 7, 8, 9]);
    resolve_top(g);
    assert_eq!(g.current(object).unwrap().controller, THIEF);
}

fn bounce(g: &mut Game, object: ObjectId) {
    assert_eq!(Driver::request(g, u64::MAX).player, YOU);
    Driver::cast(g, CardId(3));
    Driver::pick_object(g, object);
    Driver::pay(g, &[4]);
    resolve_top(g);
    assert!(g.current(object).is_err());
    assert_eq!(
        g.zone(Driver::object(g, object.card.0)),
        Some(Zone::Hand { owner: YOU }),
    );
}

/// CR 702.26b, d: Reality Ripple phases the Hero out; it stays on the
/// battlefield, treated as though it doesn't exist.
fn phase_out(g: &mut Game, object: ObjectId) {
    assert_eq!(Driver::request(g, u64::MAX).player, YOU);
    Driver::cast(g, CardId(10));
    Driver::pick_object(g, object);
    Driver::pay(g, &[4, 11]);
    resolve_top(g);
    assert!(g.current(object).unwrap().phased_out.is_some());
}

#[derive(Clone, Copy, PartialEq)]
enum Leave {
    Stays,
    Bounced,
    PhasedOut,
}

fn counters(g: &Game, thing: ObjectId) -> Quantity {
    g.current(thing)
        .unwrap()
        .counter_count(&CounterKind::PlusOnePlusOne)
}

fn reject_forged_appearance(g: &Game, snapshot: &str) {
    let baseline: Snapshot = strict_read(snapshot).unwrap();
    for wrong_zone in [true, false] {
        let mut forged = baseline.clone();
        let StackKind::Triggered {
            witness: TriggerEventWitness::Grouped { members, .. },
            ..
        } = &mut forged.state.rules.stack[0].kind
        else {
            panic!("The Thing's grouped trigger");
        };
        let TriggerEventWitness::DamageDealt {
            match_source: Some(appearance),
            ..
        } = &mut members[0].witness
        else {
            panic!("missing matched Hero appearance");
        };
        if wrong_zone {
            appearance.zone = Zone::Stack;
        } else {
            // The Hero predicate does not read power. Replay authenticates
            // even a forged appearance that still satisfies the trigger.
            appearance.characteristics.power = Some(9.into());
        }
        let mut structural = g.fork();
        structural.state = forged.state.clone();
        assert_eq!(structural.validate_trigger_state().is_err(), wrong_zone);
        forged.state_sha256 = digest(&forged.state).unwrap();
        assert!(
            Game::restore(
                g.prepared.as_ref().clone(),
                &serde_json::to_string(&forged).unwrap()
            )
            .is_err()
        );
    }
}

fn assert_turns_through_next_main(g: &mut Game, thing: ObjectId, expected: Quantity) {
    let first = g.state.rules.turn.number;
    let mut turns = Vec::new();
    for _ in 0..600 {
        let request = Driver::request(g, u64::MAX);
        let turn = (g.state.rules.turn.number, g.state.rules.turn_owner);
        if turns.last() != Some(&turn) {
            turns.push(turn);
        }
        assert_eq!(counters(g, thing), expected, "{turn:?}");
        assert!(g.state.rules.pending_triggers.is_empty(), "{turn:?}");
        assert!(g.state.rules.stack.is_empty(), "{turn:?}");
        for (seat, life) in [40, 40, 38, 40].into_iter().enumerate() {
            assert_eq!(g.state.rules.players[seat].life, life.into(), "{turn:?}");
        }
        if turn.0 == first + 4 && g.state.rules.turn.step == TurnStep::PrecombatMain {
            assert_eq!(
                turns,
                [
                    (first, YOU),
                    (first + 1, THIEF),
                    (first + 2, VICTIM),
                    (first + 3, PlayerId(3)),
                    (first + 4, YOU)
                ]
            );
            return;
        }
        let answer = match request.reason {
            Reason::Priority => mtg_witness::temporary::pass(&request),
            Reason::Attackers => request.attack(vec![]),
            Reason::Blockers => request.block(vec![]),
            ref other => panic!("unexpected request in {turn:?}: {other:?}"),
        };
        Driver::answer(g, u64::MAX, answer);
    }
    panic!("did not reach the next round: {turns:?}");
}

fn play(leave: Leave, stolen: bool) {
    let mut g = game("The Thing, Ben Grimm", THING);
    let thing = Driver::object(&g, 0);
    let hero = Driver::object(&g, 1);
    let activation = activate(&mut g, hero);
    let last_controller = if stolen {
        steal(&mut g, hero);
        THIEF
    } else {
        YOU
    };
    match leave {
        Leave::Stays => {}
        Leave::Bounced => bounce(&mut g, hero),
        Leave::PhasedOut => phase_out(&mut g, hero),
    }
    assert_eq!(g.state.rules.stack.len(), 1);
    assert_eq!(g.top().unwrap().id, activation);
    assert_eq!(g.top().unwrap().controller, YOU);
    assert_eq!(g.state.rules.players[usize::from(VICTIM.0)].life, 40.into());
    assert_eq!(counters(&g, thing), 0.into());
    resolve_top(&mut g);
    assert_eq!(g.state.rules.players[usize::from(VICTIM.0)].life, 38.into());
    let expected_counters = if stolen {
        assert!(g.state.rules.stack.is_empty());
        0
    } else {
        assert_eq!(
            g.state.rules.stack.len(),
            1,
            "the Hero's damage must trigger The Thing"
        );
        let entry = g.top().unwrap();
        assert_eq!(entry.source, Some(thing));
        let StackKind::Triggered {
            witness: TriggerEventWitness::Grouped { members, .. },
            ..
        } = &entry.kind
        else {
            panic!("The Thing's grouped trigger");
        };
        let [member] = members.as_slice() else {
            panic!("one hit to the player");
        };
        let TriggerEventWitness::DamageDealt {
            match_source: Some(appearance),
            ..
        } = &member.witness
        else {
            panic!("missing matched Hero appearance");
        };
        assert_eq!(appearance.object, hero);
        assert_eq!(appearance.zone, Zone::Battlefield);
        assert_eq!(appearance.controller, last_controller);
        if leave != Leave::Stays {
            assert_recoverable((&g).into());
            let snapshot = g.snapshot().unwrap();
            reject_forged_appearance(&g, &snapshot);
            g = restore_snapshot(&g, &snapshot);
        }
        resolve_top(&mut g);
        2
    };
    let hits: Vec<_> = turn_history(&g, usize::from(VICTIM.0))
        .filter_map(|fact| match fact {
            HistoryFact::Damaged {
                source,
                combat: false,
                amount,
            } => Some((source.object, source.controller, amount.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(hits, [(Some(hero), last_controller, 2.into())]);
    assert_turns_through_next_main(&mut g, thing, expected_counters.into());
}

#[test]
fn resolving_damage_from_a_departed_hero_triggers_the_thing() {
    play(Leave::Bounced, false);
}

#[test]
fn resolving_damage_reads_the_heros_last_controller() {
    play(Leave::Bounced, true);
}

#[test]
fn resolving_damage_from_a_present_hero_triggers_the_thing() {
    play(Leave::Stays, false);
}

#[test]
fn resolving_damage_from_a_phased_out_hero_triggers_the_thing() {
    play(Leave::PhasedOut, false);
}

#[test]
fn essence_sliver_uses_the_departed_dealers_last_controller() {
    let mut g = game("Essence Sliver", ESSENCE);
    let sliver = Driver::object(&g, 1);
    let activation = activate(&mut g, sliver);
    steal(&mut g, sliver);
    bounce(&mut g, sliver);
    assert_eq!(g.state.rules.stack.len(), 1);
    let entry = g.top().unwrap();
    assert_eq!(entry.id, activation);
    assert_eq!(entry.controller, YOU);
    assert_recoverable((&g).into());

    resolve_top(&mut g);
    let [trigger] = g.state.rules.stack.as_slice() else {
        panic!("expected a single Essence Sliver trigger");
    };
    assert_eq!(trigger.source, Some(Driver::object(&g, 0)));
    let StackKind::Triggered {
        witness: TriggerEventWitness::Grouped { members, .. },
        ..
    } = &trigger.kind
    else {
        panic!("expected a source-grouped trigger");
    };
    let [member] = members.as_slice() else {
        panic!("only the hit to the player can settle");
    };
    let TriggerEventWitness::DamageDealt {
        damage,
        match_source: Some(appearance),
        ..
    } = &member.witness
    else {
        panic!("expected the departed Sliver's damage");
    };
    assert_eq!(damage.recipient, DamageRecipient::Player { player: VICTIM });
    assert_eq!(damage.amount, 2.into());
    assert_eq!(appearance.object, sliver);
    assert_eq!(appearance.controller, THIEF);
    assert_eq!(g.state.rules.players[usize::from(VICTIM.0)].life, 38.into());
    assert_recoverable((&g).into());
    g = restore_snapshot(&g, &g.snapshot().unwrap());

    resolve_top(&mut g);
    assert!(g.state.rules.stack.is_empty());
    for (seat, life) in [40, 42, 38, 40].into_iter().enumerate() {
        assert_eq!(g.state.rules.players[seat].life, life.into(), "seat {seat}");
    }
}
