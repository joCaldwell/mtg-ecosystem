//! Full old-owned public capture oracle and exact budget/authority boundaries.
use super::*;

fn root() -> Game {
    let catalog = FixtureCatalog::Match.get().clone();
    let mut g = Game::with_trace(
        Prepared::admit_pod(
            catalog,
            MatchConfig::for_profile("commander-foundations-v1", [0; 32], PlayerId(0)).unwrap(),
        )
        .unwrap(),
        TraceMode::Off,
    );
    for _ in 0..100 {
        let Advance::AwaitingDecision(r) = g.advance(Budget::unlimited()) else {
            panic!("opening")
        };
        if matches!(
            r,
            Decision {
                player: PlayerId(0),
                reason: Reason::Priority,
                ..
            }
        ) && g.turn().step == TurnStep::PrecombatMain
            && g.state.rules.passes.is_empty()
        {
            return g;
        }
        let response = match &r {
            Decision {
                reason: Reason::OpeningHandAction,
                ..
            } => Answer::Pick {
                picks: vec![vec![]],
            },
            Decision {
                player,
                reason:
                    Reason::OpeningHand {
                        mulligans_taken, ..
                    },
                ..
            } => r.select(Candidate::Flag {
                flag: if player.0 == 0 && *mulligans_taken < 2 {
                    Flag::Mulligan
                } else {
                    Flag::Keep
                },
            }),
            found @ Decision {
                reason: Reason::BottomOpening,
                ..
            } => {
                let count = &found.required_count();
                let candidates = found.objects_offered();
                r.order_objects(candidates.iter().rev().take(*count).copied().collect())
            }
            Decision {
                reason: Reason::Priority,
                ..
            } => Answer::Pick {
                picks: vec![vec![0]],
            },
            _ => panic!("unexpected opening {r:?}"),
        };
        g.respond(r.player, r.id, response).unwrap();
    }
    panic!("root cap")
}
fn complete(g: &Game) -> SearchCapture {
    match g.capture_search(PlayerId(0), Budget::unlimited()) {
        CaptureOutcome::Complete(c) => c,
        _ => panic!("supported capture"),
    }
}
fn old_history(g: &Game) -> Vec<PermittedView> {
    g.state.knowledge.visibility[0]
        .history
        .iter()
        .map(|view| serde_json::from_value(serde_json::to_value(view).unwrap()).unwrap())
        .collect()
}
#[derive(Serialize)]
struct OwnedCapturedContext {
    observation: Observation,
    permitted_history: Vec<PermittedView>,
}
#[derive(Serialize)]
struct OwnedCapture {
    capture_version: u32,
    profile: PublicSearchProfile,
    context: OwnedCapturedContext,
    projection: SampledWorldProjection,
    own_knowledge: Vec<OwnKnowledgeAction>,
    known_bottom: Vec<RememberedCard>,
    known_hands: Vec<KnownHandMemory>,
}
fn assert_old_capture(g: &Game, c: &SearchCapture) {
    let old = old_history(g);
    let SearchCaptureData {
        capture_version,
        profile,
        context,
        projection,
        own_knowledge,
        known_bottom,
        known_hands,
        known_library_tops,
    } = c.data().clone();
    // This history has no private look, so the old capture shape holds.
    assert!(known_library_tops.is_empty());
    let CapturedSearchContext {
        observation,
        permitted_history,
    } = context;
    assert_eq!(permitted_history.iter().collect::<Vec<_>>(), old);
    let expected = OwnedCapture {
        capture_version,
        profile,
        context: OwnedCapturedContext {
            observation,
            permitted_history: old.clone(),
        },
        projection,
        own_knowledge,
        known_bottom,
        known_hands,
    };
    assert_eq!(canonical(c.data()).unwrap(), canonical(&expected).unwrap());
    let old_digest = digest(&old).unwrap();
    assert_eq!(
        c.context_id(),
        capture::capture_identity(c.data(), &old_digest, true).unwrap()
    );
    assert_eq!(
        c.sampler_identity(),
        capture::capture_identity(c.data(), &old_digest, false).unwrap()
    );
    // Arbitrary DTO decode preserves data only: it is never accepted as a
    // SearchCapture (no Deserialize/public constructor/real origin was added).
    let decoded: SearchCaptureData = strict_read(&canonical(&expected).unwrap()).unwrap();
    assert_eq!(&decoded, c.data());
}
#[test]
fn shared_capture_full_old_owned_wire_hash_and_one_object_unit_partition_are_unchanged() {
    let g = root();
    let before = g.state_digest().unwrap();
    let expected = complete(&g);
    assert_old_capture(&g, &expected);
    assert_eq!(expected.data().known_bottom.len(), 1);
    // Count original public Query units independently through its actual API.
    let mut query = g.search_context(PlayerId(0), "capture-v1".into(), Budget::new(0));
    let mut query_units = 0_u64;
    loop {
        match query {
            QueryResult::Incomplete {
                work,
                required_minimum,
            } => {
                assert_eq!(required_minimum, 1);
                query_units += 1;
                query = g.resume_work(work, Budget::new(1));
            }
            QueryResult::Complete(QueryValue::SearchContext(_)) => break,
            _ => panic!("query"),
        }
    }
    let old = old_history(&g);
    let scan_units = old.iter().map(|v| v.objects.len() as u64 + 1).sum::<u64>();
    let total =
        query_units + g.state.knowledge.visibility[0].own_knowledge.len() as u64 + scan_units + 1;
    for quantum in [1, 64, u64::MAX] {
        let mut outcome = g.capture_search(PlayerId(0), Budget::new(0));
        let mut supplied = 0_u64;
        loop {
            match outcome {
                CaptureOutcome::Incomplete {
                    work,
                    required_minimum,
                } => {
                    assert_eq!(required_minimum, 1);
                    supplied += quantum.min(total - supplied);
                    outcome = g.resume_search_capture(work, Budget::new(quantum));
                }
                CaptureOutcome::Complete(c) => {
                    assert_eq!(supplied, total);
                    assert_eq!(c.data(), expected.data());
                    assert_eq!(c.context_id(), expected.context_id());
                    assert_eq!(c.sampler_identity(), expected.sampler_identity());
                    break;
                }
                CaptureOutcome::Rejected(e) => panic!("{e:?}"),
            }
        }
    }
    assert_eq!(g.state_digest().unwrap(), before);
}
#[test]
fn shared_capture_contains_no_hidden_state_and_survives_original_history_cow() {
    let g = root();
    let c = complete(&g);
    let bytes = canonical(c.data()).unwrap();
    let mut hidden = g.fork();
    // Private information-flow domain: NOT asserted to be a reachable new
    // setup seed or restorable real origin. Existing capture inputs stay equal.
    hidden
        .state
        .rules
        .match_state
        .as_mut()
        .unwrap()
        .random
        .table = 12345;
    hidden
        .state
        .rules
        .libraries
        .get_mut(&PlayerId(1))
        .unwrap()
        .reverse();
    let paired = complete(&hidden);
    assert_ne!(g.state_digest().unwrap(), hidden.state_digest().unwrap());
    assert_eq!(paired.data(), c.data());
    assert_eq!(paired.context_id(), c.context_id());
    assert_eq!(paired.sampler_identity(), c.sampler_identity());
    assert_old_capture(&hidden, &paired);
    let mut edited = g.fork();
    edited.state.knowledge.visibility[0].history[0].update_public(|v| v.turn.number += 123);
    assert_ne!(complete(&edited).context_id(), c.context_id());
    assert_eq!(canonical(c.data()).unwrap(), bytes);
    drop(edited);
    drop(hidden);
    drop(g);
    assert_eq!(canonical(c.data()).unwrap(), bytes);
}
#[test]
fn shared_capture_still_rejects_foreign_history_viewers_and_stale_or_foreign_work() {
    let mut g = root();
    let CaptureOutcome::Incomplete { work, .. } = g.capture_search(PlayerId(0), Budget::new(0))
    else {
        panic!("lazy")
    };
    let fork = g.fork();
    assert!(matches!(
        fork.resume_search_capture(work, Budget::unlimited()),
        CaptureOutcome::Rejected(SearchRejection::StaleWork)
    ));
    let CaptureOutcome::Incomplete { work, .. } = g.capture_search(PlayerId(0), Budget::new(0))
    else {
        panic!("lazy")
    };
    g.concede(PlayerId(3)).unwrap();
    assert!(matches!(
        g.resume_search_capture(work, Budget::unlimited()),
        CaptureOutcome::Rejected(SearchRejection::StaleWork)
    ));
    let mut bad = root();
    bad.state.knowledge.visibility[0].history[0].update_public(|v| v.viewer = PlayerId(3));
    assert!(matches!(
        bad.capture_search(PlayerId(0), Budget::unlimited()),
        CaptureOutcome::Rejected(SearchRejection::UnsupportedHistory(_))
    ));
}

