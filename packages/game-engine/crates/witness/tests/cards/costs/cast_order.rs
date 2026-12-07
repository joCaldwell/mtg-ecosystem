//! CR 601.2h–i: independent nonmana cast terms, atomic settlement and replay.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const FLING: &str =
    include_str!("../../../../../tests/fixtures/cards/24227761-b50e-4b9e-93a2-e82d053b3e3d.json");
const SCALES: &str =
    include_str!("../../../../../tests/fixtures/cards/a1f3da21-af6d-450e-bf0b-985d158418e6.json");
const SEASON: &str =
    include_str!("../../../../../tests/fixtures/cards/01546b7d-a233-4176-8843-d732074dc5b6.json");

fn prepared() -> Prepared {
    let mtg_compiler::CompileResult::Lowered { mut definition } =
        mtg_witness::compile_pinned(FLING)
    else {
        panic!("Fling lowers");
    };
    // Synthetic: retain Fling's exact printed sacrifice and add a flashback
    // life term. No life-dependent power definition passes today's checker.
    definition.source_labels = None;
    definition.flashback = Some(definition.characteristics.mana_cost.clone());
    definition.graveyard_costs = vec![CostTerm::PayLife { amount: 3.into() }];
    definition.capabilities = definition.requirements();
    assert!(definition.capabilities.contains(&Capability::OrderCostsV1));
    definition.validate().unwrap();

    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(*definition);
    board_with_catalog(&[(SCALES, None), (SEASON, None)], catalog)
        .card("Fling", 0, 0, Zone::Graveyard { owner: PlayerId(0) })
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Glorious Anthem", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Hardened Scales", 0, 0, false)
        .permanent_or_hand("Doubling Season", 0, 0, false)
        .empty_libraries()
        .prepare()
}

fn begin_cast(g: &mut Game, subject: ObjectId) {
    Driver::cast(g, CardId(0));
    let d = Driver::request(g, 1);
    answer_candidate(
        g,
        &d,
        Candidate::Player {
            player: PlayerId(1),
        },
    );
    Driver::pay(g, &[3, 4]);
    let d = expect(g, 0, Reason::SacrificeCost);
    answer_candidate(g, &d, Candidate::Object { object: subject });
}

fn assert_unpaid(g: &Game, before: &Quantity) {
    assert_eq!(&life(g, 0), before);
    assert_eq!(g.mana(PlayerId(0), Color::R).unwrap(), 2.into());
    assert_eq!(zone(g, 1), Some(Zone::Battlefield));
    let stack = g.state.rules.stack.last().unwrap();
    assert!(stack.paid.is_none() && stack.sacrificed.is_none());
    assert!(
        !g.trace()
            .diagnostics()
            .any(|e| matches!(e, Event::SpellCast { .. }))
    );
}

fn assert_paid(g: &mut Game, subject: ObjectId, before: &Quantity, order: &[u8]) {
    expect(g, 0, Reason::Priority);
    assert_eq!(life(g, 0), plus(before, -3));
    assert_eq!(g.mana(PlayerId(0), Color::R).unwrap_or_default(), 0.into());
    assert_eq!(zone(g, 1), Some(Zone::Graveyard { owner: PlayerId(0) }));
    let stack = g.state.rules.stack.last().unwrap();
    let paid = stack.sacrificed.as_ref().unwrap();
    assert_eq!(paid.object, subject);
    assert_eq!(paid.characteristics.power, Some(3.into()));
    let payment = g.trace().batches().find(|batch| {
        matches!(batch.cause, BatchCause::Payment { stack_id, .. } if stack_id == stack.id)
    }).unwrap();
    let [mana, first, second] = payment.occurrences.as_slice() else {
        panic!("one fixed mana debit and two ordered nonmana terms");
    };
    assert!(matches!(
        mana.proposed,
        ProposedEvent::PayManaSelected { .. }
    ));
    for (term, occurrence) in order.iter().zip([first, second]) {
        match term {
            0 => {
                assert!(
                    matches!(occurrence.proposed, ProposedEvent::Sacrifice { object, .. } if object == subject)
                );
                assert!(occurrence.before.objects.contains(paid));
            }
            1 => assert!(matches!(
                occurrence.proposed,
                ProposedEvent::LoseLife { .. }
            )),
            _ => unreachable!(),
        }
    }
    assert_eq!(
        g.trace()
            .diagnostics()
            .filter(|e| matches!(e, Event::SpellCast { .. }))
            .count(),
        1
    );
    assert_recoverable((&*g).into());
    settle(g);
    assert_eq!(life(g, 1), 37.into());
    assert_eq!(zone(g, 0), Some(Zone::Exile));
}

