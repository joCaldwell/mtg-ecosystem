//! CR 118.11, 122.6, 601.2b/h, 602.2b, 614.16, 616.1, 701.68.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{CounterKind, QuantityEvent, StaticRule};
use mtg_contracts::{QuantityModification, StaticEffect};
use mtg_core::HistoryFact;

const DRUID: &str =
    include_str!("../../../../../tests/fixtures/cards/cb814e16-acf7-41d5-a357-1323dcc369f3.json");
const MEDIC: &str =
    include_str!("../../../../../tests/fixtures/cards/17661062-928c-4e33-a4f3-92ddc9d8c817.json");
const QUILL: &str =
    include_str!("../../../../../tests/fixtures/cards/79cf9c52-56e0-4237-a595-ec07824e5eed.json");
const BULLY: &str =
    include_str!("../../../../../tests/fixtures/cards/860affd6-8f48-4630-b613-d147299b0355.json");
const MAGE: &str =
    include_str!("../../../../../tests/fixtures/cards/ac9c81a1-f444-4051-b309-f1af1b5df12a.json");
const STRIKE: &str =
    include_str!("../../../../../tests/fixtures/cards/5ea1d89c-8650-4373-9835-e369587020ef.json");
const HEX: &str =
    include_str!("../../../../../tests/fixtures/cards/eda16b31-33db-4ad2-901a-80fbe6273733.json");
const VIZIER: &str =
    include_str!("../../../../../tests/fixtures/cards/79770e65-740a-44c7-bea2-a24e6a722c22.json");
const BOLT: &str =
    include_str!("../../../../../tests/fixtures/cards/c8e53740-c633-42f8-9e02-3434d6dc0b30.json");
const SEASON: &str =
    include_str!("../../../../../tests/fixtures/cards/01546b7d-a233-4176-8843-d732074dc5b6.json");
const SNUFFERS: &str =
    include_str!("../../../../../tests/fixtures/cards/cdd227fc-0809-45d6-bed0-e85c0c0b6c94.json");

fn activate(g: &mut Game, source: ObjectId, index: u32) {
    Driver::action(
        g,
        Action::ActivateAbility {
            object: source,
            ability: ActivatedAbilityIdentity::Printed { index },
        },
    );
}

fn placements(
    g: &Game,
    object: ObjectId,
    kind: &CounterKind,
) -> Vec<(Quantity, Option<PlayerId>, String)> {
    g.state
        .rules
        .history
        .records
        .iter()
        .filter_map(|row| {
            let HistoryFact::CountersPlaced { change, route, .. } = &row.fact else {
                return None;
            };
            (&change.counter == kind
                && matches!(change.holder, CounterHolder::Permanent { object: holder, .. }
            if object == holder))
            .then(|| {
                (
                    change.delta(),
                    change.placed_by,
                    serde_json::to_value(route)
                        .unwrap()
                        .as_str()
                        .unwrap()
                        .to_owned(),
                )
            })
        })
        .collect()
}

fn chosen(g: &mut Game, card: u32, amount: i64) {
    let recipient = Driver::object(g, card);
    let d = expect(
        g,
        0,
        Reason::ChosenObjectCost {
            action: CostChoiceAction::PlaceCounters {
                counter: CounterKind::MinusOneMinusOne,
                amount: amount.into(),
            },
        },
    );
    assert_recoverable((&*g).into());
    answer_candidate(g, &d, Candidate::Object { object: recipient });
}

fn order(g: &mut Game) {
    let d = expect(g, 0, Reason::OrderCosts);
    answer_candidate(g, &d, d.candidates[0].clone());
}