#[test]
fn sampled_world_and_restore_retain_nonzero_turn_history() {
    use crate::search_adversarial::{build, proposal, root_with_public_lands, sample_restore};

    let root = root_with_public_lands();
    let viewer = PlayerId(0);
    let capture = complete(&root);
    let rules = &root.state.rules;
    assert!(turn_history(&root, 0).any(|fact| matches!(fact, history_query::HistoryFact::Drew {})));
    assert!(rules.players.iter().all(|player| player.upkeeps > 0));
    let stamps = capture
        .data()
        .context
        .observation
        .view
        .objects
        .iter()
        .filter(|object| object.zone == Zone::Battlefield)
        .map(|object| {
            let id = root.resolve_handle(viewer, &object.handle).unwrap();
            let upkeep = root.object_before(id).unwrap().control_upkeeps;
            (object.handle.clone(), upkeep)
        })
        .collect::<Vec<_>>();
    assert!(
        stamps
            .iter()
            .any(|(_, upkeep)| upkeep.is_some_and(|n| n > 0))
    );

    for quantum in [1, u64::MAX] {
        let (sample, map) = build(&capture, proposal(&capture, false), quantum);
        let restored = sample_restore(&capture, &sample.snapshot().unwrap(), quantum).unwrap();
        for world in [&sample, &restored] {
            let game = world.test_game();
            assert_eq!(
                turn_history(game, 0)
                    .filter(|fact| matches!(fact, history_query::HistoryFact::Drew {}))
                    .count(),
                turn_history(&root, 0)
                    .filter(|fact| matches!(fact, history_query::HistoryFact::Drew {}))
                    .count(),
            );
            for (actual, expected) in game.state.rules.players.iter().zip(&rules.players) {
                assert_eq!(actual.upkeeps, expected.upkeeps);
            }
            for (handle, upkeep) in &stamps {
                let handle = map.object(handle).unwrap();
                let id = game.resolve_handle(viewer, &handle).unwrap();
                assert_eq!(game.object_before(id).unwrap().control_upkeeps, *upkeep);
            }
        }
    }
}

