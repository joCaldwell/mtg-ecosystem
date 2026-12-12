//! CR 101.4, 115.3, 121.2c, 205.3m, 608.2b–e, 700.2d: grouped destruction, creature-type choice, RL/policy integration, Kwain rejection.
use mtg_contracts::kir::{CreatureType, ValueKind};
use mtg_core::testkit::*;
use mtg_observe::action::{Composer, STOP, Step};
use mtg_sim::policy::{Policy, Strategy};
use mtg_witness::{exec, record as r7, setup};

const DECIMATE: &str = r7!("a4e5693f-12a0-451e-818d-d6efc7b4ed25");
const ORNITHOPTER: &str = r7!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
const DISTANT_MELODY: &str = r7!("ac6c5852-71c7-4f19-8c87-ccb345052862");
const KWAIN: &str = r7!("ce6a85b5-e249-4582-a6be-ce200da5fd53");

#[test]
fn decimate_grouped_destruction_and_distant_melody_type_choice_rl_and_policy() {
    // Decimate: destroys all 4 targets or remaining 3 legal targets in one Simultaneous batch.
    for (bounce, destroyed) in [(false, 4), (true, 3)] {
        let mut g = setup(
            &[DECIMATE, ORNITHOPTER],
            "any; profile=decimate-witness; unstarted; 0H Decimate; 0B Mountain; 0B Forest*3; 1B Ornithopter; 1B Grizzly Bears; 1B Glorious Anthem; 1B Forest; 0H Unsummon; 0B Island; libs Island*2",
        );
        exec(
            &mut g,
            if bounce {
                "cast 0; t 5 | 6 | 7 | 8; pay 1..=4; cast 9; t 6; pay 10; settle; recover"
            } else {
                "cast 0; t 5 | 6 | 7 | 8; pay 1..=4; settle; recover"
            },
        );
        for id in 5..=8 {
            assert_eq!(
                g.card_zone(id),
                Some(if id == 6 && bounce {
                    Zone::Hand { owner: PlayerId(1) }
                } else {
                    Zone::Graveyard { owner: PlayerId(1) }
                })
            );
        }
        assert!(g.trace().records.iter().any(|e| matches!(&e.record, EvidenceRecord::Batch { batch }
            if matches!(&batch.group, EventGroup::Simultaneous { occurrences }
                if occurrences.len() == destroyed && occurrences.iter().all(|o| matches!(o, ProposedEvent::DestroyPermanent { .. }))))));
    }

    // Distant Melody: resolution CreatureType choice, Develop policy picks Bear, RL Composer/encode covers final page.
    let mut g = setup(
        &[DISTANT_MELODY],
        "any; 0H Distant Melody; 0B Island*4; 0B Grizzly Bears*2; 1B Grizzly Bears; libs Forest*3",
    );
    let cat = g.prepared.catalog.clone();
    exec(&mut g, "cast 0; pay 1..=4; to_choice; recover");
    let choice = g.next_test_decision();
    assert_eq!(
        (choice.player, &choice.reason),
        (
            PlayerId(0),
            &Reason::ChooseValue {
                kind: ValueKind::CreatureType
            }
        )
    );
    let obs = g.observe_seat(0);
    let dec = obs.decision.as_ref().unwrap();
    let bear = Candidate::CreatureType {
        kind: CreatureType::from_name("Bear").unwrap(),
    };
    let ans = Strategy::new(&cat, Policy::Develop, [0; 4])
        .choose_with_game(&obs, &g)
        .unwrap();
    assert!(
        ans == dec.pick_one(&bear).unwrap()
            && Strategy::new(&cat, Policy::Develop, [0; 4])
                .choose(&obs)
                .unwrap()
                == ans
    );
    let last = dec.candidates.len() - 1;
    let mut actions = vec![STOP; last / STOP];
    let Step::Choose(choices) = Composer::compose(dec, &actions, None).unwrap() else {
        panic!("final page")
    };
    let observer = mtg_observe::catalog::ObservationCatalog::new(cat.clone());
    let row = mtg_observe::encode(&observer, &obs, actions.len(), &choices, true).unwrap();
    let Candidate::CreatureType { kind } = &dec.candidates[last] else {
        panic!("creature type")
    };
    assert!(row.cand[last % STOP][3] == i32::from(kind.index()) && row.ptr_mask[STOP] == 0);
    actions.push(last % STOP);
    let Step::Answer(rl_ans) = Composer::compose(dec, &actions, None).unwrap() else {
        panic!("answer")
    };
    assert_eq!(rl_ans, dec.pick_one(&dec.candidates[last]).unwrap());
    g.reply(&choice, ans);
    exec(&mut g, "settle; recover; chk hand 0=2");

    // Kwain rejects at block account; seeded Develop sim resolves Distant Melody and finishes with validated responses.
    let result = mtg_compiler::compile_frozen_witness(mtg_witness::CURRENT_MANIFEST, KWAIN);
    assert!(
        matches!(&result, mtg_compiler::CompileResult::Unsupported { path, reason }
        if path == "account" && reason == "account:player_result:unsupported_producer"),
        "{result:?}"
    );
    let mut g = Board::from_catalog((*cat).clone(), "lane2-policy-witness")
        .seed([47; 32])
        .hand(0, "Distant Melody")
        .battlefield_n(0, "Grizzly Bears", 2)
        .battlefield_n(0, "Island", 4)
        .libraries("Island", 3)
        .game(TraceMode::Detailed);
    let (mut seen_type, mut resolved, mut pol) =
        (false, false, Strategy::new(&cat, Policy::Develop, [0; 4]));
    for _ in 0..512 {
        let boundary = match Driver::settle(&mut g, 1024) {
            Advance::AwaitingDecision(d) => d,
            Advance::Finished { .. } | Advance::Draw if resolved => return,
            o => panic!("unexpected {o:?}"),
        };
        if !resolved && seen_type && g.state.rules.stack.is_empty() {
            let draws: Vec<_> = g.trace().records.iter().filter_map(|e| match &e.record {
                EvidenceRecord::Batch { batch } => match batch.cause {
                    BatchCause::InstructionDraw { source: Some(s), player, .. } if s.card == CardId(0) && matches!(batch.occurrences.as_slice(), [r] if matches!(r.proposed, ProposedEvent::DrawAttempt { player: a, .. } if a == player) && r.actual.movement.is_some()) => Some(player),
                    _ => None,
                },
                _ => None,
            }).collect();
            assert_eq!(draws, vec![PlayerId(0); 2]);
            resolved = true;
        }
        let obs = g.observe_seat(boundary.player.0);
        let ans = pol.choose_with_game(&obs, &g).unwrap();
        if boundary.reason
            == (Reason::ChooseValue {
                kind: ValueKind::CreatureType,
            })
        {
            seen_type = true;
        }
        let req = obs.decision.unwrap();
        let QueryResult::Complete(QueryValue::Validated(resp)) =
            g.check_player_response(req.player, req.id, ans, Budget::unlimited())
        else {
            panic!("invalid policy response")
        };
        g.submit(resp).unwrap();
    }
    panic!("sim did not finish within 512 decisions");
}
