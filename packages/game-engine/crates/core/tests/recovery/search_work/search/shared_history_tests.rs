//! Full old-owned public capture oracle and exact budget/authority boundaries.
use super::*;

fn root() -> Game {
    root_with_mulligans(2)
}
fn root_with_mulligans(mulligans: u8) -> Game {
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
                flag: if player.0 == 0 && *mulligans_taken < mulligans {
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
fn old_history(c: &SearchCapture) -> Vec<PermittedView> {
    c.data()
        .context
        .permitted_history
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
    let old = old_history(c);
    let knowledge = &g.state.knowledge.visibility[0];
    assert_eq!(old.len() as u64, knowledge.history_len);
    assert_eq!(
        old.last().cloned(),
        knowledge.last_view.as_ref().map(|view| view.to_public())
    );
    let mut chain = String::new();
    for view in &old {
        let mut sink = Sha256Sink::new();
        sink.update(mtg_core::testkit::VIEW_HISTORY_DOMAIN);
        sink.update(chain.as_bytes());
        sink.update(b"\0");
        sink.update(canonical(view).unwrap().as_bytes());
        chain = sink.finalize_hex();
    }
    assert_eq!(chain, knowledge.history_digest);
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
    let mut tampered = g.fork();
    tampered.state.knowledge.visibility[0].history_digest = "0".repeat(64);
    assert!(matches!(
        tampered.capture_search(PlayerId(0), Budget::unlimited()),
        CaptureOutcome::Rejected(SearchRejection::Invariant(_))
    ));
    let edited = root_with_mulligans(1);
    assert_ne!(complete(&edited).context_id(), c.context_id());
    assert_eq!(canonical(c.data()).unwrap(), bytes);
    drop(tampered);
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
    bad.state.knowledge.visibility[0]
        .last_view
        .as_mut()
        .unwrap()
        .update_public(|v| v.viewer = PlayerId(3));
    assert!(matches!(
        bad.capture_search(PlayerId(0), Budget::unlimited()),
        CaptureOutcome::Rejected(SearchRejection::Invariant(_))
    ));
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
    // A real card that was face down earlier and is now face up must still
    // reject capture through replay-derived permitted_history.
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let bears = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    bears.source_labels = None;
    bears.face_down = Some(FaceDownCast {
        kind: FaceDownKind::Morph,
        cost: ManaCost {
            generic: 1.into(),
            colored: vec![],
        },
    });
    bears.capabilities = bears.requirements();
    let mut morph = Game::new(
        Board::new(catalog, "past-face-down-history")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .libraries("Forest", 92)
            .library_card("Forest", 0)
            .library_card("Forest", 1)
            .library_card("Forest", 2)
            .library_card("Forest", 3)
            .prepare(),
    );
    let card = Driver::object(&morph, 0);
    Driver::action(&mut morph, Action::CastFaceDown { card });
    Driver::request(&mut morph, u64::MAX);
    Driver::pay(&mut morph, &[1, 2, 3]);
    while !morph.state.rules.stack.is_empty() {
        Driver::pass(&mut morph);
        Driver::request(&mut morph, u64::MAX);
    }
    let permanent = Driver::object(&morph, 0);
    assert!(morph.current(permanent).unwrap().face_down);
    Driver::action(&mut morph, Action::TurnFaceUp { object: permanent });
    Driver::request(&mut morph, u64::MAX);
    Driver::pay(&mut morph, &[4]);
    assert!(!morph.current(permanent).unwrap().face_down);
    // Advance to seat 0's next turn so Turn 1's cast record ages out of
    // rules.history and only replay-derived permitted_history remembers it.
    for _ in 0..200 {
        let decision = Driver::request(&mut morph, u64::MAX);
        if morph.turn().number >= 5
            && morph.turn().step == TurnStep::PrecombatMain
            && decision.player == PlayerId(0)
            && decision.reason == Reason::Priority
        {
            break;
        }
        let answer = match decision.reason {
            Reason::Priority => decision.select(Candidate::Action {
                action: Action::Pass,
            }),
            Reason::Attackers => decision.attack(vec![]),
            Reason::Blockers => decision.block(vec![]),
            Reason::Discard => {
                let count = decision.required_count();
                let offered = decision.objects_offered();
                decision.pick_objects(offered[..count].to_vec())
            }
            other => panic!("unexpected decision advancing past morph turn: {other:?}"),
        };
        morph.respond(decision.player, decision.id, answer).unwrap();
    }
    assert_eq!(morph.turn().number, 5);
    let QueryResult::Complete(QueryValue::SearchContext(morph_context)) =
        morph.search_context(PlayerId(0), "face-down-index".into(), Budget::unlimited())
    else {
        panic!("morph search context");
    };
    let (index, row) = morph_context
        .permitted_history
        .iter()
        .enumerate()
        .find_map(|(i, view)| {
            view.objects
                .iter()
                .position(|object| object.face_down)
                .map(|r| (i, r))
        })
        .expect("past face-down view in replay-derived history");
    let witness = SearchWorldWitness::new(&morph);
    let Err(SearchRejection::UnsupportedHistory(path)) =
        witness.capture(PlayerId(0), Budget::unlimited())
    else {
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
