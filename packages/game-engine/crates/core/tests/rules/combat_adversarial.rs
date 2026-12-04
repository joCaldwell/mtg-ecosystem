//! Independent black-box checks for the frozen G/I configurations. Decisions use
//! player projections; physical IDs are used only by trusted test assertions.
use crate::support::visible_controller;
use crate::support::{complete, input, observe, request, submit};
use mtg_contracts::Quantity;
use mtg_core::*;

fn prepared(config: ScenarioConfig) -> Prepared {
    Prepared::admit(crate::support::base_catalog(), config).unwrap()
}
fn settle(game: &mut Game, units: u64) -> Advance {
    for _ in 0..100 {
        let result = game.advance(Budget::new(units));
        match result {
            Advance::Suspended { .. } => {}
            Advance::Fault(ref reason) => panic!("unexpected engine fault: {reason}"),
            _ => return result,
        }
    }
    panic!("automatic work failed to settle")
}
fn reject(game: &Game, actor: PlayerId, token: DecisionToken, response: Answer) {
    let before = game.snapshot().unwrap();
    let mut result = game.check_player_response(actor, token, response, Budget::new(0));
    for _ in 0..200 {
        match result {
            QueryResult::Rejected(_) => {
                assert_eq!(before, game.snapshot().unwrap());
                return;
            }
            QueryResult::Incomplete { work, .. } => {
                result = game.resume_work(work, Budget::new(1));
            }
            QueryResult::Complete(_) => panic!("illegal player response accepted"),
        }
    }
    panic!("illegal-response query failed to finish")
}
fn priority_to_attackers(game: &mut Game) -> Vec<ObjectHandle> {
    for _ in 0..30 {
        assert!(matches!(settle(game, 1), Advance::AwaitingDecision(_)));
        match request(game).1 {
            found @ Decision {
                reason: Reason::Attackers,
                ..
            } => {
                let candidates = found.subjects();
                return candidates;
            }
            Decision {
                reason: Reason::Priority,
                ..
            } => input(
                game,
                Answer::Pick {
                    picks: vec![vec![0]],
                },
            ),
            other => panic!("unexpected request before combat: {other:?}"),
        }
    }
    panic!("attack declaration not reached")
}
fn handle(
    game: &Game,
    viewer: PlayerId,
    controller: PlayerId,
    zone: Zone,
    index: usize,
) -> ObjectHandle {
    observe(game, viewer)
        .view
        .objects
        .into_iter()
        .filter(|object| visible_controller(object) == controller && object.zone == zone)
        .nth(index)
        .expect("missing visible test object")
        .handle
}
fn multi_blocks(game: &mut Game) {
    let attackers = priority_to_attackers(game);
    assert_eq!(attackers.len(), 3);
    input(
        game,
        game.next_test_viewer_decision().attack(vec![
            (attackers[0].clone(), PlayerId(1)),
            (attackers[1].clone(), PlayerId(1)),
            (attackers[2].clone(), PlayerId(2)),
        ]),
    );
    for _ in 0..12 {
        let (actor, req) = request(game);
        match req.clone() {
            Decision {
                reason: Reason::Priority,
                ..
            } => input(
                game,
                Answer::Pick {
                    picks: vec![vec![0]],
                },
            ),
            found @ Decision {
                reason: Reason::Blockers,
                ..
            } => {
                let candidates = found.subjects();
                let attackers = found.allowed_objects();
                {
                    assert_eq!(actor, PlayerId(1));
                    assert_eq!(candidates.len(), 2);
                    assert_eq!(attackers.len(), 2);
                    input(
                        game,
                        req.block(vec![
                            (candidates[0].clone(), attackers[0].clone()),
                            (candidates[1].clone(), attackers[0].clone()),
                        ]),
                    );
                    assert_eq!(request(game).0, PlayerId(2));
                    assert!(matches!(
                        request(game).1,
                        Decision {
                            reason: Reason::Blockers,
                            ..
                        }
                    ));
                    input(game, request(game).1.block(vec![]));
                    return;
                }
            }
            other => panic!("unexpected declaration request: {other:?}"),
        }
    }
    panic!("blockers not reached")
}
fn damage_request(game: &mut Game) -> (Quantity, Vec<ObjectHandle>) {
    for _ in 0..12 {
        match request(game).1 {
            Decision {
                reason: Reason::Priority,
                ..
            } => input(
                game,
                Answer::Pick {
                    picks: vec![vec![0]],
                },
            ),
            found @ Decision {
                reason: Reason::CombatDamage { .. },
                ..
            } => {
                let power = match &found.reason {
                    Reason::CombatDamage { power, .. } => power.clone(),
                    _ => unreachable!(),
                };
                let recipients = found.objects_offered();
                return (power, recipients);
            }
            other => panic!("unexpected damage request: {other:?}"),
        }
    }
    panic!("damage not reached")
}

