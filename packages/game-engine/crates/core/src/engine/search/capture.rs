use super::*;

pub enum CaptureOutcome {
    Complete(SearchCapture),
    Incomplete {
        work: CaptureWork,
        required_minimum: u64,
    },
    Rejected(SearchRejection),
}
pub struct CaptureWork {
    executor: u64,
    state_token: u64,
    viewer: PlayerId,
    query: Option<Box<Work>>,
    context: Option<Box<CapturedSearchContext>>,
    own_knowledge: Vec<OwnKnowledgeAction>,
    origins: projection::CopyOrigins,
    history_cursor: usize,
    object_cursor: usize,
    seen_public: BTreeSet<(PlayerId, String)>,
    history_sink: Option<Box<Sha256Sink>>,
}
impl RulesTxn {
    #[inline]
    fn classify_search_root(&self, viewer: PlayerId) -> Result<(), SearchRejection> {
        classify_search_root(self, viewer)
    }

    #[inline]
    pub fn capture_search(&self, viewer: PlayerId, budget: Budget) -> CaptureOutcome {
        capture_search(self, viewer, budget)
    }

    #[inline]
    pub(super) fn capture_admitted_root(&self, viewer: PlayerId, budget: Budget) -> CaptureOutcome {
        capture_admitted_root(self, viewer, budget)
    }

    #[inline]
    pub fn resume_search_capture(&self, work: CaptureWork, budget: Budget) -> CaptureOutcome {
        resume_search_capture(self, work, budget)
    }

    #[inline]
    fn capture_unit(&self, w: &mut CaptureWork) -> Result<Option<SearchCapture>, SearchRejection> {
        capture_unit(self, w)
    }
}

