use super::*;
fn prepared() -> Prepared {
    Prepared::admit_pod(
        FixtureCatalog::Match.get().clone(),
        MatchConfig::for_profile("commander-foundations-v1", [0; 32], PlayerId(2)).unwrap(),
    )
    .unwrap()
}
fn answer(g: &mut Game, r: Decision<Rules>, response: Answer) {
    g.respond(r.player, r.id, response).unwrap();
}
fn take_round(g: &mut Game, take: bool) {
    for _ in 0..4 {
        let r = Driver::request(g, u64::MAX);
        assert!(matches!(
            r,
            Decision {
                reason: Reason::OpeningHand { .. },
                ..
            }
        ));
        answer(
            g,
            r,
            g.next_test_decision().select(Candidate::Flag {
                flag: if take { Flag::Mulligan } else { Flag::Keep },
            }),
        );
    }
}
/// CR 103.6: every live player is asked once; none acts here.
fn finish_opening_actions(g: &mut Game) {
    loop {
        let r = Driver::request(g, u64::MAX);
        if r.reason != Reason::OpeningHandAction {
            return;
        }
        let none = Answer::Pick {
            picks: vec![vec![]],
        };
        answer(g, r, none);
    }
}
fn hand(g: &Game, p: PlayerId) -> Vec<ObjectId> {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == (Zone::Hand { owner: p }))
        .map(|o| o.id)
        .collect()
}
#[test]
fn chacha_substreams_restart_at_zero_and_reject_legacy_or_overflow() {
    let mut random = MatchRandom::new([0; 32]);
    let stream = 1 << 56;
    assert!(random.word(0).is_err());
    // Independent OpenSSL ChaCha20 KAT: zero key, LE 64-bit block counter
    // followed by LE stream ID in the 16-byte IV.
    let first = random.word(stream).unwrap();
    assert_eq!(first, 0x7bba9cde);
    let mut copy: MatchRandom = strict_read(&canonical(&random).unwrap()).unwrap();
    assert_eq!(random.word(stream).unwrap(), copy.word(stream).unwrap());
    assert_eq!(random.word((1 << 56) | (3 << 48) | 17).unwrap(), 0xc30a88a5);
    assert_eq!(random.word(2 << 56).unwrap(), 0x374dc6c2);
    assert!(random.word((3 << 56) | (1 << 48)).is_err());
    assert_eq!(random.word(stream).unwrap(), first);
    random.open = Some(OpenStream {
        stream,
        word: u32::MAX,
    });
    let before = random.clone();
    assert!(random.word(stream).is_err());
    assert_eq!(random, before);
    assert_eq!(sample_shuffle_word(u32::MAX, 3), None);
    assert_eq!(sample_shuffle_word(u32::MAX - 1, 3), Some(2));
    assert_eq!(sample_shuffle_word(u32::MAX, 2), Some(1));
}
#[test]
fn setup_is_budget_partition_invariant_and_automatic_queries_reveal_nothing() {
    let p = prepared();
    let mut a = Game::new(p.clone());
    let mut b = a.fork();
    assert!(matches!(
        a.observe(PlayerId(0), Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::UnavailableDuringSetup)
    ));
    assert!(
        a.state
            .knowledge
            .visibility
            .iter()
            .all(|k| k.history_len == 0 && k.last_view.is_none() && k.history_digest.is_empty())
    );
    let req = Driver::request(&mut a, u64::MAX);
    let mut steps = 0;
    loop {
        match b.advance(Budget::new(1)) {
            Advance::AwaitingDecision(r) => {
                assert_eq!(r, req);
                break;
            }
            Advance::Suspended { .. } => {
                steps += 1;
                assert!(matches!(
                    b.observe(PlayerId(0), Budget::new(1)),
                    QueryResult::Rejected(QueryRejection::UnavailableDuringSetup)
                ));
                assert!(b.state.knowledge.visibility.iter().all(|k| {
                    k.history_len == 0 && k.last_view.is_none() && k.history_digest.is_empty()
                }));
            }
            x => panic!("{x:?}"),
        }
    }
    assert!(steps >= 419);
    assert_eq!(a.state, b.state);
    assert_eq!(a.trace, b.trace);
    assert_eq!(req.player, PlayerId(2));
    for seat in 0..4 {
        assert_eq!(hand(&a, PlayerId(seat)).len(), 7);
        assert_eq!(a.state.rules.libraries[&PlayerId(seat)].len(), 92);
    }
    let restored = Game::restore(p, &a.snapshot().unwrap()).unwrap();
    assert_eq!(restored.state, a.state);
}
#[test]
fn declarations_wait_for_all_free_paid_and_max_mulligans_use_ordered_bottoms() {
    let mut g = Game::new(prepared());
    let first = Driver::request(&mut g, u64::MAX);
    let old = g.state.rules.libraries.clone();
    let random = g.state.rules.match_state.as_ref().unwrap().random.clone();
    let original = hand(&g, PlayerId(2));
    {
        let selected_answer = g.next_test_decision().select(Candidate::Flag {
            flag: Flag::Mulligan,
        });
        answer(&mut g, first, selected_answer)
    };
    let next = Driver::request(&mut g, u64::MAX);
    assert_eq!(g.state.rules.libraries, old);
    assert_eq!(g.state.rules.match_state.as_ref().unwrap().random, random);
    assert_eq!(hand(&g, PlayerId(2)), original);
    assert_eq!(next.player, PlayerId(3));
    {
        let selected_answer = g.next_test_decision().select(Candidate::Flag {
            flag: Flag::Mulligan,
        });
        answer(&mut g, next, selected_answer)
    };
    for _ in 0..2 {
        let r = Driver::request(&mut g, u64::MAX);
        {
            let selected_answer = g.next_test_decision().select(Candidate::Flag {
                flag: Flag::Mulligan,
            });
            answer(&mut g, r, selected_answer)
        };
    }
    for taken in 1..=8 {
        let r = Driver::request(&mut g, u64::MAX);
        if taken == 1 {
            assert!(matches!(
                r,
                Decision {
                    reason: Reason::OpeningHand {
                        mulligans_taken: 1,
                        bottom_if_mulligan: 1,
                        ..
                    },
                    ..
                }
            ));
            {
                let selected_answer = g.next_test_decision().select(Candidate::Flag {
                    flag: Flag::Mulligan,
                });
                answer(&mut g, r, selected_answer)
            };
            for _ in 0..3 {
                let r = Driver::request(&mut g, u64::MAX);
                {
                    let selected_answer = g.next_test_decision().select(Candidate::Flag {
                        flag: Flag::Mulligan,
                    });
                    answer(&mut g, r, selected_answer)
                };
            }
        } else {
            for i in 0..4 {
                let r = if i == 0 {
                    r.clone()
                } else {
                    Driver::request(&mut g, u64::MAX)
                };
                let found @ Decision {
                    reason: Reason::BottomOpening,
                    ..
                } = &r
                else {
                    panic!("{r:?}")
                };
                let count = &found.required_count();
                let candidates = found.objects_offered();
                assert_eq!(*count, (taken - 1) as usize);
                let objects = candidates
                    .iter()
                    .rev()
                    .take(*count)
                    .copied()
                    .collect::<Vec<_>>();
                let player = r.player;
                {
                    let selected_answer = g.next_test_decision().order_objects(objects.clone());
                    answer(&mut g, r, selected_answer)
                };
                let _ = g.advance(Budget::new(1));
                let lib = &g.state.rules.libraries[&player];
                assert_eq!(
                    &lib[lib.len() - objects.len()..],
                    objects
                        .iter()
                        .map(|o| o.card)
                        .collect::<Vec<_>>()
                        .as_slice()
                );
                assert_eq!(hand(&g, player).len(), 8 - taken as usize);
            }
            if taken < 8 {
                take_round(&mut g, true);
            }
        }
    }
    finish_opening_actions(&mut g);
    let r = Driver::request(&mut g, u64::MAX);
    assert!(matches!(
        r,
        Decision {
            reason: Reason::Priority,
            ..
        }
    ));
    assert!(g.state.rules.match_state.as_ref().unwrap().setup.is_none());
    for seat in 0..4 {
        assert!(hand(&g, PlayerId(seat)).is_empty());
        assert_eq!(g.state.rules.libraries[&PlayerId(seat)].len(), 99);
    }
}
#[test]
fn setup_atomic_events_reject_wrong_phase_and_rehashed_rng_queue_order_forgeries() {
    let p = prepared();
    let mut g = Game::new(p.clone());
    let before = g.state.clone();
    let trace = g.trace.clone();
    assert!(
        g.commit(
            ProposedEvent::Setup {
                action: SetupAction::ShuffleWord {
                    player: PlayerId(0),
                    index: 98
                }
            },
            BatchCause::Setup
        )
        .is_err()
    );
    assert_eq!(g.state, before);
    assert_eq!(g.trace, trace);
    let _ = g.advance(Budget::new(3));
    let json = g.snapshot().unwrap();
    // Reject a well-formed stream from the wrong event at decode time, before replay.
    for forged in [(1u64 << 56) | (2 << 48) | 1, (2u64 << 56) | (2 << 48)] {
        let mut raw: serde_json::Value = serde_json::from_str(&json).unwrap();
        raw["state"]["match_state"]["random"]["open"]["stream"] = forged.into();
        raw["state_sha256"] = digest(&raw["state"]).unwrap().into();
        assert_eq!(
            Game::read_snapshot(p.clone(), &canonical(&raw).unwrap())
                .err()
                .as_deref(),
            Some("snapshot random identity")
        );
    }
    for path in 0..6 {
        let mut raw: serde_json::Value = serde_json::from_str(&json).unwrap();
        match path {
            0 => raw["state"]["match_state"]["random"]["seed"][0] = 1.into(),
            1 => raw["state"]["match_state"]["random"]["open"]["word"] = 4.into(),
            2 => raw["state"]["match_state"]["setup"]["phase"]["index"] = 94.into(),
            3 => {
                raw["state"]["match_state"]["setup"]["phase"]["players"] =
                    serde_json::json!([3, 2, 0, 1])
            }
            4 => {
                let a = raw["state"]["libraries"]["2"][0].clone();
                raw["state"]["libraries"]["2"][0] = raw["state"]["libraries"]["2"][1].clone();
                raw["state"]["libraries"]["2"][1] = a;
            }
            _ => raw["state"]["match_state"]["setup"]["players"][0]["mulligans_taken"] = 1.into(),
        }
        raw["state_sha256"] = digest(&raw["state"]).unwrap().into();
        assert!(strict_read::<Snapshot>(&canonical(&raw).unwrap()).is_ok());
        assert!(
            Game::restore(p.clone(), &canonical(&raw).unwrap()).is_err(),
            "mutant{path}"
        );
    }
}
