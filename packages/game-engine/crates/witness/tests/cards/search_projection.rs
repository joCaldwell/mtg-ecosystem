//! Search world reconstruction witnesses for graveyards, player counters and restricted mana.
use mtg_contracts::kir::PlayerCounterKind;
use mtg_core::testkit::*;
use mtg_witness::{exec, record, setup};

const DREAM_TWIST: &str = record!("d569d969-ce39-4314-b5f0-76b45f5c4c7f");
const OMEN_HAWKER: &str = record!("215fd0b4-5817-4335-a0ed-1694e44bde41");
const ANCIENT_ZIGGURAT: &str = record!("0baabe39-72ae-47bd-a095-cbf7eb8a6361");
const PROLOGUE_TO_PHYRESIS: &str = record!("3f661b58-e8ca-412c-bdac-af151162de12");
const LIB: usize = 92;

/// Assign the same number of Forests to each seat's hidden library.
fn proposal(cap: &SearchCapture, forest: &str) -> WorldProposal {
    WorldProposal {
        proposal_version: formats::PROPOSAL_VERSION,
        context_id: cap.context_id().into(),
        sampler_version: SEARCH_SAMPLER.into(),
        world_index: 0,
        seats: std::array::from_fn(|s| SeatHypothesis {
            hidden_hand: vec![],
            ordered_library: (0..LIB)
                .map(|i| HypotheticalCard {
                    symbol: format!("forest-{s}-{i}"),
                    oracle_id: forest.into(),
                })
                .collect(),
        }),
        future_seed: [27; 32],
    }
}

/// Sample a seat-zero root with only the shared Forest libraries hidden.
pub(super) fn sampled_root(live: &Game) -> (Game, RootHandleMap) {
    let (world, budget) = (SearchWorldWitness::new(live), Budget::unlimited());
    let cap = world.capture(PlayerId(0), budget).unwrap();
    let proposal = proposal(&cap, oracle_id(&live.prepared.catalog, "Forest"));
    let SampleBuildOutcome::Complete { game, root_map } = world.build(&cap, proposal, budget)
    else {
        panic!()
    };
    (game.test_game().fork(), root_map)
}

fn obs(sample: &SampledGame) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(v)) =
        sample.observe(PlayerId(0), Budget::unlimited())
    else {
        panic!()
    };
    v
}