#[test]
fn druid_pays_at_zero_and_untaps_with_vizier() {
    let mut g = Game::with_trace(
        board(&[(DRUID, None), (VIZIER, None)])
            .permanent_or_hand("Devoted Druid", 0, 0, false)
            .permanent_or_hand("Vizier of Remedies", 0, 0, false)
            .libraries("Forest", 2)
            .prepare(),
        TraceMode::Detailed,
    );
    let druid = Driver::object(&g, 0);
    Driver::action(&mut g, Action::ActivateMana { object: druid });
    expect(&mut g, 0, Reason::Priority);
    assert!(g.current(druid).unwrap().tapped);
    activate(&mut g, druid, 0);
    expect(&mut g, 0, Reason::Priority);
    assert!(g.state.rules.stack.last().unwrap().paid.is_some());
    assert!(g.current(druid).unwrap().tapped);
    assert!(placements(&g, druid, &CounterKind::MinusOneMinusOne).is_empty());
    let cost = g
        .trace()
        .occurrences()
        .find(|row| matches!(row.proposed, ProposedEvent::PayCounterCost { object, .. } if object == druid))
        .unwrap();
    assert!(cost.counter_changes.is_empty());
    assert_eq!(cost.quantities[0].original, 1.into());
    assert_eq!(cost.quantities[0].amount, 0.into());
    settle(&mut g);
    let druid = g.current(druid).unwrap();
    assert_eq!(druid.zone, Zone::Battlefield);
    assert!(!druid.tapped);
    assert_eq!(
        druid.counter_count(&CounterKind::MinusOneMinusOne),
        0.into()
    );
}

#[test]
fn unreplaced_source_placements_pay_before_resolution() {
    for (name, raw, untap_index, payments) in [
        ("Devoted Druid", DRUID, 0, 2),
        ("Barrenton Medic", MEDIC, 1, 1),
    ] {
        let mut g = Game::new(
            board(&[(raw, None)])
                .permanent_or_hand(name, 0, 0, false)
                .libraries("Forest", 2)
                .prepare(),
        );
        let source = Driver::object(&g, 0);
        for n in 1..=payments {
            activate(&mut g, source, untap_index);
            settle(&mut g);
            assert_eq!(
                placements(&g, source, &CounterKind::MinusOneMinusOne).len(),
                n
            );
        }
        assert_eq!(
            zone(&g, 0),
            Some(if payments == 2 {
                Zone::Graveyard { owner: PlayerId(0) }
            } else {
                Zone::Battlefield
            })
        );
    }
}

#[test]
fn quill_pays_blood_counts_blood_and_removes_blood_from_the_source() {
    let mut g = Game::new(
        board(&[(QUILL, None)])
            .permanent_or_hand("Bloodletter Quill", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .libraries("Forest", 2)
            .prepare(),
    );
    let quill = Driver::object(&g, 0);
    let blood = CounterKind::Named {
        name: "blood".into(),
    };
    let before = life(&g, 0);
    activate(&mut g, quill, 0);
    Driver::pay(&mut g, &[1, 2]);
    order(&mut g);
    settle(&mut g);
    assert_eq!(
        placements(&g, quill, &blood),
        [(1.into(), Some(PlayerId(0)), "cost".into())]
    );
    assert_eq!(life(&g, 0), plus(&before, -1));
    assert_eq!(hand_size(&g, 0), 1);
    activate(&mut g, quill, 1);
    Driver::pay(&mut g, &[3, 4]);
    settle(&mut g);
    assert_eq!(g.current(quill).unwrap().counter_count(&blood), 0.into());
}

#[test]
fn activated_cost_binds_a_controlled_creature_after_targets_and_mana() {
    for (name, raw, ability, land, mana) in [
        ("Hatchet Bully", BULLY, 0, "Mountain", &[4, 5, 6][..]),
        ("Wandering Mage", MAGE, 2, "Swamp", &[4][..]),
    ] {
        let b = board(&[(raw, None)])
            .permanent_or_hand(name, 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Forest", 0, 0, false);
        let b = (0..mana.len()).fold(b, |b, _| b.permanent_or_hand(land, 0, 0, false));
        let mut g = Game::new(b.libraries("Forest", 2).prepare());
        let source = Driver::object(&g, 0);
        let elves = Driver::object(&g, 1);
        let other = Driver::object(&g, 2);
        activate(&mut g, source, ability);
        let d = Driver::request(&mut g, u64::MAX);
        let target = TargetEntity::Player {
            player: PlayerId(1),
        };
        g.respond(d.player, d.id, d.entity_targets(vec![target]))
            .unwrap();
        Driver::pay(&mut g, mana);
        let d = Driver::request(&mut g, u64::MAX);
        assert!(d.index(&Candidate::Object { object: other }).is_none());
        chosen(&mut g, 1, 1);
        settle(&mut g);
        assert_eq!(zone(&g, 1), Some(Zone::Graveyard { owner: PlayerId(0) }));
        assert_eq!(
            placements(&g, elves, &CounterKind::MinusOneMinusOne),
            [(1.into(), Some(PlayerId(0)), "cost".into())]
        );
    }
}

fn announce(g: &mut Game, paid: bool) {
    let d = expect(g, 0, Reason::AdditionalCosts);
    assert!(matches!(
        d.candidates.as_slice(),
        [Candidate::AdditionalCost { .. }]
    ));
    let seen = crate::checked_decision_labels(g, &d);
    assert!(
        seen.decision_context.unwrap().candidates[0]
            .text
            .contains("you may blight")
    );
    g.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: vec![if paid { vec![0] } else { vec![] }],
        },
    )
    .unwrap();
}