#[test]
fn equivalent_cast_cost_orders_coalesce_without_a_replacement() {
    let mut g = Game::with_trace(prepared(), TraceMode::Detailed);
    let before = life(&g, 0);
    let subject = Driver::object(&g, 1);
    begin_cast(&mut g, subject);
    assert_paid(&mut g, subject, &before, &[0, 1]);
}

#[test]
fn cast_order_is_replayed_atomically_through_replacement_restore() {
    for order in [[0, 1], [1, 0]] {
        let mut g = Game::with_trace(prepared(), TraceMode::Detailed);
        let before = life(&g, 0);
        let subject = Driver::object(&g, 1);
        // The same test-only replacement request used for activation costs.
        // Both complete orders are offered because staging cannot prove equivalence.
        with_sacrifice_replacement(subject, || {
            begin_cast(&mut g, subject);
            let d = expect(&mut g, 0, Reason::OrderCosts);
            assert_eq!(
                d.candidates,
                [
                    Candidate::CostTerm { order: vec![0, 1] },
                    Candidate::CostTerm { order: vec![1, 0] },
                ]
            );
            assert_unpaid(&g, &before);
            assert_recoverable((&g).into());
            answer_candidate(
                &mut g,
                &d,
                Candidate::CostTerm {
                    order: order.to_vec(),
                },
            );
            assert!(matches!(
                g.advance(Budget::new(1)),
                Advance::Suspended { .. }
            ));
            let mut snapshot: Snapshot =
                mtg_contracts::strict_read(&g.snapshot().unwrap()).unwrap();
            let mut frame = serde_json::to_value(&snapshot.state.rules.frame).unwrap();
            assert_eq!(frame["order"]["order"], serde_json::json!(order));
            let mut old_frame = frame.clone();
            let old_order = old_frame.as_object_mut().unwrap().remove("order").unwrap();
            old_frame["activation"] = old_order;
            let mut raw_old = serde_json::to_value(&snapshot).unwrap();
            raw_old["state"]["rules"]["frame"] = old_frame;
            raw_old["build_id"] = "pre-cast-settlement-build".into();
            let raw_old = serde_json::to_string(&raw_old).unwrap();
            let prepared = g.prepared.as_ref().clone();
            assert!(matches!(Game::restore(prepared.clone(), &raw_old),
                Err(error) if error.contains("snapshot build identity mismatch")));
            assert!(
                matches!(Game::restore_from_reader(prepared.clone(), &mut std::io::Cursor::new(raw_old.as_bytes())),
                Err(error) if error.contains("snapshot build identity mismatch"))
            );

            frame["order"]["order"] = serde_json::json!([0, 0]);
            snapshot.state.rules.frame = serde_json::from_value(frame).unwrap();
            snapshot.state_sha256 = mtg_contracts::digest(&snapshot.state).unwrap();
            let invalid = mtg_contracts::canonical(&snapshot).unwrap();
            assert!(matches!(Game::restore(prepared.clone(), &invalid),
                Err(error) if error.contains("cost order was not offered")));

            let affected = Some(TargetEntity::Object { object: subject });
            let d = expect(&mut g, 0, Reason::Replacement { affected });
            assert_unpaid(&g, &before);
            assert_recoverable((&g).into());
            g = Game::restore(prepared, &g.snapshot().unwrap()).unwrap();
            let object = Driver::object(&g, 5);
            answer_candidate(
                &mut g,
                &d,
                Candidate::Replacement {
                    choice: ReplacementOption::Source { object },
                },
            );
            assert_paid(&mut g, subject, &before, &order);
        });
    }
}
