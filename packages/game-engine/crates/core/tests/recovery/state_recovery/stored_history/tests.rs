//! Exact serialization-domain and real-game correctness, never timing evidence.
use super::*;

fn public_fixture() -> PermittedView {
    let game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::land_return()));
    game.state.knowledge.visibility[0]
        .last_view
        .as_ref()
        .unwrap()
        .to_public()
}
fn write_view(view: &StoredPermittedView) -> Vec<u8> {
    let mut bytes = vec![];
    view.write_canonical(&mut bytes).unwrap();
    bytes
}
fn assert_views(history: &StoredHistory, public: &[PermittedView]) {
    assert_eq!(history.len(), public.len());
    assert_eq!(
        serde_json::to_string(history).unwrap(),
        serde_json::to_string(public).unwrap()
    );
    assert_eq!(canonical(history).unwrap(), canonical(&public).unwrap());
    for (view, expected) in history.iter().zip(public) {
        assert_eq!(&view.to_public(), expected);
        assert_eq!(write_view(view), canonical(expected).unwrap().as_bytes());
    }
}
#[test]
fn stored_history_shares_only_equal_previous_same_viewer_rows_and_keeps_all_ordered_values() {
    let first = public_fixture();
    assert!(!first.objects.is_empty());
    let mut unchanged = first.clone();
    unchanged.turn.number += 1;
    let mut changed = unchanged.clone();
    changed.objects[0].tapped = !changed.objects[0].tapped;
    let mut removed = changed.clone();
    removed.objects.clear();
    let mut returned = changed.clone();
    returned.turn.number += 2;
    let mut reordered = returned.clone();
    reordered.objects.reverse();
    let mut duplicate = reordered.clone();
    duplicate.objects.push(duplicate.objects[0].clone());
    let mut unequal_duplicate = duplicate.clone();
    unequal_duplicate.objects.last_mut().unwrap().marked_damage = 777.into();
    let mut other_viewer = first.clone();
    other_viewer.viewer = PlayerId(3);
    let public = vec![
        first.clone(),
        unchanged,
        changed.clone(),
        removed,
        returned,
        reordered,
        duplicate,
        unequal_duplicate,
        other_viewer,
    ];
    let mut stored = StoredHistory::default();
    for view in &public {
        stored.push_public(view.clone());
    }
    assert_views(&stored, &public);
    assert!(Arc::ptr_eq(
        &stored[0].objects[0].0,
        &stored[1].objects[0].0
    ));
    assert!(!Arc::ptr_eq(
        &stored[1].objects[0].0,
        &stored[2].objects[0].0
    ));
    assert!(
        !Arc::ptr_eq(&stored[2].objects[0].0, &stored[4].objects[0].0),
        "no nonadjacent interning after removal"
    );
    let mut other_history = StoredHistory::default();
    other_history.push_public(first);
    assert!(
        !Arc::ptr_eq(&stored[0].objects[0].0, &other_history[0].objects[0].0),
        "no cross-Knowledge/global row interner"
    );
    for a in stored[7].objects.iter() {
        for b in stored[8].objects.iter() {
            assert!(
                !Arc::ptr_eq(&a.0, &b.0),
                "different viewer never reuses rows even for forged identical handles"
            );
        }
    }
    assert_eq!(
        stored[6].objects.len(),
        public[6].objects.len(),
        "duplicates remain exact ordered entries"
    );
}
#[test]
fn every_public_view_field_roundtrips_and_metadata_changes_never_reuse_stale_segments() {
    let base = public_fixture();
    let mut value = serde_json::to_value(&base).unwrap();
    value["setup"] = serde_json::json!({"round":2,"phase":"declare","players":[{"player":0,"kept":false,"mulligans_taken":2}]});
    value["effects"] = serde_json::json!([]);
    let rich: PermittedView = serde_json::from_value(value.clone()).unwrap();
    let fields = [
        "setup",
        "effects",
        "combat",
        "viewer",
        "active",
        "turn_owner",
        "turn",
        "live_turn_order",
        "commanders",
        "priority",
        "players",
        "objects",
        "stack",
    ]
    .into_iter()
    .map(str::to_string)
    .collect::<BTreeSet<_>>();
    assert_eq!(
        value
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>(),
        fields,
        "future fields need exhaustive stored adapters/tests"
    );
    let mut stored: StoredPermittedView = rich.clone().into();
    write_view(&stored);
    for (field, replacement) in [
        ("setup", serde_json::Value::Null),
        ("viewer", serde_json::json!(3)),
        (
            "turn",
            serde_json::json!({
                "number": 999,
                "step": "cleanup",
                "lands_played": 1,
                "schedule": {"begun": [{"phase": "beginning", "added": false}], "to_come": ["combat"]},
            }),
        ),
        ("objects", serde_json::json!([])),
        ("players", serde_json::json!([])),
    ] {
        let mut changed = value.clone();
        changed[field] = replacement;
        let public: PermittedView = serde_json::from_value(changed).unwrap();
        stored.update_public(|v| *v = public.clone());
        assert_eq!(write_view(&stored), canonical(&public).unwrap().as_bytes());
        stored.update_public(|v| *v = rich.clone());
        assert_eq!(write_view(&stored), canonical(&rich).unwrap().as_bytes());
    }
}
#[test]
fn real_state_wire_hash_and_owned_search_export_stay_complete_after_sharing() {
    let prepared = Prepared::admit_pod(
        FixtureCatalog::Match.get().clone(),
        MatchConfig::for_profile("commander-foundations-v1", [13; 32], PlayerId(0)).unwrap(),
    )
    .unwrap();
    let mut game = Game::new(prepared.clone());
    for _ in 0..64 {
        let request = loop {
            match game.advance(Budget::new(1)) {
                Advance::AwaitingDecision(r) => break r,
                Advance::Suspended { .. } => (),
                other => panic!("setup:{other:?}"),
            }
        };
        let response = match &request {
            Decision {
                reason: Reason::OpeningHandAction,
                ..
            } => Answer::Pick {
                picks: vec![vec![]],
            },
            Decision {
                reason: Reason::OpeningHand { .. },
                ..
            } => request.select(Candidate::Flag { flag: Flag::Keep }),
            Decision {
                reason: Reason::Priority,
                ..
            } => Answer::Pick {
                picks: vec![vec![0]],
            },
            Decision {
                reason: Reason::Attackers,
                ..
            } => request.attack(vec![]),
            Decision {
                reason: Reason::Blockers,
                ..
            } => request.block(vec![]),
            found @ Decision {
                reason: Reason::Discard,
                ..
            } => {
                let count = &found.required_count();
                let candidates = found.objects_offered();
                request.pick_objects(candidates.iter().take(*count).copied().collect())
            }
            other => panic!("finite test:{other:?}"),
        };
        game.respond(request.player, request.id, response).unwrap();
    }
    // Search export is supported only at an installed ordinary Priority.
    // Keep the same fixed legal policy through any intervening combat/cleanup;
    // do not assume decision 64 happened to be a priority boundary.
    let mut reached_priority = false;
    for _ in 0..1024 {
        let request = match game.advance(Budget::new(1)) {
            Advance::Suspended { .. } => continue,
            Advance::AwaitingDecision(request) => request,
            other => panic!("priority drain:{other:?}"),
        };
        let response = match &request {
            Decision {
                reason: Reason::Priority,
                ..
            } => {
                reached_priority = true;
                break;
            }
            Decision {
                reason: Reason::Attackers,
                ..
            } => request.attack(vec![]),
            Decision {
                reason: Reason::Blockers,
                ..
            } => request.block(vec![]),
            found @ Decision {
                reason: Reason::Discard,
                ..
            } => {
                let count = &found.required_count();
                let candidates = found.objects_offered();
                request.pick_objects(candidates.iter().take(*count).copied().collect())
            }
            other => panic!("priority drain request:{other:?}"),
        };
        game.respond(request.player, request.id, response).unwrap();
    }
    assert!(reached_priority, "fixed bounded priority drain exhausted");
    assert!(matches!(game.state.rules.frame, Frame::Priority));
    assert!(game.state.rules.pending.is_none());
    let expected = canonical(&game.state).unwrap();
    let mut actual = vec![];
    state_digest::write_state(&game.state, &mut actual).unwrap();
    assert_eq!(actual, expected.as_bytes());
    assert_eq!(game.state_digest().unwrap(), sha256(expected.as_bytes()));
    let restored = Game::restore(prepared.clone(), &game.snapshot().unwrap()).unwrap();
    assert_eq!(canonical(&restored.state).unwrap(), expected);
    let replay = Game::replay(prepared, &game.replay_journal()).unwrap();
    assert_eq!(canonical(&replay.state).unwrap(), expected);
    let mut query = game.search_context(PlayerId(0), "full-owned-history".into(), Budget::new(1));
    let context = loop {
        match query {
            QueryResult::Complete(QueryValue::SearchContext(c)) => break c,
            QueryResult::Incomplete { work, .. } => query = game.resume_work(work, Budget::new(1)),
            QueryResult::Rejected(reason) => panic!("context rejected:{reason:?}"),
            QueryResult::Complete(_) => panic!("context returned wrong query variant"),
        }
    };
    let knowledge = &game.state.knowledge.visibility[0];
    assert_eq!(
        context.permitted_history.len() as u64,
        knowledge.history_len
    );
    assert_eq!(
        context.permitted_history.iter().last(),
        knowledge
            .last_view
            .as_ref()
            .map(StoredPermittedView::to_public)
    );
    let mut chain = String::new();
    for view in context.permitted_history.iter() {
        let mut sink = Sha256Sink::new();
        sink.update(mtg_core::testkit::VIEW_HISTORY_DOMAIN);
        sink.update(chain.as_bytes());
        sink.update(b"\0");
        sink.update(canonical(&view).unwrap().as_bytes());
        chain = sink.finalize_hex();
    }
    assert_eq!(chain, knowledge.history_digest);
    let QueryResult::Complete(QueryValue::SearchContext(restored_context)) = restored
        .search_context(
            PlayerId(0),
            "full-owned-history".into(),
            Budget::unlimited(),
        )
    else {
        panic!("restored context must match");
    };
    assert_eq!(restored_context, context);
    // Mid-game concession followed by Search replay must reconstruct and verify
    // the exact history chain across the departure boundary.
    let mut after_concede = game.fork();
    after_concede.concede(PlayerId(3)).unwrap();
    loop {
        match after_concede.advance(Budget::new(1)) {
            Advance::Suspended { .. } => continue,
            Advance::AwaitingDecision(request) if request.reason == Reason::Priority => break,
            other => panic!("unexpected boundary after mid-game concession: {other:?}"),
        }
    }
    let QueryResult::Complete(QueryValue::SearchContext(conceded_context)) = after_concede
        .search_context(
            PlayerId(0),
            "mid-game-concession-history".into(),
            Budget::unlimited(),
        )
    else {
        panic!("context after mid-game concession must complete");
    };
    let conceded_knowledge = &after_concede.state.knowledge.visibility[0];
    assert_eq!(
        conceded_context.permitted_history.len() as u64,
        conceded_knowledge.history_len
    );
    assert_eq!(
        conceded_context.permitted_history.iter().last(),
        conceded_knowledge
            .last_view
            .as_ref()
            .map(StoredPermittedView::to_public)
    );
    let restored_conceded = Game::restore(
        after_concede.prepared.as_ref().clone(),
        &after_concede.snapshot().unwrap(),
    )
    .unwrap();
    let QueryResult::Complete(QueryValue::SearchContext(restored_conceded_context)) =
        restored_conceded.search_context(
            PlayerId(0),
            "mid-game-concession-history".into(),
            Budget::unlimited(),
        )
    else {
        panic!("restored context after mid-game concession must complete");
    };
    assert_eq!(restored_conceded_context, conceded_context);
}