fn strike_board(records: &[(&str, Option<Tiers>)]) -> Board {
    board(records)
        .permanent_or_hand("Pyrrhic Strike", 0, 0, true)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Colossal Dreadmaw", 0, 0, false)
        .permanent_or_hand("Sol Ring", 1, 1, false)
}

fn strike_announce(g: &mut Game, mask: u8, expected: &[u8]) {
    let d = expect(g, 0, Reason::ChooseModes);
    assert!(
        d.candidates
            .iter()
            .map(|c| match c {
                Candidate::Modes { mask, .. } => *mask,
                _ => panic!("{c:?}"),
            })
            .eq(expected.iter().copied())
    );
    let candidate = d
        .candidates
        .iter()
        .find(|c| matches!(c, Candidate::Modes { mask: m, .. } if *m == mask))
        .unwrap();
    answer_candidate(g, &d, candidate.clone());
    let d = Driver::request(g, u64::MAX);
    let targets = [5, 4]
        .into_iter()
        .enumerate()
        .filter(|(index, _)| mask & (1 << index) != 0)
        .map(|(_, card)| Driver::object(g, card))
        .collect();
    g.respond(d.player, d.id, d.targets(targets)).unwrap();
    if mask == 3 {
        expect(g, 0, Reason::Mana { source: None });
        assert!(
            mtg_core::mana_advice::payment_advice(&g.prepared.catalog, &observation(g, 0))
                .is_none()
        );
    }
    Driver::pay(g, &[1, 2, 3]);
}

#[test]
fn pyrrhic_strike_declines_or_pays_and_season_sees_the_modified_cost() {
    for (mask, vizier, expected) in [(1, false, 0), (2, false, 0), (3, false, 2), (3, true, 2)] {
        let mut b = strike_board(&[(STRIKE, None), (VIZIER, None), (SEASON, None)])
            .permanent_or_hand("Doubling Season", 0, 0, false);
        if vizier {
            b = b.permanent_or_hand("Vizier of Remedies", 0, 0, false);
        }
        let mut g = Game::with_trace(b.libraries("Forest", 2).prepare(), TraceMode::Detailed);
        let dreadmaw = Driver::object(&g, 4);
        Driver::cast(&mut g, CardId(0));
        announce(&mut g, mask == 3);
        strike_announce(&mut g, mask, if mask == 3 { &[3] } else { &[1, 2] });
        if mask == 3 {
            chosen(&mut g, 4, 2);
        }
        expect(&mut g, 0, Reason::Priority);
        assert_eq!(
            g.current(dreadmaw)
                .unwrap()
                .counter_count(&CounterKind::MinusOneMinusOne),
            expected.into()
        );
        if mask == 3 {
            let applications = &g.trace().occurrences().find(|row| {
                matches!(row.proposed, ProposedEvent::PayCounterCost { object, .. } if object == dreadmaw)
            }).unwrap().quantities;
            if vizier {
                assert_eq!(applications[0].original, 2.into());
                assert_eq!(applications[0].amount, 2.into());
                assert_eq!(applications[0].applied.len(), 2);
            } else {
                assert!(applications.is_empty());
            }
        }
        settle(&mut g);
        let result = placements(&g, dreadmaw, &CounterKind::MinusOneMinusOne);
        if mask == 3 {
            assert_eq!(result, [(2.into(), Some(PlayerId(0)), "cost".into())]);
        } else {
            assert!(result.is_empty());
        }
        for (bit, object, owner) in [(1, 5, 1), (2, 4, 0)] {
            assert_eq!(
                zone(&g, object),
                Some(if mask & bit != 0 {
                    Zone::Graveyard {
                        owner: PlayerId(owner),
                    }
                } else {
                    Zone::Battlefield
                })
            );
        }
    }
}

