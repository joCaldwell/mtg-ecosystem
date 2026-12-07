//! CR 120.9, 400.7, 510.2, 603.2c, 608.2h: the dealer's incarnation
//! distinguishes its damage group and determines whose life total changes.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{EventGroupBy, EventObjectRole, PlayerExpr, Pred, Ref, Verb};
use mtg_core::{ActivatedAbilityIdentity, TriggerEventWitness};

const ESSENCE: &str = record!("1f35f5e3-ddd1-4293-96f8-1181bbda77eb");
const PSIONIC: &str = record!("ea79d4ee-c7b5-4687-9e33-22f98e46e8ec");
const AUTOMATON: &str = record!("d50b1d2e-1825-432a-ab73-068fdc356f50");
const FROG: &str = record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");
const VISIONS: &str = record!("66553485-4e9d-4049-9e80-3ac903f8127a");
const GUILTY: &str = record!("a1439ace-5880-4fb8-a321-ec8063e7ed0e");
const PHANTOM: &str = record!("af642b8d-a085-4a07-8a1d-ca385d4700f7");
const DEMON: &str = record!("2572add6-c0b1-44bd-8713-1e94e3fe69d6");
const ANGER: &str = record!("97913c3c-eec0-4510-921a-d70c022f7961");
const BLINK: &str = record!("a3ec6b5d-08ec-4ae0-b1db-c4b87a1849c7");
const BOMBARDMENT: &str = record!("edad60c6-80de-4033-af1b-a703ac332983");

fn check_life(g: &Game, expected: [i64; 4]) {
    for (seat, life) in expected.into_iter().enumerate() {
        assert_eq!(g.state.rules.players[seat].life, life.into(), "seat {seat}");
    }
}

fn group(entry: &StackInstance) -> Vec<(ObjectId, Quantity)> {
    let StackKind::Triggered {
        witness:
            TriggerEventWitness::Grouped {
                player: None,
                members,
            },
        ..
    } = &entry.kind
    else {
        panic!("expected a source-keyed group");
    };
    members
        .iter()
        .map(|member| {
            let TriggerEventWitness::DamageDealt { damage, .. } = &member.witness else {
                panic!("expected a damage member");
            };
            (damage.source.object, damage.amount.clone())
        })
        .collect()
}

fn cast_on(g: &mut Game, card: u32, object: ObjectId, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    Driver::pick_object(g, object);
    Driver::pay(g, lands);
    let spell = g.top().unwrap().id;
    drive(g, &[], |g| {
        g.state.rules.stack.iter().all(|entry| entry.id != spell)
    });
}

/// Change only the second hit's appearance while preserving its source ID
/// and the first member's binding. The invariant itself rejects the forgery.
fn reject_disagreeing_appearances(g: &Game) {
    let mut forged = g.fork();
    let mut state = serde_json::to_value(&g.state).unwrap();
    let member = &mut state["stack"][0]["kind"]["witness"]["members"][1]["witness"];
    let power = &mut member["match_source"]["characteristics"]["power"];
    assert_eq!(power.as_str(), Some("7"));
    *power = "9".into();
    forged.state = serde_json::from_value(state).unwrap();
    assert!(
        forged
            .validate_trigger_state()
            .unwrap_err()
            .contains("inconsistent grouped damage source facts")
    );
}

#[test]
fn visions_reads_the_current_or_last_controller_of_one_summed_damage_group() {
    for blink in [false, true] {
        let prepared = prepare(
            board_with(
                compiled(&[VISIONS, DEMON, ANGER, BLINK], false),
                TurnStep::PrecombatMain,
            )
            .permanent_or_hand("Pestilence Demon", 0, 0, false)
            .permanent_or_hand("Visions of Brutality", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Blind with Anger", 1, 1, true)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Momentary Blink", 1, 1, true)
            .permanent_or_hand("Plains", 1, 1, false)
            .permanent_or_hand("Plains", 1, 1, false),
        );
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let demon = Driver::object(&g, 0);
        cast_on(&mut g, 1, demon, &[2, 3]);
        let aura = Driver::object(&g, 1);
        assert_eq!(
            g.current(aura).unwrap().attached_to,
            Some(AttachmentHost::Object(demon))
        );
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: demon,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        Driver::pay(&mut g, &[4]);
        drive(&mut g, &[], triggered);
        let [entry] = g.state.rules.stack.as_slice() else {
            panic!("damage to the Demon and four seats is one group");
        };
        assert_eq!(entry.source, Some(aura));
        assert_eq!(group(entry), vec![(demon, 1.into()); 5]);
        check_life(&g, [39, 39, 39, 39]);
        reject_disagreeing_appearances(&g);
        assert_recoverable((&g).into());

        Driver::pass(&mut g);
        cast_on(&mut g, 5, demon, &[6, 7, 8, 9]);
        assert_eq!(g.current(demon).unwrap().controller, PlayerId(1));
        if blink {
            Driver::pass(&mut g);
            cast_on(&mut g, 10, demon, &[11, 12]);
            let returned = Driver::object(&g, 0);
            assert_ne!(returned, demon);
            let returned = g.current(returned).unwrap();
            assert_eq!(returned.zone, Zone::Battlefield);
            assert_eq!(returned.controller, PlayerId(0));
            assert!(g.current(aura).is_err());
        }
        assert_eq!(g.state.rules.stack.len(), 1);
        assert_recoverable((&g).into());
        g = restore_snapshot(&g, &g.snapshot().unwrap());
        settle(&mut g);
        check_life(&g, [39, 34, 39, 39]);
    }
}

