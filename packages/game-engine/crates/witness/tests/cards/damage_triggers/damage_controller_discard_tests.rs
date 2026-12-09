//! Complete source-lowered Locke Cole: ordinary draw then mandatory private
//! controller discard, with one frozen invocation controller throughout.
use super::*;
use mtg_witness::{check, exec, record, setup};
const ISAMARU: &str = "cfb756dd-6fe1-430a-8f04-8b10cac62a86";
const LOCKE: &str = record!("bdcb7aed-3595-4c7e-b9da-543e92de919a");

fn game(commander: bool) -> Game {
    let commander = if commander {
        "; 0L! Isamaru, Hound of Konda"
    } else {
        ""
    };
    let game = setup(
        &[LOCKE],
        &format!(
            "any; profile=damage-controller-discard-domain-witness; unstarted; 2>0B Locke Cole; 0H Swamp; 1H Forest{commander}; libs Swamp*3"
        ),
    );
    assert!(
        game.definition(CardId(0))
            .unwrap()
            .capabilities
            .contains(&Capability::DamageControllerDiscardV1)
    );
    if let Some(existing) = FixtureCatalog::Witness
        .get()
        .definition_by_oracle_id(&game.definition(CardId(0)).unwrap().oracle_id)
    {
        assert_eq!(existing, game.definition(CardId(0)).unwrap());
    }
    game
}
pub(super) fn settle(g: &mut Game) -> Decision<Rules> {
    for _ in 0..500 {
        match g.advance(Budget::new(1)) {
            Advance::AwaitingDecision(r) => return r,
            Advance::Suspended { .. } => (),
            other => panic!("step witness at {:?}: {other:?}", g.state.rules.frame),
        }
    }
    panic!("step witness budget")
}
pub(super) fn answer(g: &mut Game, response: Answer) {
    let r = settle(g);
    g.reply(&r, response);
}
fn placed(g: &mut Game) {
    exec(g, "atk 0->1");
    g.pass_until(|game, d| !game.state.rules.stack.is_empty() && d.reason == Reason::Priority);
}

fn begin_resolution(g: &mut Game) -> Decision<Rules> {
    exec(g, &format!("pass {}", g.live_players().len()));
    settle(g)
}

fn discard(g: &mut Game) -> Decision<Rules> {
    placed(g);
    let r = begin_resolution(g);
    assert!(matches!(
        r,
        Decision {player:PlayerId(0),reason:Reason::ResolveDiscard,..} if r.required_count()==1
    ));
    r
}
fn finish(g: &mut Game) {
    let _ = settle(g);
    assert!(g.state.rules.stack.is_empty());
}
fn finish_discard_instruction(g: &mut Game) {
    for _ in 0..8 {
        let _ = g.advance(Budget::new(1));
        if matches!(g.state.rules.frame, Frame::Resolve { ref frame } if frame.cursor == 2) {
            return;
        }
    }
    panic!("discard did not reach its instruction boundary");
}