#[test]
fn current_rules_allow_nonlethal_split_and_simultaneous_multiplayer_losses() {
    let prepared = prepared(ScenarioConfig::combat_interactions());
    let mode = TraceMode::Detailed;
    let units = u64::MAX;
    let mut game = Game::with_trace(prepared.clone(), mode);
    multi_blocks(&mut game);
    let (power, recipients) = damage_request(&mut game);
    assert_eq!(power, Quantity::from(2));
    assert_eq!(recipients.len(), 2);
    {
        let selected_answer = game.next_test_viewer_decision().damage_to(vec![
            (recipients[0].clone(), Quantity::from(1)),
            (recipients[1].clone(), Quantity::from(1)),
        ]);
        submit(&mut game, selected_answer)
    };
    let before = game.snapshot().unwrap();
    assert!(matches!(
        game.advance(Budget::new(0)),
        Advance::Suspended { .. }
    ));
    assert_eq!(before, game.snapshot().unwrap());

    assert!(matches!(
        settle(&mut game, units),
        Advance::AwaitingDecision(_)
    ));
    assert_eq!(game.live_players(), vec![PlayerId(0), PlayerId(3)]);
    let view = observe(&game, PlayerId(0));
    assert_eq!(view.view.players[0].life, Quantity::from(6));
    assert_eq!(view.view.players[1].life, Quantity::zero());
    assert_eq!(view.view.players[2].life, Quantity::zero());
    assert_eq!(
        game.zone(game.object_id(CardId(0)).unwrap()),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    assert!(game.object_id(CardId(3)).is_none());
    assert!(game.object_id(CardId(4)).is_none());
    assert!(game.object_id(CardId(5)).is_none());
    assert_eq!(view.view.priority, Some(PlayerId(0)));
    if mode == TraceMode::Detailed {
        assert!(game.trace().occurrences().any(|event| matches!(event,
            OccurrenceResult { actual: EventFacts { damage: Some(DamageSettlement { results, .. }), .. }, .. }
            if results.iter().any(|result| matches!(result.recipient, DamageRecipient::Permanent { object } if object.card == CardId(0))
                && result.previous == Quantity::zero() && result.current == Quantity::from(4))
        )), "both blockers' simultaneous damage must accumulate against common pre-state");
    }
    assert!(
        game.trace()
            .diagnostics()
            .all(|e| !matches!(e, Event::GameWon { .. }))
    );
    let replay = Game::replay(prepared.clone(), &game.replay_journal()).unwrap();
    assert_eq!(game.state_digest().unwrap(), replay.state_digest().unwrap());
}

#[test]
fn complete_declarations_reject_duplicates_foreign_defenders_and_stale_tokens() {
    let prepared = prepared(ScenarioConfig::combat_interactions());
    let mut game = Game::new(prepared.clone());
    let attackers = priority_to_attackers(&mut game);
    let (actor, req) = request(&game);
    let token = req.id.clone();
    for attacks in [
        vec![(attackers[0].clone(), PlayerId(0))],
        vec![(attackers[0].clone(), PlayerId(4))],
        vec![
            (attackers[0].clone(), PlayerId(1)),
            (attackers[0].clone(), PlayerId(2)),
        ],
        vec![(ObjectHandle("unseen-object".into()), PlayerId(1))],
        vec![(
            handle(&game, PlayerId(0), PlayerId(1), Zone::Battlefield, 0),
            PlayerId(1),
        )],
    ] {
        reject(
            &game,
            actor,
            token.clone(),
            game.next_test_viewer_decision().attack(attacks),
        );
    }
    reject(
        &game,
        PlayerId(1),
        token.clone(),
        game.next_test_viewer_decision().attack(vec![]),
    );
    {
        let selected_answer = game.next_test_viewer_decision().attack(vec![
            (attackers[0].clone(), PlayerId(1)),
            (attackers[1].clone(), PlayerId(2)),
        ]);
        input(&mut game, selected_answer)
    };
    reject(
        &game,
        actor,
        token,
        game.next_test_viewer_decision().attack(vec![]),
    );
    for _ in 0..8 {
        if matches!(
            request(&game).1,
            Decision {
                reason: Reason::Blockers,
                ..
            }
        ) {
            break;
        }
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            input(&mut game, selected_answer)
        };
    }
    let (actor, req) = request(&game);
    let found @ Decision {
        reason: Reason::Blockers,
        ..
    } = req
    else {
        panic!()
    };
    let candidates = found.subjects();
    let attackers = found.allowed_objects();
    let token = found.id.clone();
    assert_eq!(actor, PlayerId(1));
    assert_eq!(attackers.len(), 1, "defender-specific attack domain");
    let foreign_attacker = handle(&game, actor, PlayerId(0), Zone::Battlefield, 1);
    for blocks in [
        vec![(candidates[0].clone(), foreign_attacker)],
        vec![
            (candidates[0].clone(), attackers[0].clone()),
            (candidates[0].clone(), attackers[0].clone()),
        ],
        vec![(
            handle(&game, actor, PlayerId(2), Zone::Battlefield, 0),
            attackers[0].clone(),
        )],
    ] {
        reject(
            &game,
            actor,
            token.clone(),
            game.next_test_viewer_decision().block(blocks),
        );
    }
    reject(
        &game,
        actor,
        token,
        Answer::Pick {
            picks: vec![vec![0]],
        },
    );
    {
        let selected_answer = game.next_test_viewer_decision().block(vec![]);
        input(&mut game, selected_answer)
    };
    assert_eq!(request(&game).0, PlayerId(2), "no intervening priority");
}

