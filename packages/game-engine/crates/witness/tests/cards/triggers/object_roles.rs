//! Event participants are separate bindings, and resolution reads the
//! exact appearance named at the event (CR 400.7, 509.3b/d, 603.10, 608.2h).
use super::*;
use mtg_contracts::kir::{EventObjectRole, PlayerExpr, Pred, Ref, Verb};

const ASHMOUTH_HOUND: &str = record!("d40fd63b-f55d-49f6-b4e5-a8d00f22e8e1");
const SKEWER_SLINGER: &str = record!("2e8433a2-ad71-4d30-84fe-12b709197824");
const MEGLONOTH: &str = record!("92e287b1-7cb1-4536-8942-d1ad059bf9bc");
const MORTIS_DOGS: &str = record!("a89994d0-2110-4ca0-abfc-5dd232981acf");
const VAMPIRE_SLAYER: &str = record!("bae41d41-9dbe-4d6b-bf5d-8a7d7041462c");
const PIT_SPAWN: &str = record!("f536acf3-ff8e-48da-8509-00e7ce4a1678");
const MARCH: &str = record!("51092634-308e-4779-aa51-182715dbc734");
const FOG: &str = record!("27e9db49-7af7-4bef-ad4c-bf5dfb92030d");
const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");
const TAR_PIT_WARRIOR: &str = record!("05a7ca83-e820-433f-b9e9-151e817d3708");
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
            .seats(3)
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
fn object_roles_an_attacking_artifact_keeps_its_relation_after_animation_ends() {
    let mut g = Game::with_trace(
        prepare(
            with_records(&[MEGLONOTH, MARCH], TurnStep::BeginningCombat)
                .permanent_or_hand("Sol Ring", 0, 0, false)
                .permanent_or_hand("Meglonoth", 1, 1, false)
                .permanent_or_hand("March of the Machines", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    let [artifact, blocker, animation] = [0, 1, 2].map(|id| Driver::object(&g, id));
    block(&mut g, &[artifact], &[(blocker, artifact)]);
    assert_recoverable((&g).into());
    move_to(&mut g, animation, Zone::Graveyard { owner: PlayerId(1) });
    assert!(
        !g.characteristics(artifact)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    g.validate_state().unwrap();
    settle_fixture(&mut g);
    assert_eq!(life(&g, 0), 34.into());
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
fn object_roles_vampire_slayer_requires_a_positive_hit_on_a_vampire() {
    for (blocker, fog, destroys) in [
        ("Vampire Nighthawk", false, true),
        ("Grizzly Bears", false, false),
        ("Vampire Nighthawk", true, false),
    ] {
        let mut g = Game::with_trace(
            prepare(
                with_records(&[VAMPIRE_SLAYER, FOG], TurnStep::BeginningCombat)
                    .permanent_or_hand("Vampire Slayer", 0, 0, false)
                    .permanent_or_hand(blocker, 1, 1, false)
                    .permanent_or_hand("Fog", 0, 0, true)
                    .permanent_or_hand("Forest", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        if fog {
            Driver::cast(&mut g, CardId(2));
            Driver::pay(&mut g, &[3]);
            settle(&mut g);
        }
        let [source, target] = [0, 1].map(|id| Driver::object(&g, id));
        block(&mut g, &[source], &[(target, source)]);
        drive(&mut g, &[], |g| {
            g.current(source).is_err() || g.state.rules.turn.step == TurnStep::PostcombatMain
        });
        let triggered = g
            .state
            .rules
            .stack
            .iter()
            .any(|entry| entry.source == Some(source));
        assert_eq!(triggered, destroys);
        assert_recoverable((&g).into());
        settle(&mut g);
        if destroys {
            assert_eq!(
                g.zone(Driver::object(&g, 1)),
                Some(Zone::Graveyard { owner: PlayerId(1) })
            );
        }
    }
}

fn activate_one_damage(g: &mut Game, source: ObjectId, target: ObjectId) {
    Driver::prepare_damage_activation(
        g,
        source,
        ActivatedAbilityIdentity::Printed { index: 0 },
        DamageRecipient::Permanent { object: target },
    );
}

fn wait_for_damage_trigger(g: &mut Game) {
    for _ in 0..128 {
        if !g.state.rules.pending_triggers.is_empty() {
            return;
        }
        assert!(matches!(
            g.advance(Budget::new(1)),
            Advance::Suspended { .. }
        ));
    }
    panic!("damage trigger was not collected");
}

#[test]
fn object_roles_pit_spawn_exiles_the_old_appearance_even_if_it_stops_being_a_creature() {
    for blink in [false, true] {
        let mut defs = compiled(&[PIT_SPAWN, MARCH], false);
        Driver::add_damage_activation(&mut defs[0], 1.into());
        let mut g = Game::with_trace(
            prepare(
                board_with(defs, TurnStep::PrecombatMain)
                    .permanent_or_hand("Pit Spawn", 0, 0, false)
                    .permanent_or_hand("Izzet Signet", 1, 1, false)
                    .permanent_or_hand("March of the Machines", 1, 1, false),
            ),
            TraceMode::Detailed,
        );
        let [source, damaged, animation] = [0, 1, 2].map(|id| Driver::object(&g, id));
        assert!(
            g.current_keywords(source)
                .contains(&KeywordAbility::FirstStrike)
        );
        activate_one_damage(&mut g, source, damaged);
        wait_for_damage_trigger(&mut g);
        assert_recoverable((&g).into());
        move_to(&mut g, animation, Zone::Graveyard { owner: PlayerId(1) });
        let live = if blink {
            let exiled = move_to(&mut g, damaged, Zone::Exile);
            move_to(&mut g, exiled, Zone::Battlefield)
        } else {
            damaged
        };
        assert!(
            !g.characteristics(live)
                .unwrap()
                .has_type(CardKind::Creature)
        );
        g.validate_state().unwrap();
        settle_fixture(&mut g);
        assert_eq!(
            g.zone(Driver::object(&g, 1)),
            Some(if blink {
                Zone::Battlefield
            } else {
                Zone::Exile
            })
        );
    }
}

#[test]
fn object_roles_pit_spawn_keeps_its_upkeep_payment() {
    for pays in [false, true] {
        let mut g = Game::with_trace(
            prepare(
                with_records(&[PIT_SPAWN], TurnStep::Untap)
                    .permanent_or_hand("Pit Spawn", 0, 0, false)
                    .permanent_or_hand("Swamp", 0, 0, false)
                    .permanent_or_hand("Swamp", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        let source = Driver::object(&g, 0);
        let d = (0..32)
            .find_map(|_| {
                let d = Driver::request(&mut g, 1);
                if d.reason == Reason::OptionalEffect {
                    return Some(d);
                }
                assert_eq!(d.reason, Reason::Priority);
                Driver::pass(&mut g);
                None
            })
            .expect("Pit Spawn offers its upkeep payment");
        assert_eq!(d.player, PlayerId(0));
        assert_recoverable((&g).into());
        let flag = if pays { Flag::Accept } else { Flag::Decline };
        g.respond(
            d.player,
            d.id,
            d.pick_one(&Candidate::Flag { flag }).unwrap(),
        )
        .unwrap();
        if pays {
            Driver::pay(&mut g, &[1, 2]);
        }
        settle(&mut g);
        assert_eq!(
            g.zone(Driver::object(&g, 0)),
            Some(if pays {
                Zone::Battlefield
            } else {
                Zone::Graveyard { owner: PlayerId(0) }
            }),
        );
        assert_eq!(g.current(source).is_ok(), pays);
        assert_recoverable((&g).into());
    }
}

#[test]
fn object_roles_permanent_hit_binds_both_objects_and_checks_each_row_on_restore() {
    let mut defs = compiled(&[VAMPIRE_SLAYER, crate::planeswalker::JACE], false);
    let source_def = &mut defs[0];
    Driver::add_damage_activation(source_def, 1.into());
    let trigger = &mut source_def.triggered[0];
    trigger.condition = TriggerCondition::on(EventPattern::DealsDamage {
        source: Pred::source(),
        combat: false,
        recipient: None,
        permanent_recipient: Some(Pred::default()),
    });
    let controller = |role| PlayerExpr::ControllerOf {
        object: Ref::EventObject { role },
    };
    let one = Amount::Fixed { value: 1.into() };
    trigger.program.instructions = vec![
        Instruction::act(
            Verb::GainLife {
                player: controller(EventObjectRole::DealtDamage),
                amount: one.clone(),
            },
            0,
        ),
        Instruction::act(
            Verb::LoseLife {
                player: controller(EventObjectRole::Damaged),
                amount: one,
            },
            0,
        ),
    ];
    source_def.capabilities = source_def.requirements();
    let mut g = Game::with_trace(
        prepare(
            board_with(defs, TurnStep::PrecombatMain)
                .permanent_or_hand("Vampire Slayer", 0, 0, false)
                .permanent_or_hand("Jace Beleren", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    let [source, damaged] = [0, 1].map(|id| Driver::object(&g, id));
    activate_one_damage(&mut g, source, damaged);
    wait_for_damage_trigger(&mut g);
    assert_recoverable((&g).into());
    for lie in ["swap", "omit", "last_known", "handles"] {
        let mut snapshot: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
        let rows = &mut snapshot["state"]["pending_triggers"][0]["binding"]["objects"];
        assert_eq!(
            rows["dealt_damage"]["facts"]["object"],
            serde_json::to_value(source).unwrap()
        );
        assert_eq!(
            rows["damaged"]["facts"]["object"],
            serde_json::to_value(damaged).unwrap()
        );
        match lie {
            "swap" => {
                let damaged = rows["damaged"].clone();
                rows["damaged"] = rows["dealt_damage"].clone();
                rows["dealt_damage"] = damaged;
            }
            "omit" => {
                rows.as_object_mut().unwrap().remove("damaged");
            }
            "last_known" => {
                rows["damaged"]["last_known"] = rows["dealt_damage"]["facts"].clone();
            }
            "handles" => {
                let row = &mut snapshot["state"]["pending_triggers"][0];
                row["binding"]["objects"]["damaged"]["handles"] = row["source_handles"].clone();
            }
            _ => unreachable!(),
        }
        let forged: Snapshot = serde_json::from_value(snapshot).unwrap();
        let mut branch = g.fork();
        branch.state = forged.state;
        let error = branch.validate_state().unwrap_err();
        assert!(error.contains("event object"), "{lie}: {error}");
    }
    settle(&mut g);
    assert_eq!(life(&g, 0), 41.into());
    assert_eq!(life(&g, 1), 39.into());
    assert_eq!(g.zone(damaged), Some(Zone::Battlefield));
}

#[test]
fn object_roles_a_source_pronoun_cannot_sacrifice_the_returned_incarnation() {
    let mut g = Game::with_trace(
        prepare(
            with_records(&[TAR_PIT_WARRIOR], TurnStep::PrecombatMain)
                .permanent_or_hand("Tar Pit Warrior", 1, 1, false)
                .permanent_or_hand("Unsummon", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let warrior = Driver::object(&g, 0);
    Driver::cast(&mut g, CardId(1));
    Driver::pick_object(&mut g, warrior);
    Driver::pay(&mut g, &[2]);
    drive(&mut g, &[], triggered);
    assert_eq!(g.top().unwrap().source, Some(warrior));
    assert_recoverable((&g).into());
    let exiled = move_to(&mut g, warrior, Zone::Exile);
    let returned = move_to(&mut g, exiled, Zone::Battlefield);
    g.validate_state().unwrap();
    settle_fixture(&mut g);
    assert_eq!(g.zone(returned), Some(Zone::Battlefield));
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