#[test]
fn damage_controller_discard_draws_before_private_controller_choice() {
    let mut g = game(false);
    let r = discard(&mut g);
    assert_eq!(g.state.rules.libraries[&PlayerId(0)].len(), 2);
    // Complete source includes lifelink: its actual two combat damage
    // gains two life before the triggered draw/discard program resolves.
    check(&g, "life 0=42; life 1=38");
    assert_eq!(g.hand_cards(0).len(), 2);
    assert_eq!(g.hand_cards(1).len(), 1);
    assert!(
        matches!(g.state.rules.frames.first(),Some(Frame::Resolve {frame}) if frame.cursor==1 && matches!(frame.outcomes.as_slice(),[InstructionOutcome::Drawn {player:PlayerId(0),failed:false,movement:Some(_)}]))
    );

    let own = g.observe_seat(0).decision.unwrap();
    let found @ Decision {
        reason: Reason::ResolveDiscard,
        ..
    } = &own
    else {
        panic!("controller discard");
    };
    let candidates = found.objects_offered();
    assert_eq!(candidates.len(), 2);
    assert!(g.observe_seat(1).decision.is_none());
    let chosen = candidates
        .iter()
        .find(|h| g.resolve_handle(PlayerId(0), h).unwrap().card == CardId(1))
        .unwrap()
        .clone();
    for h in candidates {
        let object = g.resolve_handle(PlayerId(0), &h).unwrap();
        assert_eq!(
            g.current(object).unwrap().zone,
            Zone::Hand { owner: PlayerId(0) }
        );
    }
    let object = g.object_id(CardId(1)).unwrap();
    let foreign = g.object_id(CardId(2)).unwrap();
    let state = g.state.clone();
    let trace = g.trace.clone();
    for (player, decision, card) in [
        (PlayerId(1), r.id, object),
        (PlayerId(0), r.id.wrapping_add(1), object),
        (PlayerId(0), r.id, foreign),
    ] {
        assert!(
            g.respond(
                player,
                decision,
                g.next_test_decision().pick_objects(vec![card])
            )
            .is_err()
        );
    }
    let foreign_handle = g.handle_for(PlayerId(1), foreign).unwrap();
    assert!(matches!(
        g.check_player_response(
            PlayerId(0),
            own.id.clone(),
            g.next_test_viewer_decision()
                .pick_objects(vec![foreign_handle]),
            Budget::unlimited()
        ),
        QueryResult::Rejected(_)
    ));
    assert_eq!(g.state, state);
    assert_eq!(g.trace, trace);
    let QueryResult::Complete(QueryValue::Validated(receipt)) = g.check_player_response(
        PlayerId(0),
        own.id.clone(),
        g.next_test_viewer_decision().pick_objects(vec![chosen]),
        Budget::unlimited(),
    ) else {
        panic!("valid controller discard");
    };
    g.submit(receipt).unwrap();

    finish_discard_instruction(&mut g);
    assert_eq!(
        g.state.rules.objects[&CardId(1)].zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );

    finish(&mut g);
    assert_eq!(g.hand_cards(0).len(), 1);
    assert_eq!(g.hand_cards(1).len(), 1);
    assert!(g.is_live(PlayerId(0)));
}
#[test]
fn damage_controller_discard_hidden_commander_draw_replacement_resumes_at_discard() {
    for to_command in [false, true] {
        let mut g = game(true);
        placed(&mut g);
        let return_revision = g.next_test_decision().id;
        assert!(matches!(
            begin_resolution(&mut g),
            Decision {
                player: PlayerId(0),
                reason: Reason::CommanderReturn {
                    destination: Zone::Hand { owner: PlayerId(0) },
                    ..
                },
                ..
            }
        ));
        assert!(matches!(
            g.observe_seat(0).decision,
            Some(Decision {
                reason: Reason::CommanderReturn { object: None, .. },
                ..
            })
        ));
        for viewer in 0..4 {
            assert!(
                !g.observe_seat(viewer)
                    .view
                    .objects
                    .iter()
                    .any(|o| o.oracle_id == ISAMARU)
            );
        }
        let next = g.state.rules.libraries[&PlayerId(0)][1];

        {
            let selected_answer = g.next_test_decision().select(Candidate::Flag {
                flag: if to_command {
                    Flag::CommandZone
                } else {
                    Flag::Destination
                },
            });
            answer(&mut g, selected_answer)
        };
        assert!(matches!(
            settle(&mut g),
            Decision {
                player: PlayerId(0),
                reason: Reason::ResolveDiscard,
                ..
            }
        ));
        assert!(
            matches!(g.state.rules.frames.first(),Some(Frame::Resolve {frame}) if frame.cursor==1)
        );
        assert_eq!(g.state.rules.libraries[&PlayerId(0)].first(), Some(&next));
        assert_eq!(g.state.rules.libraries[&PlayerId(0)].len(), 3);
        assert_eq!(g.hand_cards(0).len(), if to_command { 1 } else { 2 });

        let object = g.object_id(CardId(1)).unwrap();
        {
            let selected_answer = g.next_test_decision().pick_objects(vec![object]);
            answer(&mut g, selected_answer)
        };
        finish(&mut g);
        assert_eq!(
            g.state.rules.objects[&CardId(3)].zone,
            if to_command {
                Zone::Command { owner: PlayerId(0) }
            } else {
                Zone::Hand { owner: PlayerId(0) }
            }
        );
        assert_eq!(g.state.rules.libraries[&PlayerId(0)].first(), Some(&next));
        assert_eq!(g.hand_cards(0).len(), usize::from(!to_command));
        assert_eq!(
            g.replay_journal()
                .decisions
                .iter()
                .filter(|i| i.decision_id == return_revision)
                .count(),
            1
        );
    }
}