#[test]
fn damage_choice_validation_query_recovery_and_fork_isolation() {
    let prepared = prepared(ScenarioConfig::combat_interactions());
    let mut game = Game::new(prepared.clone());
    multi_blocks(&mut game);
    let (_, recipients) = damage_request(&mut game);
    let (actor, req) = request(&game);
    for opponent in [PlayerId(1), PlayerId(2), PlayerId(3)] {
        assert!(matches!(
            complete(&game, game.player_decision_for(opponent, Budget::new(1))),
            QueryValue::Decision(None)
        ));
    }
    reject(
        &game,
        actor,
        req.id.clone(),
        Answer::Pick {
            picks: vec![vec![0]],
        },
    );
    for assignments in [
        vec![],
        vec![(recipients[0].clone(), Quantity::from(1))],
        vec![(recipients[0].clone(), Quantity::from(3))],
        vec![
            (recipients[0].clone(), Quantity::from(-1)),
            (recipients[1].clone(), Quantity::from(3)),
        ],
        vec![
            (recipients[0].clone(), Quantity::from(1)),
            (recipients[0].clone(), Quantity::from(1)),
        ],
    ] {
        reject(
            &game,
            actor,
            req.id.clone(),
            game.next_test_viewer_decision().damage_to(assignments),
        );
    }
    let QueryResult::Incomplete { work, .. } = game.observe(PlayerId(3), Budget::new(0)) else {
        panic!()
    };
    let saved = game.save_work(&work).unwrap();
    let before = game.snapshot().unwrap();
    let restored = Game::restore(prepared.clone(), &before).unwrap();
    assert!(matches!(
        restored.resume_work(work, Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::StaleOrForeignWork)
    ));
    let recovered = restored.restore_work(&saved).unwrap();
    let QueryValue::Observation(recovered_view) =
        complete(&restored, restored.resume_work(recovered, Budget::new(1)))
    else {
        panic!()
    };
    assert_eq!(recovered_view, observe(&game, PlayerId(3)));
    assert_eq!(before, game.snapshot().unwrap());
    let response = game.next_test_viewer_decision().damage_to(vec![
        (recipients[0].clone(), Quantity::from(2)),
        (recipients[1].clone(), Quantity::zero()),
    ]);
    let QueryValue::Validated(receipt) = complete(
        &game,
        game.check_player_response(actor, req.id.clone(), response.clone(), Budget::new(0)),
    ) else {
        panic!()
    };
    let mut branch = game.fork();
    assert!(branch.submit(receipt).is_err());
    submit(&mut branch, response);
    settle(&mut branch, 1);
    assert_eq!(before, game.snapshot().unwrap());
    assert_eq!(branch.live_players(), vec![PlayerId(0), PlayerId(3)]);
    // The 2/0 split must destroy a blocker before its owner's departure removes it.
    assert!(branch.trace().occurrences().any(|event| matches!(event,
        OccurrenceResult { actual: EventFacts { movement: Some(movement), creature_loss: Some(CreatureLossReason::LethalDamage), .. }, .. }
        if movement.previous.card == CardId(3) && movement.destination == (Zone::Graveyard { owner: PlayerId(1) })
    )));
    let QueryResult::Incomplete { work, .. } = game.player_decision_for(actor, Budget::new(0))
    else {
        panic!()
    };
    {
        let selected_answer = game.next_test_viewer_decision().damage_to(vec![
            (recipients[0].clone(), Quantity::from(1)),
            (recipients[1].clone(), Quantity::from(1)),
        ]);
        submit(&mut game, selected_answer)
    };
    assert!(matches!(
        game.resume_work(work, Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::StaleOrForeignWork)
    ));
}