fn classify_search_root(txn: &RulesTxn, viewer: PlayerId) -> Result<(), SearchRejection> {
    if txn.prepared.config.mode != Mode::Match || txn.prepared.match_config().is_none() {
        return Err(unsupported(
            "requires an admitted search-enabled Commander profile",
        ));
    }
    // CR 500.7, 500.8: a sampled world's turn has only printed phases to
    // come, and the turns after it go around the table.
    let rules = &txn.state.rules;
    let to_come = &rules.turn.schedule.to_come;
    if to_come.iter().any(|entry| entry.added) || !rules.turn_order.is_plain(rules.turn_owner) {
        return Err(unsupported("added phases or turns still to come"));
    }
    if !txn.seating().has(viewer)
        || !txn.is_live(viewer)
        || txn.state.rules.active != Some(viewer)
        || txn.state.rules.priority != viewer
        || txn.state.rules.turn.step != TurnStep::PrecombatMain
        || !matches!(txn.state.rules.frame, Frame::Priority)
        || !txn.state.rules.passes.is_empty()
        || txn.state.rules.pending.is_some()
        || !txn.state.rules.pending_concessions.is_empty()
        || !txn.state.rules.stack.is_empty()
        || !txn.state.rules.pending_triggers.is_empty()
        || !txn.state.rules.effects.is_empty()
        || !txn.state.rules.pending_effects.is_empty()
        || !txn.state.rules.linked_exile.is_empty()
        || !txn.state.rules.linked_returns.is_empty()
        || !txn.state.rules.combat.is_empty()
        || txn.state.rules.combat_declared
        || txn.state.rules.combat_entrants
        || !txn.state.rules.combat_defenders.is_empty()
        || !txn.state.rules.assign_as_unblocked.is_empty()
        || !txn.state.rules.damage_choices.is_empty()
        || !txn.state.rules.commander_returns.is_empty()
        || txn.state.rules.cleanup_repeat
        || txn.state.rules.simultaneous_losses
        || !txn.state.rules.losing_players.is_empty()
        || txn
            .state
            .rules
            .match_state
            .as_ref()
            .is_none_or(|m| m.setup.is_some())
        || txn.live_players().len() < 2
    {
        return Err(unsupported(
            "not a fresh active precombat empty-window root",
        ));
    }
    // Search grants require the reviewed IR capability set. A data flag
    // alone cannot extend the hidden-information reconstruction proof.
    if txn
        .prepared
        .match_config()
        .and_then(|c| match_profile(&c.profile))
        .is_none_or(|p| {
            p.require_feature(&txn.prepared.catalog, Feature::Search)
                .is_err()
                || p.catalog_sha256 != txn.prepared.catalog_digest
        })
        || txn.state.rules.objects.values().any(|o| {
            o.marked_damage != Quantity::zero()
                || txn
                    .state
                    .rules
                    .cards
                    .get(&o.id.card)
                    .is_none_or(|c| o.default_controller != c.owner || o.controller != c.owner)
        })
    {
        return Err(unsupported(
            "root needs zero marks and owner-default control",
        ));
    }
    Ok(())
}
fn capture_search(txn: &RulesTxn, viewer: PlayerId, budget: Budget) -> CaptureOutcome {
    if let Err(e) = txn.classify_search_root(viewer) {
        return CaptureOutcome::Rejected(e);
    }
    txn.capture_admitted_root(viewer, budget)
}
fn capture_admitted_root(txn: &RulesTxn, viewer: PlayerId, budget: Budget) -> CaptureOutcome {
    let query = match txn.search_context(viewer, "capture-v1".into(), Budget::new(0)) {
        QueryResult::Incomplete { work, .. } => work,
        _ => return CaptureOutcome::Rejected(invariant("capture query initialization")),
    };
    txn.resume_search_capture(
        CaptureWork {
            executor: txn.executor,
            state_token: txn.state_token,
            viewer,
            query: Some(Box::new(query)),
            context: None,
            own_knowledge: vec![],
            origins: projection::CopyOrigins::default(),
            history_cursor: 0,
            object_cursor: 0,
            seen_public: BTreeSet::new(),
            history_sink: Some(Box::new(Sha256Sink::new())),
        },
        budget,
    )
}
fn resume_search_capture(
    txn: &RulesTxn,
    mut work: CaptureWork,
    mut budget: Budget,
) -> CaptureOutcome {
    if work.executor != txn.executor || work.state_token != txn.state_token {
        return CaptureOutcome::Rejected(SearchRejection::StaleWork);
    }
    while budget.consume() {
        match txn.capture_unit(&mut work) {
            Ok(Some(capture)) => return CaptureOutcome::Complete(capture),
            Ok(None) => {}
            Err(e) => return CaptureOutcome::Rejected(e),
        }
    }
    CaptureOutcome::Incomplete {
        work,
        required_minimum: 1,
    }
}
fn capture_unit(
    txn: &RulesTxn,
    w: &mut CaptureWork,
) -> Result<Option<SearchCapture>, SearchRejection> {
    if let Some(query) = w.query.take() {
        match txn.resume_work(*query, Budget::new(1)) {
            QueryResult::Incomplete { work, .. } => w.query = Some(Box::new(work)),
            QueryResult::Complete(QueryValue::SearchContext(context)) => {
                w.context = Some(Box::new(CapturedSearchContext {
                    observation: context.observation,
                    permitted_history: context.permitted_history,
                }));
            }
            _ => return Err(invariant("capture observation query failed")),
        }
        return Ok(None);
    }
    if let Some(action) = txn.state.knowledge.visibility[w.viewer.0 as usize]
        .own_knowledge
        .get(w.own_knowledge.len())
    {
        w.own_knowledge.push(action.clone());
        return Ok(None);
    }
    let context = w
        .context
        .as_ref()
        .ok_or_else(|| invariant("capture payload"))?;
    if let Some(view) = context.permitted_history.stored(w.history_cursor) {
        if view.viewer != w.viewer {
            return Err(SearchRejection::UnsupportedHistory(
                "foreign viewer history".into(),
            ));
        }
        if !view.links.is_empty() {
            return Err(SearchRejection::UnsupportedHistory("linked cards".into()));
        }
        if let Some(object) = view.objects.get(w.object_cursor) {
            if object.face_down {
                return Err(SearchRejection::UnsupportedHistory(format!(
                    "permitted_history[{}].objects[{}].visibility",
                    w.history_cursor, w.object_cursor
                )));
            }
            w.origins.observe(w.history_cursor, object);
            w.object_cursor += 1;
            if object.owner != w.viewer
                && !matches!(object.zone, Zone::Hand { .. } | Zone::Library { .. })
            {
                w.seen_public
                    .insert((object.owner, object.oracle_id.clone()));
            }
        } else {
            let sink = w
                .history_sink
                .as_mut()
                .ok_or_else(|| invariant("capture history hash state"))?;
            sink.update(if w.history_cursor == 0 { b"[" } else { b"," });
            view.write_canonical(sink).map_err(invariant)?;
            w.history_cursor += 1;
            w.object_cursor = 0;
        }
        return Ok(None);
    }
    // Resolve all copy keys only after the same budgeted history walk,
    // even if the physical original is currently hidden (CR 402.3).
    let context = w
        .context
        .take()
        .ok_or_else(|| invariant("capture completion"))?;
    let config = txn
        .prepared
        .match_config()
        .ok_or_else(|| invariant("capture pod"))?;
    let mut data = SearchCaptureData {
        capture_version: crate::formats::CAPTURE_VERSION,
        projection: txn.project_sampled_world(&context.observation, &w.origins)?,
        profile: PublicSearchProfile {
            reconstruction_schema: SEARCH_RECONSTRUCTION.into(),
            information_policy: SEARCH_INFORMATION.into(),
            engine_build_id: build_id().into(),
            catalog_digest: txn.prepared.catalog_digest.clone(),
            rules_digest: RULES_SHA256.into(),
            commander_policy_digest: policy_digest(&config.profile, config.format)
                .map_err(invariant)?,
            match_profile: config.profile.clone(),
            decks: config.decks.clone(),
            starting_player: config.starting_player,
        },
        context: *context,
        own_knowledge: std::mem::take(&mut w.own_knowledge),
        known_bottom: vec![],
        known_hands: vec![],
        known_library_tops: vec![],
    };
    let view = &data.context.observation.view;
    let own = view
        .players
        .iter()
        .find(|p| p.player == w.viewer)
        .ok_or_else(|| invariant("capture owner"))?;
    data.known_bottom = known_suffix(&data.own_knowledge, own.library_count as usize)?;
    for (player, oracle_id) in &w.seen_public {
        if view
            .players
            .iter()
            .any(|p| p.player == *player && p.status == PlayerStatus::Live)
            && !view
                .objects
                .iter()
                .any(|o| o.owner == *player && o.oracle_id == *oracle_id)
        {
            data.known_hands.push(KnownHandMemory {
                player: *player,
                oracle_id: oracle_id.clone(),
            });
        }
    }
    // CR 701.20e: what this seat alone looked at in other players' hands
    // and in libraries. Only the capturing seat's own Knowledge is read.
    let mut copies = BTreeMap::<(PlayerId, String), u32>::new();
    for known in &data.known_hands {
        *copies
            .entry((known.player, known.oracle_id.clone()))
            .or_default() += 1;
    }
    let seat = &txn.state.knowledge.visibility[w.viewer.0 as usize];
    for (owner, rows) in &seat.looked_hand {
        for (oracle_id, looked) in rows {
            let held = copies.entry((*owner, oracle_id.clone())).or_default();
            for _ in *held..*looked {
                data.known_hands.push(KnownHandMemory {
                    player: *owner,
                    oracle_id: oracle_id.clone(),
                });
            }
            *held = (*held).max(*looked);
        }
    }
    // CR 400.2, 701.20e: what this seat remembers, not a live look grant
    // (CR 401.5), which the sampled world derives again.
    let looked: BTreeSet<_> = seat
        .looked_library
        .union(&seat.public_tucked_cards)
        .map(|id| id.card)
        .collect();
    data.known_library_tops = txn
        .known_library_positions(w.viewer)
        .map_err(invariant)?
        .into_iter()
        .filter(|row| {
            txn.state
                .rules
                .libraries
                .get(&row.library_owner)
                .and_then(|cards| cards.get(row.position as usize - 1))
                .is_some_and(|card| looked.contains(card))
        })
        .collect();
    // Sealed actual origin proves the history was reachable. This finite
    // constraint projection preserves its future-relevant identities and
    // positions; it does not claim a proposed root has a ChaCha setup seed.
    // The identity covers the complete ordered history without allocating
    // an unbounded canonical Value/string for it. Each view was hashed at
    // its own budgeted cursor. The domain/version pins this composition.
    let mut sink = w
        .history_sink
        .take()
        .ok_or_else(|| invariant("capture history hash completion"))?;
    if w.history_cursor == 0 {
        sink.update(b"[");
    }
    sink.update(b"]");
    let history_digest = sink.finalize_hex();
    let id = capture_identity(&data, &history_digest, true).map_err(invariant)?;
    let sampler_identity = capture_identity(&data, &history_digest, false).map_err(invariant)?;
    Ok(Some(SearchCapture {
        data: Arc::new(data),
        id,
        sampler_identity,
        room: txn.state.rules.room,
    }))
}

// Build identity scopes permissions/restore, but is not strategy entropy. Otherwise
// even a byte-preserving optimization would change every sampled world, preventing
// identical-worklist comparisons. Every permitted semantic field stays bound.
pub fn capture_identity(
    data: &SearchCaptureData,
    history_digest: &str,
    bind_build: bool,
) -> Result<String, String> {
    let mut profile = data.profile.clone();
    if !bind_build {
        profile.engine_build_id.clear();
    }
    digest(&(
        if bind_build {
            "capture-identity-v1"
        } else {
            "sampler-permitted-identity-v2"
        },
        data.capture_version,
        profile,
        &data.context.observation,
        &data.projection,
        &data.own_knowledge,
        &data.known_bottom,
        &data.known_hands,
        history_digest,
    ))
}
