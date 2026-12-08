//! Event participants are separate bindings, and resolution reads the
//! exact appearance named at the event (CR 400.7, 509.3b/d, 603.10, 608.2h).
use super::*;

const ASHMOUTH_HOUND: &str = record!("d40fd63b-f55d-49f6-b4e5-a8d00f22e8e1");
const SKEWER_SLINGER: &str = record!("2e8433a2-ad71-4d30-84fe-12b709197824");
const MEGLONOTH: &str = record!("92e287b1-7cb1-4536-8942-d1ad059bf9bc");
const MORTIS_DOGS: &str = record!("a89994d0-2110-4ca0-abfc-5dd232981acf");
const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");
const CITY_OF_BRASS: &str = record!("f25351e3-539b-4bbc-b92d-6480acf4d722");

fn with_records(records: &[&str], step: TurnStep) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for definition in compiled(records, false) {
        catalog
            .definitions
            .retain(|existing| existing.oracle_id != definition.oracle_id);
        catalog.definitions.push(definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "ordinary-event-objects").step(step)
}

fn block(g: &mut Game, attackers: &[ObjectId], blocks: &[(ObjectId, ObjectId)]) {
    for _ in 0..256 {
        let d = Driver::request(g, 1);
        let answer = match d.reason {
            Reason::Priority if g.state.rules.turn.step == TurnStep::DeclareBlockers => return,
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(attackers.iter().map(|a| (*a, PlayerId(1))).collect()),
            Reason::Blockers => d.block(
                blocks
                    .iter()
                    .copied()
                    .filter(|(b, _)| g.current(*b).unwrap().controller == d.player)
                    .collect(),
            ),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            _ => panic!("unexpected decision {d:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("expected declare blockers priority");
}

fn move_to(g: &mut Game, object: ObjectId, destination: Zone) -> ObjectId {
    g.commit_batch(
        BatchCause::Fixture,
        EventGroup::Occurrence {
            proposed: ProposedEvent::Move {
                object,
                destination,
            },
        },
    )
    .unwrap();
    let successor = Driver::object(g, object.card.0);
    assert_ne!(successor, object);
    successor
}

// A direct fixture move deliberately has no accepted player input. Check the
// state before and after resolving it; replay checkpoints precede the move.
fn settle_fixture(g: &mut Game) {
    drive(g, &[], |g| {
        g.state.rules.stack.is_empty()
            && g.state.rules.pending_triggers.is_empty()
            && matches!(g.state.rules.frame, Frame::Priority)
    });
    g.validate_state().unwrap();
}

#[test]
fn object_roles_blocking_pairs_keep_both_directions_and_each_member() {
    // Permit this one private fixture to block any number of attackers.
    let mut definitions = compiled(&[ASHMOUTH_HOUND, SKEWER_SLINGER], false);
    use mtg_contracts::StaticAbility;
    use mtg_contracts::kir::{CombatRequirement, Scope, StaticEffect, StaticRule};
    let hound = &mut definitions[0];
    hound.static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: StaticEffect::Rule {
            condition: None,
            rule: StaticRule::Combat {
                affects: Scope::Source,
                requirement: CombatRequirement::UnlimitedBlocks,
            },
        },
    });
    hound.source_labels = None;
    hound.capabilities = hound.requirements();
    let prepared = prepare(
        board_with(definitions, TurnStep::BeginningCombat)
            .permanent_or_hand("Skewer Slinger", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Ashmouth Hound", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false),
    );
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let [slinger, bear, hound, other] = [0, 1, 2, 3].map(|id| Driver::object(&g, id));
    block(
        &mut g,
        &[slinger, bear],
        &[(hound, slinger), (hound, bear), (other, slinger)],
    );
    assert_eq!(g.state.rules.stack.len(), 4);
    let mut actual: Vec<_> = g
        .state
        .rules
        .stack
        .iter()
        .map(|entry| {
            let StackKind::Triggered { ref witness, .. } = entry.kind else {
                panic!("{entry:?}")
            };
            (entry.source.unwrap(), witness.subject().unwrap())
        })
        .collect();
    actual.sort();
    let mut expected = vec![
        (slinger, hound),
        (slinger, other),
        (hound, slinger),
        (hound, bear),
    ];
    expected.sort();
    assert_eq!(actual, expected);
    assert_recoverable((&g).into());
    settle(&mut g);
    assert_eq!(g.current(bear).unwrap().marked_damage, 1.into());
    assert_eq!(g.current(other).unwrap().marked_damage, 1.into());
    assert_eq!(g.current(slinger).unwrap().marked_damage, 1.into());
    assert_eq!(
        g.zone(Driver::object(&g, hound.card.0)),
        Some(Zone::Graveyard { owner: PlayerId(1) })
    );
}

#[test]
fn object_roles_meglonoth_reads_counterpart_controller_now_or_on_departure() {
    use crate::token_controllers::{ACT_OF_AGGRESSION, aggression};
    for leaves in [false, true] {
        let mut b = with_records(&[MEGLONOTH, ACT_OF_AGGRESSION], TurnStep::BeginningCombat)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Meglonoth", 1, 1, false)
            .permanent_or_hand("Act of Aggression", 2, 2, true)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false);
        for _ in 0..5 {
            b = b.permanent_or_hand("Mountain", 2, 2, false);
        }
        let mut g = Game::with_trace(prepare(b), TraceMode::Detailed);
        let [attacker, blocker] = [0, 1].map(|id| Driver::object(&g, id));
        block(&mut g, &[attacker], &[(blocker, attacker)]);
        let original = g.top().unwrap().id;
        while Driver::request(&mut g, 1).player != PlayerId(2) {
            Driver::pass(&mut g);
        }
        aggression(&mut g, 2, attacker, &[5, 6, 7, 8, 9]);
        drive(&mut g, &[], |g| {
            g.top().is_ok_and(|entry| entry.id == original)
        });
        assert_eq!(g.current(attacker).unwrap().controller, PlayerId(2));
        if leaves {
            Driver::cast(&mut g, CardId(3));
            Driver::pick_object(&mut g, attacker);
            Driver::pay(&mut g, &[4]);
            drive(&mut g, &[], |g| {
                g.top().is_ok_and(|entry| entry.id == original)
            });
            assert!(g.current(attacker).is_err());
        }
        assert_recoverable((&g).into());
        settle(&mut g);
        assert_eq!(life(&g, 0), 40.into());
        assert_eq!(life(&g, 1), 40.into());
        assert_eq!(life(&g, 2), 34.into());
    }
}

#[test]
fn object_roles_mortis_dogs_measures_dead_incarnation_not_the_target_or_returned_card() {
    let mut g = Game::with_trace(
        prepare(
            with_records(&[MORTIS_DOGS, MURDER], TurnStep::BeginningCombat)
                .permanent_or_hand("Mortis Dogs", 0, 0, false)
                .permanent_or_hand("Murder", 0, 0, true)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let dogs = Driver::object(&g, 0);
    block(&mut g, &[dogs], &[]);
    assert_eq!(g.characteristics(dogs).unwrap().power, Some(4.into()));
    Driver::cast(&mut g, CardId(1));
    Driver::pick_object(&mut g, dogs);
    Driver::pay(&mut g, &[2, 3, 4]);
    drive(&mut g, &[], |g| g.current(dogs).is_err());
    let dead = Driver::object(&g, 0);
    let d = Driver::request(&mut g, 1);
    assert!(matches!(d.reason, Reason::Targets { .. }));
    g.respond(d.player, d.id, d.player_targets(vec![PlayerId(1)]))
        .unwrap();
    assert_recoverable((&g).into());
    let returned = move_to(&mut g, dead, Zone::Battlefield);
    assert_eq!(g.characteristics(returned).unwrap().power, Some(2.into()));
    g.validate_state().unwrap();
    settle_fixture(&mut g);
    assert_eq!(life(&g, 1), 36.into());
}

#[test]
fn object_roles_a_source_pronoun_can_deal_damage_using_departure_facts() {
    let mut g = Game::with_trace(
        prepare(
            with_records(&[CITY_OF_BRASS], TurnStep::PrecombatMain).permanent_or_hand(
                "City of Brass",
                0,
                0,
                false,
            ),
        ),
        TraceMode::Detailed,
    );
    let city = Driver::object(&g, 0);
    Driver::action(&mut g, Action::ActivateMana { object: city });
    let d = Driver::request(&mut g, 1);
    let pick = d.pick_one(&Candidate::Color { color: Color::U }).unwrap();
    g.respond(d.player, d.id, pick).unwrap();
    drive(&mut g, &[], triggered);
    assert_eq!(g.top().unwrap().source, Some(city));
    assert_recoverable((&g).into());
    move_to(&mut g, city, Zone::Hand { owner: PlayerId(0) });
    g.validate_state().unwrap();
    settle_fixture(&mut g);
    assert_eq!(life(&g, 0), 39.into());
    let damage = g
        .trace()
        .occurrences()
        .find_map(|row| row.actual.damage.as_ref())
        .unwrap();
    assert_eq!(damage.hits[0].source.object, city);
    assert_eq!(damage.hits[0].source.zone, Zone::Battlefield);
}