fn single_attack(game: &mut Game) {
    let attackers = priority_to_attackers(game);
    input(
        game,
        game.next_test_viewer_decision()
            .attack(vec![(attackers[0].clone(), PlayerId(1))]),
    );
    for _ in 0..8 {
        if matches!(
            request(game).1,
            Decision {
                reason: Reason::Blockers,
                ..
            }
        ) {
            return;
        }
        input(
            game,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
    }
    panic!("single defender never asked to block")
}
fn pass_to_step(game: &mut Game, step: TurnStep) {
    for _ in 0..60 {
        if game.turn().step == step {
            return;
        }
        match request(game).1 {
            Decision {
                reason: Reason::Priority,
                ..
            } => input(
                game,
                Answer::Pick {
                    picks: vec![vec![0]],
                },
            ),
            Decision {
                reason: Reason::Blockers,
                ..
            } => input(game, game.next_test_viewer_decision().block(vec![])),
            other => panic!("unexpected request advancing steps: {other:?}"),
        }
    }
    panic!("failed to reach {step:?}")
}

#[test]
fn bounced_last_blocker_stays_blocked_and_the_instant_has_real_response_windows() {
    let prepared = prepared(ScenarioConfig::combat_interactions());
    let mut game = Game::new(prepared.clone());
    single_attack(&mut game);
    let found @ Decision {
        reason: Reason::Blockers,
        ..
    } = request(&game).1
    else {
        panic!()
    };
    let candidates = found.subjects();
    let attackers = found.allowed_objects();
    {
        let selected_answer = game
            .next_test_viewer_decision()
            .block(vec![(candidates[0].clone(), attackers[0].clone())]);
        input(&mut game, selected_answer)
    };
    assert_eq!(observe(&game, PlayerId(0)).view.combat[0].blockers.len(), 1);
    for player in 0..3 {
        assert_eq!(request(&game).0, PlayerId(player));
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            input(&mut game, selected_answer)
        };
    }
    assert_eq!(request(&game).0, PlayerId(3));
    let spell = handle(
        &game,
        PlayerId(3),
        PlayerId(3),
        Zone::Hand { owner: PlayerId(3) },
        0,
    );
    {
        let selected_answer = game.next_test_viewer_decision().select(Candidate::Action {
            action: Action::Cast { card: spell },
        });
        input(&mut game, selected_answer)
    };
    assert!(matches!(
        request(&game).1,
        Decision {
            reason: Reason::Targets { .. },
            ..
        }
    ));
    let target = handle(&game, PlayerId(3), PlayerId(1), Zone::Battlefield, 0);
    {
        let selected_answer = game
            .next_test_viewer_decision()
            .targets(vec![target.clone()]);
        input(&mut game, selected_answer)
    };
    let island = handle(&game, PlayerId(3), PlayerId(3), Zone::Battlefield, 0);
    {
        let selected_answer = game.next_test_viewer_decision().activate_mana(island);
        input(&mut game, selected_answer)
    };
    {
        let selected_answer = Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        };
        input(&mut game, selected_answer)
    };
    for expected in [3, 0, 1, 2] {
        assert_eq!(request(&game).0, PlayerId(expected));
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            input(&mut game, selected_answer)
        };
    }
    assert!(observe(&game, PlayerId(0)).view.stack.is_empty());
    let combat = observe(&game, PlayerId(0)).view.combat;
    assert_eq!(combat.len(), 1);
    assert!(combat[0].blocked);
    assert!(combat[0].blockers.is_empty());
    assert_eq!(
        game.zone(game.object_id(CardId(3)).unwrap()),
        Some(Zone::Hand { owner: PlayerId(1) })
    );
    let view = observe(&game, PlayerId(3));
    assert!(
        view.view
            .objects
            .iter()
            .all(|object| object.handle != target)
    );
    assert!(
        view.view
            .objects
            .iter()
            .all(|object| object.zone != (Zone::Hand { owner: PlayerId(1) }))
    );
    pass_to_step(&mut game, TurnStep::CombatDamage);
    assert_eq!(
        observe(&game, PlayerId(0)).view.players[1].life,
        Quantity::from(2)
    );
    assert_eq!(game.live_players().len(), 4);
    let replay = Game::replay(prepared.clone(), &game.replay_journal()).unwrap();
    assert_eq!(replay.state_digest().unwrap(), game.state_digest().unwrap());
}

#[test]
fn departed_defender_does_not_remove_surviving_attacker_or_receive_damage() {
    let prepared = prepared(ScenarioConfig::combat_interactions());
    let mut game = Game::new(prepared.clone());
    single_attack(&mut game);
    game.concede(PlayerId(1)).unwrap();
    assert!(matches!(
        game.observe(PlayerId(0), Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::UnsupportedBoundary)
    ));
    assert!(matches!(settle(&mut game, 1), Advance::AwaitingDecision(_)));
    let combat = observe(&game, PlayerId(0)).view.combat;
    assert_eq!(
        combat.len(),
        1,
        "defender departure alone does not remove attacker"
    );
    assert_eq!(combat[0].defender, PlayerId(1));
    pass_to_step(&mut game, TurnStep::CombatDamage);
    assert_eq!(
        observe(&game, PlayerId(0)).view.players[1].life,
        Quantity::from(2)
    );
    assert_eq!(
        game.live_players(),
        vec![PlayerId(0), PlayerId(2), PlayerId(3)]
    );
}

#[test]
fn empty_declaration_skips_steps_but_later_removed_attackers_do_not() {
    let prepared = prepared(ScenarioConfig::combat_interactions());
    let mut empty = Game::new(prepared.clone());
    priority_to_attackers(&mut empty);
    {
        let selected_answer = empty.next_test_viewer_decision().attack(vec![]);
        input(&mut empty, selected_answer)
    };
    for _ in 0..4 {
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            input(&mut empty, selected_answer)
        };
    }
    assert_eq!(empty.turn().step, TurnStep::EndCombat);

    let mut departed = Game::new(prepared.clone());
    let attackers = priority_to_attackers(&mut departed);
    {
        let selected_answer = departed
            .next_test_viewer_decision()
            .attack(vec![(attackers[0].clone(), PlayerId(1))]);
        input(&mut departed, selected_answer)
    };
    departed.concede(PlayerId(0)).unwrap();
    settle(&mut departed, 1);
    assert_eq!(departed.active_player(), None);
    assert!(observe(&departed, PlayerId(1)).view.combat.is_empty());
    pass_to_step(&mut departed, TurnStep::DeclareBlockers);
    assert_eq!(departed.turn().number, 1);
    pass_to_step(&mut departed, TurnStep::CombatDamage);
    assert_eq!(departed.turn().number, 1);
}