// Normal structural mechanism checks only. Runtime sizeof/capacity facts are
// recorded when explicitly executed later; this authored source is not proof
// that the complete legal workload fits its existing process-memory cap.
fn capacity_public_rows(template: &VisibleObject, len: usize, extra: usize) -> Vec<VisibleObject> {
    let mut rows = Vec::with_capacity(len + extra);
    for index in 0..len {
        let mut row = template.clone();
        row.handle.0 = format!("capacity-domain-{index}");
        rows.push(row);
    }
    rows
}

// Serialization-domain fixtures only: no invented card admission/replay claim.
fn collection_fixture() -> PermittedView {
    let mut view = public_fixture();
    assert!(!view.players.is_empty() && !view.objects.is_empty());
    let row = view.objects[0].clone();
    view.objects = capacity_public_rows(&row, 33, 0);
    view.commanders = vec![VisibleCommander {
        designation: "collection-domain-commander".into(),
        oracle_id: row.oracle_id,
        history: CommanderHistory {
            owner: PlayerId(0),
            color_identity: vec![Color::W],
            command_casts: BTreeMap::from([(PlayerId(0), 1.into())]),
            combat_damage: BTreeMap::from([(PlayerId(3), 2.into())]),
        },
    }];
    view
}
#[test]
fn stored_collections_share_complete_adjacent_arrays_and_decode_exact_original_wire() {
    let first = collection_fixture();
    let public = (0..65)
        .map(|i| {
            let mut next = first.clone();
            next.turn.number += i;
            next
        })
        .collect::<Vec<_>>();
    let mut history = StoredHistory::default();
    for view in &public {
        history.push_public(view.clone());
    }
    // Independent whole owned generic oracle; no cache writer constructs expected bytes.
    assert_views(&history, &public);
    for i in 1..history.len() {
        assert!(Arc::ptr_eq(
            &history[0].data.objects,
            &history[i].data.objects
        ));
        assert!(Arc::ptr_eq(
            &history[0].data.players,
            &history[i].data.players
        ));
        assert!(Arc::ptr_eq(
            &history[0].data.commanders,
            &history[i].data.commanders
        ));
    }
    let json = serde_json::to_string(&public).unwrap();
    let restored: StoredHistory = serde_json::from_str(&json).unwrap();
    assert_views(&restored, &public);
    assert!(!Arc::ptr_eq(
        &history[0].data.objects,
        &restored[0].data.objects
    ));
    for i in 1..restored.len() {
        assert!(Arc::ptr_eq(
            &restored[0].data.objects,
            &restored[i].data.objects
        ));
        assert!(Arc::ptr_eq(
            &restored[0].data.players,
            &restored[i].data.players
        ));
        assert!(Arc::ptr_eq(
            &restored[0].data.commanders,
            &restored[i].data.commanders
        ));
    }
    // Field adapters retain the old strict element/array decoder, not Arc metadata.
    let value = serde_json::to_value(&first).unwrap();
    for field in ["objects", "players", "commanders"] {
        let mut bad = value.clone();
        bad[field] = serde_json::json!({"shared_allocation":123});
        assert!(serde_json::from_value::<StoredPermittedView>(bad).is_err());
        let mut bad = value.clone();
        bad[field][0]["unknown_collection_field"] = true.into();
        assert!(serde_json::from_value::<StoredPermittedView>(bad).is_err());
    }
}

