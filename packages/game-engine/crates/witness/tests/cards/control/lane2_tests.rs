//! Exact printed control programs and their recovery boundaries.
//! CR 101.4, 115.3, 121.2c, 205.3m, 608.2b–e, 700.2d.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_observe::action::{Composer, STOP, Step};
use mtg_sim::policy::{Policy, Strategy};

macro_rules! frozen {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

fn board(raw: &str, step: TurnStep) -> Board {
    Board::new(catalog(&[raw]), "control-results-witness").step(step)
}

fn catalog(records: &[&str]) -> mtg_contracts::Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("frozen control fixture failed: {result:?}");
        };
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

fn observe(game: &Game, seat: PlayerId) -> mtg_core::Observation {
    let QueryResult::Complete(QueryValue::Observation(observation)) =
        game.observe(seat, Budget::unlimited())
    else {
        panic!("missing permitted view");
    };
    observation
}

fn next_resolution_choice(game: &mut Game) -> Decision<Rules> {
    for _ in 0..16 {
        let request = Driver::request(game, 1);
        if request.reason != Reason::Priority {
            return request;
        }
        assert!(!game.state.rules.stack.is_empty(), "resolved before choice");
        Driver::pass(game);
    }
    panic!("resolution choice was not offered");
}

fn settle(game: &mut Game) {
    for _ in 0..16 {
        let request = Driver::request(game, 1);
        assert_eq!(request.reason, Reason::Priority, "{request:?}");
        if game.state.rules.stack.is_empty() {
            assert_recoverable((&*game).into());
            return;
        }
        Driver::pass(game);
    }
    panic!("stack did not settle");
}

fn hand(game: &Game, player: PlayerId) -> usize {
    game.state
        .rules
        .objects
        .values()
        .filter(|object| object.zone == (Zone::Hand { owner: player }))
        .count()
}

#[test]
fn lane2_decimate_groups_independent_targets_in_one_destruction_event() {
    decimate([5, 6, 7, 8], false, 4);
}

#[test]
fn lane2_decimate_resolves_remaining_targets_after_one_leaves() {
    decimate([5, 6, 7, 8], true, 3);
}