fn passive(req: Decision<Viewer>) -> Answer {
    match req.clone() {
        Decision {
            reason: Reason::Priority,
            ..
        } => Answer::Pick {
            picks: vec![vec![0]],
        },
        Decision {
            reason: Reason::Attackers,
            ..
        } => req.attack(vec![]),
        Decision {
            reason: Reason::Blockers,
            ..
        } => req.block(vec![]),
        found @ Decision {
            reason: Reason::Discard,
            ..
        } => {
            let count = found.required_count();
            let candidates = found.objects_offered();
            req.pick_objects(candidates.into_iter().take(count).collect())
        }
        other => panic!("passive policy cannot handle {other:?}"),
    }
}

#[test]
fn ordered_draws_and_cleanup_discard_preserve_hidden_information() {
    let prepared = prepared(ScenarioConfig::combat_game());
    let mut game = Game::new(prepared.clone());
    let mut discarded = false;
    for _ in 0..350 {
        assert!(matches!(settle(&mut game, 1), Advance::AwaitingDecision(_)));
        let (actor, req) = request(&game);
        for viewer in game.live_players() {
            let observation = observe(&game, viewer);
            assert!(
                observation
                    .view
                    .objects
                    .iter()
                    .all(|object| !matches!(object.zone, Zone::Library { .. }))
            );
            assert!(
                observation
                    .view
                    .objects
                    .iter()
                    .all(|object| !matches!(object.zone, Zone::Hand { owner } if owner != viewer))
            );
        }
        if matches!(req.reason, Reason::Discard) {
            let count = req.required_count();
            let candidates = req.objects_offered();
            assert_eq!(actor, PlayerId(3));
            assert_eq!(count, 2, "unused Unsummon plus seven Islands plus draw");
            assert_eq!(candidates.len(), 9);
            for objects in [
                vec![],
                vec![candidates[0].clone()],
                vec![candidates[0].clone(), candidates[0].clone()],
            ] {
                reject(
                    &game,
                    actor,
                    req.id.clone(),
                    game.next_test_viewer_decision().pick_objects(objects),
                );
            }
            let foreign = handle(&game, actor, PlayerId(0), Zone::Battlefield, 0);
            reject(
                &game,
                actor,
                req.id.clone(),
                game.next_test_viewer_decision()
                    .pick_objects(vec![candidates[0].clone(), foreign]),
            );

            discarded = true;
        }
        if game.turn().number == 5 && game.turn().step == TurnStep::PrecombatMain {
            assert!(discarded);
            assert_eq!(
                game.zone(game.object_id(CardId(6)).unwrap()),
                Some(Zone::Hand { owner: PlayerId(0) })
            );
            assert_eq!(
                game.zone(game.object_id(CardId(4)).unwrap()),
                Some(Zone::Library { owner: PlayerId(0) })
            );
            assert_eq!(
                game.zone(game.object_id(CardId(16)).unwrap()),
                Some(Zone::Hand { owner: PlayerId(2) })
            );
            assert_eq!(
                game.zone(game.object_id(CardId(15)).unwrap()),
                Some(Zone::Library { owner: PlayerId(2) })
            );
            assert_eq!(observe(&game, PlayerId(3)).view.players[3].hand_count, 7);

            return;
        }
        submit(&mut game, passive(req));
    }
    panic!("passive policy failed to reach next P0 main phase")
}

#[test]
fn nonlethal_marked_damage_does_not_reduce_toughness_and_clears_at_cleanup() {
    let prepared = prepared(ScenarioConfig::combat_interactions());
    let mut game = Game::new(prepared.clone());
    single_attack(&mut game);
    let found @ Decision {
        reason: Reason::Blockers,
        ..
    } = request(&game).1
    else {
        panic!()
    };
    let candidates = found.subjects();
    let attackers = found.allowed_objects();
    {
        let selected_answer = game.next_test_viewer_decision().block(
            candidates
                .into_iter()
                .map(|blocker| (blocker, attackers[0].clone()))
                .collect(),
        );
        input(&mut game, selected_answer)
    };
    let (_, recipients) = damage_request(&mut game);
    {
        let selected_answer = game.next_test_viewer_decision().damage_to(
            recipients
                .into_iter()
                .map(|recipient| (recipient, Quantity::from(1)))
                .collect(),
        );
        input(&mut game, selected_answer)
    };
    assert_eq!(game.live_players().len(), 4);
    for card in [3, 4] {
        assert_eq!(
            game.characteristics(game.object_id(CardId(card)).unwrap())
                .unwrap()
                .toughness,
            Some(Quantity::from(2))
        );
    }
    let blockers: Vec<_> = observe(&game, PlayerId(1))
        .view
        .objects
        .into_iter()
        .filter(|object| {
            visible_controller(object) == PlayerId(1) && object.zone == Zone::Battlefield
        })
        .collect();
    assert_eq!(blockers.len(), 2);
    assert!(
        blockers
            .iter()
            .all(|object| object.marked_damage == Quantity::from(1) && !object.tapped)
    );
    for _ in 0..50 {
        if game.turn().number == 2 {
            assert!(
                observe(&game, PlayerId(1))
                    .view
                    .objects
                    .iter()
                    .all(|object| object.marked_damage == Quantity::zero())
            );
            return;
        }
        let response = passive(request(&game).1);
        submit(&mut game, response);
        settle(&mut game, 1);
    }
    panic!("cleanup did not complete")
}

