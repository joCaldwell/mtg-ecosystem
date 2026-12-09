//! Exact printed control programs and their recovery boundaries.
//! CR 101.4, 115.3, 121.2c, 205.3m, 608.2b–e, 700.2d.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_observe::action::{Composer, STOP, Step};
use mtg_sim::policy::{Policy, Strategy};

use mtg_witness::record as frozen;

fn board(raw: &str, step: TurnStep) -> Board {
    Board::from_catalog(mtg_witness::catalog(&[raw]), "control-results-witness").step(step)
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

#[test]
fn lane2_decimate_groups_destruction_of_its_remaining_legal_targets() {
    for (bounce_creature, destroyed) in [(false, 4), (true, 3)] {
        let mut game = Board::new(
            mtg_witness::catalog(&[
                frozen!("a4e5693f-12a0-451e-818d-d6efc7b4ed25"),
                frozen!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba"),
            ]),
            "decimate-witness",
        )
        .step(TurnStep::PrecombatMain)
        .hand(0, "Decimate")
        .battlefield(0, "Mountain")
        .battlefield_n(0, "Forest", 3)
        .battlefield(1, "Ornithopter")
        .battlefield(1, "Grizzly Bears")
        .battlefield(1, "Glorious Anthem")
        .battlefield(1, "Forest")
        .hand(0, "Unsummon")
        .battlefield(0, "Island")
        .libraries("Island", 2)
        .game(TraceMode::Detailed);
        Driver::cast(&mut game, CardId(0));
        let targets = Driver::request(&mut game, 1);
        let picks = [5, 6, 7, 8]
            .into_iter()
            .map(|id| {
                vec![
                    targets
                        .index(&Candidate::Object {
                            object: game.obj(id),
                        })
                        .unwrap(),
                ]
            })
            .collect();
        game.reply(&targets, Answer::Pick { picks });
        Driver::pay(&mut game, &[1, 2, 3, 4]);
        if bounce_creature {
            Driver::cast(&mut game, CardId(9));
            let creature = game.obj(6);
            Driver::pick_object(&mut game, creature);
            Driver::pay(&mut game, &[10]);
        }
        game.settle_and_recover();
        for id in 5..=8 {
            let expected = match id {
                6 if bounce_creature => Zone::Hand { owner: PlayerId(1) },
                _ => Zone::Graveyard { owner: PlayerId(1) },
            };
            assert_eq!(game.card_zone(id), Some(expected));
        }
        assert!(game.trace().records.iter().any(|entry| {
            matches!(&entry.record, EvidenceRecord::Batch { batch }
                if matches!(&batch.group, EventGroup::Simultaneous { occurrences }
                    if occurrences.len() == destroyed && occurrences.iter().all(|occurrence| matches!(occurrence, ProposedEvent::DestroyPermanent { .. }))))
        }));
    }
}

#[test]
fn lane2_distant_melody_binds_the_type_at_resolution() {
    let records = frozen!("ac6c5852-71c7-4f19-8c87-ccb345052862");
    let catalog = mtg_witness::catalog(&[records]);
    let mut game = Game::new(
        board(records, TurnStep::PrecombatMain)
            .hand(0, "Distant Melody")
            .battlefield_n(0, "Island", 4)
            .battlefield_n(0, "Grizzly Bears", 2)
            .battlefield(1, "Grizzly Bears")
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
    let observation = game.observe_seat(choice.player.0);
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

    game.reply(&choice, answer);
    game.settle_and_recover();
    assert_eq!(game.hand_cards(0).len(), 2);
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
    let catalog = mtg_witness::catalog(&[frozen!("ac6c5852-71c7-4f19-8c87-ccb345052862")]);
    let mut game = Board::from_catalog(catalog.clone(), "lane2-policy-witness")
        .seed([47; 32])
        .hand(0, "Distant Melody")
        .battlefield_n(0, "Grizzly Bears", 2)
        .battlefield_n(0, "Island", 4)
        .libraries("Island", 3)
        .game(TraceMode::Detailed);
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
        let observation = game.observe_seat(boundary.player.0);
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