#[test]
fn if_the_cost_was_paid_reads_the_committed_cast_when_placement_is_zero() {
    for paid in [false, true] {
        let mut g = Game::new(
            board(&[(HEX, None), (VIZIER, None)])
                .permanent_or_hand("Requiting Hex", 0, 0, true)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Vizier of Remedies", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .libraries("Forest", 2)
                .prepare(),
        );
        let vizier = Driver::object(&g, 2);
        let bears = Driver::object(&g, 3);
        let before = life(&g, 0);
        Driver::cast(&mut g, CardId(0));
        announce(&mut g, paid);
        Driver::pick_object(&mut g, bears);
        Driver::pay(&mut g, &[1]);
        if paid {
            chosen(&mut g, 2, 1);
        }
        settle(&mut g);
        assert_eq!(life(&g, 0), plus(&before, if paid { 2 } else { 0 }));
        assert_eq!(zone(&g, 3), Some(Zone::Graveyard { owner: PlayerId(1) }));
        assert!(placements(&g, vizier, &CounterKind::MinusOneMinusOne).is_empty());
    }
}

#[test]
fn strike_offers_the_legal_unpaid_mode_when_no_creature_can_pay() {
    let mut g = Game::new(
        board(&[(STRIKE, None)])
            .permanent_or_hand("Pyrrhic Strike", 0, 0, true)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
            .permanent_or_hand("Sol Ring", 1, 1, false)
            .libraries("Forest", 2)
            .prepare(),
    );
    Driver::cast(&mut g, CardId(0));
    strike_announce(&mut g, 1, &[1, 2]);
    settle(&mut g);
    assert_eq!(zone(&g, 5), Some(Zone::Graveyard { owner: PlayerId(1) }));
    assert_eq!(zone(&g, 4), Some(Zone::Battlefield));
}

#[test]
fn restore_rejects_the_paid_mode_with_a_forged_optional_intent() {
    let mut g = Game::new(
        strike_board(&[(STRIKE, None)])
            .libraries("Forest", 2)
            .prepare(),
    );
    Driver::cast(&mut g, CardId(0));
    announce(&mut g, true);
    strike_announce(&mut g, 3, &[3]);
    let d = Driver::request(&mut g, u64::MAX);
    assert!(matches!(d.reason, Reason::ChosenObjectCost { .. }));
    for forged in [serde_json::json!([]), serde_json::json!(["foreign-cost"])] {
        let mut snapshot: Snapshot = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
        let stack = snapshot.state.rules.stack.last_mut().unwrap();
        let mut entry = serde_json::to_value(&*stack).unwrap();
        entry["selected_additional_costs"] = forged;
        *stack = serde_json::from_value(entry).unwrap();
        snapshot.state_sha256 = mtg_contracts::digest(&snapshot.state).unwrap();
        assert!(
            Game::restore(
                g.prepared.as_ref().clone(),
                &mtg_contracts::canonical(&snapshot).unwrap()
            )
            .is_err()
        );
    }
    chosen(&mut g, 4, 2);
    settle(&mut g);
}