fn interaction_policy(req: Decision<Viewer>) -> Answer {
    match req.clone() {
        found @ Decision {
            reason: Reason::Attackers,
            ..
        } => {
            let candidates = found.subjects();
            req.attack(
                candidates
                    .into_iter()
                    .enumerate()
                    .map(|(index, object)| (object, PlayerId(if index < 2 { 1 } else { 2 })))
                    .collect(),
            )
        }
        found @ Decision {
            reason: Reason::Blockers,
            ..
        } if (found.player) == PlayerId(1) => {
            let candidates = found.subjects();
            let attackers = found.allowed_objects();
            req.block(
                candidates
                    .into_iter()
                    .map(|blocker| (blocker, attackers[0].clone()))
                    .collect(),
            )
        }
        found @ Decision {
            reason: Reason::CombatDamage { .. },
            ..
        } => {
            let recipients = found.objects_offered();
            req.damage_to(
                recipients
                    .into_iter()
                    .map(|recipient| (recipient, Quantity::from(1)))
                    .collect(),
            )
        }
        other => passive(other),
    }
}

#[test]
fn concessions_at_every_interaction_boundary_preserve_recovery_and_budget_equivalence() {
    let prepared = prepared(ScenarioConfig::combat_interactions());
    let mut witness = Game::new(prepared.clone());
    let mut boundaries = Vec::new();
    for _ in 0..140 {
        boundaries.push(witness.snapshot().unwrap());
        match witness.advance(Budget::new(1)) {
            Advance::Suspended { .. } => {}
            Advance::AwaitingDecision(_) => {
                if witness.turn().step == TurnStep::CombatDamage
                    && witness.live_players().len() == 2
                {
                    boundaries.push(witness.snapshot().unwrap());
                    break;
                }
                let response = interaction_policy(request(&witness).1);
                submit(&mut witness, response);
            }
            other => panic!("interaction witness stopped: {other:?}"),
        }
    }
    assert_eq!(witness.live_players(), vec![PlayerId(0), PlayerId(3)]);
    assert!(boundaries.len() > 30);
    let boundary_count = boundaries.len();
    let mut departure_cases = 0;
    for snapshot in boundaries {
        let base = Game::restore(prepared.clone(), &snapshot).unwrap();
        for player in base.live_players() {
            departure_cases += 1;
            let mut small = base.fork();
            let mut large = base.fork();
            small.concede(player).unwrap();
            large.concede(player).unwrap();

            let small_result = settle(&mut small, 1);
            let large_result = settle(&mut large, u64::MAX);
            assert_eq!(small_result, large_result);
            assert_eq!(small.state_digest().unwrap(), large.state_digest().unwrap());
            assert_eq!(small.trace().verification, large.trace().verification);
            assert!(!small.live_players().contains(&player));
            match small_result {
                Advance::AwaitingDecision(_) => {
                    let (actor, req) = request(&small);
                    assert!(small.live_players().contains(&actor));
                    // Every surviving decision has at least one legal complete response.
                    let response = match req.clone() {
                        found @ Decision {
                            reason: Reason::CombatDamage { .. },
                            ..
                        } => {
                            let recipients = found.objects_offered();
                            let power = match &found.reason {
                                Reason::CombatDamage { power, .. } => power.clone(),
                                _ => unreachable!(),
                            };
                            req.damage_to(
                                recipients
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, recipient)| {
                                        (
                                            recipient,
                                            if index == 0 {
                                                power.clone()
                                            } else {
                                                Quantity::zero()
                                            },
                                        )
                                    })
                                    .collect(),
                            )
                        }
                        other => passive(other),
                    };
                    submit(&mut small, response);
                }
                Advance::Finished { winner } => assert_eq!(small.live_players(), vec![winner]),
                other => panic!("concession produced unexpected outcome: {other:?}"),
            }
        }
    }
    eprintln!(
        "independent I boundary sweep: {boundary_count} saved boundaries, {departure_cases} concession branches"
    );
}