#[test]
fn sampled_world_and_restore_install_the_previous_turn_cast_and_move() {
    use crate::search_adversarial::{
        build, capture_following_command_cast, proposal, sample_restore,
    };
    use history_query::HistoryFact;

    let (capture, cast_turn) = capture_following_command_cast();
    for quantum in [1, u64::MAX] {
        let (sample, _) = build(&capture, proposal(&capture, false), quantum);
        let restored = sample_restore(&capture, &sample.snapshot().unwrap(), quantum).unwrap();
        for world in [&sample, &restored] {
            let records = &world.test_game().state.rules.history.records;
            assert!(records.iter().any(|record| {
                record.turn == cast_turn
                    && record.player == PlayerId(0)
                    && matches!(&record.fact, HistoryFact::Cast { cast }
                        if cast.from == (Zone::Command { owner: PlayerId(0) })
                            && cast.spell.characteristics.legendary && cast.spell.object.is_none())
            }));
            assert!(records.iter().any(|record| {
                record.turn == cast_turn
                    && matches!(&record.fact, HistoryFact::Moved { to: Some(Zone::Battlefield), appearance, .. }
                        if appearance.characteristics.legendary && appearance.object.is_some())
            }));
        }
    }
}

#[test]
fn concealed_damage_source_history_rejects_at_the_ledger_row() {
    let mut game = crate::search_adversarial::root_with_public_lands();
    let id = game
        .state
        .rules
        .objects
        .values()
        .find(|object| object.zone == (Zone::Hand { owner: PlayerId(1) }))
        .unwrap()
        .id;
    let source = Box::new((&game.object_before(id).unwrap()).into());
    let turn = game.state.rules.turn.number;
    let index = game.state.rules.history.records.len();
    game.state.rules.history.push(history_query::HistoryRecord {
        id: history_query::HistoryId::Actual(EventId {
            occurrence: OccurrenceId {
                batch: 0,
                path: vec![],
            },
            member: 0,
        }),
        turn,
        combat: None,
        player: PlayerId(1),
        fact: history_query::HistoryFact::Damaged {
            source,
            combat: true,
            amount: 1.into(),
        },
    });
    let outcome = game.capture_search(PlayerId(0), Budget::unlimited());
    let CaptureOutcome::Rejected(SearchRejection::UnsupportedHistory(path)) = outcome else {
        panic!("concealed source facts should reject at capture");
    };
    assert_eq!(
        path,
        format!("history.records[{index}].damage.appearance (turn {turn})")
    );
}

