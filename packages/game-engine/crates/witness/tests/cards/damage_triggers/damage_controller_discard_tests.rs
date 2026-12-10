//! Source-lowered Locke Cole: draw before private controller discard and hidden commander draw replacement.
use super::*;
use mtg_witness::{check, exec, record, setup};

const ISAMARU: &str = "cfb756dd-6fe1-430a-8f04-8b10cac62a86";
const LOCKE: &str = record!("bdcb7aed-3595-4c7e-b9da-543e92de919a");

fn game(commander: bool) -> Game {
    let g = setup(
        &[LOCKE],
        &format!(
            "any; profile=damage-controller-discard-domain-witness; unstarted; 2>0B Locke Cole; 0H Swamp; 1H Forest{}; libs Swamp*3",
            if commander {
                "; 0L! Isamaru, Hound of Konda"
            } else {
                ""
            }
        ),
    );
    let def = g.definition(CardId(0)).unwrap();
    assert!(
        def.capabilities
            .contains(&Capability::DamageControllerDiscardV1)
    );
    if let Some(ex) = FixtureCatalog::Witness
        .get()
        .definition_by_oracle_id(&def.oracle_id)
    {
        assert_eq!(ex, def);
    }
    g
}

pub(super) fn settle(g: &mut Game) -> Decision<Rules> {
    for _ in 0..500 {
        match g.advance(Budget::new(1)) {
            Advance::AwaitingDecision(r) => return r,
            Advance::Suspended { .. } => (),
            o => panic!("step witness at {:?}: {o:?}", g.state.rules.frame),
        }
    }
    panic!("step witness budget")
}

pub(super) fn answer(g: &mut Game, response: Answer) {
    let r = settle(g);
    g.reply(&r, response);
}

fn to_resolution(g: &mut Game) -> Decision<Rules> {
    exec(g, "atk 0->1");
    g.pass_until(|g, d| !g.state.rules.stack.is_empty() && d.reason == Reason::Priority);
    exec(g, &format!("pass {}", g.live_players().len()));
    settle(g)
}

#[test]
fn damage_controller_discard_draws_before_private_choice_and_commander_replacement() {
    let mut g = game(false);
    let r = to_resolution(&mut g);
    assert!(
        matches!(r, Decision { player: PlayerId(0), reason: Reason::ResolveDiscard, .. } if r.required_count() == 1)
    );
    check(&g, "life 0=42; life 1=38; hand 0=2; hand 1=1; lib 0=2");
    assert!(
        matches!(g.state.rules.frames.first(), Some(Frame::Resolve { frame }) if frame.cursor == 1 && matches!(frame.outcomes.as_slice(), [InstructionOutcome::Drawn { player: PlayerId(0), failed: false, movement: Some(_) }]))
    );

    let own = g.observe_seat(0).decision.unwrap();
    assert!(matches!(own.reason, Reason::ResolveDiscard) && g.observe_seat(1).decision.is_none());
    let cands = own.objects_offered();
    assert!(
        cands.len() == 2
            && cands.iter().all(|h| g
                .current(g.resolve_handle(PlayerId(0), h).unwrap())
                .unwrap()
                .zone
                == Zone::Hand { owner: PlayerId(0) })
    );
    let chosen = cands
        .iter()
        .find(|h| g.resolve_handle(PlayerId(0), h).unwrap().card == CardId(1))
        .unwrap()
        .clone();
    let (obj, foreign) = (
        g.object_id(CardId(1)).unwrap(),
        g.object_id(CardId(2)).unwrap(),
    );
    let (state, trace) = (g.state.clone(), g.trace.clone());
    for (p, id, card) in [
        (PlayerId(1), r.id, obj),
        (PlayerId(0), r.id.wrapping_add(1), obj),
        (PlayerId(0), r.id, foreign),
    ] {
        assert!(
            g.respond(p, id, g.next_test_decision().pick_objects(vec![card]))
                .is_err()
        );
    }
    let foreign_h = g.handle_for(PlayerId(1), foreign).unwrap();
    assert!(matches!(
        g.check_player_response(
            PlayerId(0),
            own.id.clone(),
            g.next_test_viewer_decision().pick_objects(vec![foreign_h]),
            Budget::unlimited()
        ),
        QueryResult::Rejected(_)
    ));
    assert!(g.state == state && g.trace == trace);
    let QueryResult::Complete(QueryValue::Validated(receipt)) = g.check_player_response(
        PlayerId(0),
        own.id.clone(),
        g.next_test_viewer_decision().pick_objects(vec![chosen]),
        Budget::unlimited(),
    ) else {
        panic!("valid discard")
    };
    g.submit(receipt).unwrap();
    for _ in 0..8 {
        let _ = g.advance(Budget::new(1));
        if matches!(g.state.rules.frame, Frame::Resolve { ref frame } if frame.cursor == 2) {
            break;
        }
    }
    assert!(matches!(g.state.rules.frame, Frame::Resolve { ref frame } if frame.cursor == 2));
    check(&g, "zone 1=G0");
    let _ = settle(&mut g);
    check(&g, "stack=0; hand 0=1; hand 1=1");
    assert!(g.is_live(PlayerId(0)));

    // Hidden commander draw replacement resumes cleanly at ResolveDiscard for both CommandZone and Destination.
    for to_cmd in [false, true] {
        let mut g = game(true);
        exec(&mut g, "atk 0->1");
        g.pass_until(|g, d| !g.state.rules.stack.is_empty() && d.reason == Reason::Priority);
        let rev = g.next_test_decision().id;
        let n = g.live_players().len();
        exec(&mut g, &format!("pass {n}"));
        assert!(matches!(
            settle(&mut g),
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
        assert!((0..4).all(|v| {
            g.observe_seat(v)
                .view
                .objects
                .iter()
                .all(|o| o.oracle_id != ISAMARU)
        }));
        let next = g.state.rules.libraries[&PlayerId(0)][1];
        let ans = g.next_test_decision().select(Candidate::Flag {
            flag: if to_cmd {
                Flag::CommandZone
            } else {
                Flag::Destination
            },
        });
        answer(&mut g, ans);
        assert!(matches!(
            settle(&mut g),
            Decision {
                player: PlayerId(0),
                reason: Reason::ResolveDiscard,
                ..
            }
        ));
        assert!(
            matches!(g.state.rules.frames.first(), Some(Frame::Resolve { frame }) if frame.cursor == 1)
        );
        assert!(
            g.state.rules.libraries[&PlayerId(0)].first() == Some(&next)
                && g.state.rules.libraries[&PlayerId(0)].len() == 3
                && g.hand_cards(0).len() == if to_cmd { 1 } else { 2 }
        );
        let ans = g
            .next_test_decision()
            .pick_objects(vec![g.object_id(CardId(1)).unwrap()]);
        answer(&mut g, ans);
        let _ = settle(&mut g);
        check(
            &g,
            &format!(
                "stack=0; zone 3={}; hand 0={}",
                if to_cmd { "C0" } else { "H0" },
                usize::from(!to_cmd)
            ),
        );
        assert!(
            g.state.rules.libraries[&PlayerId(0)].first() == Some(&next)
                && g.replay_journal()
                    .decisions
                    .iter()
                    .filter(|i| i.decision_id == rev)
                    .count()
                    == 1
        );
    }
}
