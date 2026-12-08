//! Independent black-box checks for the frozen G/I configurations. Decisions use
//! player projections; physical IDs are used only by trusted test assertions.
use crate::support::visible_controller;
use crate::support::{input, observe, request, submit};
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
