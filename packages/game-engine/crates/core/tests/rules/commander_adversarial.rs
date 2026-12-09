//! Independent black-box evidence for Commander casting/return continuations.
//! Actions use player-facing handles; physical IDs are trusted assertions only.
use crate::support::visible_controller;
use crate::support::{action_scenario, complete, input, observe, replay_equal, request, settle};
use mtg_contracts::{Color, Quantity};
use mtg_core::*;

fn visible(game: &Game, player: PlayerId, owner: PlayerId, zone: Zone) -> ObjectHandle {
    observe(game, player)
        .view
        .objects
        .into_iter()
        .find(|object| object.owner == owner && object.zone == zone)
        .expect("missing visible object")
        .handle
}
fn activate(game: &mut Game, player: PlayerId) {
    let land = observe(game, player)
        .view
        .objects
        .into_iter()
        .find(|object| {
            visible_controller(object) == player
                && object.zone == Zone::Battlefield
                && !object.tapped
                && object.oracle_id != "cfb756dd-6fe1-430a-8f04-8b10cac62a86"
        })
        .expect("missing untapped land")
        .handle;
    input(game, game.next_test_viewer_decision().activate_mana(land));
}
fn finish_mana(game: &mut Game, undo_mana: bool) {
    input(
        game,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: undo_mana,
            },
        },
    );
}
fn cast_first(game: &mut Game) {
    let card = visible(
        game,
        PlayerId(0),
        PlayerId(0),
        Zone::Command { owner: PlayerId(0) },
    );
    input(
        game,
        game.next_test_viewer_decision().select(Candidate::Action {
            action: Action::Cast { card },
        }),
    );
    let Decision {
        shape: Shape::Pay { cost, .. },
        reason: Reason::Mana { .. },
        ..
    } = request(game).1
    else {
        panic!()
    };
    assert_eq!(cost.generic, Quantity::zero());
    assert_eq!(cost.colored, vec![Color::W]);
    activate(game, PlayerId(0));
    finish_mana(game, true);
    for _ in 0..4 {
        input(
            game,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
    }
    assert_eq!(
        game.zone(game.object_id(CardId(0)).unwrap()),
        Some(Zone::Battlefield)
    );
    assert_eq!(
        game.commander_ledger().tax(CardId(0), PlayerId(0)).unwrap(),
        Quantity::from(2)
    );
}
fn bounce_to_choice(game: &mut Game) {
    assert_eq!(request(game).0, PlayerId(0));
    input(
        game,
        Answer::Pick {
            picks: vec![vec![0]],
        },
    );
    assert_eq!(request(game).0, PlayerId(1));
    activate(game, PlayerId(1));
    let card = visible(
        game,
        PlayerId(1),
        PlayerId(1),
        Zone::Hand { owner: PlayerId(1) },
    );
    input(
        game,
        game.next_test_viewer_decision().select(Candidate::Action {
            action: Action::Cast { card },
        }),
    );
    let found @ Decision {
        reason: Reason::Targets { .. },
        ..
    } = request(game).1
    else {
        panic!()
    };
    let candidates = found.objects_offered();
    assert_eq!(candidates.len(), 1);
    input(game, game.next_test_viewer_decision().targets(candidates));
    finish_mana(game, true);
    for _ in 0..4 {
        input(
            game,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
    }
    assert!(matches!(
        request(game),
        (
            PlayerId(0),
            Decision {
                reason: Reason::CommanderReturn {
                    destination: Zone::Hand { owner: PlayerId(0) },
                    ..
                },
                ..
            }
        )
    ));
}
fn pass_until(game: &mut Game, wanted: fn(&Decision<Viewer>) -> bool) {
    for _ in 0..40 {
        let req = request(game).1;
        if wanted(&req) {
            return;
        }
        assert!(matches!(
            req,
            Decision {
                reason: Reason::Priority,
                ..
            }
        ));
        input(
            game,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
    }
    panic!("expected request not reached")
}

#[test]
fn departure_invalidates_accepted_return_receipt_and_never_resurrects_owner_objects() {
    for config in [
        ScenarioConfig::command_casting(),
        ScenarioConfig::commander_exile(),
    ] {
        let prepared = action_scenario(config.clone());
        let mut game = Game::new(prepared.clone());
        if config == ScenarioConfig::command_casting() {
            cast_first(&mut game);
            bounce_to_choice(&mut game);
        } else {
            game.concede(PlayerId(1)).unwrap();
            assert!(matches!(settle(&mut game), Advance::AwaitingDecision(_)));
        }
        let (owner, req) = request(&game);
        assert_eq!(owner, PlayerId(0));
        assert!(matches!(
            req,
            Decision {
                reason: Reason::CommanderReturn { .. },
                ..
            }
        ));
        let QueryValue::Validated(receipt) = complete(
            &game,
            game.check_player_response(
                owner,
                req.id.clone(),
                game.next_test_viewer_decision().select(Candidate::Flag {
                    flag: Flag::CommandZone,
                }),
                Budget::new(0),
            ),
        ) else {
            panic!()
        };
        game.concede(owner).unwrap();
        assert!(game.submit(receipt).is_err());
        assert!(matches!(settle(&mut game), Advance::AwaitingDecision(_)));
        assert!(game.object_id(CardId(0)).is_none());
        assert_eq!(
            game.commander_ledger().history(CardId(0)).unwrap().owner,
            owner
        );
        replay_equal(&game, &prepared, TraceMode::Detailed);
    }
}

#[test]
fn lethal_damage_graveyard_return_uses_a_separate_wave_and_decline_is_one_shot() {
    let prepared = action_scenario(ScenarioConfig::commander_lifecycle());
    let mut game = Game::new(prepared.clone());
    pass_until(&mut game, |r| {
        matches!(
            r,
            Decision {
                reason: Reason::Attackers,
                ..
            }
        )
    });
    let found @ Decision {
        reason: Reason::Attackers,
        ..
    } = request(&game).1
    else {
        panic!()
    };
    let candidates = found.subjects();
    assert_eq!(candidates.len(), 1);
    {
        let selected_answer = game
            .next_test_viewer_decision()
            .attack(vec![(candidates[0].clone(), PlayerId(1))]);
        input(&mut game, selected_answer)
    };
    pass_until(&mut game, |r| {
        matches!(
            r,
            Decision {
                reason: Reason::Blockers,
                ..
            }
        )
    });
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
    pass_until(&mut game, |r| {
        matches!(
            r,
            Decision {
                reason: Reason::CommanderReturn { .. },
                ..
            }
        )
    });
    assert_eq!(
        game.zone(game.object_id(CardId(0)).unwrap()),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    assert_eq!(
        game.zone(game.object_id(CardId(14)).unwrap()),
        Some(Zone::Graveyard { owner: PlayerId(1) })
    );
    assert_eq!(game.object_id(CardId(0)).unwrap().incarnation, 1);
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
        assert_eq!(
            branch.object_id(CardId(0)).unwrap().incarnation,
            if to_command { 2 } else { 1 }
        );
        activate(&mut branch, PlayerId(0));
        assert!(matches!(
            request(&branch).1,
            Decision {
                reason: Reason::Priority,
                ..
            }
        ));
        assert_eq!(
            branch
                .commander_ledger()
                .tax(CardId(0), PlayerId(0))
                .unwrap(),
            Quantity::zero()
        );
        replay_equal(&branch, &prepared, TraceMode::Detailed);
    }
}