#[test]
fn puncture_bolt_stops_at_zero_or_applies_in_the_affected_controllers_order() {
    for add_first in [None, Some(false), Some(true)] {
        let mut catalog = FixtureCatalog::Witness.get().clone();
        if add_first.is_some() {
            // Winding Constrictor's creature placement rule expressed in
            // the checked subset. Its printed player-counter rule remains fenced.
            let mtg_compiler::CompileResult::Lowered { definition } =
                mtg_witness::compile_pinned(VIZIER)
            else {
                panic!("Vizier failed to lower")
            };
            let mut replacement = definition.static_abilities[0].clone();
            let StaticEffect::Rule {
                rule: StaticRule::ModifyQuantity { change, .. },
                ..
            } = &mut replacement.effect
            else {
                panic!("missing quantity rule")
            };
            *change = QuantityModification::Add { amount: 1.into() };
            let ring = catalog
                .definitions
                .iter_mut()
                .find(|d| d.name == "Sol Ring")
                .unwrap();
            ring.static_abilities.push(replacement);
            ring.source_labels = None;
            ring.capabilities = ring.requirements();
        }
        let mut g = Game::new(
            board_with_catalog(&[(BOLT, None), (VIZIER, None)], catalog)
                .permanent_or_hand("Puncture Bolt", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
                .permanent_or_hand("Vizier of Remedies", 1, 1, false)
                .permanent_or_hand("Sol Ring", 1, 1, false)
                .libraries("Forest", 2)
                .prepare(),
        );
        let creature = Driver::object(&g, 3);
        Driver::cast(&mut g, CardId(0));
        Driver::pick_object(&mut g, creature);
        Driver::pay(&mut g, &[1, 2]);
        if let Some(add_first) = add_first {
            let d = loop {
                let d = Driver::request(&mut g, 1);
                if d.reason != Reason::Priority {
                    break d;
                }
                Driver::pass(&mut g);
            };
            assert_eq!(d.player, PlayerId(1));
            assert_eq!(
                d.reason,
                Reason::Replacement {
                    affected: Some(TargetEntity::Object { object: creature })
                }
            );
            assert_recoverable((&g).into());
            let object = Driver::object(&g, if add_first { 5 } else { 4 });
            answer_candidate(
                &mut g,
                &d,
                Candidate::Replacement {
                    choice: ReplacementOption::Source { object },
                },
            );
        }
        settle(&mut g);
        let change = placements(&g, creature, &CounterKind::MinusOneMinusOne);
        if add_first == Some(true) {
            assert_eq!(
                change,
                [(1.into(), Some(PlayerId(0)), "instruction".into())]
            );
        } else {
            assert!(change.is_empty());
        }
    }
}

#[test]
fn a_resolving_multi_recipient_placement_can_end_at_zero_for_some_creatures() {
    let mut g = Game::new(
        board(&[(SNUFFERS, None), (VIZIER, None)])
            .permanent_or_hand("Soul Snuffers", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Vizier of Remedies", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Colossal Dreadmaw", 0, 0, false)
            .libraries("Forest", 2)
            .prepare(),
    );
    let bears = Driver::object(&g, 6);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    settle(&mut g);
    let snuffers = Driver::object(&g, 0);
    assert_eq!(
        placements(&g, snuffers, &CounterKind::MinusOneMinusOne).len(),
        1
    );
    assert!(placements(&g, bears, &CounterKind::MinusOneMinusOne).is_empty());
    assert_eq!(
        placements(&g, Driver::object(&g, 7), &CounterKind::MinusOneMinusOne).len(),
        1
    );
}

#[test]
fn subtraction_checks_the_event_and_fixed_positive_operand() {
    let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile_pinned(VIZIER)
    else {
        panic!("Vizier failed to lower")
    };
    let mut invalid = definition.clone();
    let StaticEffect::Rule {
        rule: StaticRule::ModifyQuantity { event, .. },
        ..
    } = &mut invalid.static_abilities[0].effect
    else {
        panic!("missing quantity rule")
    };
    *event = QuantityEvent::GainLife;
    invalid.capabilities = invalid.requirements();
    assert!(definition_tiers(&invalid).is_err());

    let mut invalid = definition.clone();
    let StaticEffect::Rule {
        rule: StaticRule::ModifyQuantity { change, .. },
        ..
    } = &mut invalid.static_abilities[0].effect
    else {
        panic!("missing quantity rule")
    };
    *change = QuantityModification::Subtract { amount: 0.into() };
    assert!(definition_tiers(&invalid).is_err());
    assert!(
        serde_json::from_value::<QuantityModification>(serde_json::json!({
            "operation": "subtract",
            "amount": {"kind": "announced_x"}
        }))
        .is_err()
    );

    let subtract = QuantityModification::Subtract { amount: 1.into() };
    let add = QuantityModification::Add { amount: 1.into() };
    let multiply = QuantityModification::Multiply { factor: 2.into() };
    assert!(subtract.commutes_with(&subtract));
    assert!(!subtract.commutes_with(&add) && !add.commutes_with(&subtract));
    assert!(!subtract.commutes_with(&multiply) && !multiply.commutes_with(&subtract));
}
