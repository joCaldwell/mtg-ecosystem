//! Independent player-facing regression evidence for damage and hidden draws.
use crate::support::visible_controller;
use crate::support::{action_scenario, input, observe, reject, replay_equal, request};
use mtg_contracts::Quantity;
use mtg_core::*;

const ISAMARU: &str = "cfb756dd-6fe1-430a-8f04-8b10cac62a86";

fn library_prepared() -> Prepared {
    action_scenario(ScenarioConfig::commander_library())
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
        _ => panic!("unexpected passive request"),
    }
}
fn until(game: &mut Game, wanted: impl Fn(&Game, &Decision<Viewer>) -> bool) {
    for _ in 0..250 {
        let req = request(game).1;
        if wanted(game, &req) {
            return;
        }
        input(game, passive(req));
    }
    panic!("expected boundary not reached")
}
fn library_order(game: &Game, player: PlayerId) -> Vec<CardId> {
    let snapshot: serde_json::Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    serde_json::from_value(snapshot["state"]["libraries"][player.0.to_string()].clone()).unwrap()
}
fn target_handle(game: &Game, viewer: PlayerId, oracle: &str) -> ObjectHandle {
    observe(game, viewer)
        .view
        .objects
        .into_iter()
        .find(|o| o.oracle_id == oracle && o.zone == Zone::Battlefield)
        .expect("target")
        .handle
}
fn tuck(game: &mut Game, oracle: &str) -> ObjectHandle {
    let card = observe(game, PlayerId(0))
        .view
        .objects
        .into_iter()
        .find(|o| o.zone == Zone::Hand { owner: PlayerId(0) })
        .unwrap()
        .handle;
    input(
        game,
        game.next_test_viewer_decision().select(Candidate::Action {
            action: Action::Cast { card },
        }),
    );
    let target = target_handle(game, PlayerId(0), oracle);
    input(
        game,
        game.next_test_viewer_decision()
            .targets(vec![target.clone()]),
    );
    for _ in 0..3 {
        let land = observe(game, PlayerId(0))
            .view
            .objects
            .into_iter()
            .find(|o| {
                visible_controller(o) == PlayerId(0) && o.zone == Zone::Battlefield && !o.tapped
            })
            .unwrap()
            .handle;
        input(game, game.next_test_viewer_decision().activate_mana(land));
    }
    input(
        game,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    for _ in 0..4 {
        input(
            game,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
    }
    target
}
fn declined_tuck_to_draw(game: &mut Game) {
    tuck(game, ISAMARU);
    input(
        game,
        game.next_test_viewer_decision().select(Candidate::Flag {
            flag: Flag::Destination,
        }),
    );
    assert_eq!(
        library_order(game, PlayerId(1)),
        vec![CardId(4), CardId(10), CardId(11)]
    );
    until(game, |_, req| {
        matches!(
            req,
            Decision {
                reason: Reason::CommanderReturn {
                    destination: Zone::Hand { .. },
                    ..
                },
                ..
            }
        )
    });
    assert_eq!(game.turn().step, TurnStep::Draw);
    assert_eq!(request(game).0, PlayerId(1));
}

#[test]
fn declined_tuck_has_hidden_draw_replacement_then_exactly_one_draw_and_recast() {
    let prepared = library_prepared();
    let mut game = Game::new(prepared.clone());
    let old_target = target_handle(&game, PlayerId(1), ISAMARU);
    let designation = observe(&game, PlayerId(1)).view.commanders[0]
        .designation
        .clone();
    declined_tuck_to_draw(&mut game);
    let (owner, req) = request(&game);
    let Decision {
        id: token,
        reason:
            Reason::CommanderReturn {
                object,
                designation: returned_designation,
                ..
            },
        ..
    } = req
    else {
        panic!()
    };
    assert_eq!(object, None);
    assert_eq!(designation, returned_designation);
    for viewer in game.live_players() {
        let view = observe(&game, viewer).view;
        assert!(
            view.objects
                .iter()
                .all(|o| !matches!(o.zone, Zone::Library { .. }))
        );
        assert!(view.objects.iter().all(|o| o.oracle_id != ISAMARU));
        assert_eq!(view.players[1].library_count, 3);
        assert!(view.objects.iter().all(|o| o.handle != old_target));
    }
    for other in [PlayerId(0), PlayerId(2), PlayerId(3)] {
        reject(
            &game,
            other,
            token.clone(),
            game.next_test_viewer_decision().select(Candidate::Flag {
                flag: Flag::CommandZone,
            }),
        );
    }
    reject(
        &game,
        owner,
        token.clone(),
        Answer::Pick {
            picks: vec![vec![u32::MAX]],
        },
    );
    for to_command in [false, true] {
        let mut branch = game.fork();
        {
            let selected_answer = branch.next_test_viewer_decision().select(Candidate::Flag {
                flag: if to_command {
                    Flag::CommandZone
                } else {
                    Flag::Destination
                },
            });
            input(&mut branch, selected_answer)
        };
        assert_eq!(library_order(&branch, owner), vec![CardId(10), CardId(11)]);
        assert_eq!(
            branch.zone(branch.object_id(CardId(4)).unwrap()),
            Some(if to_command {
                Zone::Command { owner }
            } else {
                Zone::Hand { owner }
            })
        );
        assert_eq!(branch.object_id(CardId(4)).unwrap().incarnation, 2);
        for viewer in branch.live_players() {
            let seen = observe(&branch, viewer)
                .view
                .objects
                .iter()
                .any(|o| o.oracle_id == ISAMARU);
            assert_eq!(seen, to_command || viewer == owner);
        }
        reject(
            &branch,
            owner,
            token.clone(),
            branch.next_test_viewer_decision().select(Candidate::Flag {
                flag: if to_command {
                    Flag::CommandZone
                } else {
                    Flag::Destination
                },
            }),
        );
        until(&mut branch, |g, req| {
            g.turn().step == TurnStep::PrecombatMain
                && matches!(
                    req,
                    Decision {
                        player: PlayerId(1),
                        reason: Reason::Priority,
                        ..
                    }
                )
        });
        reject(
            &branch,
            owner,
            request(&branch).1.id.clone(),
            branch
                .next_test_viewer_decision()
                .select(Candidate::Action {
                    action: Action::Cast {
                        card: old_target.clone(),
                    },
                }),
        );
        let card = observe(&branch, owner)
            .view
            .objects
            .into_iter()
            .find(|o| o.oracle_id == ISAMARU)
            .unwrap()
            .handle;
        {
            let selected_answer = branch
                .next_test_viewer_decision()
                .select(Candidate::Action {
                    action: Action::Cast { card },
                });
            input(&mut branch, selected_answer)
        };
        let Decision {
            shape: Shape::Pay { cost, .. },
            reason: Reason::Mana { .. },
            ..
        } = request(&branch).1
        else {
            panic!()
        };
        assert_eq!(cost.generic, Quantity::zero());
        let land = observe(&branch, owner)
            .view
            .objects
            .into_iter()
            .find(|o| o.owner == owner && o.zone == Zone::Battlefield)
            .unwrap()
            .handle;
        {
            let selected_answer = branch.next_test_viewer_decision().activate_mana(land);
            input(&mut branch, selected_answer)
        };
        {
            let selected_answer = Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: true,
                },
            };
            input(&mut branch, selected_answer)
        };
        assert_eq!(
            branch.commander_ledger().tax(CardId(4), owner).unwrap(),
            Quantity::from(if to_command { 2 } else { 0 })
        );
        assert_eq!(library_order(&branch, owner), vec![CardId(10), CardId(11)]);
        replay_equal(&branch, &prepared);
    }
}