#[test]
fn face_down_root_rejects_without_exporting_the_card_identity() {
    let mut game = crate::search_adversarial::root_with_public_lands();
    let object = game
        .state
        .rules
        .objects
        .values()
        .find(|o| o.zone == Zone::Battlefield && o.controller == PlayerId(1))
        .unwrap()
        .id;
    game.state
        .rules
        .objects
        .get_mut(&object.card)
        .unwrap()
        .face_down = true;
    let QueryResult::Complete(QueryValue::Observation(observation)) =
        game.observe(PlayerId(0), Budget::unlimited())
    else {
        panic!("root observation");
    };
    let view = observation.view;
    let row = view.objects.iter().position(|o| o.face_down).unwrap();
    assert!(view.objects[row].oracle_id.is_empty());
    let before = game.state_digest().unwrap();
    let result = game.capture_search(PlayerId(0), Budget::unlimited());
    let CaptureOutcome::Rejected(SearchRejection::UnsupportedHistory(path)) = result else {
        panic!("face-down card should reject at capture");
    };
    assert_eq!(path, format!("observation.view.objects[{row}].visibility"));
    assert_eq!(game.state_digest().unwrap(), before);
    game.state
        .rules
        .objects
        .get_mut(&object.card)
        .unwrap()
        .face_down = false;
    let index = game.state.knowledge.visibility[0].history.len();
    game.state.knowledge.visibility[0].history.push_public(view);
    let result = game.capture_search(PlayerId(0), Budget::unlimited());
    let CaptureOutcome::Rejected(SearchRejection::UnsupportedHistory(path)) = result else {
        panic!("past face-down card should reject at capture");
    };
    assert_eq!(
        path,
        format!("permitted_history[{index}].objects[{row}].visibility")
    );
}

pub(crate) fn format_projection_capture() -> String {
    let mut game = crate::search_adversarial::root_with_public_lands();
    game.state.rules.players[0]
        .restricted_mana
        .push(mtg_contracts::mana_spend::RestrictedMana {
            restriction: mtg_contracts::ManaUnitRule::new(
                vec![mtg_contracts::ManaSpendPermit::Activation {
                    source: mtg_contracts::kir::Pred::default(),
                    battlefield: false,
                }],
                None,
            ),
            color: mtg_contracts::Color::C,
            amount: 2.into(),
        });
    let capture = complete(&game);
    canonical(capture.data()).unwrap()
}