#[test]
fn guilty_conscience_deals_the_summed_damage_to_its_groups_dealer() {
    let prepared = prepare(
        board_with(compiled(&[GUILTY, DEMON], false), TurnStep::PrecombatMain)
            .permanent_or_hand("Pestilence Demon", 0, 0, false)
            .permanent_or_hand("Guilty Conscience", 0, 0, true)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false),
    );
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let demon = Driver::object(&g, 0);
    cast_on(&mut g, 1, demon, &[2]);
    let aura = Driver::object(&g, 1);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: demon,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[3]);
    drive(&mut g, &[], triggered);
    let [entry] = g.state.rules.stack.as_slice() else {
        panic!("expected one Guilty Conscience trigger");
    };
    assert_eq!(entry.source, Some(aura));
    assert_eq!(group(entry), vec![(demon, 1.into()); 5]);
    assert_recoverable((&g).into());
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 0)),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    check_life(&g, [39, 39, 39, 39]);
}

#[test]
fn leyline_phantom_returns_the_combat_damage_dealer() {
    let mut g = Game::with_trace(
        prepare(
            board(&[PHANTOM], TurnStep::BeginningCombat).permanent_or_hand(
                "Leyline Phantom",
                0,
                0,
                false,
            ),
        ),
        TraceMode::Detailed,
    );
    let phantom = Driver::object(&g, 0);
    drive(&mut g, &[phantom], triggered);
    let [entry] = g.state.rules.stack.as_slice() else {
        panic!("expected one Leyline Phantom trigger");
    };
    assert_eq!(group(entry), [(phantom, 5.into())]);
    assert_recoverable((&g).into());
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 0)),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
    check_life(&g, [40, 35, 40, 40]);
}

#[test]
fn essence_sliver_keeps_each_combat_source_even_after_a_type_change() {
    let prepared = prepare(
        board_with(
            compiled(&[ESSENCE, PSIONIC, AUTOMATON, FROG], false),
            TurnStep::BeginningCombat,
        )
        .permanent_or_hand("Essence Sliver", 2, 2, false)
        .permanent_or_hand("Psionic Sliver", 0, 0, false)
        .permanent_or_hand("Universal Automaton", 0, 0, false)
        .permanent_or_hand("Turn to Frog", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false),
    );
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let [essence, psionic, automaton] = [0, 1, 2].map(|id| Driver::object(&g, id));
    drive(&mut g, &[psionic, automaton], triggered);
    let mut groups: Vec<_> = g
        .state
        .rules
        .stack
        .iter()
        .map(|entry| {
            assert_eq!(entry.source, Some(essence));
            group(entry)
        })
        .collect();
    groups.sort();
    assert_eq!(
        groups,
        [vec![(psionic, 2.into())], vec![(automaton, 1.into())]]
    );
    check_life(&g, [40, 37, 40, 40]);

    cast_on(&mut g, 3, psionic, &[4, 5]);
    assert_eq!(Driver::object(&g, 1), psionic);
    let changed = g.object_before(psionic).unwrap().characteristics;
    assert!(changed.has_subtype("Frog") && !changed.has_subtype("Sliver"));
    assert_eq!(g.state.rules.stack.len(), 2);
    assert_recoverable((&g).into());
    settle(&mut g);
    check_life(&g, [43, 37, 40, 40]);
}

#[test]
fn grouped_dealer_can_be_an_enchantment_or_a_spell() {
    let mut catalog = catalog_with(compiled(&[BOMBARDMENT], false));
    let observer = catalog
        .definitions
        .iter_mut()
        .find(|row| row.name == "Grizzly Bears")
        .unwrap();
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions = vec![Instruction::act(
        Verb::GainLife {
            player: PlayerExpr::ControllerOf {
                object: Ref::EventObject {
                    role: EventObjectRole::DealtDamage,
                },
            },
            amount: Amount::Var {
                of: Ref::EventAmount,
            },
        },
        0,
    )];
    observer.triggered.push(TriggeredAbility {
        chapter: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition: TriggerCondition::on(EventPattern::Grouped {
            by: EventGroupBy::Source,
            pattern: Box::new(EventPattern::DealsDamage {
                source: Pred::default(),
                combat: false,
                recipient: None,
                permanent_recipient: None,
            }),
        }),
        program,
        modal: None,
    });
    observer.source_labels = None;
    observer.capabilities = observer.requirements();
    let mut g = Game::with_trace(
        prepare(
            Board::new(catalog, "grouped-noncreature-dealer")
                .step(TurnStep::PrecombatMain)
                .permanent_or_hand("Goblin Bombardment", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let [bombardment, observer, sacrifice] = [0, 1, 2].map(|id| Driver::object(&g, id));
    let target = TargetEntity::Player {
        player: PlayerId(2),
    };
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: bombardment,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let d = Driver::request(&mut g, u64::MAX);
    Driver::answer(&mut g, u64::MAX, d.entity_targets(vec![target]));
    Driver::pick_object(&mut g, sacrifice);
    drive(&mut g, &[], triggered);
    let entry = g.top().unwrap();
    assert_eq!(entry.source, Some(observer));
    assert_eq!(group(entry), [(bombardment, 1.into())]);
    settle(&mut g);
    check_life(&g, [41, 40, 39, 40]);

    Driver::cast(&mut g, CardId(3));
    let d = Driver::request(&mut g, u64::MAX);
    Driver::answer(&mut g, u64::MAX, d.entity_targets(vec![target]));
    Driver::pay(&mut g, &[4]);
    let spell = Driver::object(&g, 3);
    drive(&mut g, &[], triggered);
    assert!(g.current(spell).is_err());
    let entry = g.top().unwrap();
    assert_eq!(entry.source, Some(observer));
    assert_eq!(group(entry), [(spell, 3.into())]);
    assert_recoverable((&g).into());
    settle(&mut g);
    check_life(&g, [44, 40, 36, 40]);
}