#[test]
fn persistent_stack_preserves_exact_order_fields_memos_and_restore_sharing() {
    let mut base = public_fixture();
    let row: VisibleStackEntry = serde_json::from_value(serde_json::json!({
        "handle":"s","spell":"a","ability":null,"controller":0,
        "cast_complete":true,"targets":[{"announced":"old","current":null}],
        "entity_targets":[{"entity":"player","player":2}],
        "stack_targets":[{"announced":"s2","current":null}],"player_targets":[3]
    }))
    .unwrap();
    base.stack = vec![row.clone(); 3]; // duplicates must remain distinct ordered entries
    let mut changed = base.clone();
    changed.stack[2].controller = PlayerId(2);
    let mut reordered = changed.clone();
    reordered.stack.reverse();
    let mut popped = changed.clone();
    popped.stack.pop();
    let mut other = base.clone();
    other.viewer = PlayerId(3);
    let public = vec![base.clone(), base, changed, popped, reordered, other];
    let mut history = StoredHistory::default();
    for view in &public {
        history.push_public(view.clone());
    }
    assert_views(&history, &public); // warms row and metadata canonical memos
    let pointers = |i: usize| history[i].stack.node_pointers();
    assert_eq!(pointers(0), pointers(1));
    assert_eq!(pointers(1)[..2], pointers(2)[..2]);
    assert_ne!(pointers(1)[2], pointers(2)[2]);
    assert_eq!(pointers(2)[..2], pointers(3));
    assert!(pointers(5).iter().all(|p| !pointers(4).contains(p)));
    let restored: StoredHistory =
        serde_json::from_str(&serde_json::to_string(&history).unwrap()).unwrap();
    assert_views(&restored, &public);
    assert_eq!(restored.retention_charge(), history.retention_charge());
    assert_eq!(
        restored[0].stack.node_pointers(),
        restored[1].stack.node_pointers()
    );
    let mut sibling = history.clone();
    sibling[1].update_public(|v| v.stack[0].player_targets = vec![PlayerId(1)]);
    let mut edited = public.clone();
    edited[1].stack[0].player_targets = vec![PlayerId(1)];
    assert_views(&sibling, &edited);
    assert_views(&history, &public);
}