#[test]
fn resolved_creature_cannot_attack_until_its_controller_begins_another_turn() {
    let prepared = prepared(ScenarioConfig::combat_game());
    let mut game = Game::new(prepared.clone());
    settle(&mut game, 1);
    let land = handle(
        &game,
        PlayerId(0),
        PlayerId(0),
        Zone::Hand { owner: PlayerId(0) },
        0,
    );
    {
        let selected_answer = game.next_test_viewer_decision().select(Candidate::Action {
            action: Action::PlayLand { object: land },
        });
        input(&mut game, selected_answer)
    };
    let creature = handle(
        &game,
        PlayerId(0),
        PlayerId(0),
        Zone::Hand { owner: PlayerId(0) },
        0,
    );
    {
        let selected_answer = game.next_test_viewer_decision().select(Candidate::Action {
            action: Action::Cast { card: creature },
        });
        input(&mut game, selected_answer)
    };
    for index in [0, 2] {
        let land = handle(&game, PlayerId(0), PlayerId(0), Zone::Battlefield, index);
        {
            let selected_answer = game.next_test_viewer_decision().activate_mana(land);
            input(&mut game, selected_answer)
        };
    }
    {
        let selected_answer = Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        };
        input(&mut game, selected_answer)
    };
    for _ in 0..4 {
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            input(&mut game, selected_answer)
        };
    }
    let candidates = priority_to_attackers(&mut game);
    assert_eq!(candidates.len(), 1);
    let (actor, req) = request(&game);
    let newer = handle(&game, actor, actor, Zone::Battlefield, 3);
    assert_ne!(candidates[0], newer);
    reject(
        &game,
        actor,
        req.id.clone(),
        game.next_test_viewer_decision()
            .attack(vec![(newer.clone(), PlayerId(1))]),
    );
    for _ in 0..350 {
        if game.turn().number == 5 {
            let view = observe(&game, actor);
            let newer = view
                .view
                .objects
                .iter()
                .find(|object| object.handle == newer)
                .unwrap();
            assert!(newer.attack_ready);
            assert!(!newer.tapped);
            assert_eq!(game.turn().lands_played, 0);

            return;
        }
        let response = passive(request(&game).1);
        submit(&mut game, response);
        assert!(matches!(settle(&mut game, 1), Advance::AwaitingDecision(_)));
    }
    panic!("next controller turn did not start")
}

/// Later-turn automatic boundaries are deliberately reached without restoring
/// every setup transition; only the new departure boundaries are recovered.
fn cleanup_discard_boundary(prepared: &Prepared) -> Game {
    let mut game = Game::new(prepared.clone());
    for _ in 0..350 {
        assert!(matches!(
            settle(&mut game, u64::MAX),
            Advance::AwaitingDecision(_)
        ));
        let (_, req) = request(&game);
        if matches!(req.reason, Reason::Discard) {
            let count = req.required_count();
            let candidates = req.objects_offered();
            let player = req.player;
            assert_eq!(game.turn().number, 4);
            assert_eq!(player, PlayerId(3));
            assert_eq!(count, 2);
            assert_eq!(candidates.len(), 9);
            return game;
        }
        submit(&mut game, passive(req));
    }
    panic!("G did not reach its first passive cleanup discard")
}

#[test]
fn cleanup_departures_preserve_or_discard_pending_choices_and_recover() {
    let prepared = prepared(ScenarioConfig::combat_game());
    let original = cleanup_discard_boundary(&prepared);
    let chooser = PlayerId(3);
    let discard = request(&original).1;
    let mut kept = discard.objects_offered();
    let selected: Vec<_> = kept.drain(..discard.required_count()).collect();
    kept.sort_by(|a, b| a.0.cmp(&b.0));

    for accepted in [false, true] {
        for departing in [PlayerId(3), PlayerId(0)] {
            let mut boundary = original.fork();
            if accepted {
                let response = discard.pick_objects(selected.clone());
                submit(&mut boundary, response);
            }

            let mut small = boundary.fork();
            let mut large = boundary.fork();
            small.concede(departing).unwrap();
            large.concede(departing).unwrap();

            let small_result = settle(&mut small, 1);
            let large_result = settle(&mut large, u64::MAX);
            assert_eq!(small_result, large_result);
            assert!(matches!(small_result, Advance::AwaitingDecision(_)));
            assert_eq!(small.state_digest().unwrap(), large.state_digest().unwrap());
            assert_eq!(small.trace().verification, large.trace().verification);
            assert!(!small.live_players().contains(&departing));
            if departing == PlayerId(3) {
                assert_eq!(small.turn().number, 5);
                assert_eq!(small.active_player(), Some(PlayerId(0)));
                assert!(
                    small.trace().occurrences().all(|event| !matches!(event,
                        OccurrenceResult { actual: EventFacts { movement: Some(movement), .. }, .. }
                        if movement.destination == (Zone::Graveyard { owner: PlayerId(3) })
                    )),
                    "departed chooser's accepted discard must not become ghost graveyard moves"
                );
            } else {
                if !accepted {
                    let (actor, req) = request(&small);
                    assert_eq!(actor, chooser);
                    assert!(matches!(req.reason, Reason::Discard) && req.required_count() == 2);
                    submit(&mut small, req.pick_objects(selected.clone()));

                    assert!(matches!(
                        settle(&mut small, 1),
                        Advance::AwaitingDecision(_)
                    ));
                }
                let view = observe(&small, chooser).view;
                assert_eq!(view.players[3].hand_count, 7);
                let mut hand: Vec<_> = view
                    .objects
                    .iter()
                    .filter(|object| object.zone == (Zone::Hand { owner: chooser }))
                    .map(|object| object.handle.clone())
                    .collect();
                hand.sort_by(|a, b| a.0.cmp(&b.0));
                assert_eq!(hand, kept);
                assert_eq!(
                    view.objects
                        .iter()
                        .filter(|object| object.zone == (Zone::Graveyard { owner: chooser }))
                        .count(),
                    selected.len()
                );
                assert_eq!(small.turn().number, 5);
                assert_eq!(small.active_player(), Some(PlayerId(1)));
            }
            let replay = Game::replay(prepared.clone(), &small.replay_journal()).unwrap();
            assert_eq!(
                small.state_digest().unwrap(),
                replay.state_digest().unwrap()
            );
            assert_eq!(small.trace(), replay.trace());
            let (actor, req) = request(&small);
            assert!(small.live_players().contains(&actor));
            submit(&mut small, passive(req));
        }
    }
}

