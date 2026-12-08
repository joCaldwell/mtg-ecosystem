//! Source-only oracle tests for immutable Prepared ownership, not timing claims.
use super::*;

fn historical() -> Prepared {
    FixtureCatalog::Base.admit(ScenarioConfig::land_return())
}
fn admitted_match() -> Prepared {
    Prepared::admit_pod(
        FixtureCatalog::Match.get().clone(),
        MatchConfig::for_profile("commander-foundations-v1", [21; 32], PlayerId(0)).unwrap(),
    )
    .unwrap()
}

// Independently spell out ALL original derived-Clone Prepared fields. A new
// Prepared field must be accounted for here at compile time. Catalog was already
// shared in the frozen implementation; all other owned data are deeply copied.
// This is the old fork ownership oracle, NOT an alternate rules interpreter.
fn old_deep_owned_fork(game: &Game) -> Game {
    Game {
        committed: RulesTxn {
            sampled_history_origin: None,
            opening_library_sizes: game.opening_library_sizes,
            prepared: Arc::new(Prepared {
                match_source: game.prepared.match_source.clone(),
                catalog: Arc::clone(&game.prepared.catalog),
                catalog_digest: game.prepared.catalog_digest.clone(),
                config: game.prepared.config.clone(),
                profile_digest: game.prepared.profile_digest.clone(),
                stack_limit: game.prepared.stack_limit,
            }),
            definition_index: Arc::clone(&game.definition_index),
            state: game.state.clone(),
            trace: game.trace.clone(),
            cast_reversals: game.cast_reversals(),
            stream_buffer: Vec::new(),
            executor: Arc::new(()),
            priority_cache: Default::default(),
            state_token: Arc::new(()),
            in_rule_step: false,
            // The deep fork owns nothing derived: its first publication is complete.
            published: None,
            actual_journal: None,
            prospective_entry: None,
            step_first_batch: None,
            replacement_answers: Arc::new([]),
            replacement_request: None,
            quantity_log: vec![],
        },
    }
}
fn complete(game: &Game, mut value: QueryResult) -> QueryValue {
    for _ in 0..100_000 {
        match value {
            QueryResult::Complete(v) => return v,
            QueryResult::Incomplete { work, .. } => value = game.resume_work(work, Budget::new(1)),
            QueryResult::Rejected(e) => panic!("query rejected: {e:?}"),
        }
    }
    panic!("bounded query did not complete")
}
fn observation(game: &Game, viewer: PlayerId) -> Observation {
    match complete(game, game.observe(viewer, Budget::new(1))) {
        QueryValue::Observation(v) => v,
        _ => panic!("wrong query result"),
    }
}
fn full_equal(a: &Game, b: &Game) {
    assert_eq!(a.state, b.state);
    assert_eq!(a.trace, b.trace);
    assert_eq!(a.config(), b.config());
    assert_eq!(a.prepared.match_config(), b.prepared.match_config());
    assert_eq!(a.prepared.catalog_digest(), b.prepared.catalog_digest());
    assert_eq!(a.prepared.profile_digest(), b.prepared.profile_digest());
    // Full generic canonical State, independent of production history/digest
    // memoization. No fields, history rows, RNG or trace facts are projected out.
    let generic = canonical(&a.state).unwrap();
    assert_eq!(generic, canonical(&b.state).unwrap());
    assert_eq!(sha256(generic.as_bytes()), a.state_digest().unwrap());
    assert_eq!(sha256(generic.as_bytes()), b.state_digest().unwrap());
    assert_eq!(a.snapshot().unwrap(), b.snapshot().unwrap());
}
fn checked_pass(game: &Game) -> ValidatedResponse {
    let o = observation(game, PlayerId(0));
    let QueryValue::Validated(receipt) = complete(
        game,
        game.check_player_response(
            PlayerId(0),
            o.decision.unwrap().id.clone(),
            Answer::Pick {
                picks: vec![vec![0]],
            },
            Budget::new(1),
        ),
    ) else {
        panic!("pass validation")
    };
    receipt
}

#[test]
fn prepared_arc_matches_old_deep_fork_and_keeps_receipts_and_work_executor_scoped() {
    let parent = Game::with_trace(historical(), TraceMode::Detailed);
    let mut shared = parent.fork();
    let owned = old_deep_owned_fork(&parent);
    assert!(Arc::ptr_eq(&parent.prepared, &shared.prepared));
    assert!(!Arc::ptr_eq(&parent.prepared, &owned.prepared));
    assert!(Arc::ptr_eq(
        &parent.prepared.catalog,
        &owned.prepared.catalog
    ));
    assert_ne!(
        parent.config().cards.as_ptr(),
        owned.config().cards.as_ptr()
    );
    full_equal(&shared, &owned);
    let before = canonical(&shared.state).unwrap();
    assert!(shared.submit(checked_pass(&parent)).is_err());
    assert_eq!(before, canonical(&shared.state).unwrap());
    let QueryResult::Incomplete { work, .. } = parent.observe(PlayerId(0), Budget::new(0)) else {
        panic!("Budget0 must suspend")
    };
    assert!(matches!(
        shared.resume_work(work, Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::StaleOrForeignWork)
    ));
    shared.submit(checked_pass(&shared)).unwrap();
    assert_ne!(shared.state, parent.state);
    assert!(Arc::ptr_eq(&shared.prepared, &parent.prepared));
    assert!(parent.state.rules.pending.is_none());
}

#[test]
fn prepared_arc_private_cow_tamper_does_not_mutate_admitted_parent() {
    let parent = Game::with_trace(admitted_match(), TraceMode::Off);
    let mut branch = parent.fork();
    let original = canonical(parent.config()).unwrap();
    // Deliberate internal corruption only. Public Game exposes no mutable
    // Prepared access; any future deliberate mutation must explicitly detach.
    Arc::make_mut(&mut branch.prepared).config.cards[0].owner = PlayerId(3);
    assert!(!Arc::ptr_eq(&parent.prepared, &branch.prepared));
    assert_eq!(canonical(parent.config()).unwrap(), original);
    assert!(parent.validate_state().is_ok());
    assert!(branch.validate_state().is_err());
    let restored = Game::restore(
        parent.prepared.as_ref().clone(),
        &parent.snapshot().unwrap(),
    )
    .unwrap();
    full_equal(&parent, &restored);
}

#[test]
fn stream_delivers_committed_non_step_batches_in_order() {
    let p = historical();
    let mut stream = Game::with_trace(p.clone(), TraceMode::Stream);
    let mut detailed = Game::with_trace(p, TraceMode::Detailed);
    for game in [&mut stream, &mut detailed] {
        for card in [CardId(0), CardId(2)] {
            let object = game.object_id(card).unwrap();
            game.commit_batch(
                BatchCause::Fixture,
                EventGroup::Occurrence {
                    proposed: ProposedEvent::Tap { object },
                },
            )
            .unwrap();
        }
    }
    assert_eq!(
        detailed
            .trace()
            .records
            .iter()
            .filter(|r| matches!(r.record, EvidenceRecord::Batch { .. }))
            .count(),
        2
    );
    let mut records = vec![];
    stream.drain_trace(&mut |r| records.push(r.clone()));
    assert!(records.iter().eq(detailed.trace().records.iter()));
}