#[test]
fn player_rows_share_individually_charge_only_new_rows_and_decode_identically() {
    let mut first = collection_fixture();
    assert!(first.players.len() >= 2);
    // Large unchanged nested zone in another player, serialization domain only.
    first.players[1].exile = (0..1000)
        .map(|i| ObjectHandle(format!("exile-{i}")))
        .collect();
    let mut public = vec![first.clone()];
    let mut history = StoredHistory::default();
    history.push_public(first);
    let before = history.retention_charge();
    for turn in 10..30 {
        let mut next = public.last().unwrap().clone();
        next.turn.number = turn;
        next.players[0].life.add(&1.into());
        history.push_public(next.clone());
        public.push(next);
    }
    assert_views(&history, &public);
    for index in 1..history.len() {
        assert!(Arc::ptr_eq(
            &history[0].players[1].0,
            &history[index].players[1].0
        ));
        assert!(!Arc::ptr_eq(
            &history[index - 1].players[0].0,
            &history[index].players[0].0
        ));
    }
    assert!(
        history.retention_charge() - before < 20 * 1500,
        "unchanged exile rows recharged"
    );
    let restored: StoredHistory = serde_json::from_str(&canonical(&history).unwrap()).unwrap();
    assert_eq!(restored.retention_charge(), history.retention_charge());
    assert_views(&restored, &public);
    let mut other = public.last().unwrap().clone();
    other.viewer = PlayerId(3);
    history.push_public(other);
    for old in &*history[20].players {
        for new in &*history[21].players {
            assert!(!Arc::ptr_eq(&old.0, &new.0));
        }
    }
}