fn failed_draw_boundary(prepared: &Prepared) -> Game {
    let mut game = Game::new(prepared.clone());
    for _ in 0..200 {
        let result = game.advance(Budget::new(1));
        if game.trace().occurrences().any(|event| {
            matches!(
                event,
                OccurrenceResult {
                    proposed: ProposedEvent::DrawAttempt {
                        player: PlayerId(1),
                        ..
                    },
                    actual: EventFacts { movement: None, .. },
                    ..
                }
            )
        }) {
            assert_eq!(
                game.live_players().len(),
                4,
                "draw attempt precedes SBA loss"
            );
            assert_eq!(game.turn().number, 2);
            assert_eq!(game.turn().step, TurnStep::Draw);
            return game;
        }
        match result {
            Advance::Suspended { .. } => {}
            Advance::AwaitingDecision(_) => {
                let response = passive(request(&game).1);
                submit(&mut game, response);
            }
            other => panic!("I ended before failed-draw boundary: {other:?}"),
        }
    }
    panic!("I did not reach its first failed draw")
}

#[test]
fn departure_between_failed_draw_and_sba_has_no_duplicate_or_ghost_loss() {
    let prepared = prepared(ScenarioConfig::combat_interactions());
    let original = failed_draw_boundary(&prepared);

    for departing in [PlayerId(1), PlayerId(0)] {
        let mut small = original.fork();
        let mut large = original.fork();
        small.concede(departing).unwrap();
        large.concede(departing).unwrap();

        let small_result = settle(&mut small, 1);
        let large_result = settle(&mut large, u64::MAX);
        assert_eq!(small_result, large_result);
        assert!(matches!(small_result, Advance::AwaitingDecision(_)));
        assert_eq!(small.state_digest().unwrap(), large.state_digest().unwrap());
        assert_eq!(small.trace().verification, large.trace().verification);
        assert!(!small.live_players().contains(&PlayerId(1)));
        assert!(!small.live_players().contains(&departing));
        assert_eq!(small.turn().number, 2);
        assert_eq!(small.turn().step, TurnStep::Draw);
        assert_eq!(small.active_player(), None);
        let view = observe(&small, PlayerId(2));
        assert_eq!(view.view.players[1].life, Quantity::from(2));
        assert_eq!(view.view.players[1].status, PlayerStatus::Left);
        assert_eq!(view.view.priority, Some(PlayerId(2)));
        assert_eq!(
            small
                .trace()
                .occurrences()
                .filter(|event| matches!(
                    event,
                    OccurrenceResult {
                        proposed: ProposedEvent::DrawAttempt {
                            player: PlayerId(1),
                            ..
                        },
                        actual: EventFacts { movement: None, .. },
                        ..
                    }
                ))
                .count(),
            1
        );
        assert_eq!(
            small
                .trace()
                .occurrences()
                .filter(|event| matches!(
                    event,
                    OccurrenceResult {
                        actual: EventFacts {
                            player: Some(PlayerId(1)),
                            loss: Some(PlayerLossReason::FailedDraw),
                            ..
                        },
                        ..
                    }
                ))
                .count(),
            usize::from(departing != PlayerId(1))
        );
        assert!(
            small
                .trace()
                .diagnostics()
                .all(|event| !matches!(event, Event::GameWon { .. } | Event::GameDrawn))
        );
        let replay = Game::replay(prepared.clone(), &small.replay_journal()).unwrap();
        assert_eq!(
            small.state_digest().unwrap(),
            replay.state_digest().unwrap()
        );
        assert_eq!(small.trace(), replay.trace());
        let (actor, req) = request(&small);
        assert_eq!(actor, PlayerId(2));
        submit(&mut small, passive(req));
    }
}