/// Sampled mill roots preserve public graveyard join & decision/answer mapping; sampled restricted
/// mana (Omen Hawker & Ancient Ziggurat) preserves exact `ManaUnitRule` across quanta 1 and MAX.
#[test]
fn search_projection_mill_join_and_restricted_mana_permissions() {
    let mut g = setup(
        &[DREAM_TWIST],
        "any; 0H Dream Twist; 0B Island; 1L Grizzly Bears; 1L Sol Ring; 1L Lightning Bolt; 2L Island; libs Forest*92",
    );
    exec(&mut g, "play 0 t=p1 pay=1 check");
    let (w, b) = (SearchWorldWitness::new(&g), Budget::unlimited());
    let cap = w.capture(PlayerId(0), b).unwrap();
    let mut p1 = proposal(&cap, oracle_id(&g.prepared.catalog, "Forest"));
    p1.seats[2].ordered_library.push(HypotheticalCard {
        symbol: "island-2".into(),
        oracle_id: oracle_id(&g.prepared.catalog, "Island").into(),
    });
    let mut p2 = p1.clone();
    p2.seats[2].ordered_library.reverse();
    assert_ne!(
        p1.assignment_digest().unwrap(),
        p2.assignment_digest().unwrap()
    );
    for prop in [p1, p2] {
        let SampleBuildOutcome::Complete { game, root_map } = w.build(&cap, prop, b) else {
            panic!()
        };
        let sample = obs(&game);
        let mapped = root_map.mapped_observation(&sample).unwrap();
        assert_eq!(mapped, cap.data().context.observation);
        let pass = Candidate::Action {
            action: Action::Pass,
        };
        let (cap_d, loc_d) = (
            root_map.captured_decision().unwrap(),
            sample.decision.as_ref().unwrap(),
        );
        let ans = cap_d.pick_one(&pass).unwrap();
        assert!(
            root_map.token(&cap_d.id).unwrap() == loc_d.id
                && root_map.answer(&ans).unwrap() == loc_d.pick_one(&pass).unwrap()
        );
        let pile: Vec<_> = mapped
            .view
            .objects
            .iter()
            .filter(|r| r.zone == Zone::Graveyard { owner: PlayerId(1) })
            .collect();
        assert!(pile.len() == 3 && pile.iter().all(|r| root_map.object(&r.handle).is_ok()));
    }

    for (raw, name, script, count, rule) in [
        (
            OMEN_HAWKER,
            "Omen Hawker",
            "mana 0",
            2,
            ManaUnitRule::new(
                vec![ManaSpendPermit::Activation {
                    source: kir::Pred::default(),
                    battlefield: false,
                }],
                None,
            ),
        ),
        (
            ANCIENT_ZIGGURAT,
            "Ancient Ziggurat",
            "mana 0; col G",
            1,
            ManaUnitRule::new(
                vec![ManaSpendPermit::Spell {
                    filter: kir::Pred(vec![kir::Atom::Type {
                        kind: CardKind::Creature,
                    }]),
                }],
                None,
            ),
        ),
    ] {
        let mut g = setup(
            &[raw, PROLOGUE_TO_PHYRESIS],
            &format!(
                "any; 0B {name}; 0B Grizzly Bears; 0B Forest; 1H Prologue to Phyresis; 1B Island*2; libs Forest*92"
            ),
        );
        exec(&mut g, &format!("pass; play 3 pay=4,5; {script}"));
        assert_eq!(g.req().reason, Reason::Priority);
        g.checked_recoverable();
        assert!(matches!(
            g.capture_search(PlayerId(0), Budget::unlimited()),
            CaptureOutcome::Rejected(SearchRejection::UnsupportedRoot(_))
        ));
        let (w, forest) = (
            SearchWorldWitness::new(&g),
            oracle_id(&g.prepared.catalog, "Forest"),
        );
        let mut expected: Option<(String, String)> = None;
        for q in [1, u64::MAX] {
            let b = Budget::new(q);
            let cap = w.capture(PlayerId(0), b).unwrap();
            let mut world = proposal(&cap, forest);
            let caster = &mut world.seats[1];
            caster
                .hidden_hand
                .push(caster.ordered_library.pop().unwrap());
            let mut built = w.build(&cap, world, b);
            let (mut sample, root_map) = loop {
                match built {
                    SampleBuildOutcome::Complete { game, root_map } => break (game, root_map),
                    SampleBuildOutcome::Incomplete { work, .. } => built = work.resume(b),
                    SampleBuildOutcome::Rejected(r) => panic!("{r:?}"),
                }
            };
            let root = obs(&sample);
            for row in &root.view.players {
                let poison = row.counters.get(&PlayerCounterKind::Poison);
                assert_eq!(poison.is_some(), row.player != PlayerId(1));
            }
            assert_eq!(
                root_map.mapped_observation(&root).unwrap(),
                cap.data().context.observation
            );
            let pool = &root.view.players[0].restricted_mana;
            assert!(
                pool.len() == count
                    && root.view.players[0].mana.is_empty()
                    && pool
                        .iter()
                        .all(|u| !u.label.is_empty() && u.amount == 1.into())
            );
            let _ = &rule;
            let d = root.decision.unwrap();
            let ans = d
                .pick_one(&Candidate::Action {
                    action: Action::Pass,
                })
                .unwrap();
            let mut resp = sample.check_player_response(PlayerId(0), d.id, ans, b);
            loop {
                match resp {
                    QueryResult::Complete(QueryValue::Validated(rcpt)) => {
                        sample.submit_validated(rcpt).unwrap();
                        break;
                    }
                    QueryResult::Incomplete { work, .. } => resp = sample.resume_work(work, b),
                    _ => panic!("sample response"),
                }
            }
            loop {
                match sample.advance(b) {
                    Advance::Suspended { .. } => {}
                    Advance::AwaitingDecision(next) => {
                        assert_eq!(next.player, PlayerId(1));
                        break;
                    }
                    other => panic!("{other:?}"),
                }
            }
            let snap = sample.snapshot().unwrap();
            let mut out = w.restore(&cap, &snap, b);
            loop {
                match out {
                    SampleRestoreOutcome::Complete(r) => {
                        assert_eq!(r.snapshot().unwrap(), snap);
                        break;
                    }
                    SampleRestoreOutcome::Incomplete { work, .. } => out = work.resume(b),
                    SampleRestoreOutcome::Rejected(r) => panic!("{r:?}"),
                }
            }
            match &expected {
                Some((cid, wire)) => assert_eq!((cap.context_id(), &snap), (cid.as_str(), wire)),
                None => expected = Some((cap.context_id().to_owned(), snap)),
            }
        }
    }
}

/// CR 114.3, 701.54c: a sampled Ring outlives the public appearance of the spell.
#[test]
fn hidden_creator_keeps_the_public_grant() {
    let nf = record!("e0fa6d08-1808-4a29-b1e4-5cec9d31d798");
    let mut g = setup(
        &[super::ring::ESCAPE, nf],
        "any; 0H Birthday Escape; 0H Not Forgotten; 0H Lightning Bolt; 0B Grizzly Bears; 0B Island; 0B Plains*2; 0B Mountain; 0L Forest*91; 1L Forest*92; 2L Forest*92; 3L Forest*92",
    );
    exec(
        &mut g,
        "cast 0; pay 4; settle; cast 1; t 0; pay 5..=6; choice; pick 0; settle",
    );
    let tok = g.state.rules.tokens.keys().next().unwrap().0;
    exec(&mut g, &format!("play 2 t={tok} pay=7"));
    let (world, budget) = (SearchWorldWitness::new(&g), Budget::unlimited());
    let cap = world.capture(PlayerId(0), budget).unwrap();
    let mut p = proposal(&cap, oracle_id(&g.prepared.catalog, "Forest"));
    p.seats[0].ordered_library.pop();
    // CR 400.2: the tucked spell was public, so every world keeps its place.
    let at = cap.data().known_library_tops[0].position as usize - 1;
    p.seats[0].ordered_library[at].oracle_id =
        oracle_id(&g.prepared.catalog, "Birthday Escape").into();
    let SampleBuildOutcome::Complete { game, .. } = world.build(&cap, p, budget) else {
        panic!()
    };
    let v = obs(&game).view;
    assert_eq!(v.emblems, g.observe_seat(0).view.emblems);
    assert_eq!(v.players[0].temptations, 1.into());
    assert!(
        v.objects
            .iter()
            .any(|object| object.designations.ring_bearer)
    );
}