pub(crate) fn format_completion_capture() -> String {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let bears = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    bears.source_labels = None;
    bears
        .spell
        .as_mut()
        .unwrap()
        .optional_additional_costs
        .push(OptionalCostDeclaration {
            identity: KICKER_COST.into(),
            source_block: 0,
            terms: vec![CostTerm::Mana {
                cost: ManaCost {
                    generic: 1.into(),
                    colored: vec![],
                },
            }],
            repeatable: false,
            permanent_completion: None,
            condition: None,
        });
    bears.capabilities = bears.requirements();
    let mut game = Game::new(
        Board::new(catalog, "format-search-completion")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .libraries("Forest", 92)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    let d = Driver::request(&mut game, 1);
    assert_eq!(d.reason, Reason::AdditionalCosts);
    game.respond(d.player, d.id, d.pick_one(&d.candidates[0]).unwrap())
        .unwrap();
    Driver::pay(&mut game, &[1, 2, 3]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    let witness = SearchWorldWitness::new(&game);
    let capture = witness.capture(PlayerId(0), Budget::unlimited()).unwrap();
    let wire = canonical(capture.data()).unwrap();
    assert!(
        wire.contains(r#""completion":{"costs":{"face":"front","oracle_id":"#),
        "{wire}"
    );
    assert!(wire.contains(r#""selected":["kicker"]"#), "{wire}");
    wire
}

pub(crate) fn block_history_shape() -> Game {
    use mtg_contracts::kir::{CombatRequirement, Scope, StaticEffect, StaticRule};

    let mut catalog = FixtureCatalog::Witness.get().clone();
    let guard = catalog
        .definitions
        .iter_mut()
        .find(|definition| definition.name == "Grizzly Bears")
        .unwrap();
    // A synthetic block-capacity rule lets one cohort retain more than one
    // anonymous counterpart after combat damage.
    guard.source_labels = None;
    guard.static_abilities.push(mtg_contracts::StaticAbility {
        functioning_zone: mtg_contracts::FunctioningZone::Battlefield,
        effect: StaticEffect::Rule {
            rule: StaticRule::Combat {
                affects: Scope::Source,
                requirement: CombatRequirement::AdditionalBlocks(1),
            },
            condition: None,
        },
    });
    guard.capabilities = guard.requirements();
    let mut game = Game::new(
        Board::new(catalog, "block-history-projection")
            .step(TurnStep::BeginningCombat)
            .permanent_or_hand("Isamaru, Hound of Konda", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Glorious Anthem", 1, 1, false)
            .permanent_or_hand("Glorious Anthem", 1, 1, false)
            .libraries("Forest", 92)
            // Scenarios skip private draw memory. Start with one extra card
            // for the viewer's draw before the capture root.
            .library_card("Forest", 1)
            .prepare(),
    );
    let attacker = Driver::object(&game, 0);
    let second = Driver::object(&game, 1);
    let blocker = Driver::object(&game, 2);
    let combat_turn = game.turn().number;
    for _ in 0..100 {
        let decision = Driver::request(&mut game, u64::MAX);
        if game.turn().number > combat_turn && game.turn().step == TurnStep::PrecombatMain {
            assert_eq!(decision.player, PlayerId(1));
            assert!(game.current(attacker).is_err());
            assert!(game.current(second).is_err());
            assert!(game.current(blocker).is_ok());
            return game;
        }
        let answer = match decision.reason {
            Reason::Priority => decision.select(Candidate::Action {
                action: Action::Pass,
            }),
            Reason::Attackers => {
                decision.attack(vec![(attacker, PlayerId(1)), (second, PlayerId(1))])
            }
            Reason::Blockers => decision.block(vec![(blocker, attacker), (blocker, second)]),
            Reason::CombatDamage { source, .. } if source == blocker => {
                decision.damage_to(vec![(attacker, 2.into()), (second, 2.into())])
            }
            reason => panic!("unexpected decision {reason:?}"),
        };
        game.respond(decision.player, decision.id, answer).unwrap();
    }
    panic!("next precombat main");
}

pub(crate) fn format_block_history_capture() -> String {
    let witness = SearchWorldWitness::new(&block_history_shape());
    let capture = witness.capture(PlayerId(1), Budget::unlimited()).unwrap();
    canonical(capture.data()).unwrap()
}

#[test]
fn sampled_block_history_retains_anonymous_departed_counterparts() {
    use history_query::HistoryFact;
    use mtg_contracts::kir::HistoryCombatRole;

    let game = block_history_shape();
    let viewer = PlayerId(1);
    let witness = SearchWorldWitness::new(&game);
    for quantum in [1, u64::MAX] {
        let budget = Budget::new(quantum);
        let capture = witness.capture(viewer, budget).unwrap();
        let blocker_handle = capture
            .data()
            .context
            .observation
            .view
            .objects
            .iter()
            .find(|object| object.oracle_id == oracle_id(&game.prepared.catalog, "Grizzly Bears"))
            .unwrap()
            .handle
            .clone();
        let proposal = crate::search_adversarial::proposal(&capture, false);
        let mut outcome = witness.build(&capture, proposal, budget);
        let (sample, map) = loop {
            match outcome {
                SampleBuildOutcome::Complete { game, root_map } => break (game, root_map),
                SampleBuildOutcome::Incomplete { work, .. } => outcome = work.resume(budget),
                SampleBuildOutcome::Rejected(reason) => panic!("sample build: {reason:?}"),
            }
        };
        let snapshot = sample.snapshot().unwrap();
        let mut outcome = witness.restore(&capture, &snapshot, budget);
        let restored = loop {
            match outcome {
                SampleRestoreOutcome::Complete(game) => break game,
                SampleRestoreOutcome::Incomplete { work, .. } => outcome = work.resume(budget),
                SampleRestoreOutcome::Rejected(reason) => panic!("sample restore: {reason:?}"),
            }
        };
        for world in [&sample, &restored] {
            let installed = world.test_game();
            let pile = &capture.data().context.observation.view.players[0].graveyard;
            assert_eq!(pile.len(), 2);
            let mapped_pile = pile
                .iter()
                .map(|handle| {
                    installed
                        .resolve_handle(viewer, &map.object(handle).unwrap())
                        .unwrap()
                })
                .collect::<Vec<_>>();
            assert_eq!(installed.state.rules.graveyards[0], mapped_pile);
            let blocker = installed
                .resolve_handle(viewer, &map.object(&blocker_handle).unwrap())
                .unwrap();
            assert!(installed.state.rules.history.records.iter().any(|record| {
                record.turn + 1 == installed.turn().number && matches!(&record.fact,
                    HistoryFact::Declared { role: HistoryCombatRole::Blocker, participant, counterparts, .. }
                    if participant.object == Some(blocker)
                        && matches!(&counterparts[..], [first, second]
                            if first.object.is_none() && first.characteristics.legendary
                                && second.object.is_none() && !second.characteristics.legendary))
            }));
        }
    }
}

/// CR 119.3, 800.4i: a player who lost four life and then left still has
/// the greatest settled loss this turn. The sampled world installs the same
/// public life rows, so the live and sampled reads agree.
#[test]
fn sampled_world_keeps_a_departed_players_settled_life_loss() {
    use mtg_contracts::kir::{
        HistoryAggregate, HistoryEvent, HistoryField, HistoryPlayer, HistoryQuery, HistoryWindow,
    };

    let mut game = Game::new(
        Board::new(FixtureCatalog::Witness.get().clone(), "departed-life-loss")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Sign in Blood", 0, 0, true)
            .permanent_or_hand("Sign in Blood", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            // The search root admits a viewer library of 92 with no draws.
            .libraries("Forest", 92)
            .prepare(),
    );
    for (card, swamps) in [(0, [2, 3]), (1, [4, 5])] {
        Driver::cast(&mut game, CardId(card));
        let decision = Driver::request(&mut game, u64::MAX);
        let answer = decision.entity_targets(vec![TargetEntity::Player {
            player: PlayerId(1),
        }]);
        game.respond(decision.player, decision.id, answer).unwrap();
        Driver::pay(&mut game, &swamps);
        loop {
            Driver::request(&mut game, u64::MAX);
            if game.state.rules.stack.is_empty() {
                break;
            }
            Driver::pass(&mut game);
        }
    }
    game.concede(PlayerId(1)).unwrap();
    assert_eq!(Driver::request(&mut game, u64::MAX).player, PlayerId(0));
    assert_eq!(game.state.rules.players[1].life, 36.into());
    let query = HistoryQuery {
        window: HistoryWindow::Turn,
        event: HistoryEvent::Life { gain: false },
        player: HistoryPlayer::Any,
        aggregate: HistoryAggregate::MaxPerPlayer {
            field: Some(HistoryField::Amount {}),
        },
    };
    query
        .check_at(mtg_contracts::kir::HistoryReader::Trigger)
        .unwrap();
    assert_eq!(
        game.read_controller_history(&query, PlayerId(0)),
        Ok(4.into())
    );

    let witness = SearchWorldWitness::new(&game);
    for quantum in [1, u64::MAX] {
        let budget = Budget::new(quantum);
        let capture = witness.capture(PlayerId(0), budget).unwrap();
        let proposal = crate::search_adversarial::proposal(&capture, false);
        let mut outcome = witness.build(&capture, proposal, budget);
        let sample = loop {
            match outcome {
                SampleBuildOutcome::Complete { game, .. } => break game,
                SampleBuildOutcome::Incomplete { work, .. } => outcome = work.resume(budget),
                SampleBuildOutcome::Rejected(reason) => panic!("sample build: {reason:?}"),
            }
        };
        let snapshot = sample.snapshot().unwrap();
        let mut outcome = witness.restore(&capture, &snapshot, budget);
        let restored = loop {
            match outcome {
                SampleRestoreOutcome::Complete(game) => break game,
                SampleRestoreOutcome::Incomplete { work, .. } => outcome = work.resume(budget),
                SampleRestoreOutcome::Rejected(reason) => panic!("sample restore: {reason:?}"),
            }
        };
        for world in [&sample, &restored] {
            assert_eq!(
                world
                    .test_game()
                    .read_controller_history(&query, PlayerId(0)),
                Ok(4.into())
            );
        }
    }
}