fn decimate(target_ids: [u32; 4], bounce_creature: bool, destroyed: usize) {
    let mut game = Game::with_trace(
        Board::new(
            catalog(&[
                frozen!("a4e5693f-12a0-451e-818d-d6efc7b4ed25"),
                frozen!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba"),
            ]),
            "decimate-witness",
        )
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Decimate", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Ornithopter", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Glorious Anthem", 1, 1, false)
        .permanent_or_hand("Forest", 1, 1, false)
        .permanent_or_hand("Unsummon", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .libraries("Island", 2)
        .prepare(),
        TraceMode::Detailed,
    );
    Driver::cast(&mut game, CardId(0));
    let targets = Driver::request(&mut game, 1);
    let picks = target_ids
        .into_iter()
        .map(|id| {
            vec![
                targets
                    .index(&Candidate::Object {
                        object: Driver::object(&game, id),
                    })
                    .unwrap(),
            ]
        })
        .collect();
    game.respond(targets.player, targets.id, Answer::Pick { picks })
        .unwrap();
    Driver::pay(&mut game, &[1, 2, 3, 4]);
    if bounce_creature {
        Driver::cast(&mut game, CardId(9));
        let creature = Driver::object(&game, 6);
        Driver::pick_object(&mut game, creature);
        Driver::pay(&mut game, &[10]);
    }
    settle(&mut game);
    for id in 5..=8 {
        let expected = match id {
            6 if bounce_creature => Zone::Hand { owner: PlayerId(1) },
            6 if !target_ids.contains(&6) => Zone::Battlefield,
            _ => Zone::Graveyard { owner: PlayerId(1) },
        };
        assert_eq!(game.zone(Driver::object(&game, id)), Some(expected));
    }
    assert!(game.trace().records.iter().any(|entry| {
        matches!(&entry.record, EvidenceRecord::Batch { batch }
            if matches!(&batch.group, EventGroup::Simultaneous { occurrences }
                if occurrences.len() == destroyed && occurrences.iter().all(|occurrence| matches!(occurrence, ProposedEvent::DestroyPermanent { .. }))))
    }));
}

#[test]
fn lane2_distant_melody_binds_the_type_at_resolution() {
    let records = frozen!("ac6c5852-71c7-4f19-8c87-ccb345052862");
    let catalog = catalog(&[records]);
    let mut game = Game::new(
        board(records, TurnStep::PrecombatMain)
            .permanent_or_hand("Distant Melody", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .libraries("Forest", 3)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1, 2, 3, 4]);
    let choice = next_resolution_choice(&mut game);
    assert_eq!(
        (choice.player, &choice.reason),
        (
            PlayerId(0),
            &Reason::ChooseValue {
                kind: mtg_contracts::kir::ValueKind::CreatureType
            }
        )
    );
    assert_recoverable((&game).into());
    let observation = observe(&game, choice.player);
    let bear = Candidate::CreatureType {
        kind: mtg_contracts::kir::CreatureType::from_name("Bear").unwrap(),
    };
    let decision = observation.decision.as_ref().unwrap();
    let answer = Strategy::new(&catalog, Policy::Develop, [0; 4])
        .choose_with_game(&observation, &game)
        .unwrap();
    assert_eq!(answer, decision.pick_one(&bear).unwrap());
    assert_eq!(
        Strategy::new(&catalog, Policy::Develop, [0; 4])
            .choose(&observation)
            .unwrap(),
        answer
    );

    // The RL head keeps the full legal vocabulary, including its final page.
    let last = decision.candidates.len() - 1;
    let prefix = vec![STOP; last / STOP];
    let Step::Choose(choices) = Composer::compose(decision, &prefix, None).unwrap() else {
        panic!("expected the final creature-type page");
    };
    let observer = mtg_observe::catalog::ObservationCatalog::new(catalog.into());
    let row = mtg_observe::encode(&observer, &observation, prefix.len(), &choices, true).unwrap();
    let Candidate::CreatureType { kind } = &decision.candidates[last] else {
        panic!("expected a creature type");
    };
    assert_eq!(row.cand[last % STOP][3], i32::from(kind.index()));
    assert_eq!(row.ptr_mask[STOP], 0);
    let mut actions = prefix;
    actions.push(last % STOP);
    let Step::Answer(rl_answer) = Composer::compose(decision, &actions, None).unwrap() else {
        panic!("the last page must yield an answer");
    };
    assert_eq!(
        rl_answer,
        decision.pick_one(&decision.candidates[last]).unwrap()
    );

    game.respond(choice.player, choice.id, answer).unwrap();
    settle(&mut game);
    assert_eq!(hand(&game, PlayerId(0)), 2);
}

/// The seeded Develop policy casts Distant Melody, draws for each Bear, and
/// plays on to the end of the game with only validated responses. Kwain
/// rejects at the block account.
#[test]
fn lane2_seeded_sim_policy_resolves_distant_melody() {
    crate::account_rejects(
        frozen!("ce6a85b5-e249-4582-a6be-ce200da5fd53"),
        "account:player_result:unsupported_producer",
    );
    let catalog = catalog(&[frozen!("ac6c5852-71c7-4f19-8c87-ccb345052862")]);
    let mut game = Game::with_trace(
        Board::new(catalog.clone(), "lane2-policy-witness")
            .step(TurnStep::PrecombatMain)
            .seed([47; 32])
            .permanent_or_hand("Distant Melody", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .libraries("Island", 3)
            .prepare(),
        TraceMode::Detailed,
    );
    let mut seen_type = false;
    let mut resolved = false;
    let mut policy = Strategy::new(&catalog, Policy::Develop, [0; 4]);
    for _ in 0..512 {
        let boundary = match Driver::settle(&mut game, 1024) {
            Advance::AwaitingDecision(decision) => decision,
            Advance::Finished { .. } | Advance::Draw if resolved => return,
            other => panic!("unexpected seeded simulation outcome {other:?}"),
        };
        if !resolved && seen_type && game.state.rules.stack.is_empty() {
            let draws = |card| {
                game.trace()
                    .records
                    .iter()
                    .filter_map(|entry| {
                        let EvidenceRecord::Batch { batch } = &entry.record else {
                            return None;
                        };
                        match batch.cause {
                            BatchCause::InstructionDraw { source, player, .. }
                                if source.unwrap().card == card
                                    && matches!(batch.occurrences.as_slice(), [result]
                                if matches!(result.proposed, ProposedEvent::DrawAttempt { player: actor } if actor == player)
                                    && result.actual.movement.is_some()) =>
                            {
                                Some(player)
                            }
                            _ => None,
                        }
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(draws(CardId(0)), vec![PlayerId(0); 2]);
            resolved = true;
        }
        let observation = observe(&game, boundary.player);
        let answer = policy.choose_with_game(&observation, &game).unwrap();
        if boundary.reason
            == (Reason::ChooseValue {
                kind: mtg_contracts::kir::ValueKind::CreatureType,
            })
        {
            seen_type = true;
        }
        let request = observation.decision.unwrap();
        let QueryResult::Complete(QueryValue::Validated(response)) =
            game.check_player_response(request.player, request.id, answer, Budget::unlimited())
        else {
            panic!(
                "sim policy generated an invalid response to {:?}",
                boundary.reason
            );
        };
        game.submit(response).unwrap();
    }
    panic!("the seeded simulation did not finish within 512 decisions");
}
