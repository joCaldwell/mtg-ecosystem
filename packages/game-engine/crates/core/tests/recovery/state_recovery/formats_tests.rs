//! Golden wire fingerprints for Observation, Snapshot and SavedWork. Re-pin
//! the fingerprint after reviewing a changed shape. See `formats` for the
//! version policy.
//!
//! `Observation` derives `JsonSchema`, so its pin covers the complete schema.
//! The private `Snapshot` and `SavedWork` envelopes do not (deriving it across
//! all rules state would add schema code to every core build), so their pins
//! are a structural shape over representative instances (a Foundations pod,
//! and a game paused inside a resolving spell's choice): every object key and
//! JSON type reached, with ID-keyed maps folded. That catches added, removed,
//! renamed or retyped fields on the reached state; payloads of enum variants
//! a representative never reaches are not covered. A third representative
//! pays a spell with a pain land's colored mana ability, reaching a selected
//! printed mana ability, its rider's retained damage batch and a kept receipt; a
//! fourth stops a granted mana ability at its color choice; a fifth puts a
//! loyalty ability and its source's prior-row facts on the stack; a sixth
//! fills a held mana receipt's cost event identities and ledger delta; a
//! seventh suspends a counted draw between attempts; an eighth suspends a
//! proliferate on a replacement order, crosses a departure and commits
//! its lineage; a ninth suspends an evaluated move on a commander owner's
//! choice. Damage settlement samples retain positive hits, resulting balances,
//! replacement proofs and cancelled recipients; a kernel damage step held
//! at its batch saves each recipient's hits.
//! A restricted mana pool retains its purchase predicates and spend effect.
//! A mana child awaiting a color holds the parent credit, an earlier child
//! credit and the frozen occurrence that caused both matches.
//! The Saga chapter retains a counter placement receipt and its keyed amount.
//! The per-counter watcher identifies a unit of a settled entry placement.
//! The delayed death sample retains its watched battlefield incarnation.
//! A graveyard cast keeps its original slot and a nonempty pile.
//! A written mana tap saves an in-progress choice and the settled member receipts.
//! A chosen mana sacrifice retains its departure proof and retired handles.
//! A resolving move replacement retains the announced permanent incarnation.
//! An original modal cast retains the condition read during announcement.
//! A chosen counter cost retains the announced count and the paid before-fact.
//! Source-grouped damage retains the group's common dealer as an event object.
//! A delayed step retains the enclosing event object's incarnation.
use super::*;
use mtg_contracts::kir::{Atom, CounterKind, EventPattern, Pred};
use mtg_contracts::{canonical, sha256};
use mtg_core::testkit::formats::*;
use serde_json::Value;
use std::collections::BTreeSet;

const OBSERVATION_PIN: (u32, &str) = (
    119,
    "8c890ff6ebbccc5b4eec1b1dc0737285b0a2574ce39543812351a199918ec796",
);
const SNAPSHOT_PIN: (u32, &str) = (
    151,
    "316ebe7493a60d1253a35b13d1c285980d4798af0730a875626b8387aa43da6d",
);
const WORK_PIN: (u32, &str) = (
    71,
    "99c711c3f23fcbfb775fc8f04492c6fe13a4e92465ad3547f6da242edf8296b0",
);
const CAPTURE_PIN: (u32, &str) = (
    3,
    "df04df2635d31dd1b74b94e0a73310122cbbdd4aa6bae2798bfaf89312a8be8b",
);

#[test]
fn capture_shape_fingerprint_is_pinned_to_capture_version() {
    use crate::search_work::search::shared_history_tests::{
        format_block_history_capture, format_completion_capture, format_projection_capture,
    };
    let samples = [
        format_projection_capture(),
        format_block_history_capture(),
        format_completion_capture(),
    ]
    .map(|wire| {
        let mut value: Value = serde_json::from_str(&wire).unwrap();
        let battlefield = value["projection"]["battlefield"].as_object_mut().unwrap();
        // Opaque handles index the supplemental root facts.
        assert!(!battlefield.is_empty());
        *battlefield = std::mem::take(battlefield)
            .into_values()
            .enumerate()
            .map(|(index, facts)| (index.to_string(), facts))
            .collect();
        canonical(&value).unwrap()
    });
    let actual = shape_digest(&samples);
    check(
        "SearchCaptureData",
        "CAPTURE_VERSION",
        CAPTURE_VERSION,
        CAPTURE_PIN,
        &actual,
    );
}

fn check(format: &str, constant: &str, version: u32, pin: (u32, &str), actual: &str) {
    if pin == (version, actual) {
        return;
    }
    if version == pin.0 {
        // Shapes change in place until a consumer reads them (formats.rs).
        panic!(
            "{format} wire format changed: keep {constant} and re-pin ({version}, {actual:?}) \
             in formats_tests.rs after reviewing the {format} change"
        );
    }
    panic!(
        "{format}: {constant} is {version}; re-pin ({version}, {actual:?}) in formats_tests.rs \
         after reviewing the {format} change"
    );
}

/// Shape of one JSON value. Objects whose keys are all identifiers (decimal
/// handles, UUIDs, digests) are maps: their values fold into one shape.
fn shape(value: &Value) -> Value {
    fn identifier(key: &str) -> bool {
        !key.is_empty()
            && (key.bytes().all(|b| b.is_ascii_digit())
                || key.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') && key.len() >= 32)
    }
    fn union(shapes: impl IntoIterator<Item = Value>) -> Value {
        let set = shapes
            .into_iter()
            .map(|s| canonical(&s).unwrap())
            .collect::<BTreeSet<_>>();
        Value::Array(
            set.into_iter()
                .map(|s| serde_json::from_str(&s).unwrap())
                .collect(),
        )
    }
    match value {
        Value::Null => "null".into(),
        Value::Bool(_) => "bool".into(),
        Value::Number(_) => "number".into(),
        Value::String(_) => "string".into(),
        Value::Array(items) => serde_json::json!({ "array": union(items.iter().map(shape)) }),
        Value::Object(map) if !map.is_empty() && map.keys().all(|k| identifier(k)) => {
            serde_json::json!({ "map": union(map.values().map(shape)) })
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), shape(v)))
                .collect::<serde_json::Map<_, _>>(),
        ),
    }
}

fn shape_digest(samples: &[String]) -> String {
    let shapes = samples
        .iter()
        .map(|raw| canonical(&shape(&serde_json::from_str(raw).unwrap())).unwrap())
        .collect::<BTreeSet<_>>();
    sha256(canonical(&shapes).unwrap().as_bytes())
}

/// Foundations pod at its opening decision and after one automatic step past it.
fn representatives() -> Vec<Game> {
    let catalog = FixtureCatalog::Match.get().clone();
    let config =
        MatchConfig::for_profile("commander-foundations-v1", [41; 32], PlayerId(2)).unwrap();
    let mut game = Game::new(Prepared::admit_pod(catalog, config).unwrap());
    let mut games = vec![game.fork()];
    for _ in 0..20_000 {
        if !matches!(game.advance(Budget::new(4096)), Advance::Suspended { .. }) {
            break;
        }
    }
    games.push(game);
    games
}

#[test]
fn observation_schema_fingerprint_is_pinned_to_observation_version() {
    let schema = serde_json::to_value(schemars::schema_for!(Observation)).unwrap();
    let actual = sha256(canonical(&schema).unwrap().as_bytes());
    check(
        "Observation",
        "OBSERVATION_VERSION",
        OBSERVATION_VERSION,
        OBSERVATION_PIN,
        &actual,
    );
}

#[test]
fn sdk_3_snapshot_rejects_missing_or_malformed_graveyard_membership() {
    let game = suspended_cast_order();
    let prepared = game.prepared.as_ref().clone();
    let mut missing: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    missing["state"]
        .as_object_mut()
        .unwrap()
        .remove("graveyards")
        .unwrap();
    assert!(Game::restore(prepared.clone(), &canonical(&missing).unwrap()).is_err());

    let member = *game.state.rules.graveyards[0].last().unwrap();
    for (seat, pile) in [(0, vec![]), (0, vec![member, member]), (1, vec![member])] {
        let mut state = game.fork();
        state.state.rules.graveyards[seat] = pile;
        assert!(Game::restore(prepared.clone(), &state.snapshot().unwrap()).is_err());
    }
}

/// A live resolving frame: the Actions scenario's edict has resolved to its
/// target player's sacrifice choice (CR 608.2), so the snapshot carries the
/// `ResolutionChoice` around a `Resolving` frame and its invocation's stack
/// entry. Fixed inputs make it deterministic; restoring it must reproduce it.
pub(super) fn actions_scenario() -> Prepared {
    FixtureCatalog::Action.admit(ScenarioConfig::actions())
}

pub(super) fn cast_edict(prepared: Prepared) -> Game {
    cast_edict_at(prepared, vec![PlayerId(1)])
}

pub(super) fn cast_edict_at(prepared: Prepared, targets: Vec<PlayerId>) -> Game {
    let mut game = Game::new(prepared);
    let answer = |game: &mut Game, response: Answer| {
        let Advance::AwaitingDecision(request) = game.advance(Budget::unlimited()) else {
            panic!("expected a decision before {response:?}")
        };
        game.respond(request.player, request.id, response).unwrap();
    };
    {
        let selected_answer = game.next_test_decision().cast(CardId(4));
        answer(&mut game, selected_answer)
    };
    {
        let selected_answer = game.next_test_decision().player_targets(targets);
        answer(&mut game, selected_answer)
    };
    for land in [2, 3] {
        let object = game.object_id(CardId(land)).unwrap();
        {
            let selected_answer = game.next_test_decision().activate_mana(object);
            answer(&mut game, selected_answer)
        };
    }
    {
        let selected_answer = Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        };
        answer(&mut game, selected_answer)
    };
    {
        let selected_answer = Answer::Pay {
            pay: PayAnswer::Spend {
                unrestricted: BTreeMap::from([
                    (Color::B, Quantity::from(1)),
                    (Color::G, Quantity::from(1)),
                ]),
            },
        };
        answer(&mut game, selected_answer)
    };
    for _ in 0..game.live_players().len() {
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            answer(&mut game, selected_answer)
        };
    }
    game
}

/// CR 113.10a: a granted mana ability waiting for its color, on a land
/// whose synthetic artifact grants lands their controller controls "{T}:
/// Add one mana of any color." Frozen witnesses live in `mtg-witness`.
fn granted_mana() -> Game {
    use mtg_contracts::kir::{Atom, Change, Pred, Scope, StaticEffect};
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let relic = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Darksteel Relic")
        .unwrap();
    relic.source_labels = None;
    let static_ability = relic.static_abilities.len() as u32;
    relic.static_abilities.push(mtg_contracts::StaticAbility {
        functioning_zone: mtg_contracts::FunctioningZone::Battlefield,
        effect: StaticEffect::continuous(
            Scope::matching(Pred(vec![
                Atom::Type {
                    kind: CardKind::Land,
                },
                Atom::ControlledBy {
                    player: mtg_contracts::kir::PlayerExpr::static_controller(),
                },
            ])),
            vec![Change::GrantAbility {
                ability: mtg_contracts::kir::GrantedAbility::Mana(mtg_contracts::ManaAbility {
                    spend_restriction: None,
                    restriction: None,
                    condition: None,
                    costs: mtg_contracts::ActivationCost(vec![mtg_contracts::CostTerm::TapSource]),
                    hybrid_mana: vec![],
                    production: mtg_contracts::ManaProduction::AnyColor,
                    riders: vec![],
                    source_block: 0,
                }),
            }],
        ),
    });
    relic.capabilities = relic.requirements();
    relic.validate().unwrap();
    let prepared = Board::new(catalog, "granted-mana-format-witness")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Darksteel Relic", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::new(prepared);
    let forest = Driver::object(&game, 1);
    let activate = game.next_test_decision().activate_mana(forest);
    Driver::answer(&mut game, u64::MAX, activate);
    let d = Driver::request(&mut game, u64::MAX);
    let answer = d
        .pick_one(&Candidate::ManaAbility {
            ability: ManaAbilityIdentity::Granted {
                grant: mtg_core::GrantedAbilityId {
                    grantor: Driver::object(&game, 0),
                    static_ability,
                    change: 0,
                },
            },
        })
        .unwrap();
    game.respond(d.player, d.id, answer).unwrap();
    assert!(matches!(
        Driver::request(&mut game, u64::MAX).reason,
        Reason::ManaColor { .. }
    ));
    game
}

/// CR 733.1: a held mana receipt whose cost published actuals, as a
/// sacrificed source's would (cards admit sacrifice mana costs only on
/// predefined tokens, which no fixture board here creates): its event
/// identities and every ledger delta field. Only its JSON shape is
/// fingerprinted.
fn sacrificed_mana_receipt() -> String {
    fn fill(value: &mut Value) -> bool {
        match value {
            Value::Object(map) if map.contains_key("cost_events") => {
                map.insert(
                    "cost_events".into(),
                    serde_json::to_value([EventId {
                        occurrence: OccurrenceId {
                            batch: 1,
                            path: vec![0],
                        },
                        member: 0,
                    }])
                    .unwrap(),
                );
                map.insert(
                    "ledger".into(),
                    serde_json::json!({ "records": [{
                        "id": {"actual": {"occurrence": {"batch": 1, "path": [0]}, "member": 0}},
                        "turn": 1, "combat": null, "player": PlayerId(0),
                        "fact": {"fact": "life", "gain": false, "amount": Quantity::from(2)}
                    }] }),
                );
                true
            }
            Value::Object(map) => map.values_mut().any(fill),
            Value::Array(items) => items.iter_mut().any(fill),
            _ => false,
        }
    }
    let game = mana_riders().pop().unwrap();
    let mut sample: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    assert!(fill(&mut sample["state"]), "a held mana receipt");
    // The shape must round-trip through the real receipt type.
    let mut receipt = None;
    fn find(value: &Value, out: &mut Option<ManaActivationReceipt>) {
        match value {
            Value::Object(map) if map.contains_key("cost_events") => {
                *out = Some(serde_json::from_value(value.clone()).unwrap())
            }
            Value::Object(map) => map.values().for_each(|v| find(v, out)),
            Value::Array(items) => items.iter().for_each(|v| find(v, out)),
            _ => {}
        }
    }
    find(&sample["state"], &mut receipt);
    assert_eq!(receipt.unwrap().ledger.records.len(), 1);
    serde_json::to_string(&sample).unwrap()
}

/// CR 605.3a-b, 733.1: a cast paid by Yavimaya Coast's second printed mana
/// ability, sampled at its color choice (a nonzero ability index), inside its
/// damage rider's suspended transaction, and with its kept receipt retained
/// by the cast.
fn mana_riders() -> Vec<Game> {
    let prepared = Board::new(
        FixtureCatalog::Witness.get().clone(),
        "w3-mana-format-witness",
    )
    .step(TurnStep::PrecombatMain)
    .permanent_or_hand("Colossal Dreadmaw", 0, 0, true)
    .permanent_or_hand("Yavimaya Coast", 0, 0, false)
    .libraries("Forest", 4)
    .prepare();
    let mut game = Game::new(prepared);
    Driver::cast(&mut game, CardId(0));
    let coast = Driver::object(&game, 1);
    let activate = game.next_test_decision().activate_mana(coast);
    Driver::answer(&mut game, u64::MAX, activate);
    let d = Driver::request(&mut game, u64::MAX);
    let answer = d
        .pick_one(&Candidate::ManaAbility {
            ability: ManaAbilityIdentity::Printed { index: 1 },
        })
        .unwrap();
    game.respond(d.player, d.id, answer).unwrap();
    let mut samples = vec![];
    let d = Driver::request(&mut game, u64::MAX);
    assert!(matches!(d.reason, Reason::ManaColor { .. }));
    samples.push(game.fork());
    let answer = d.pick_one(&Candidate::Color { color: Color::G }).unwrap();
    game.respond(d.player, d.id, answer).unwrap();
    while !matches!(&game.state.rules.frame, Frame::SettleBatch { batch } if batch.damage().is_some())
    {
        assert!(matches!(
            game.advance(Budget::new(1)),
            Advance::Suspended { .. }
        ));
    }
    samples.push(game.fork());
    let d = Driver::request(&mut game, u64::MAX);
    assert!(matches!(d.reason, Reason::Mana { .. }));
    samples.push(game);
    samples
}

fn mid_resolution() -> Game {
    let mut game = cast_edict(actions_scenario());
    let Advance::AwaitingDecision(Decision {
        player,
        reason: Reason::Sacrifice,
        ..
    }) = game.advance(Budget::unlimited())
    else {
        panic!("the edict resolves to its target player's sacrifice")
    };
    assert_eq!(player, PlayerId(1));
    assert!(matches!(game.state.rules.frame, Frame::Kernel { .. }));
    let restored =
        Game::restore(game.prepared.as_ref().clone(), &game.snapshot().unwrap()).unwrap();
    assert_eq!(
        restored.state_digest().unwrap(),
        game.state_digest().unwrap()
    );
    game
}

fn suspended_battlefield_entry() -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let land = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Forest")
        .unwrap();
    land.source_labels = None;
    land.static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: StaticEffect::PayLifeOrEnterTapped { amount: 2.into() },
    });
    land.capabilities = land.requirements();
    let mut game = Game::new(
        Board::new(catalog, "snapshot-entry-choice")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Forest", 0, 0, true)
            .libraries("Forest", 4)
            .prepare(),
    );
    let object = Driver::object(&game, 0);
    Driver::action(&mut game, Action::PlayLand { object });
    assert_eq!(
        Driver::request(&mut game, u64::MAX).reason,
        Reason::OptionalEffect
    );
    game
}

#[test]
fn suspended_land_play_rejects_rehashed_tampering() {
    let game = suspended_battlefield_entry();
    let raw = game.snapshot().unwrap();
    let prepared = game.prepared.as_ref();
    Game::restore(prepared.clone(), &raw).unwrap();
    for (tamper, expected) in [
        ("controller", "invalid suspended land play origin"),
        (
            "zone",
            "invalid suspended land play: invalid or unsupported land play",
        ),
        ("cause", "invalid suspended battlefield entry cause"),
        ("decision_id", "invalid suspended land play origin"),
        ("resume", "invalid suspended land play origin"),
        ("timing", "invalid suspended land play: land play requires"),
        (
            "allowance",
            "invalid suspended land play: invalid or unsupported land play",
        ),
    ] {
        let mut forged: Snapshot = strict_read(&raw).unwrap();
        let object = Driver::object(&game, 0);
        let mut frame = serde_json::to_value(&forged.state.rules.frame).unwrap();
        match tamper {
            "controller" => frame["entry"]["controller"] = serde_json::json!(PlayerId(1)),
            "zone" => {
                forged
                    .state
                    .rules
                    .objects
                    .get_mut(&object.card)
                    .unwrap()
                    .zone = Zone::Exile
            }
            "cause" => frame["entry"]["cause"] = serde_json::json!(BatchCause::Fixture),
            "decision_id" => frame["entry"]["cause"]["decision_id"] = u64::MAX.into(),
            "resume" => forged.state.rules.frames[0] = Frame::Transition,
            "timing" => {
                forged.state.rules.turn.step = TurnStep::Upkeep;
                forged.state.rules.turn.schedule = PhaseSchedule::printed_through(TurnStep::Upkeep);
            }
            "allowance" => forged.state.rules.turn.lands_played = 1,
            _ => unreachable!(),
        }
        forged.state.rules.frame = serde_json::from_value(frame).unwrap();
        forged.state_sha256 = digest(&forged.state).unwrap();
        let error = Game::restore(prepared.clone(), &canonical(&forged).unwrap())
            .err()
            .expect("tampered entry must not restore");
        assert!(error.starts_with(expected), "{tamper}: {error}");
    }
}

/// Wire shapes no fixture board suspends in: a battlefield search's entry
/// choice with a chosen Aura host, a payment and reveals (CR 303.4f,
/// 614.1c, 701.20a), and a
/// forced tapped entry that still offers its payment, and a private
/// top-order choice and outcome. Only their JSON shape is fingerprinted.
fn library_entry_shapes() -> Vec<String> {
    let game = mid_resolution();
    let object = Driver::object(&game, 0);
    let Frame::Resolve { frame } = &game.state.rules.frames[0] else {
        unreachable!("fixture has a saved resolving frame")
    };
    let snapshot: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let mut entry: Value =
        serde_json::from_str(&suspended_battlefield_entry().snapshot().unwrap()).unwrap();
    entry["state"]["frame"]["entry"]["force_tapped"] = true.into();
    let stage = |progress: &str, field: &str, data: Value| {
        let mut sample = snapshot.clone();
        let mut current = serde_json::to_value(&game.state.rules.frame).unwrap();
        current["task"]["stage"] = serde_json::json!({
            "stage": "step",
            "progress": progress,
            (field): data,
        });
        let decoded: Frame = serde_json::from_value(current.clone()).unwrap();
        assert_eq!(current, serde_json::to_value(decoded).unwrap());
        sample["state"]["frame"] = current;
        sample
    };
    let capture = |progress, phase| {
        stage(
            progress,
            "captured",
            serde_json::json!({
                "chooser": PlayerId(0), "pool": [object], "phase": phase,
            }),
        )
    };
    let search = |phase| {
        stage(
            "search",
            "search",
            serde_json::json!({
                "chooser": PlayerId(0), "from": "library", "maximum": 1, "phase": phase,
            }),
        )
    };
    let search_entry = search(serde_json::json!({
        "phase": "entry", "found": [object],
        "answers": {
            "hosts": [[object, object]],
            "paid": [[object, true]],
            "revealed": [[object, object], [object, null]],
        },
    }));
    let mut frame = frame.clone();
    frame.cursor = 1;
    frame.outcomes = vec![InstructionOutcome::Effect {
        actual: Some(EventFacts {
            player: Some(PlayerId(0)),
            library: Some(LibraryChange {
                placed: Some(LibraryPlacement {
                    end: LibraryEnd::Top,
                    cards: vec![object],
                    random: false,
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
    }];
    let mut completed = snapshot.clone();
    completed["state"]["frame"] = serde_json::to_value(Frame::Resolve { frame }).unwrap();
    let split = search(serde_json::json!({"phase": "split", "found": [object, object]}));
    let grouped = search(serde_json::json!({"phase": "pick", "found": [object]}));
    let found_move = search(serde_json::json!({
        "phase": "settle", "found": [object],
    }));
    let mut bottomed = completed.clone();
    bottomed["state"]["frame"]["frame"]["outcomes"][0] =
        serde_json::to_value(InstructionOutcome::Effect {
            actual: Some(EventFacts {
                player: Some(PlayerId(0)),
                library: Some(LibraryChange {
                    placed: Some(LibraryPlacement {
                        end: LibraryEnd::Bottom,
                        cards: vec![object],
                        random: true,
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }),
        })
        .unwrap();
    bottomed["state"]["visibility"][0]["own_knowledge"] =
        serde_json::json!([OwnKnowledgeAction::LibraryBottomRandomized { count: 2 }]);
    let partition_select = capture("partition_captured", serde_json::json!({"phase": "pick"}));
    let partition_top = capture(
        "partition_captured",
        serde_json::json!({
            "phase": "order_top",
            "selected": [],
        }),
    );
    let partition_bottom = capture(
        "partition_captured",
        serde_json::json!({
            "phase": "order_bottom",
            "selected": [object],
            "top": [],
        }),
    );
    [
        search_entry,
        entry,
        completed,
        split,
        grouped,
        found_move,
        bottomed,
        partition_select,
        partition_top,
        partition_bottom,
    ]
    .iter()
    .map(|value| serde_json::to_string(value).unwrap())
    .collect()
}

fn chosen_cost_shapes() -> Vec<Game> {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let forest = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Forest")
        .unwrap();
    forest.source_labels = None;
    for action in [ChosenCostAction::Discard, ChosenCostAction::Tap] {
        forest.activated.push(ActivatedAbility {
            keyword: None,
            x_mana: 0,
            hybrid_mana: vec![],
            modal: None,
            cost_changes: vec![],
            cost: ActivationCost(vec![CostTerm::Object {
                cost: ObjectCost::Chosen(ChosenObjectCost {
                    minimum_power: None,
                    action,
                    filter: Pred(vec![Atom::Type {
                        kind: CardKind::Land,
                    }]),
                    count: 1,
                    another: false,
                }),
            }]),
            functioning_zone: FunctioningZone::Battlefield,
            restriction: None,
            program: SpellProgram::instructions(SpellTiming::Instant).with_instructions([
                Instruction::act(
                    mtg_contracts::kir::Verb::Draw {
                        player: PlayerExpr::you(Context::Activated),
                        amount: mtg_contracts::kir::Amount::fixed(1),
                    },
                    0,
                ),
            ]),
        });
    }
    forest.capabilities = forest.requirements();
    let prepared = Board::new(catalog, "snapshot-chosen-cost")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, true)
        .empty_libraries()
        .prepare();
    let mut samples = vec![];
    for (ability, card) in [(0, 1), (1, 0)] {
        let mut game = Game::new(prepared.clone());
        let source = Driver::object(&game, 0);
        let object = Driver::object(&game, card);
        Driver::action(
            &mut game,
            Action::ActivateAbility {
                object: source,
                ability: ActivatedAbilityIdentity::Printed { index: ability },
            },
        );
        assert!(matches!(
            Driver::request(&mut game, u64::MAX).reason,
            Reason::ChosenObjectCost { .. }
        ));
        samples.push(game.fork());
        Driver::pick_object(&mut game, object);
        assert_eq!(
            Driver::request(&mut game, u64::MAX).reason,
            Reason::Priority
        );
        samples.push(game);
    }
    samples
}

/// CR 601.2h, 605.3a: a partial selection holds no performed cost.
/// A complete selection keeps a separate tap receipt per permanent.
fn written_mana_tap_shapes() -> [Game; 3] {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let ring = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Sol Ring")
        .unwrap();
    ring.source_labels = None;
    ring.mana_abilities[0].costs = ActivationCost(vec![CostTerm::Object {
        cost: ObjectCost::Chosen(ChosenObjectCost {
            minimum_power: None,
            action: ChosenCostAction::Tap,
            filter: Pred(vec![Atom::Type {
                kind: CardKind::Artifact,
            }]),
            count: 2,
            another: false,
        }),
    }]);
    ring.mana_abilities[0].production = ManaProduction::AnyColor;
    ring.capabilities = ring.requirements();
    let mut game = Game::new(
        Board::new(catalog, "snapshot-written-mana-taps")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let [source, other] = [0, 1].map(|card| Driver::object(&game, card));
    Driver::action(&mut game, Action::ActivateMana { object: source });
    assert!(matches!(
        Driver::request(&mut game, u64::MAX).reason,
        Reason::ChosenObjectCost { .. }
    ));
    assert_restorable(&game);
    let empty = game.fork();
    Driver::pick_object(&mut game, source);
    assert!(matches!(
        Driver::request(&mut game, u64::MAX).reason,
        Reason::ChosenObjectCost { .. }
    ));
    assert_restorable(&game);
    let partial = game.fork();
    Driver::pick_object(&mut game, other);
    assert!(matches!(
        Driver::request(&mut game, u64::MAX).reason,
        Reason::ManaColor { .. }
    ));
    assert_restorable(&game);
    [empty, partial, game]
}

/// The chosen sacrifice is committed before choosing the mana color.
fn chosen_mana_sacrifice_shape() -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let ring = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Sol Ring")
        .unwrap();
    ring.source_labels = None;
    ring.mana_abilities[0].costs = ActivationCost(vec![CostTerm::Object {
        cost: ObjectCost::Chosen(ChosenObjectCost {
            minimum_power: None,
            action: ChosenCostAction::Sacrifice,
            filter: Pred(vec![Atom::Type {
                kind: CardKind::Artifact,
            }]),
            count: 1,
            another: false,
        }),
    }]);
    ring.mana_abilities[0].production = ManaProduction::AnyColor;
    ring.capabilities = ring.requirements();
    let mut game = Game::new(
        Board::new(catalog, "snapshot-chosen-mana-sacrifice")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let [source, other] = [0, 1].map(|card| Driver::object(&game, card));
    Driver::action(&mut game, Action::ActivateMana { object: source });
    assert_eq!(
        Driver::request(&mut game, u64::MAX).reason,
        Reason::SacrificeCost
    );
    Driver::pick_object(&mut game, other);
    assert!(matches!(
        Driver::request(&mut game, u64::MAX).reason,
        Reason::ManaColor { .. }
    ));
    assert_restorable(&game);
    game
}

/// CR 602.5: a conditioned mana ability's receipt in an open mana window,
/// then the conditioned stack activation it paid for, each with the counts
/// read as the activation began.
fn activation_condition_shapes() -> Vec<Game> {
    let you = PlayerExpr::you(Context::Activated);
    let controls = |kind| mtg_contracts::kir::Cond::Compare {
        left: Amount::Count {
            set: SetExpr::battlefield(mtg_contracts::kir::Pred(vec![
                mtg_contracts::kir::Atom::Type { kind },
                mtg_contracts::kir::Atom::ControlledBy {
                    player: you.clone(),
                },
            ])),
        },
        cmp: mtg_contracts::kir::Cmp::AtLeast,
        right: Amount::fixed(1),
    };
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for d in &mut catalog.definitions {
        if d.name == "Forest" {
            d.activated.push(ActivatedAbility {
                keyword: None,
                x_mana: 0,
                hybrid_mana: vec![],
                cost: ActivationCost(vec![CostTerm::Mana {
                    cost: ManaCost {
                        generic: 2.into(),
                        colored: vec![],
                    },
                }]),
                functioning_zone: FunctioningZone::Battlefield,
                restriction: Some(ActivationRestriction {
                    window: None,
                    once_each_turn: false,
                    times_each_turn: None,
                    condition: Some(controls(CardKind::Land)),
                }),
                modal: None,
                cost_changes: vec![],
                program: SpellProgram::instructions(SpellTiming::Instant).with_instructions([
                    Instruction::act(
                        mtg_contracts::kir::Verb::Draw {
                            player: you.clone(),
                            amount: mtg_contracts::kir::Amount::fixed(1),
                        },
                        0,
                    ),
                ]),
            });
        } else if d.name == "Sol Ring" {
            d.mana_abilities[0].condition = Some(controls(CardKind::Artifact));
        } else {
            continue;
        }
        d.source_labels = None;
        d.capabilities = d.requirements();
    }
    let prepared = Board::new(catalog, "snapshot-activation-condition")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Sol Ring", 0, 0, false)
        .libraries("Forest", 2)
        .prepare();
    let mut game = Game::new(prepared);
    let forest = Driver::object(&game, 0);
    let ring = Driver::object(&game, 1);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: forest,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let d = Driver::request(&mut game, u64::MAX);
    let source = d
        .index(&Candidate::Action {
            action: Action::ActivateMana { object: ring },
        })
        .unwrap();
    Driver::answer(
        &mut game,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    );
    Driver::request(&mut game, u64::MAX);
    let window = game.fork();
    Driver::pay(&mut game, &[]);
    assert_eq!(
        Driver::request(&mut game, u64::MAX).reason,
        Reason::Priority
    );
    vec![window, game]
}

/// CR 605.3b, 614.15: pause after a tap cost at conditional color selection.
fn suspended_mana_replacements() -> impl Iterator<Item = Game> {
    use mtg_contracts::{
        ManaProduction, ManaReplacementCondition,
        kir::{Atom, Cmp, Pred},
    };
    let controlled = mtg_contracts::kir::Cond::Compare {
        left: Amount::Count {
            set: SetExpr::battlefield(Pred(vec![Atom::ControlledBy {
                player: PlayerExpr::you(Context::Activated),
            }])),
        },
        cmp: Cmp::AtLeast,
        right: Amount::fixed(1),
    };
    [
        ManaReplacementCondition::LandPlayedThisTurn,
        ManaReplacementCondition::Controlled {
            condition: controlled,
        },
    ]
    .into_iter()
    .map(|condition| {
        let mut catalog = FixtureCatalog::Witness.get().clone();
        let lotus = catalog
            .definitions
            .iter_mut()
            .find(|d| d.name == "Gilded Lotus")
            .unwrap();
        let production = &mut lotus.mana_abilities[0].production;
        *production = ManaProduction::Instead {
            condition,
            original: Box::new(ManaProduction::AnyColor),
            replacement: Box::new(production.clone()),
        };
        lotus.capabilities = lotus.requirements();
        let prepared = Board::new(catalog, "snapshot-mana-replacement")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Gilded Lotus", 0, 0, false)
            .empty_libraries()
            .prepare();
        let mut game = Game::new(prepared);
        let lotus = Driver::object(&game, 0);
        let offer = Driver::request(&mut game, u64::MAX);
        Driver::answer(&mut game, u64::MAX, offer.activate_mana(lotus));
        assert!(matches!(
            Driver::request(&mut game, u64::MAX).reason,
            Reason::ManaColor { .. }
        ));
        let raw = game.snapshot().unwrap();
        assert!(raw.contains(r#""mana":"instead""#));
        Game::restore(game.prepared.as_ref().clone(), &raw).unwrap();
        game
    })
}

/// CR 605.3a: the saved mana activation retains its repeated production
/// while it waits for the mana cost to be paid.
fn suspended_repeated_mana() -> Game {
    use mtg_contracts::{ManaProduction, kir::Pred};
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let ring = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Sol Ring")
        .unwrap();
    let ability = &mut ring.mana_abilities[0];
    ability.costs.0.push(CostTerm::Mana {
        cost: ManaCost {
            generic: 1.into(),
            colored: vec![],
        },
    });
    ability.production = ManaProduction::Repeated {
        symbols: vec![Color::C],
        count: Box::new(Amount::Count {
            set: SetExpr::battlefield(Pred::default()),
        }),
    };
    ring.capabilities = ring.requirements();
    let mut game = Game::new(
        Board::new(catalog, "snapshot-repeated-mana")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let source = Driver::object(&game, 0);
    let offer = Driver::request(&mut game, u64::MAX);
    Driver::answer(&mut game, u64::MAX, offer.activate_mana(source));
    assert!(matches!(
        Driver::request(&mut game, u64::MAX).reason,
        Reason::Mana { .. }
    ));
    let raw = game.snapshot().unwrap();
    assert!(raw.contains(r#""mana":"repeated""#));
    Game::restore(game.prepared.as_ref().clone(), &raw).unwrap();
    game
}

/// Substitute each observed-value variant in a saved resolution check to
/// fingerprint its wire shape.
fn intervening_comparison_shapes() -> impl Iterator<Item = String> {
    let mut sample: Value = serde_json::from_str(&mid_resolution().snapshot().unwrap()).unwrap();
    [
        vec![Observed::Value(5.into())],
        vec![Observed::Absent],
        vec![
            Observed::Members(vec![PlayerId(1), PlayerId(2)]),
            Observed::Value(2.into()),
            Observed::Value(3.into()),
        ],
    ]
    .into_iter()
    .map(move |observed| {
        sample["state"]["frames"][0]["frame"]["condition_check"] =
            serde_json::to_value(ConditionEvidence {
                passed: true,
                observed,
            })
            .unwrap();
        serde_json::to_string(&sample).unwrap()
    })
}

/// CR 701.34a: proliferate as `rules::verbs::keyword_actions` lowers it: a
/// pick of permanents with counters, then of players with counters.
fn proliferate() -> Instruction {
    use mtg_contracts::kir::{
        Amount, ChoiceDomain, Cmp, Cond, Context, Node, PlayerExpr, Ref, SetExpr, Verb,
    };
    let you = PlayerExpr::you(Context::Spell);
    let holders = SetExpr::battlefield(Pred(vec![Atom::Counters {
        counter: None,
        cmp: Cmp::AtLeast,
        value: 1.into(),
    }]));
    let holding = PlayerExpr::Where {
        players: Box::new(PlayerExpr::EachPlayer),
        var: 2,
        condition: Box::new(Cond::Compare {
            left: Amount::PlayerCounters {
                player: PlayerExpr::Is {
                    who: Ref::BoundVar { id: 2 },
                },
                counter: None,
            },
            cmp: Cmp::AtLeast,
            right: Amount::fixed(1),
        }),
    };
    Instruction::Kernel {
        source_block: 0,
        node: Node::Choose {
            var: 0,
            chooser: mtg_contracts::kir::ChoiceBy::decision(you.clone()),
            domain: ChoiceDomain::Objects {
                set: holders.clone(),
                minimum: Amount::fixed(0),
                maximum: Amount::Count { set: holders },
            },
            body: Box::new(Node::Choose {
                var: 1,
                chooser: mtg_contracts::kir::ChoiceBy::decision(you),
                domain: ChoiceDomain::Players {
                    players: holding.clone(),
                    minimum: Amount::fixed(0),
                    maximum: Amount::CountPlayers { players: holding },
                },
                body: Box::new(Node::Do(Verb::AddExistingCounters {
                    on: SetExpr::Pool {
                        pool: Ref::BoundVar { id: 0 },
                    },
                    players: PlayerExpr::Is {
                        who: Ref::BoundVar { id: 1 },
                    },
                    amount: Amount::fixed(1),
                })),
            }),
        },
    }
}

/// A paused proliferate player pick, offering the one player whose
/// counters came from the preceding leaf (CR 608.2d: still asked).
fn suspended_proliferate() -> Game {
    use mtg_contracts::kir::{Amount, Context, PlayerCounterKind, PlayerExpr, Verb};

    let mut catalog = FixtureCatalog::Base.get().clone();
    let spell = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Unsummon")
        .unwrap();
    spell.source_labels = None;
    let program = spell.spell.as_mut().unwrap();
    program.targets.clear();
    let player = PlayerExpr::you(Context::Spell);
    program.instructions = vec![
        Instruction::act(
            Verb::GiveCounters {
                player: player.clone(),
                counter: PlayerCounterKind::Energy,
                amount: Amount::fixed(2),
            },
            0,
        ),
        proliferate(),
    ];
    spell.capabilities = spell.requirements();
    let mut game = Game::new(
        Board::new(catalog, "snapshot-proliferate")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    assert_eq!(
        Driver::request(&mut game, u64::MAX).reason,
        Reason::ResolveEntityChoice
    );
    game
}

/// CR 616.1: a proliferate whose +1/+1 placement meets an addition and a
/// multiplication suspends on the creature controller's order inside the
/// kernel's counter placement; answering it commits the placement with its
/// recorded lineage (traced in detail).
fn quantity_replacement_catalog() -> Catalog {
    use mtg_contracts::QuantityModification;
    use mtg_contracts::kir::{
        CounterKind, CounterRecipients, QuantityEvent, ReplacementOrigin, StaticEffect, StaticRule,
    };

    let mut catalog = FixtureCatalog::Witness.get().clone();
    for (name, change) in [
        (
            "Darksteel Relic",
            QuantityModification::Add { amount: 1.into() },
        ),
        (
            "Forest",
            QuantityModification::Multiply { factor: 2.into() },
        ),
    ] {
        let d = catalog
            .definitions
            .iter_mut()
            .find(|d| d.name == name)
            .unwrap();
        d.source_labels = None;
        d.static_abilities = vec![StaticAbility {
            functioning_zone: FunctioningZone::Battlefield,
            effect: StaticEffect::rule(StaticRule::ModifyQuantity {
                event: QuantityEvent::PutCounters {
                    counter: Some(CounterKind::PlusOnePlusOne),
                    recipients: CounterRecipients::Creatures,
                    origin: ReplacementOrigin::Any,
                },
                change,
            }),
        }];
        d.capabilities = d.requirements();
    }
    catalog
}

fn suspended_attack_payment() -> Game {
    use mtg_contracts::kir::{Scope, StaticEffect, StaticRule};

    let mut catalog = FixtureCatalog::Witness.get().clone();
    let relic = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Darksteel Relic")
        .unwrap();
    relic.source_labels = None;
    // Checked synthetic: a tapped-creature restriction proves that both the
    // quote and the actual cost lock see the CR 508.1f state.
    let mut filter = Pred::creatures();
    filter.0.push(Atom::Tapped);
    relic.static_abilities = vec![StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: StaticEffect::rule(StaticRule::AttackCost {
            affects: Scope::matching(filter),
            defender: PlayerExpr::static_controller(),
            mana: ManaCost {
                generic: 1.into(),
                colored: vec![],
            },
            multiplier: None,
            planeswalkers: false,
        }),
    }];
    relic.capabilities = relic.requirements();
    let mut game = Game::new(
        Board::new(catalog, "declaration-taps")
            .step(TurnStep::BeginningCombat)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Darksteel Relic", 1, 1, false)
            .libraries("Plains", 2)
            .prepare(),
    );
    let attacker = Driver::object(&game, 0);
    let decision = loop {
        let decision = Driver::request(&mut game, 1);
        if decision.reason == Reason::Attackers {
            break decision;
        }
        assert_eq!(decision.reason, Reason::Priority);
        Driver::pass(&mut game);
    };
    let answer = decision.attack(vec![(attacker, PlayerId(1))]);
    assert_eq!(
        game.quote_attack_cost(decision.player, &answer)
            .unwrap()
            .generic,
        1.into()
    );
    assert!(!game.current(attacker).unwrap().tapped);
    game.respond(decision.player, decision.id, answer).unwrap();
    let payment = Driver::request(&mut game, 1);
    assert!(matches!(&payment.shape, Shape::Pay { cost, .. } if cost.generic == 1.into()));
    assert!(game.current(attacker).unwrap().tapped);
    game
}

#[test]
fn attack_payment_restore_authenticates_declaration_taps() {
    let game = suspended_attack_payment();
    let raw = game.snapshot().unwrap();
    let prepared = game.prepared.as_ref();
    Game::restore(prepared.clone(), &raw).unwrap();

    let forge = |replacement: Vec<ObjectId>| {
        let mut forged: Value = serde_json::from_str(&raw).unwrap();
        let taps = &mut forged["state"]["frame"]["payment"]["declaration_taps"];
        assert_eq!(*taps, serde_json::json!([Driver::object(&game, 0)]));
        *taps = serde_json::json!(replacement);
        let mut forged: Snapshot = serde_json::from_value(forged).unwrap();
        forged.state_sha256 = mtg_contracts::digest(&forged.state).unwrap();
        canonical(&forged).unwrap()
    };
    let extra = forge(vec![Driver::object(&game, 1)]);
    let Err(error) = Game::read_snapshot(prepared.clone(), &extra) else {
        panic!("accepted a tap outside the attack declaration");
    };
    assert!(
        error.contains("attack payment declaration taps invariant"),
        "{error}"
    );
    let omitted = forge(vec![]);
    let Err(error) = Game::restore(prepared.clone(), &omitted) else {
        panic!("accepted a declaration with a missing tap");
    };
    assert!(
        error.contains("not reachable from this scenario"),
        "{error}"
    );
}

#[test]
fn block_history_restore_authenticates_relations() {
    use crate::search_work::search::shared_history_tests::block_history_shape;

    let game = block_history_shape();
    let snapshot = game.snapshot().unwrap();
    let prepared = game.prepared.as_ref();
    Game::restore(prepared.clone(), &snapshot).unwrap();
    let forge = |change: fn(&mut Vec<Value>)| {
        let mut forged: Value = serde_json::from_str(&snapshot).unwrap();
        let records = forged["state"]["history"]["records"]
            .as_array_mut()
            .unwrap();
        let blocker = records
            .iter_mut()
            .find_map(|row| row.get_mut("fact")?.get_mut("counterparts")?.as_array_mut())
            .expect("committed blocker row");
        assert_eq!(blocker.len(), 2);
        change(blocker);
        let mut forged: Snapshot = serde_json::from_value(forged).unwrap();
        forged.state_sha256 = mtg_contracts::digest(&forged.state).unwrap();
        canonical(&forged).unwrap()
    };
    for forged in [
        forge(Vec::clear),
        forge(|facts| facts.push(facts[0].clone())),
    ] {
        let Err(error) = Game::read_snapshot(prepared.clone(), &forged) else {
            panic!("accepted a missing or duplicate block counterpart");
        };
        assert!(error.contains("history occurrence invariant"), "{error}");
    }
    let forged = forge(|facts| {
        assert_eq!(facts[0]["characteristics"]["legendary"], true);
        facts[0]["characteristics"]["legendary"] = Value::Bool(false);
    });
    let Err(error) = Game::read_snapshot(prepared.clone(), &forged) else {
        panic!("accepted a forged counterpart characteristic");
    };
    assert!(error.contains("changed printed identity"), "{error}");
    let forged = forge(|facts| facts.truncate(1));
    Game::read_snapshot(prepared.clone(), &forged).unwrap();
    let Err(error) = Game::restore(prepared.clone(), &forged) else {
        panic!("accepted an incomplete block relation");
    };
    assert!(
        error.contains("not reachable from this scenario"),
        "{error}"
    );
}

fn suspended_activation_orders() -> Vec<Game> {
    let mut catalog = quantity_replacement_catalog();
    let ring = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Sol Ring")
        .unwrap();
    ring.source_labels = None;
    let cost = ActivationCost(vec![
        CostTerm::TapSource,
        CostTerm::Object {
            cost: ObjectCost::Chosen(ChosenObjectCost {
                minimum_power: None,
                action: ChosenCostAction::Sacrifice,
                filter: Pred::creatures(),
                count: 1,
                another: false,
            }),
        },
    ]);
    ring.mana_abilities[0].costs = cost.clone();
    ring.activated.push(ActivatedAbility {
        keyword: None,
        functioning_zone: FunctioningZone::Battlefield,
        x_mana: 0,
        hybrid_mana: vec![],
        restriction: None,
        cost,
        program: SpellProgram::instructions(SpellTiming::Instant).with_instructions([
            Instruction::act(
                Verb::Draw {
                    player: PlayerExpr::you(Context::Activated),
                    amount: Amount::fixed(1),
                },
                0,
            ),
        ]),
        modal: None,
        cost_changes: vec![],
    });
    ring.capabilities = ring.requirements();
    let prepared = Board::new(catalog, "snapshot-activation-order")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Sol Ring", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Darksteel Relic", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .empty_libraries()
        .prepare();
    let mut samples = vec![];
    for mana in [false, true] {
        let mut game = Game::new(prepared.clone());
        let object = Driver::object(&game, 0);
        let bears = Driver::object(&game, 1);
        with_sacrifice_replacement(bears, || {
            Driver::action(
                &mut game,
                if mana {
                    Action::ActivateMana { object }
                } else {
                    Action::ActivateAbility {
                        object,
                        ability: ActivatedAbilityIdentity::Printed { index: 0 },
                    }
                },
            );
            assert_eq!(Driver::request(&mut game, 1).reason, Reason::SacrificeCost);
            Driver::pick_object(&mut game, bears);
            let decision = Driver::request(&mut game, 1);
            assert_eq!(decision.reason, Reason::OrderCosts);
            let answer = decision
                .pick_one(&Candidate::CostTerm { order: vec![1, 0] })
                .unwrap();
            game.respond(decision.player, decision.id, answer).unwrap();
            samples.push(game.fork());
            let decision = Driver::request(&mut game, 1);
            assert!(matches!(decision.reason, Reason::Replacement { .. }));
            Game::restore(game.prepared.as_ref().clone(), &game.snapshot().unwrap()).unwrap();
            samples.push(game);
        });
    }
    samples
}

fn suspended_cast_order() -> Game {
    let mut catalog = quantity_replacement_catalog();
    let spell = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Unsummon")
        .unwrap();
    spell.source_labels = None;
    spell.flashback = Some(spell.characteristics.mana_cost.clone());
    spell.graveyard_costs = vec![CostTerm::PayLife { amount: 3.into() }];
    spell.spell.as_mut().unwrap().additional_costs = vec![CostTerm::Object {
        cost: ObjectCost::Chosen(ChosenObjectCost {
            minimum_power: None,
            action: ChosenCostAction::Sacrifice,
            filter: Pred::creatures(),
            count: 1,
            another: false,
        }),
    }];
    spell.capabilities = spell.requirements();

    let prepared = Board::new(catalog, "snapshot-cast-order")
        .step(TurnStep::PrecombatMain)
        .card("Unsummon", 0, 0, Zone::Graveyard { owner: PlayerId(0) })
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Darksteel Relic", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .card("Forest", 0, 0, Zone::Graveyard { owner: PlayerId(0) })
        .empty_libraries()
        .prepare();
    let mut game = Game::new(prepared);
    let target = Driver::object(&game, 2);
    let bears = Driver::object(&game, 1);
    with_sacrifice_replacement(bears, || {
        Driver::cast(&mut game, CardId(0));
        Driver::pick_object(&mut game, target);
        Driver::pay(&mut game, &[3]);
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::SacrificeCost);
        Driver::pick_object(&mut game, bears);
        let decision = Driver::request(&mut game, 1);
        assert_eq!(decision.reason, Reason::OrderCosts);
        let answer = decision
            .pick_one(&Candidate::CostTerm { order: vec![1, 0] })
            .unwrap();
        game.respond(decision.player, decision.id, answer).unwrap();
        let decision = Driver::request(&mut game, 1);
        assert!(matches!(decision.reason, Reason::Replacement { .. }));
        Game::restore(game.prepared.as_ref().clone(), &game.snapshot().unwrap()).unwrap();
    });
    game
}

fn suspended_replacement_order() -> [Game; 4] {
    let mut catalog = quantity_replacement_catalog();
    let spell = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Unsummon")
        .unwrap();
    spell.source_labels = None;
    let program = spell.spell.as_mut().unwrap();
    program.targets.clear();
    program.instructions = vec![proliferate()];
    spell.capabilities = spell.requirements();
    let mut game = Game::with_trace(
        Board::new(catalog, "snapshot-replacement-order")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Darksteel Relic", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 2, 2, false)
            .permanent_or_hand("Forest", 2, 2, true)
            .card("Forest", 2, 2, Zone::Graveyard { owner: PlayerId(2) })
            .empty_libraries()
            .prepare(),
        TraceMode::Detailed,
    );
    let bears = Driver::object(&game, 2);
    game.state
        .rules
        .objects
        .get_mut(&bears.card)
        .unwrap()
        .plus_one_counters = 1.into();
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    // The one permanent with a counter is offered; no player has one.
    let d = Driver::request(&mut game, u64::MAX);
    assert_eq!(d.reason, Reason::OptionalEffect);
    let answer = d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap();
    game.respond(d.player, d.id, answer).unwrap();
    let d = Driver::request(&mut game, u64::MAX);
    assert_eq!(
        d.reason,
        Reason::Replacement {
            affected: Some(TargetEntity::Object { object: bears })
        }
    );
    let pending = game.fork();
    let mut rebuilding = pending.fork();
    rebuilding.concede(PlayerId(2)).unwrap();
    assert!(matches!(
        rebuilding.advance(Budget::new(1)),
        Advance::Suspended { .. }
    ));
    let relic = Driver::object(&game, 3);
    let answer = d
        .pick_one(&Candidate::Replacement {
            choice: ReplacementOption::Source { object: relic },
        })
        .unwrap();
    game.respond(d.player, d.id, answer).unwrap();
    let accepted = game.fork();
    Driver::request(&mut game, u64::MAX);
    // 1 + (1 + 1) × 2.
    assert_eq!(game.current(bears).unwrap().plus_one_counters, 5.into());
    [pending, rebuilding, accepted, game]
}

/// A damage-result order keeps the source incarnation even if it has left.
/// The card witness proves the reachable pending and accepted forms.
fn damage_counter_order_shapes() -> [String; 2] {
    let [game, ..] = suspended_replacement_order();
    let mut sample: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let order = &mut sample["state"]["frame"]["order"];
    let choice = &mut order["request"]["choice"];
    assert_eq!(choice["choice"], "order");
    choice["counter"] = serde_json::json!(CounterKind::MinusOneMinusOne);
    choice["damage_source"] = serde_json::json!(Driver::object(&game, 2));
    let mut pending = order["request"].clone();
    pending["choice"]["damage_source"] = serde_json::json!(Driver::object(&game, 3));
    let key = pending["choice"]["offered"][0].clone();
    let mut accepted = sample.clone();
    accepted["state"]["frame"]["order"]["answers"] = serde_json::json!([{
        "request": pending,
        "chosen": { "answer": "order", "key": key },
    }]);
    [sample, accepted].map(|sample| {
        let _: Snapshot = serde_json::from_value(sample.clone()).unwrap();
        canonical(&sample).unwrap()
    })
}

/// CR 903.9b: a spell returning a commander to its owner's hand suspends
/// the evaluated move on that owner's command-zone choice.
fn suspended_commander_move() -> Game {
    let mut game = Game::new(
        Prepared::admit(
            FixtureCatalog::Action.get().clone(),
            ScenarioConfig::command_casting(),
        )
        .unwrap(),
    );
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1]);
    for _ in 0..5 {
        Driver::pass(&mut game);
    }
    Driver::cast(&mut game, CardId(7));
    let commander = Driver::object(&game, 0);
    let answer = game.next_test_decision().targets(vec![commander]);
    Driver::answer(&mut game, u64::MAX, answer);
    Driver::pay(&mut game, &[6]);
    for _ in 0..4 {
        Driver::pass(&mut game);
    }
    assert!(matches!(
        Driver::request(&mut game, u64::MAX).reason,
        Reason::CommanderReturn { .. }
    ));
    let Frame::ReplacementOrder { order } = &game.state.rules.frame else {
        panic!("expected move settlement order");
    };
    let saved = &game.state.rules.frames[order.resume.0];
    assert!(
        matches!(saved, Frame::Resolve { .. } | Frame::Kernel { .. }),
        "{saved:?}"
    );
    let request = serde_json::to_value(&order.request).unwrap();
    assert_eq!(request["choice"]["choice"], "move");
    assert_eq!(request["choice"]["offer"]["commander_consent"], true);
    game
}

/// A stack target offer with two public regeneration shields. The first
/// shield can be projected while the second still keeps work suspended.
fn stack_target_and_shields() -> Game {
    use mtg_contracts::kir::{Ref, SetExpr, Verb};

    let mut catalog = FixtureCatalog::Witness.get().clone();
    for (name, domain, verb) in [
        (
            "Unsummon",
            TargetDomain::BattlefieldPermanent,
            Verb::InstallReplacement {
                rule: mtg_contracts::kir::ReplacementRule::Destruction {
                    what: SetExpr::target(0),
                },
                until: mtg_contracts::kir::Until::EndOfTurn,
            },
        ),
        (
            "Giant Growth",
            TargetDomain::stack_spells(),
            Verb::Counter {
                what: Ref::Target { slot: 0 },
            },
        ),
    ] {
        let spell = catalog
            .definitions
            .iter_mut()
            .find(|d| d.name == name)
            .unwrap();
        spell.source_labels = None;
        let program = spell.spell.as_mut().unwrap();
        program.targets[0].filter = (domain == TargetDomain::BattlefieldPermanent)
            .then(|| PermanentFilter::any().with_types([CardKind::Creature]));
        program.targets[0].domain = domain;
        program.instructions = vec![Instruction::act(verb, 0)];
        spell.capabilities = spell.requirements();
    }
    let mut board =
        Board::new(catalog, "formats-stack-target-and-shields").step(TurnStep::PrecombatMain);
    for _ in 0..3 {
        board = board.permanent_or_hand("Unsummon", 0, 0, true);
    }
    board = board
        .permanent_or_hand("Giant Growth", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false);
    for _ in 0..3 {
        board = board.permanent_or_hand("Island", 0, 0, false);
    }
    let mut game = Game::new(board.empty_libraries().prepare());
    let bear = Driver::object(&game, 4);
    for card in 0..3 {
        Driver::cast(&mut game, CardId(card));
        Driver::pick_object(&mut game, bear);
        Driver::pay(&mut game, &[6 + card]);
        if card < 2 {
            for _ in game.live_players() {
                Driver::pass(&mut game);
            }
        }
    }
    Driver::cast(&mut game, CardId(3));
    let offer = Driver::request(&mut game, u64::MAX);
    assert!(matches!(
        offer.candidates.as_slice(),
        [Candidate::Stack { .. }]
    ));
    assert_eq!(game.state.rules.effects.len(), 2);
    game
}

#[test]
fn simultaneous_effect_records_may_share_a_timestamp() {
    let mut game = stack_target_and_shields();
    let effects = &mut game.state.rules.effects;
    assert!(effects[0].timestamp < effects[1].timestamp);
    let later = effects[1].timestamp;
    effects[1].timestamp = effects[0].timestamp;
    game.validate_effect_state().unwrap();

    let effects = &mut game.state.rules.effects;
    effects[0].timestamp = later;
    assert_eq!(
        game.validate_effect_state().unwrap_err(),
        "effect creation order invariant"
    );
}

fn pending_stack_target() -> Game {
    let mut game = stack_target_and_shields();
    let offer = Driver::request(&mut game, u64::MAX);
    let answer = offer.pick_one(&offer.candidates[0]).unwrap();
    game.respond(offer.player, offer.id, answer).unwrap();
    game
}

fn suspended_delve() -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let ring = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Sol Ring")
        .unwrap();
    ring.delve = true;
    let mut game = Game::new(
        Board::new(catalog, "snapshot-delve")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Sol Ring", 0, 0, true)
            .card("Island", 0, 0, Zone::Graveyard { owner: PlayerId(0) })
            .libraries("Island", 2)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    Driver::answer(
        &mut game,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    let card = Driver::object(&game, 1);
    Driver::pick_object(&mut game, card);
    Driver::request(&mut game, u64::MAX);
    game
}

fn suspended_convoke() -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let ring = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Sol Ring")
        .unwrap();
    ring.convoke = true;
    let mut game = Game::new(
        Board::new(catalog, "snapshot-convoke")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Sol Ring", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .libraries("Island", 2)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    Driver::answer(
        &mut game,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    let card = Driver::object(&game, 1);
    Driver::pick_object(&mut game, card);
    Driver::request(&mut game, u64::MAX);
    game
}

/// A frozen Saga cast that entered with a lore counter and put its first
/// chapter on the stack (CR 714.2b, 714.3a).
fn saga_chapter() -> Game {
    let mut game = Game::new(
        Board::new(
            FixtureCatalog::Witness.get().clone(),
            "formats-saga-chapter",
        )
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("The Birth of Meletis", 0, 0, true)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .empty_libraries()
        .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1, 2]);
    for _ in 0..8 {
        let d = Driver::request(&mut game, u64::MAX);
        assert_eq!(d.reason, Reason::Priority);
        if game.state.rules.stack.last().is_some_and(|entry| {
            matches!(
                &entry.kind,
                StackKind::Triggered {
                    witness: TriggerEventWitness::CounterChanged { .. },
                    ..
                }
            )
        }) {
            return game;
        }
        Driver::pass(&mut game);
    }
    panic!("Saga chapter did not reach the stack");
}

fn per_counter_entry_shape() -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let mut trigger = catalog
        .definitions
        .iter()
        .find(|definition| definition.name == "The Birth of Meletis")
        .unwrap()
        .triggered[0]
        .clone();
    trigger.chapter = None;
    trigger.condition = TriggerCondition::on(EventPattern::CountersPlaced {
        object: Pred::default(),
        counter: CounterKind::Lore,
        placer: None,
        per_counter: true,
    });
    let watcher = catalog
        .definitions
        .iter_mut()
        .find(|definition| definition.name == "Sol Ring")
        .unwrap();
    watcher.triggered.push(trigger);
    watcher.source_labels = None;
    watcher.capabilities = watcher.requirements();
    let prepared = Board::new(catalog, "formats-per-counter-entry")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("The Birth of Meletis", 0, 0, true)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Sol Ring", 0, 0, false)
        .empty_libraries()
        .prepare();
    let mut game = Game::new(prepared);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1, 2]);
    for _ in 0..8 {
        let decision = Driver::request(&mut game, u64::MAX);
        if decision.reason == Reason::OrderTriggers {
            assert!(game.state.rules.pending_triggers.iter().any(|trigger| {
                matches!(
                    trigger.witness,
                    TriggerEventWitness::CounterChanged {
                        ordinal: Some(0),
                        ..
                    }
                )
            }));
            assert_restorable(&game);
            return game;
        }
        assert_eq!(decision.reason, Reason::Priority);
        Driver::pass(&mut game);
    }
    panic!("entry did not produce its per-counter trigger");
}

/// CR 606.4, 733.1: a loyalty ability on the stack, whose source facts
/// carry the planeswalker's loyalty counters as captured at activation. The
/// planeswalker is a synthetic retype of Darksteel Relic with loyalty 3 and
/// "[-1]: Draw a card." The sample also sets the remaining optional prior-row
/// fields (a loyalty use stamp, attachment, phasing, a hideaway link and an
/// Adventure permission) on those facts so the fingerprint covers their shape.
fn loyalty_activation() -> String {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let walker = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Darksteel Relic")
        .unwrap();
    walker.source_labels = None;
    walker.static_abilities.clear();
    walker.keywords.clear();
    walker.characteristics.kind = CardKind::Planeswalker;
    walker.characteristics.loyalty = Some(3.into());
    walker.activated.push(ActivatedAbility {
        keyword: None,
        x_mana: 0,
        hybrid_mana: vec![],
        modal: None,
        cost_changes: vec![],
        cost: ActivationCost(vec![CostTerm::Loyalty {
            change: (-1).into(),
        }]),
        functioning_zone: FunctioningZone::Battlefield,
        restriction: None,
        program: SpellProgram::instructions(SpellTiming::MainPhase).with_instructions([
            Instruction::act(
                mtg_contracts::kir::Verb::Draw {
                    player: PlayerExpr::you(Context::Activated),
                    amount: mtg_contracts::kir::Amount::fixed(1),
                },
                0,
            ),
        ]),
    });
    walker.capabilities = walker.requirements();
    let mut game = Game::new(
        Board::new(catalog, "formats-loyalty-activation")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Darksteel Relic", 0, 0, false)
            .libraries("Forest", 3)
            .prepare(),
    );
    let walker = Driver::object(&game, 0);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: walker,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::request(&mut game, u64::MAX);
    assert_eq!(game.state.rules.stack.len(), 1);
    assert_eq!(game.current(walker).unwrap().loyalty_counters, 2.into());
    let mut sample: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let facts = sample["state"]["stack"][0]["source_facts"]
        .as_object_mut()
        .expect("the loyalty ability records its source facts");
    // Captured before the cost is paid: three counters and no use yet.
    assert_eq!(facts["loyalty_counters"], "3");
    assert!(!facts.contains_key("loyalty_used_turn"));
    facts.insert("loyalty_used_turn".into(), 1.into());
    facts.insert("attached_to".into(), serde_json::to_value(walker).unwrap());
    facts.insert("attachment_timestamp".into(), 1.into());
    facts.insert(
        "phased_out".into(),
        serde_json::to_value(PhaseReturn::Indirect {
            attached_to: walker,
        })
        .unwrap(),
    );
    facts.insert(
        "hideaway".into(),
        serde_json::json!({
            "card": walker,
            "source": walker,
            "source_block": 0,
            "source_handles": ["v0-o1", "v1-o1", "v2-o1", "v3-o1"],
            "lookers": [true, false, false, false],
        }),
    );
    facts.insert(
        "adventure_player".into(),
        serde_json::to_value(PlayerId(0)).unwrap(),
    );
    serde_json::to_string(&sample).unwrap()
}

/// CR 702.26b, g, k: a committed phase-out batch, and a member that phased
/// out with a host that has since left, which names no host.
fn phase_out_shapes() -> [String; 2] {
    let mut game = Game::with_trace(
        Board::new(FixtureCatalog::Witness.get().clone(), "formats-phase-out")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .libraries("Forest", 3)
            .prepare(),
        TraceMode::Detailed,
    );
    let bears = Driver::object(&game, 0);
    game.phase_out_permanents(&[bears]).unwrap();
    let raw = game.snapshot().unwrap();
    let mut sample: Value = serde_json::from_str(&raw).unwrap();
    assert!(raw.contains("\"phase_out\""));
    sample["state"]["objects"]["0"]["phased_out"] =
        serde_json::to_value(PhaseReturn::Stranded).unwrap();
    [raw, serde_json::to_string(&sample).unwrap()]
}

/// The kernel can suspend during APNAP choice collection, while asking for a
/// value, or with a chosen value or revealed objects bound in the child. Check these private frame shapes through the real decoder.
fn kernel_choice_shapes() -> impl Iterator<Item = String> {
    use mtg_contracts::kir::{CardTypeName, ChosenValue, CreatureType};
    use serde_json::json;

    let game = super::kernel_control_tests::suspended_control();
    let sample: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    assert_eq!(sample["state"]["frame"]["stage"], "kernel");
    [
        (
            json!({"stage": "optional_draws", "remaining": [PlayerId(1)], "choices": [(PlayerId(0), true)]}),
            json!({}),
        ),
        (json!({"stage": "value", "chooser": PlayerId(0)}), json!({})),
        (
            json!({"stage": "run"}),
            json!({"0": {"value": ChosenValue::CreatureType {
                kind: CreatureType::from_name("Bear").unwrap(),
            }}}),
        ),
        (
            json!({"stage": "run"}),
            json!({"0": {"value": ChosenValue::CardType {
                kind: CardTypeName::Artifact,
            }}}),
        ),
        (
            json!({"stage": "run"}),
            json!({"0": {"value": ChosenValue::Colors {
                colors: vec![mtg_contracts::Color::U],
            }}}),
        ),
        (
            json!({"stage": "run"}),
            json!({"0": {"inspected": {
                "cards": [Driver::object(&game, 0)],
                "shown_to": "all",
            }}}),
        ),
        (
            json!({"stage": "run"}),
            json!({"0": {"inspected": {
                "cards": [Driver::object(&game, 0)],
                "shown_to": {"only": PlayerId(0)},
            }}}),
        ),
    ]
    .into_iter()
    .map(move |(stage, bindings)| {
        let mut sample = sample.clone();
        let frame = &mut sample["state"]["frame"];
        frame["task"]["stage"] = stage;
        frame["task"]["bindings"] = bindings;
        let decoded: Frame = serde_json::from_value(frame.clone()).unwrap();
        assert_eq!(*frame, serde_json::to_value(decoded).unwrap());
        serde_json::to_string(&sample).unwrap()
    })
}

/// CR 702.33c: a snapshot may retain the repeatable choice or a locked
/// payment with the same declaration selected more than once.
fn repeatable_cost_shapes() -> [Game; 2] {
    let mut catalog = FixtureCatalog::Base.get().clone();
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
        .push(mtg_contracts::OptionalCostDeclaration {
            identity: mtg_contracts::KICKER_COST.into(),
            source_block: 0,
            terms: vec![mtg_contracts::CostTerm::Mana {
                cost: ManaCost {
                    generic: 1.into(),
                    colored: vec![],
                },
            }],
            repeatable: true,
            permanent_completion: None,
            condition: None,
        });
    bears.capabilities = bears.requirements();
    let mut game = Game::new(
        Board::new(catalog, "snapshot-repeatable-cost")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .libraries("Forest", 4)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    let decision = Driver::request(&mut game, u64::MAX);
    assert_eq!(decision.reason, Reason::AdditionalCosts);
    let choice = game.fork();
    game.respond(
        decision.player,
        decision.id,
        Answer::Pick {
            picks: vec![vec![0, 0]],
        },
    )
    .unwrap();
    Driver::request(&mut game, u64::MAX);
    [choice, game]
}

/// CR 702.96: the targetless alternative is a required announcement when
/// the printed spell cannot bind a target.
fn targetless_cost_shapes() -> [Game; 2] {
    use mtg_contracts::{OVERLOAD_COST, OptionalCostDeclaration, kir};
    let mut catalog = FixtureCatalog::Base.get().clone();
    let spell = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Unsummon")
        .unwrap();
    spell.source_labels = None;
    let mut alternate = spell.spell.clone().unwrap();
    alternate.targets.clear();
    alternate.instructions = vec![mtg_contracts::Instruction::act(
        kir::Verb::Move {
            what: kir::SetExpr::Matching {
                zone: kir::ZoneExpr::Battlefield,
                filter: kir::Pred::creatures(),
            },
            to: kir::Destination::OwnerHand,
        },
        0,
    )];
    spell.alternative_spell = Some(alternate);
    spell.alternative_cost = Some(OptionalCostDeclaration {
        identity: OVERLOAD_COST.into(),
        source_block: 0,
        terms: vec![mtg_contracts::CostTerm::Mana {
            cost: ManaCost {
                generic: 2.into(),
                colored: vec![Color::U],
            },
        }],
        repeatable: false,
        permanent_completion: None,
        condition: None,
    });
    spell.capabilities = spell.requirements();
    let mut game = Game::new(
        Board::new(catalog, "snapshot-targetless-cost")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .libraries("Island", 4)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    let d = Driver::request(&mut game, u64::MAX);
    assert_eq!(d.reason, Reason::AdditionalCosts);
    let choice = game.fork();
    game.respond(d.player, d.id, d.pick_one(&d.candidates[0]).unwrap())
        .unwrap();
    Driver::request(&mut game, u64::MAX);
    [choice, game]
}

/// CR 603.7c, 702.109a: the paid alternative cost registers a delayed
/// body against the exact battlefield incarnation produced by resolution.
fn registered_permanent_completion() -> Game {
    let mut catalog = FixtureCatalog::Base.get().clone();
    let bears = catalog
        .definitions
        .iter_mut()
        .find(|definition| definition.name == "Grizzly Bears")
        .unwrap();
    bears.source_labels = None;
    bears.alternative_cost = Some(mtg_contracts::OptionalCostDeclaration {
        identity: mtg_contracts::DASH_COST.into(),
        source_block: 0,
        terms: vec![mtg_contracts::CostTerm::Mana {
            cost: ManaCost {
                generic: 0.into(),
                colored: vec![Color::G],
            },
        }],
        repeatable: false,
        permanent_completion: Some(mtg_contracts::PermanentCompletion {
            grant_haste: true,
            delayed: mtg_contracts::kir::Node::delayed_permanent_move(
                0,
                mtg_contracts::kir::DelayedEvent::step(
                    mtg_contracts::BeginningStep::End,
                    mtg_contracts::kir::PlayerExpr::EachPlayer,
                    false,
                ),
                mtg_contracts::kir::Destination::OwnerHand,
            ),
        }),
        condition: None,
    });
    bears.capabilities = bears.requirements();
    let mut game = Game::new(
        Board::new(catalog, "snapshot-permanent-completion")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .libraries("Island", 4)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    let decision = Driver::request(&mut game, u64::MAX);
    assert_eq!(decision.reason, Reason::AdditionalCosts);
    game.respond(
        decision.player,
        decision.id,
        Answer::Pick {
            picks: vec![vec![0]],
        },
    )
    .unwrap();
    Driver::request(&mut game, u64::MAX);
    Driver::pay(&mut game, &[1]);
    for _ in 0..8 {
        let decision = Driver::request(&mut game, u64::MAX);
        if game.zone(Driver::object(&game, 0)) == Some(Zone::Battlefield) {
            let snapshot = game.snapshot().unwrap();
            assert!(snapshot.contains("\"kind\":\"permanent_completion\""));
            assert!(snapshot.contains("\"entry_haste\":true"));
            assert!(snapshot.contains("\"completed_cast\""));
            return game;
        }
        let pass = decision
            .pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap();
        game.respond(decision.player, decision.id, pass).unwrap();
    }
    panic!("permanent spell did not resolve");
}

/// CR 603.7c: the follow-up captures the preceding move's incarnation.
fn registered_move_capture() -> Game {
    let mut catalog = FixtureCatalog::Base.get().clone();
    let bears = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    bears.source_labels = None;
    bears
        .activated
        .push(mtg_contracts::ActivatedAbility::unearth(
            0,
            ManaCost {
                generic: 0.into(),
                colored: vec![Color::G],
            },
        ));
    bears.capabilities = bears.requirements();
    let graveyard = Zone::Graveyard { owner: PlayerId(0) };
    let mut game = Game::new(
        Board::new(catalog, "snapshot-delayed-move")
            .step(TurnStep::PrecombatMain)
            .card("Grizzly Bears", 0, 0, graveyard)
            .permanent_or_hand("Forest", 0, 0, false)
            .libraries("Island", 4)
            .prepare(),
    );
    let object = Driver::object(&game, 0);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut game, &[1]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    Driver::request(&mut game, u64::MAX);
    assert_eq!(game.zone(Driver::object(&game, 0)), Some(Zone::Battlefield));
    let snapshot = game.snapshot().unwrap();
    assert!(snapshot.contains("\"exile_on_leave\":true"));
    let wire: Value = serde_json::from_str(&snapshot).unwrap();
    let rows = wire["state"]["resolution_triggers"].as_object().unwrap();
    assert_eq!(rows.len(), 1);
    let registration = rows.values().next().unwrap();
    assert!(registration["capture"].is_object());
    assert!(registration.get("watched").is_none());
    game
}

/// CR 603.7b–c: a turn-duration watch stores the legal announced incarnation.
fn registered_death_watch() -> Game {
    use mtg_contracts::Instruction;
    use mtg_contracts::kir::{Amount, Context, DelayedEvent, Node, PlayerExpr, Verb};

    let mut catalog = FixtureCatalog::Witness.get().clone();
    let spell = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Unsummon")
        .unwrap();
    spell.source_labels = None;
    let program = spell.spell.as_mut().unwrap();
    program.targets[0].filter = Some(PermanentFilter::any());
    program.instructions = vec![Instruction::Kernel {
        source_block: 0,
        node: Node::Delayed {
            event: DelayedEvent::target_dies_this_turn(0),
            capture_from: None,
            capture_event_object: None,
            program: Box::new(
                SpellProgram::instructions(SpellTiming::Instant).with_instructions([
                    Instruction::act(
                        Verb::Draw {
                            player: PlayerExpr::you(Context::Triggered),
                            amount: Amount::fixed(1),
                        },
                        0,
                    ),
                ]),
            ),
        },
    }];
    spell.capabilities = spell.requirements();
    let mut game = Game::new(
        Board::new(catalog, "snapshot-delayed-death")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Sol Ring", 1, 1, false)
            .permanent_or_hand("Island", 0, 0, false)
            .libraries("Island", 4)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    let watched = Driver::object(&game, 1);
    Driver::pick_object(&mut game, watched);
    Driver::pay(&mut game, &[2]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    Driver::request(&mut game, u64::MAX);
    let value: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let rows = value["state"]["resolution_triggers"].as_object().unwrap();
    assert_eq!(rows.len(), 1);
    let row = rows.values().next().unwrap();
    assert_eq!(
        row["capture"]["watched"],
        serde_json::to_value(watched).unwrap()
    );
    assert_restorable(&game);
    game
}

/// CR 603.7c: a delayed step's saved capture contains the bound incarnation.
fn registered_event_capture() -> Game {
    use mtg_contracts::kir::{DelayedEvent, EventObjectRole, EventPattern, Node, SetExpr};

    let mut catalog = FixtureCatalog::Witness.get().clone();
    let source = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    source.source_labels = None;
    source.triggered.push(TriggeredAbility {
        chapter: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition: TriggerCondition::on(EventPattern::DealsDamage {
            source: Pred::source(),
            combat: true,
            recipient: None,
            permanent_recipient: Some(Pred::creatures()),
        }),
        program: SpellProgram::instructions(SpellTiming::Instant).with_instructions([
            Instruction::Kernel {
                source_block: 0,
                node: Node::Delayed {
                    event: DelayedEvent::step(
                        mtg_contracts::BeginningStep::EndOfCombat,
                        PlayerExpr::EachPlayer,
                        false,
                    ),
                    capture_from: None,
                    capture_event_object: Some(EventObjectRole::Damaged),
                    program: Box::new(
                        SpellProgram::instructions(SpellTiming::Instant).with_instructions([
                            Instruction::act(
                                Verb::Destroy {
                                    what: SetExpr::Captured {},
                                    regeneration_forbidden: false,
                                },
                                0,
                            ),
                        ]),
                    ),
                },
            },
        ]),
        modal: None,
    });
    source.capabilities = source.requirements();
    let mut game = Game::new(
        Board::new(catalog, "snapshot-delayed-event-object")
            .step(TurnStep::BeginningCombat)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
            .libraries("Island", 4)
            .prepare(),
    );
    let attacker = Driver::object(&game, 0);
    let blocker = Driver::object(&game, 1);
    for _ in 0..64 {
        let decision = Driver::request(&mut game, u64::MAX);
        if !game.state.rules.resolution_triggers.is_empty() {
            let wire: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
            let row = wire["state"]["resolution_triggers"]
                .as_object()
                .unwrap()
                .values()
                .next()
                .unwrap();
            assert_eq!(row["capture"], serde_json::json!({"event_object": blocker}));
            assert_restorable(&game);
            return game;
        }
        let answer = match decision.reason {
            Reason::Priority => decision.select(Candidate::Action {
                action: Action::Pass,
            }),
            Reason::Attackers => decision.attack(vec![(attacker, PlayerId(1))]),
            Reason::Blockers => decision.block(vec![(blocker, attacker)]),
            reason => panic!("unexpected decision {reason:?}"),
        };
        game.respond(decision.player, decision.id, answer).unwrap();
    }
    panic!("delayed capture not registered");
}

#[test]
fn delayed_capture_without_an_event_selector_rejects_a_rehashed_event_capture() {
    for (game, expected) in [
        (
            registered_death_watch(),
            "delayed watch is missing its target capture",
        ),
        (
            registered_move_capture(),
            "resolution trigger has no capture producer",
        ),
    ] {
        let mut forged: Snapshot = strict_read(&game.snapshot().unwrap()).unwrap();
        let mut rows = serde_json::to_value(&forged.state.rules.resolution_triggers).unwrap();
        let event_object = Driver::object(&game, 1);
        rows.as_object_mut().unwrap().values_mut().next().unwrap()["capture"] =
            serde_json::json!({"event_object": event_object});
        forged.state.rules.resolution_triggers = serde_json::from_value(rows).unwrap();
        forged.state_sha256 = digest(&forged.state).unwrap();
        let error = Game::restore(game.prepared.as_ref().clone(), &canonical(&forged).unwrap())
            .err()
            .expect("event capture restored without its selector");
        assert!(error.contains(expected), "{error}");
    }
}

/// CR 400.7j, 603.7c: the capture and its committed instruction receipt.
fn registered_exile_capture() -> Game {
    use mtg_contracts::Instruction;
    use mtg_contracts::kir::{
        DelayedEvent, Destination, Domain, Node, PlayerExpr, Ref, SetExpr, Verb,
    };

    let mut catalog = FixtureCatalog::Witness.get().clone();
    let spell = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Unsummon")
        .unwrap();
    spell.source_labels = None;
    let program = spell.spell.as_mut().unwrap();
    let block = program.instructions[0].source_block();
    program.instructions[0] = Instruction::move_target(0, Destination::Exile, block);
    let mut delayed = SpellProgram::instructions(SpellTiming::Instant);
    let object = Ref::BoundVar { id: 0 };
    delayed.instructions.push(Instruction::Kernel {
        source_block: block,
        node: Node::ForEach {
            var: 0,
            over: Domain::Objects {
                set: SetExpr::Captured {},
            },
            body: Box::new(Node::Do(Verb::Move {
                what: SetExpr::One { object },
                to: Destination::Battlefield {
                    controller: PlayerExpr::OwnerOf { object },
                    tapped: false,
                    counters: vec![],
                },
            })),
        },
    });
    program.instructions.push(Instruction::Kernel {
        source_block: block,
        node: Node::Delayed {
            event: DelayedEvent::step(
                mtg_contracts::BeginningStep::End,
                mtg_contracts::kir::PlayerExpr::EachPlayer,
                false,
            ),
            capture_from: Some(0),
            capture_event_object: None,
            program: Box::new(delayed),
        },
    });
    spell.capabilities = spell.requirements();
    let mut game = Game::new(
        Board::new(catalog, "snapshot-exile-capture")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Island", 0, 0, false)
            .libraries("Island", 4)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    let target = Driver::object(&game, 1);
    Driver::pick_object(&mut game, target);
    Driver::pay(&mut game, &[2]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    Driver::request(&mut game, u64::MAX);
    let exiled = Driver::object(&game, 1);
    assert_eq!(game.zone(exiled), Some(Zone::Exile));
    let wire: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let rows = wire["state"]["resolution_triggers"].as_object().unwrap();
    assert_eq!(rows.len(), 1);
    let capture = &rows.values().next().unwrap()["capture"]["exiled"];
    assert_eq!(capture, &serde_json::to_value([exiled]).unwrap());
    assert!(
        wire["state"]["history"]["records"]
            .as_array()
            .unwrap()
            .iter()
            .any(|record| record["fact"].get("exiling_instruction").is_some())
    );
    game
}

fn restricted_mana_pool() -> Game {
    use mtg_contracts::kir::{Atom, Pred};
    let restriction = ManaUnitRule::new(
        vec![
            ManaSpendPermit::Spell {
                filter: Pred(vec![Atom::AnyOf {
                    alternatives: vec![
                        Pred(vec![Atom::Legendary]),
                        Pred(vec![Atom::Type {
                            kind: CardKind::Sorcery,
                        }]),
                    ],
                }]),
            },
            ManaSpendPermit::Activation {
                source: Pred(vec![Atom::Type {
                    kind: CardKind::Artifact,
                }]),
                battlefield: true,
            },
        ],
        Some(ManaSpendEffect::CannotBeCountered {
            spell: Pred(vec![Atom::Legendary]),
        }),
    );
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let producer = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Llanowar Elves")
        .unwrap();
    producer.mana_abilities[0].spend_restriction = Some(restriction);
    producer.capabilities = producer.requirements();
    producer.validate().unwrap();
    let mut game = Game::new(
        Board::new(catalog, "restricted-mana-format-witness")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .libraries("Forest", 4)
            .prepare(),
    );
    let object = Driver::object(&game, 0);
    Driver::action(&mut game, Action::ActivateMana { object });
    Driver::request(&mut game, u64::MAX);
    assert_eq!(game.state.rules.players[0].restricted_mana.len(), 1);
    let raw = game.snapshot().unwrap();
    let restored = Game::restore(game.prepared.as_ref().clone(), &raw).unwrap();
    assert_eq!(restored.snapshot().unwrap(), raw);
    game
}

#[test]
fn retired_status_proposals_are_rejected_by_native_wire() {
    let samples = [
        serde_json::json!({"proposal": "phase_out_controlled", "controller": PlayerId(0)}),
        serde_json::json!({
            "proposal": "phase_out_target",
            "object": Driver::object(&mid_resolution(), 0),
        }),
        serde_json::json!({"proposal": "freeze_life_until_next_turn", "player": PlayerId(0)}),
    ];
    for sample in samples {
        let tag = sample["proposal"].as_str().unwrap().to_owned();
        let error = serde_json::from_value::<ProposedEvent>(sample).unwrap_err();
        assert!(
            error
                .to_string()
                .contains(&format!("unknown variant `{tag}`"))
        );
    }
}

#[test]
fn split_entry_and_unselected_mana_tags_are_rejected_by_native_wire() {
    for tag in ["enter_tapped", "enter_attached", "pay_mana"] {
        let error = serde_json::from_value::<ProposedEvent>(serde_json::json!({
            "proposal": tag,
        }))
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains(&format!("unknown variant `{tag}`"))
        );
    }
}

#[test]
fn token_creation_proposal_round_trips_and_rejects_split_tags() {
    let source = Driver::object(&mid_resolution(), 0);
    for spec in [
        TokenCreationSpec::Recipe {
            token: Box::new(mtg_contracts::kir::TokenSpec::Predefined {
                kind: PredefinedToken::Treasure,
            }),
        },
        TokenCreationSpec::Copy { original: source },
    ] {
        let proposal = ProposedEvent::CreateTokens {
            controller: PlayerId(0),
            source,
            count: 1,
            spec,
            tapped: false,
        };
        let wire = serde_json::to_value(&proposal).unwrap();
        assert_eq!(wire["proposal"], "create_tokens");
        assert_eq!(
            serde_json::from_value::<ProposedEvent>(wire).unwrap(),
            proposal
        );
    }
    for tag in [
        "create_creature_tokens",
        "create_predefined_tokens",
        "create_token_copy",
    ] {
        let error = serde_json::from_value::<ProposedEvent>(serde_json::json!({
            "proposal": tag,
        }))
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains(&format!("unknown variant `{tag}`"))
        );
    }
}

/// CR 605.4a: the cast payment is still live while the second child
/// requests a choice. The shape includes the first child's credit.
fn suspended_triggered_mana() -> Game {
    use mtg_contracts::kir::{Context, EventPattern, PlayerExpr, Verb};
    use mtg_contracts::{FunctioningZone, ManaProduction, TriggerCondition, TriggeredAbility};

    let mut catalog = FixtureCatalog::Witness.get().clone();
    let relic = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Darksteel Relic")
        .unwrap();
    relic.source_labels = None;
    for (index, production) in [
        ManaProduction::Fixed {
            symbols: vec![Color::G],
        },
        ManaProduction::AnyColor,
    ]
    .into_iter()
    .enumerate()
    {
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        program.instructions.push(Instruction::act(
            Verb::AddMana {
                player: PlayerExpr::you(Context::Triggered),
                production,
                spend_restriction: None,
            },
            0,
        ));
        relic.triggered.push(TriggeredAbility {
            chapter: None,
            functioning_zone: FunctioningZone::Battlefield,
            condition: TriggerCondition::Event {
                pattern: EventPattern::BecomesTapped {
                    object: Pred(vec![Atom::Type {
                        kind: CardKind::Land,
                    }]),
                    activator: Some(PlayerExpr::you(Context::Triggered)),
                },
                intervening_if: None,
                match_if: None,
                once_each_turn: index == 0,
                your_turn: false,
            },
            program,
            modal: None,
        });
    }
    relic.capabilities = relic.requirements();
    let mut game = Game::new(
        Board::new(catalog, "triggered-mana-format-witness")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Darksteel Relic", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .libraries("Forest", 4)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(2));
    let source = Driver::object(&game, 1);
    let activate = game.next_test_decision().activate_mana(source);
    Driver::answer(&mut game, u64::MAX, activate);
    let decision = Driver::request(&mut game, u64::MAX);
    assert!(matches!(decision.reason, Reason::ManaColor { .. }));
    assert_eq!(game.mana(PlayerId(0), Color::G), Some(2.into()));
    assert_restorable(&game);
    game
}

fn retarget_shapes() -> [String; 2] {
    use mtg_contracts::kir::{Ref, RetargetMode, Verb};
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let mut shunt = catalog
        .definitions
        .iter()
        .find(|d| d.name == "Lightning Bolt")
        .unwrap()
        .clone();
    shunt.name = "Single-target change".into();
    shunt.oracle_id = "c6f805c0-7d5a-4b31-a6e8-0a0000000001".into();
    shunt.source_labels = None;
    let program = shunt.spell.as_mut().unwrap();
    program.targets[0].domain = TargetDomain::Stack {
        classes: vec![StackTargetClass::Spell],
        predicate: None,
        target_count: Some(1),
    };
    program.instructions = vec![Instruction::act(
        Verb::RetargetStackObject {
            what: Ref::Target { slot: 0 },
            mode: RetargetMode::ChangeAll,
        },
        0,
    )];
    shunt.capabilities = shunt.requirements();
    catalog.definitions.push(shunt);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut g = Game::new(
        Board::new(catalog, "snapshot-target-update")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Single-target change", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .libraries("Mountain", 4)
            .prepare(),
    );
    let pick = |g: &mut Game, candidate: Candidate<Rules>| {
        let d = Driver::request(g, 1);
        g.respond(d.player, d.id, d.pick_one(&candidate).unwrap())
            .unwrap();
    };
    Driver::cast(&mut g, CardId(0));
    pick(
        &mut g,
        Candidate::Player {
            player: PlayerId(0),
        },
    );
    Driver::pay(&mut g, &[2]);
    let affected = g.state.rules.stack[0].id;
    Driver::cast(&mut g, CardId(1));
    pick(&mut g, Candidate::Stack { stack: affected });
    Driver::pay(&mut g, &[3]);
    let shunt = g.state.rules.stack.last().unwrap().id;
    let request = loop {
        let request = Driver::request(&mut g, 1);
        if request.reason != Reason::Priority
            || g.state
                .rules
                .stack
                .last()
                .is_none_or(|entry| entry.id != shunt)
        {
            break request;
        }
        Driver::pass(&mut g);
    };
    assert_eq!(
        request.reason,
        Reason::ResolveEntityChoice,
        "{:?}",
        g.state.rules.stack
    );
    let pending = g.snapshot().unwrap();
    pick(
        &mut g,
        Candidate::Player {
            player: PlayerId(1),
        },
    );
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    assert_restorable(&g);
    [pending, g.snapshot().unwrap()]
}

fn installed_move_replacement_shape(nested: bool) -> Game {
    use mtg_contracts::Instruction;
    use mtg_contracts::kir::{
        Cond, Destination, Node, Ref, ReplacementRule, Scope, Until, Verb, ZoneExpr,
    };

    let mut catalog = FixtureCatalog::Witness.get().clone();
    let spell = catalog
        .definitions
        .iter_mut()
        .find(|definition| definition.name == "Unsummon")
        .unwrap();
    spell.source_labels = None;
    let program = spell.spell.as_mut().unwrap();
    program.targets[0].filter = Some(PermanentFilter::any());
    let install = Node::Do(Verb::InstallReplacement {
        rule: ReplacementRule::Move {
            affects: Scope::Matching {
                filter: Pred(vec![Atom::Is {
                    object: Ref::Target { slot: 0 },
                }]),
                member: None,
                zone: ZoneExpr::Battlefield,
            },
            from: Some(ZoneExpr::Battlefield),
            to: ZoneExpr::Graveyards,
            instead: Destination::Exile,
        },
        until: Until::EndOfTurn,
    });
    let node = if nested {
        Node::If {
            condition: Cond::Satisfies {
                object: Ref::Target { slot: 0 },
                filter: Pred(vec![Atom::Type {
                    kind: CardKind::Artifact,
                }]),
            },
            then: Box::new(install),
            otherwise: None,
        }
    } else {
        install
    };
    program.instructions = vec![Instruction::Kernel {
        node,
        source_block: 0,
    }];
    spell.capabilities = spell.requirements();
    let mut game = Game::new(
        Board::new(catalog, "snapshot-installed-move-replacement")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Sol Ring", 1, 1, false)
            .permanent_or_hand("Island", 0, 0, false)
            .libraries("Island", 4)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    let target = Driver::object(&game, 1);
    Driver::pick_object(&mut game, target);
    Driver::pay(&mut game, &[2]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    Driver::request(&mut game, u64::MAX);
    let value: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let [effect] = value["state"]["effects"].as_array().unwrap().as_slice() else {
        panic!("expected one installed replacement");
    };
    assert_eq!(
        effect["kind"]["target"],
        serde_json::to_value(target).unwrap()
    );
    if nested {
        assert_eq!(effect["origin"]["path"], serde_json::json!([0]));
    }
    assert_restorable(&game);
    game
}

#[test]
fn nested_installed_move_replacement_restores() {
    installed_move_replacement_shape(true);
}

fn chosen_counter_removal_offer() -> Game {
    use mtg_contracts::kir::CounterKind;
    use mtg_contracts::{CounterCostAmount, RemoveCounterCost};

    let mut catalog = FixtureCatalog::Witness.get().clone();
    let saga = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "The Birth of Meletis")
        .unwrap();
    Driver::add_damage_activation(saga, 2.into());
    saga.activated[0]
        .cost
        .0
        .push(CostTerm::RemoveSourceCounters {
            cost: RemoveCounterCost {
                kind: CounterKind::Lore,
                amount: CounterCostAmount::Chosen { minimum: 0.into() },
            },
        });
    saga.capabilities = saga.requirements();
    let mut game = Game::new(
        Board::new(catalog, "formats-chosen-counter-removal")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("The Birth of Meletis", 0, 0, true)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .libraries("Plains", 8)
            .prepare(),
    );
    let turn = game.turn().number;
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1, 2]);
    for _ in 0..4 {
        Driver::pass(&mut game);
    }
    let priority = Driver::request(&mut game, u64::MAX);
    let source = Driver::object(&game, 0);
    assert_eq!(
        game.current(source)
            .unwrap()
            .counter_count(&CounterKind::Lore),
        1.into()
    );
    let action = Action::ActivateAbility {
        object: source,
        ability: ActivatedAbilityIdentity::Printed { index: 0 },
    };
    let answer = priority
        .pick_one(&Candidate::Action { action })
        .unwrap_or_else(|error| {
            panic!("{error}: {:?}; {:?}", priority.reason, priority.candidates)
        });
    game.respond(priority.player, priority.id, answer).unwrap();
    let decision = Driver::request(&mut game, u64::MAX);
    assert_eq!(
        decision.reason,
        Reason::CounterRemovalCost {
            source,
            counter: CounterKind::Lore
        }
    );
    assert_eq!(
        decision.shape,
        Shape::Number {
            min: 0.into(),
            max: Some(1.into())
        }
    );
    assert_eq!(
        (game.turn().number, game.active_player()),
        (turn, Some(PlayerId(0)))
    );
    game
}

fn chosen_counter_removal_shapes() -> Vec<Game> {
    let mut game = chosen_counter_removal_offer();
    let pending = game.fork();
    let number = Driver::request(&mut game, u64::MAX);
    game.respond(number.player, number.id, Answer::Number { value: 1.into() })
        .unwrap();
    let target = Driver::request(&mut game, u64::MAX);
    let announced = game.fork();
    game.respond(
        target.player,
        target.id,
        target.entity_targets(vec![TargetEntity::Player {
            player: PlayerId(1),
        }]),
    )
    .unwrap();
    assert_eq!(
        Driver::request(&mut game, u64::MAX).reason,
        Reason::Priority
    );
    let raw = game.snapshot().unwrap();
    assert!(raw.contains(r#""counter_removal":{"count":"1","paid":{"#));
    for sample in [&pending, &announced, &game] {
        assert_restorable(sample);
    }
    vec![pending, announced, game]
}

fn chosen_mana_counter_removal_offer() -> Game {
    use mtg_contracts::kir::{CounterKind, StepRole};
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let land = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Yavimaya Coast")
        .unwrap();
    let counter = CounterKind::Named {
        name: "storage".into(),
    };
    land.source_labels = None;
    land.static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: StaticEffect::EntersWithCounters {
            kind: counter.clone(),
            count: 3.into(),
            per: None,
        },
    });
    land.mana_abilities.truncate(1);
    let ability = &mut land.mana_abilities[0];
    ability.costs.0.push(CostTerm::RemoveSourceCounters {
        cost: RemoveCounterCost {
            kind: counter,
            amount: CounterCostAmount::Chosen { minimum: 0.into() },
        },
    });
    ability.production = ManaProduction::Repeated {
        symbols: vec![Color::G],
        count: Box::new(Amount::Var {
            of: Ref::CostResult {
                role: StepRole::Amount,
            },
        }),
    };
    land.capabilities = land.requirements();
    let mut board = Board::new(catalog, "formats-chosen-mana-counter-removal")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Yavimaya Coast", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 0, 0, true);
    for (seat, name) in [(0, "Plains"), (1, "Island"), (2, "Swamp"), (3, "Mountain")] {
        for _ in 0..12 {
            board = board.library_card(name, seat);
        }
    }
    let mut game = Game::new(board.prepare());
    let land = Driver::object(&game, 0);
    Driver::action(&mut game, Action::PlayLand { object: land });
    Driver::cast(&mut game, CardId(1));
    let land = Driver::object(&game, 0);
    let payment = Driver::request(&mut game, u64::MAX);
    Driver::answer(&mut game, u64::MAX, payment.activate_mana(land));
    assert!(matches!(
        Driver::request(&mut game, u64::MAX).reason,
        Reason::CounterRemovalCost { .. }
    ));
    game
}

fn chosen_mana_counter_removal_shapes() -> Vec<Game> {
    let pending = chosen_mana_counter_removal_offer();
    let mut game = pending.fork();
    Driver::answer(&mut game, u64::MAX, Answer::Number { value: 2.into() });
    let order = Driver::request(&mut game, u64::MAX);
    assert_eq!(order.reason, Reason::OrderCosts);
    let ordered = game.fork();
    Driver::answer(
        &mut game,
        u64::MAX,
        order.pick_one(&order.candidates[0]).unwrap(),
    );
    assert!(matches!(
        Driver::request(&mut game, u64::MAX).shape,
        Shape::Pay { .. }
    ));
    let raw = game.snapshot().unwrap();
    assert!(raw.contains(r#""counter_removal":{"count":"2","event":{"#));
    for sample in [&pending, &ordered, &game] {
        assert_restorable(sample);
    }
    vec![pending, ordered, game]
}

/// CR 614.12a, 707.2: two token copies of an opponent's pay-life land,
/// each asked as it is created, before it exists: pending the first
/// question, and pending the second with the first's answer recorded.
fn token_copy_entry_shapes() -> Vec<Game> {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let land = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Swamp")
        .unwrap();
    land.source_labels = None;
    land.static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: StaticEffect::PayLifeOrEnterTapped { amount: 2.into() },
    });
    land.capabilities = land.requirements();
    let spell = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Unsummon")
        .unwrap();
    spell.source_labels = None;
    let program = spell.spell.as_mut().unwrap();
    // "Create two tokens that are copies of target land."
    program.targets = serde_json::from_value(serde_json::json!([{
        "slot": 0, "selection_id": "line:0:7", "chooser": "controller",
        "stage": "announcement", "domain": "battlefield_permanent",
        "filter": {"types": ["land"], "non_types": [], "non_colors": [], "opponent": false}
    }]))
    .unwrap();
    program.instructions = serde_json::from_value(serde_json::json!([{
        "op": "kernel", "source_block": 0,
        "node": {"do": {
            "verb": "create_tokens",
            "controller": {"player": "is", "who": {"ref": "controller", "role": "spell_controller"}},
            "count": {"amount": "fixed", "value": "2"},
            "token": {"token": "copy", "original": {"ref": "target", "slot": 0}}
        }}
    }]))
    .unwrap();
    spell.capabilities = spell.requirements();
    catalog.validate().unwrap();
    let mut game = Game::new(
        Board::new(catalog, "formats-token-copy-entry")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Swamp", 2, 2, false)
            .libraries("Forest", 4)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    let land = Driver::object(&game, 2);
    Driver::pick_object(&mut game, land);
    Driver::pay(&mut game, &[1]);
    let mut asked = vec![];
    loop {
        let d = Driver::request(&mut game, u64::MAX);
        match d.reason {
            Reason::Priority if game.state.rules.stack.is_empty() => break,
            Reason::Priority => Driver::pass(&mut game),
            Reason::OptionalEffect => {
                asked.push(game.fork());
                Driver::answer(
                    &mut game,
                    u64::MAX,
                    d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
                );
            }
            reason => panic!("unexpected {reason:?}"),
        }
    }
    let [first, second] = <[Game; 2]>::try_from(asked).ok().unwrap();
    assert!(
        first
            .snapshot()
            .unwrap()
            .contains(r#""choice":"entry_question""#)
    );
    assert!(
        second
            .snapshot()
            .unwrap()
            .contains(r#""answer":"entry_question""#)
    );
    assert_eq!(game.state.rules.players[0].life, 36.into());
    for sample in [&first, &second, &game] {
        assert_restorable(sample);
    }
    vec![first, second, game]
}

#[test]
fn snapshot_shape_fingerprint_is_pinned_to_snapshot_version() {
    // Games are chained as heap `Vec`s, never inline arrays: an inline array
    // rides inside every adapter of this chain, and unoptimized frames copied
    // ~32 games per adapter past libtest's 2 MiB thread stack.
    let samples = representatives()
        .into_iter()
        .chain(Vec::from([
            mid_resolution(),
            suspended_battlefield_entry(),
            suspended_proliferate(),
            super::kernel_control_tests::suspended_control(),
            super::kernel_control_tests::suspended_computed_payment(),
            super::kernel_control_tests::suspended_counted_draw(),
            super::kernel_control_tests::suspended_creature_payment(false),
            super::kernel_control_tests::suspended_creature_payment(true),
            pending_stack_target(),
            suspended_delve(),
            suspended_convoke(),
            saga_chapter(),
            suspended_commander_move(),
            suspended_turn_draw(),
            registered_permanent_completion(),
            registered_move_capture(),
            registered_exile_capture(),
            registered_death_watch(),
            registered_event_capture(),
            installed_move_replacement_shape(false),
            restricted_mana_pool(),
            suspended_copy_targets(false),
            copied_mode_cost_spell(),
            suspended_repeated_mana(),
            chosen_mana_sacrifice_shape(),
            suspended_attack_payment(),
            source_grouped_damage_shape(),
            suspended_damage_step(),
            suspended_member_damage_step(),
            crate::search_work::search::shared_history_tests::block_history_shape(),
        ]))
        .chain(Vec::from(suspended_replacement_order()))
        .chain(suspended_activation_orders())
        .chain(Vec::from([suspended_cast_order()]))
        .chain(mana_riders())
        .chain(Vec::from([granted_mana(), suspended_triggered_mana()]))
        .chain(chosen_cost_shapes())
        .chain(chosen_counter_removal_shapes())
        .chain(chosen_mana_counter_removal_shapes())
        .chain(token_copy_entry_shapes())
        .chain(written_mana_tap_shapes())
        .chain(activation_condition_shapes())
        .chain(suspended_mana_replacements())
        .chain(std::iter::once_with(per_counter_entry_shape))
        .chain(Vec::from(repeatable_cost_shapes()))
        .chain(Vec::from(targetless_cost_shapes()))
        .chain(Vec::from(super::kernel_control_tests::suspended_votes()))
        .map(|g| g.snapshot().unwrap())
        .chain(library_entry_shapes())
        .chain(kernel_choice_shapes())
        .chain(intervening_comparison_shapes())
        .chain(damage_counter_order_shapes())
        .chain([settled_action_shapes(), damage_settlement_shape(false), damage_settlement_shape(true)])
        .chain(opening_action_shapes())
        .chain([
            pending_batch_shape(),
            suspended_evaluated_procedure_shape(),
            trigger_event_binding_shape(),
        ])
        .chain(suspended_random_choice_shapes())
        .chain(new_trigger_evidence_shapes())
        .chain(retarget_shapes())
        .chain(linked_return_shapes())
        .chain([{
            let mut sample: Value =
                serde_json::from_str(&mid_resolution().snapshot().unwrap()).unwrap();
            let event = Event::TriggeredAbilityNotPlaced {
                trigger_id: TriggerId(1),
                stack_id: StackId(1),
                reason: TriggerPlacementFailure::NoModesChosen,
            };
            sample["trace"]["records"] = serde_json::json!([TraceRecord {
                sequence: 1,
                boundary: 1,
                decisions_seen: 1,
                concessions_seen: 0,
                record: EvidenceRecord::Event {
                    event: Box::new(event)
                },
            }]);
            sample["state"]["history"]["records"] = serde_json::json!([
                {
                    "id": {"actual": {"occurrence": {"batch": 0, "path": []}, "member": 0}},
                    "turn": 1, "combat": null, "player": 0, "fact": {"fact": "life", "gain": true, "amount": Quantity::from(2)}
                },
                {
                    "id": {"actual": {"occurrence": {"batch": 1, "path": []}, "member": 0}},
                    "turn": 1, "combat": null, "player": 0, "fact": {"fact": "created_token"}
                }
            ]);
            sample["state"]["play_permission_uses"] = serde_json::json!([[{
                "permission": {"static": Driver::object(&mid_resolution(), 0)}, "count": 1
            }], [], [], []]);
            sample["state"]["monarch"] = serde_json::json!(PlayerId(0));
            // CR 707.10: a copied ability's original controller.
            sample["state"]["stack"][0]["copy_of"] = serde_json::json!(PlayerId(0));
            sample["state"]["frames"][0]["frame"]["condition_check"] =
                serde_json::to_value(ConditionEvidence {
                    passed: true,
                    observed: vec![Observed::Value(2.into())],
                })
                .unwrap();
            sample["state"]["stack"][0]["mode_condition"] =
                serde_json::to_value(ConditionEvidence {
                    passed: true,
                    observed: vec![Observed::Value(1.into())],
                })
                .unwrap();
            sample["state"]["stack"][0]["alternative_condition"] =
                serde_json::to_value(ConditionEvidence {
                    passed: false,
                    observed: vec![Observed::Value(0.into())],
                })
                .unwrap();
            serde_json::to_string(&sample).unwrap()
        }])
        .chain([
            loyalty_activation(),
            sacrificed_mana_receipt(),
            token_identity_shapes(),
            spell_capture_shape(),
        ])
        .chain(phase_out_shapes())
        .collect::<Vec<_>>();
    for raw in &samples {
        let value: Value = serde_json::from_str(raw).unwrap();
        assert_eq!(value["snapshot_version"], SNAPSHOT_VERSION);
    }
    check(
        "Snapshot",
        "SNAPSHOT_VERSION",
        SNAPSHOT_VERSION,
        SNAPSHOT_PIN,
        &shape_digest(&samples),
    );
}

/// CR 707.2, 708.2: copies record their original appearance and the
/// printed card their values came from. CR 603.7c: created tokens record
/// their producing instruction.
fn token_identity_shapes() -> String {
    use mtg_core::testkit::tokens::{TokenIdentity, TokenOrigin, TokenTemplate};
    let game = suspended_copy_targets(false);
    let original = game.state.rules.stack[0].source.unwrap();
    let printed = FixtureCatalog::Base.get().definitions[0].oracle_id.clone();
    let mut value: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    value["state"]["tokens"] = serde_json::json!({
        "100000": TokenIdentity {
            source: original,
            origin: None,
            spec: TokenTemplate::SpellCopy {
                original,
                stack_id: StackId(42),
                original_face_down: true,
                copied_oracle_id: None,
            },
            definition: FixtureCatalog::Base.get().definitions[0].clone(),
        },
        "100001": TokenIdentity {
            source: original,
            origin: Some(TokenOrigin {
                stack_id: StackId(42),
                key: serde_json::from_value(serde_json::json!({ "card": original.card })).unwrap(),
                instruction: 0,
                path: Vec::new(),
            }),
            spec: TokenTemplate::Predefined { kind: mtg_contracts::PredefinedToken::Treasure },
            definition: FixtureCatalog::Base.get().definitions[0].clone(),
        },
        "100002": TokenIdentity {
            source: original,
            origin: None,
            spec: TokenTemplate::TokenCopy {
                original,
                original_face_down: true,
                original_copy: None,
                copied_oracle_id: None,
            },
            definition: FixtureCatalog::Base.get().definitions[0].clone(),
        },
        "100003": TokenIdentity {
            source: original,
            origin: None,
            spec: TokenTemplate::TokenCopy {
                original,
                original_face_down: false,
                original_copy: None,
                copied_oracle_id: Some(printed.clone()),
            },
            definition: FixtureCatalog::Base.get().definitions[0].clone(),
        },
        "100004": TokenIdentity {
            source: original,
            origin: None,
            spec: TokenTemplate::SpellCopy {
                original,
                stack_id: StackId(43),
                original_face_down: false,
                copied_oracle_id: Some(printed),
            },
            definition: FixtureCatalog::Base.get().definitions[0].clone(),
        }
    });
    canonical(&value).unwrap()
}

/// CR 603.7d: the spell that created a delayed ability retains its program selection.
fn spell_capture_shape() -> String {
    let game = registered_move_capture();
    let mut value: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let registrations = value["state"]["resolution_triggers"]
        .as_object_mut()
        .unwrap();
    let registration = registrations.values_mut().next().unwrap();
    registration["creator_program"] =
        serde_json::json!({"kind": "spell", "mode": null, "alternate": true});
    canonical(&value).unwrap()
}

/// CR 707.10: even a copied spell with an unselected mode surcharge carries
/// the whole copiable definition in its token identity.
fn copied_mode_cost_spell() -> Game {
    let mut game = suspended_copy_targets(true);
    let decision = Driver::request(&mut game, 1);
    game.respond(
        decision.player,
        decision.id,
        decision
            .pick_one(&Candidate::Player {
                player: PlayerId(0),
            })
            .unwrap(),
    )
    .unwrap();
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    let copy = game.state.rules.stack.last().unwrap();
    let id = copy.source.unwrap();
    let definition = &game.state.rules.tokens[&id.card].definition;
    let cost = definition
        .modal_spell
        .as_ref()
        .unwrap()
        .mode_cost
        .as_ref()
        .unwrap();
    assert!(matches!(cost, mtg_contracts::ModeCost::All { terms }
        if terms.len() == 1 && terms[0].chosen_object().is_some()));
    assert_eq!(copy.mode_mask, Some(1));
    assert!(copy.paid.is_none());
    assert_restorable(&game);
    game
}

/// CR 707.10c: a saved retargeting decision keeps the choices already made
/// separately from the original spell's frozen cast occurrence.
fn suspended_copy_targets(with_mode_cost: bool) -> Game {
    use mtg_contracts::TriggerCondition;
    use mtg_contracts::kir::{Context, EventPattern, Node, PlayerExpr, Pred};
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let original = catalog
        .definitions
        .iter()
        .find(|d| d.name == "Lightning Bolt")
        .unwrap();
    let mut copy_source = original.clone();
    if with_mode_cost {
        use mtg_contracts::{
            ChosenCostAction, ChosenObjectCost, CostTerm, ModalSpell, ModeCost, ObjectCost,
        };
        let mode = copy_source
            .spell
            .replace(SpellProgram::instructions(SpellTiming::Instant))
            .unwrap();
        copy_source.modal_spell = Some(ModalSpell {
            source_block: mode.instructions[0].source_block(),
            min: 1,
            max: 1,
            labels: vec!["First mode".into(), "Second mode".into()],
            repeat: false,
            mode_cost: Some(ModeCost::All {
                terms: vec![CostTerm::Object {
                    cost: ObjectCost::Chosen(ChosenObjectCost {
                        action: ChosenCostAction::Sacrifice,
                        filter: Pred::default(),
                        count: 2,
                        minimum_power: None,
                        another: false,
                    }),
                }],
            }),
            conditional_count: None,
            selections: BTreeMap::from([(1, mode.clone()), (2, mode.clone()), (3, mode)]),
        });
    }
    copy_source.name = "Copy Source".into();
    copy_source.oracle_id = "c6f805c0-7d5a-4b31-a6e8-0a0000000000".into();
    copy_source.source_labels = None;
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program
        .instructions
        .push(mtg_contracts::Instruction::Kernel {
            source_block: 0,
            node: Node::Do(mtg_contracts::kir::Verb::CopyStackObject {
                what: mtg_contracts::kir::Ref::EventStackObject,
                copier: PlayerExpr::you(Context::Triggered),
                count: mtg_contracts::kir::Amount::Difference {
                    minuend: Box::new(
                        mtg_contracts::kir::HistoryQuery::casts(
                            mtg_contracts::kir::HistoryWindow::EventPrefix,
                            mtg_contracts::kir::HistoryPlayer::Any,
                            mtg_contracts::kir::HistoryCast::default(),
                        )
                        .amount(),
                    ),
                    subtrahend: Box::new(mtg_contracts::kir::Amount::fixed(1)),
                },
                may_retarget: true,
            }),
        });
    copy_source.triggered.push(mtg_contracts::TriggeredAbility {
        chapter: None,
        modal: None,
        functioning_zone: mtg_contracts::FunctioningZone::Stack,
        condition: TriggerCondition::Event {
            pattern: EventPattern::Cast {
                caster: PlayerExpr::you(Context::Triggered),
                spell: Pred::source(),
                targets_source: false,
                target: Pred::default(),
                from: None,
                not_from: None,
            },
            intervening_if: None,
            match_if: None,
            once_each_turn: false,
            your_turn: false,
        },
        program,
    });
    copy_source.capabilities = copy_source.requirements();
    catalog.definitions.push(copy_source);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut game = Game::new(
        Board::new(catalog, "snapshot-copy-targets")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Copy Source", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .libraries("Forest", 3)
            .prepare(),
    );
    for card in 0..3 {
        Driver::cast(&mut game, CardId(card));
        if with_mode_cost && card == 2 {
            let decision = Driver::request(&mut game, 1);
            let selected = decision
                .candidates
                .iter()
                .find(|candidate| matches!(candidate, Candidate::Modes { mask: 1, .. }))
                .unwrap();
            game.respond(
                decision.player,
                decision.id,
                decision.pick_one(selected).unwrap(),
            )
            .unwrap();
        }
        let decision = Driver::request(&mut game, 1);
        game.respond(
            decision.player,
            decision.id,
            decision.entity_targets(vec![TargetEntity::Player {
                player: PlayerId(1),
            }]),
        )
        .unwrap();
        Driver::pay(&mut game, &[card + 3]);
        if card < 2 {
            for _ in 0..game.state.rules.original_seating.len() {
                Driver::pass(&mut game);
            }
        }
    }
    for _ in 0..game.state.rules.original_seating.len() {
        Driver::pass(&mut game);
    }
    let d = Driver::request(&mut game, 1);
    assert_eq!(d.reason, Reason::ResolveEntityChoice);
    game.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Player {
            player: PlayerId(0),
        })
        .unwrap(),
    )
    .unwrap();
    let d = Driver::request(&mut game, 1);
    assert_eq!(d.reason, Reason::ResolveEntityChoice);
    game.validate_state().unwrap();
    game
}

/// The turn draw saves the settled count before inspecting the top card.
fn suspended_turn_draw() -> Game {
    let mut catalog = FixtureCatalog::Base.get().clone();
    let source = catalog
        .definitions
        .iter_mut()
        .find(|definition| definition.name == "Grizzly Bears")
        .unwrap();
    source.source_labels = None;
    source.static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: mtg_contracts::kir::StaticEffect::Rule {
            rule: mtg_contracts::kir::StaticRule::ModifyQuantity {
                event: mtg_contracts::kir::QuantityEvent::DrawCards {
                    max_hand_size: Some(1),
                },
                change: mtg_contracts::QuantityModification::Add { amount: 1.into() },
            },
            condition: None,
        },
    });
    source.capabilities = source.requirements();
    let mut game = Game::with_trace(
        Board::new(catalog, "snapshot-turn-draw")
            .step(TurnStep::Upkeep)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .libraries("Island", 4)
            .prepare(),
        TraceMode::Detailed,
    );
    for _ in 0..64 {
        if let Frame::TurnDraw { player, remaining } = &game.state.rules.frame {
            assert_eq!(*player, PlayerId(0));
            assert_eq!(*remaining, 2.into());
            return game;
        }
        match game.advance(Budget::new(1)) {
            Advance::AwaitingDecision(_) => Driver::pass(&mut game),
            Advance::Suspended { .. } => {}
            stopped => panic!("turn draw stopped: {stopped:?}"),
        }
    }
    panic!("expected a suspended turn draw instruction")
}

/// Fingerprint a retained zone change and the trigger's object and role bindings.
fn trigger_event_binding_shape() -> String {
    let prepared = Board::new(FixtureCatalog::Match.get().clone(), "trigger-event-shape")
        .permanent_or_hand("Blood Artist", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .empty_libraries()
        .prepare();
    let mut game = Game::new(prepared);
    let object = Driver::object(&game, 1);
    game.commit_batch(
        BatchCause::Fixture,
        EventGroup::Occurrence {
            proposed: ProposedEvent::Move {
                object,
                destination: Zone::Graveyard { owner: PlayerId(1) },
            },
        },
    )
    .unwrap();
    let mut sample: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let row = &mut sample["state"]["pending_triggers"][0];
    assert_eq!(row["witness"]["event"], "zone_change");
    assert_eq!(row["binding"]["players"]["controller_of_event_object"], 1);
    // The captured handles use the same per-seat representation as the
    // source handles. Card witnesses exercise an actual handle capture.
    let handles = row["source_handles"].clone();
    assert_eq!(handles.as_array().unwrap().len(), 4);
    row["binding"]["objects"]["died"]["handles"] = handles;
    // CR 603.4: the condition records its match evidence on the trigger.
    row["match_condition"] = serde_json::to_value(ConditionEvidence {
        passed: true,
        observed: vec![Observed::Value(1.into())],
    })
    .unwrap();
    serde_json::to_string(&sample).unwrap()
}

/// Sample the witness payloads through the native snapshot serializers.
/// Card witnesses exercise the same shapes with actual declarations and moves.
fn new_trigger_evidence_shapes() -> [String; 4] {
    let mut sample: Value = serde_json::from_str(&trigger_event_binding_shape()).unwrap();
    let change: MoveOutcome =
        serde_json::from_value(sample["state"]["pending_triggers"][0]["witness"]["change"].clone())
            .unwrap();
    let game = Game::new(
        Board::new(
            FixtureCatalog::Match.get().clone(),
            "attack-declaration-shape",
        )
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .empty_libraries()
        .prepare(),
    );
    let attacker = game.object_before(Driver::object(&game, 0)).unwrap();
    let member = DeclaredAttacker {
        attacker,
        defender: AttackDestination::Player {
            player: PlayerId(1),
            most_life: true,
        },
    };
    let declaration = TriggerEventWitness::AttackDeclared {
        player: PlayerId(0),
        attackers: vec![member.clone()],
        per_defender: false,
        attached_player: None,
    };
    let creature_attacks = TriggerEventWitness::CreatureAttacked {
        attacker: Box::new(member.attacker.clone()),
        defender: AttackDestination::Planeswalker {
            object: change.previous,
            controller: PlayerId(1),
        },
        alone: false,
        outpowered: true,
        attached_player: None,
    };
    let movement = TriggerEventWitness::ResolutionPerformed {
        movement: Some(MoveOutcome {
            previous: change.successor,
            successor: ObjectId {
                incarnation: change.successor.incarnation + 1,
                ..change.successor
            },
            from: change.destination,
            destination: Zone::Exile,
            redirect: None,
        }),
    };
    let attacked = TriggerEventWitness::AttackDeclared {
        player: PlayerId(0),
        attackers: vec![member],
        per_defender: true,
        attached_player: Some(PlayerId(1)),
    };
    [declaration, creature_attacks, movement, attacked].map(|witness| {
        sample["state"]["pending_triggers"][0]["witness"] = serde_json::to_value(witness).unwrap();
        serde_json::to_string(&sample).unwrap()
    })
}

/// Pin the queued incarnation pair and its suspended battlefield-entry choices.
fn linked_return_shapes() -> [String; 2] {
    let game = mid_resolution();
    let mut sample: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let source = Driver::object(&game, 0);
    let exiled = Driver::object(&game, 1);
    let link = serde_json::json!({
        "source": source,
        "exiled": exiled,
        "movement": OccurrenceId { batch: 1, path: vec![] },
        "linked_ability": true,
    });
    sample["state"]["linked_exile"] = serde_json::json!([link]);
    let retained = serde_json::to_string(&sample).unwrap();
    sample["state"]
        .as_object_mut()
        .unwrap()
        .remove("linked_exile");
    sample["state"]["linked_returns"] = serde_json::json!([[link]]);
    let frame: Frame = serde_json::from_value(serde_json::json!({
        "stage": "linked_return",
        "group": {
            "resume": 0,
            "links": [link],
            "hosts": [[exiled, AttachmentHost::Player { player: PlayerId(1) }]],
            "paid": [],
            "revealed": [],
        },
    }))
    .unwrap();
    sample["state"]["frame"] = serde_json::to_value(frame).unwrap();
    [retained, serde_json::to_string(&sample).unwrap()]
}

// Cover both suspended random-choice pools (a captured public pick and a
// die roll) even for a catalog without a random fixture in this suite.
fn suspended_random_choice_shapes() -> [String; 2] {
    let game = mid_resolution();
    let objects = [0, 1, 2].map(|card| Driver::object(&game, card));
    let shape = |pool: Value, selected: Value| {
        let mut sample: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
        let mut frame = serde_json::to_value(&game.state.rules.frame).unwrap();
        frame["task"]["stage"] = serde_json::json!({
            "stage": "step",
            "progress": "random_choice",
            "player": PlayerId(0),
            "pool": pool,
            "sampling": { "stream": 5, "selected": selected },
        });
        let decoded: Frame = serde_json::from_value(frame.clone()).unwrap();
        assert_eq!(frame, serde_json::to_value(decoded).unwrap());
        sample["state"]["frame"] = frame;
        serde_json::to_string(&sample).unwrap()
    };
    [
        shape(
            serde_json::json!({ "objects": objects }),
            serde_json::json!([objects[0]]),
        ),
        shape(
            serde_json::json!({ "die": { "sides": 20 } }),
            serde_json::json!([]),
        ),
    ]
}

/// A native procedure continues the checked step in its parent frame.
/// Whole-card witnesses exercise the same link in valid snapshots.
fn suspended_evaluated_procedure_shape() -> String {
    let game = mid_resolution();
    let mut sample: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let mut task = serde_json::to_value(&game.state.rules.frame).unwrap();
    task["task"]["stage"] = serde_json::json!({"stage": "await_procedure"});
    let parent: Frame = serde_json::from_value(task.clone()).unwrap();
    assert_eq!(task, serde_json::to_value(parent).unwrap());
    let frames = sample["state"]["frames"].as_array_mut().unwrap();
    let link = FrameLink(frames.len());
    frames.push(task);
    let mut resolving = sample["state"]["frames"][0]["frame"].clone();
    resolving["procedure"] = serde_json::to_value(link).unwrap();
    let frame = serde_json::json!({
        "stage": "resolution_choice",
        "frame": resolving,
        "choice": {
            "choice": "copy_targets",
            "progress": { "copier": PlayerId(0), "selected": [] },
        },
    });
    let child: Frame = serde_json::from_value(frame.clone()).unwrap();
    assert_eq!(frame, serde_json::to_value(child).unwrap());
    sample["state"]["frame"] = frame;
    serde_json::to_string(&sample).unwrap()
}

/// Fingerprint the retained proposal before selecting the live shield.
fn pending_batch_shape() -> String {
    let game = mid_resolution();
    let mut sample: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let object = Driver::object(&game, 0);
    let frame = serde_json::json!({
        "stage": "settle_batch",
        "batch": {
            "completion": {"completion": "instruction", "frame": sample["state"]["frames"][0]["frame"]},
            "cause": BatchCause::StateBased,
            "occurrences": [ProposedEvent::DestroyPermanent { object }],
        },
    });
    let decoded: Frame = serde_json::from_value(frame.clone()).unwrap();
    assert_eq!(frame, serde_json::to_value(decoded).unwrap());
    sample["state"]["frame"] = frame;
    serde_json::to_string(&sample).unwrap()
}

/// CR 103.6: the opening-actions setup queue, and a trace of one seat's
/// opening action and its finish.
fn opening_action_shapes() -> Vec<String> {
    let game = representatives().remove(0);
    let mut sample: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let setup = &mut sample["state"]["match_state"]["setup"];
    assert!(setup.is_object(), "match snapshot has no setup");
    setup["phase"] = serde_json::json!({"phase": "opening_actions", "players": [2, 3, 0, 1]});
    let queued = serde_json::to_string(&sample).unwrap();
    let game = mid_resolution();
    let mut sample: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let player = PlayerId(2);
    let setup = |action, outcome| {
        (
            ProposedEvent::Setup { action },
            EventFacts {
                setup: Some(outcome),
                ..Default::default()
            },
        )
    };
    let receipts = vec![
        setup(
            SetupAction::OpeningAction {
                player,
                object: Some(Driver::object(&game, 0)),
            },
            SetupOutcome::Moved {
                player,
                moves: vec![],
                bottom: vec![],
            },
        ),
        setup(
            SetupAction::OpeningAction {
                player,
                object: None,
            },
            SetupOutcome::OpeningActionsDone { player },
        ),
    ];
    sample["trace"]["records"] = serde_json::json!([batch_shape(&game, receipts)]);
    vec![queued, serde_json::to_string(&sample).unwrap()]
}

/// Exercise receipt shapes independently of a legal replay.
fn batch_shape(game: &Game, receipts: Vec<(ProposedEvent, EventFacts)>) -> TraceRecord {
    let before = game.trace().batches().next().unwrap().before.clone();
    let occurrences: Vec<_> = receipts
        .into_iter()
        .enumerate()
        .map(|(index, (proposed, actual))| OccurrenceResult {
            id: OccurrenceId {
                batch: 0,
                path: vec![index as u32],
            },
            before: before.clone(),
            proposed,
            actual,
            counter_changes: vec![],
            quantities: vec![],
        })
        .collect();
    let group = EventGroup::Ordered {
        children: occurrences
            .iter()
            .map(|occurrence| EventGroup::Occurrence {
                proposed: occurrence.proposed.clone(),
            })
            .collect(),
    };
    TraceRecord {
        sequence: 0,
        boundary: 1,
        decisions_seen: 1,
        concessions_seen: 0,
        record: EvidenceRecord::Batch {
            batch: Box::new(CommittedBatch {
                batch_id: 0,
                cause: BatchCause::Fixture,
                rules: vec![],
                group,
                before,
                occurrences,
            }),
        },
    }
}

/// The bounded resolving outcome and detailed trace carry the same typed receipts.
fn damage_settlement_shape(redirected: bool) -> String {
    let game = mid_resolution();
    let object = Driver::object(&game, 0);
    let player = PlayerId(1);
    let recipient = DamageRecipient::Player { player };
    let final_recipient = if redirected {
        DamageRecipient::Permanent { object }
    } else {
        recipient
    };
    let transaction = DamageTransactionId(1);
    let damage = DamageId(0);
    let effect = EffectKey::Resolved { id: EffectId(1) };
    let mut applications = vec![DamageApplication {
        qualification: None,
        damage,
        effect: effect.clone(),
        before: 4.into(),
        after: 3.into(),
        prevented: 1.into(),
        recipient_after: None,
    }];
    if redirected {
        applications.push(DamageApplication {
            qualification: None,
            damage,
            effect: EffectKey::StaticAbility {
                source: object,
                ability: 0,
            },
            before: 3.into(),
            after: 3.into(),
            prevented: Quantity::zero(),
            recipient_after: Some(final_recipient),
        });
    }
    let receipts = vec![(
        ProposedEvent::Damage {
            group: Box::new(DamageGroup {
                id: transaction,
                kind: DamageKind::Combat,
                entries: vec![PreparedDamage {
                    id: damage,
                    source: game.object_before(object).unwrap(),
                    source_appearance: None,
                    source_handles: vec![],
                    controller: PlayerId(0),
                    original_recipient: recipient,
                    recipient: final_recipient,
                    original_amount: 4.into(),
                    amount: 3.into(),
                    applied: applications.iter().map(|row| row.effect.clone()).collect(),
                }],
                applications,
            }),
        },
        EventFacts {
            damage: Some(DamageSettlement {
                transaction,
                hits: vec![ActualDamage {
                    id: damage,
                    source: game.object_before(object).unwrap(),
                    controller: PlayerId(0),
                    recipient: final_recipient,
                    amount: 3.into(),
                }],
                results: vec![DamageResult {
                    recipient: final_recipient,
                    previous: if redirected { 0 } else { 40 }.into(),
                    current: if redirected { 3 } else { 37 }.into(),
                }],
                commander_damage: if redirected {
                    vec![]
                } else {
                    vec![CommanderDamageResult {
                        commander: object.card,
                        recipient: player,
                        amount: 3.into(),
                        previous: 0.into(),
                        current: 3.into(),
                    }]
                },
                cancelled: vec![DamageId(1)],
                life_gains: vec![],
                placements: if redirected {
                    vec![DamagePlacement {
                        hits: vec![damage],
                        placer: PlayerId(0),
                    }]
                } else {
                    vec![]
                },
            }),
            ..Default::default()
        },
    )];
    let mut sample: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    sample["state"]["pending"] = serde_json::json!(PendingInput {
        input: AcceptedInput {
            decision_id: 1,
            player,
            answer: Answer::Pick {
                picks: vec![vec![0]],
            },
        },
        decision: Decision::<Rules> {
            id: 1,
            player,
            reason: Reason::Replacement {
                affected: Some(TargetEntity::Player { player }),
            },
            candidates: vec![Candidate::Replacement {
                choice: ReplacementOption::Damage { effect, damage },
            }],
            shape: Shape::Pick {
                slots: vec![Slot {
                    role: SlotRole::Choice,
                    subject: None,
                    allowed: vec![0],
                    min: 1,
                    max: 1,
                    repeat: false,
                }],
                rules: vec![],
            },
        },
    });
    sample["trace"]["records"] = serde_json::json!([batch_shape(&game, receipts)]);
    serde_json::to_string(&sample).unwrap()
}

fn settled_action_shapes() -> String {
    let game = mid_resolution();
    let object = Driver::object(&game, 0);
    let player = PlayerId(0);
    let hand = Zone::Hand { owner: player };
    let graveyard = Zone::Graveyard { owner: player };
    let life = EventFacts {
        life: Some(LifeChange {
            player,
            previous: 40.into(),
            current: 42.into(),
            source: None,
        }),
        ..Default::default()
    };
    let discard = EventFacts {
        movements: vec![MoveOutcome {
            previous: object,
            successor: ObjectId {
                incarnation: object.incarnation + 1,
                ..object
            },
            from: hand,
            destination: graveyard,
            redirect: None,
        }],
        action: Some(ZoneAction::Discard {
            player,
            cycled: true,
        }),
        ..Default::default()
    };
    let mut sample: Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    sample["trace"]["records"] = serde_json::json!([batch_shape(
        &game,
        vec![
            (
                ProposedEvent::GainLife {
                    player,
                    amount: 2.into()
                },
                life.clone()
            ),
            (
                ProposedEvent::DiscardCard { object, player },
                discard.clone()
            ),
            (
                ProposedEvent::Untap { object },
                EventFacts {
                    object: Some(object),
                    tapped: Some(false),
                    ..Default::default()
                }
            ),
            (
                ProposedEvent::DestroyPermanent { object },
                EventFacts {
                    object: Some(object),
                    replacement: Some(EffectId(1)),
                    prevented: true,
                    ..Default::default()
                },
            ),
            (ProposedEvent::DrawAttempt { player }, EventFacts::default()),
            (
                ProposedEvent::CounterStackObject {
                    target: StackId(0),
                    countering: StackId(1),
                    domain: TargetDomain::Stack {
                        classes: vec![
                            mtg_contracts::StackTargetClass::Spell,
                            mtg_contracts::StackTargetClass::ActivatedAbility,
                        ],
                        target_count: None,
                        predicate: Some(mtg_contracts::kir::Pred(vec![
                            mtg_contracts::kir::Atom::NotType {
                                kind: mtg_contracts::CardKind::Creature,
                            },
                        ])),
                    },
                },
                EventFacts::default(),
            ),
            (
                ProposedEvent::DestroyPermanent { object },
                EventFacts {
                    movement: Some(MoveOutcome {
                        previous: object,
                        successor: ObjectId {
                            incarnation: object.incarnation + 1,
                            ..object
                        },
                        from: Zone::Battlefield,
                        destination: Zone::Exile,
                        redirect: Some(ZoneRedirect {
                            proposed_destination: graveyard,
                            destination: Zone::Exile,
                            applied: vec![MoveReplacementKey::Static {
                                source: object,
                                key: serde_json::from_value(
                                    serde_json::json!({ "card": object.card })
                                )
                                .unwrap(),
                                ability: 0
                            }],
                        }),
                    }),
                    ..Default::default()
                },
            ),
        ]
    )]);
    sample["state"]["frames"][0]["frame"]["outcomes"] = serde_json::json!([
        InstructionOutcome::Life { actual: Some(life) },
        InstructionOutcome::Effect {
            actual: Some(discard)
        },
    ]);
    serde_json::to_string(&sample).unwrap()
}

/// Fingerprint a saved block decision in the captured search wire shape.
fn search_with_blocker_limit() -> String {
    use mtg_contracts::kir::{BlockRestriction, Scope, StaticEffect, StaticRule};

    let mut catalog = FixtureCatalog::Witness.get().clone();
    let attacker = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    attacker.source_labels = None;
    attacker.static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: StaticEffect::Rule {
            rule: StaticRule::Block {
                affects: Scope::Source,
                restriction: BlockRestriction::AtMost { count: 1 },
            },
            condition: None,
        },
    });
    attacker.capabilities = attacker.requirements();
    let mut game = Game::new(
        Board::new(catalog, "formats-search-blocker-limit")
            .step(TurnStep::BeginningCombat)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .empty_libraries()
            .prepare(),
    );
    let attackers = loop {
        let decision = Driver::request(&mut game, u64::MAX);
        if decision.reason == Reason::Attackers {
            break decision;
        }
        assert_eq!(decision.reason, Reason::Priority);
        Driver::pass(&mut game);
    };
    let answer = attackers.attack(vec![(Driver::object(&game, 0), PlayerId(1))]);
    game.respond(attackers.player, attackers.id, answer)
        .unwrap();
    let blockers = loop {
        let decision = Driver::request(&mut game, u64::MAX);
        if decision.reason == Reason::Blockers {
            break decision;
        }
        assert_eq!(decision.reason, Reason::Priority);
        Driver::pass(&mut game);
    };
    let QueryResult::Incomplete { work, .. } = game.observe(blockers.player, Budget::new(1)) else {
        panic!("block decision observation should suspend");
    };
    let raw = game.save_work(&work).unwrap();
    let restored = game.restore_work(&raw).unwrap();
    assert_eq!(game.save_work(&restored).unwrap(), raw);
    let saved: Value = serde_json::from_str(&raw).unwrap();
    let decision = &saved["data"]["task"]["builder"]["decision"];
    assert_eq!(decision["shape"]["rules"][0]["rule"], "picked_at_most");
    assert_eq!(decision["shape"]["rules"][0]["count"], 1);

    // Search admission is priority-only. Fingerprint its captured decision
    // slots with the real block decision without admitting combat searches.
    let mut root = Game::new(
        Board::new(FixtureCatalog::Witness.get().clone(), "formats-search-root")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let priority = Driver::request(&mut root, u64::MAX);
    assert_eq!(priority.reason, Reason::Priority);
    let viewer = priority.player;
    let units = root.observation_work_units(viewer).unwrap() + 1;
    let QueryResult::Incomplete { work, .. } =
        root.search_context(viewer, "formats".into(), Budget::new(units))
    else {
        panic!("search should suspend after capturing an observation");
    };
    let search = root.save_work(&work).unwrap();
    root.restore_work(&search).unwrap();
    let mut saved: Value = serde_json::from_str(&search).unwrap();
    let task = &mut saved["data"]["task"];
    assert!(task["observation"].is_object());
    task["observation"]["decision"] = decision.clone();
    task["builder"]["decision"] = decision.clone();
    serde_json::to_string(&saved).unwrap()
}

/// A suspended observation keeps the counter predicate in its target offer.
fn work_with_counter_target() -> String {
    use mtg_contracts::kir::{Atom, Cmp, Pred};

    let mut catalog = FixtureCatalog::Base.get().clone();
    let spell = catalog
        .definitions
        .iter_mut()
        .find(|definition| definition.name == "Unsummon")
        .unwrap();
    spell.source_labels = None;
    let target = &mut spell.spell.as_mut().unwrap().targets[0];
    target.domain = TargetDomain::BattlefieldPermanent;
    let mut filter =
        mtg_contracts::PermanentFilter::any().with_types([mtg_contracts::CardKind::Creature]);
    filter.predicate = Some(Pred(vec![Atom::Counters {
        counter: None,
        cmp: Cmp::Exactly,
        value: 0.into(),
    }]));
    target.filter = Some(filter);
    spell.capabilities = spell.requirements();
    let mut game = Game::new(
        Board::new(catalog, "formats-counter-target")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    let offer = Driver::request(&mut game, u64::MAX);
    assert!(matches!(offer.reason, Reason::Targets { .. }));
    let QueryResult::Incomplete { work, .. } = game.observe(offer.player, Budget::new(1)) else {
        panic!("target observation should suspend");
    };
    let raw = game.save_work(&work).unwrap();
    assert!(raw.contains(r#""atom":"counters""#));
    game.restore_work(&raw).unwrap();
    raw
}

#[test]
fn saved_work_shape_fingerprint_is_pinned_to_work_version() {
    // Suspended observation and decision queries; a query finishing within its
    // budget has no work to save.
    let mut samples = vec![];
    for game in representatives() {
        for viewer in [PlayerId(0), PlayerId(1), PlayerId(2), PlayerId(3)] {
            for result in [
                game.observe(viewer, Budget::new(1)),
                game.player_decision_for(viewer, Budget::new(1)),
            ] {
                if let QueryResult::Incomplete { work, .. } = result {
                    samples.push(game.save_work(&work).unwrap());
                }
            }
        }
    }
    let game = stack_target_and_shields();
    let units = 6 + game.state.rules.objects.len() + game.state.rules.stack.len();
    let QueryResult::Incomplete { work, .. } = game.observe(PlayerId(0), Budget::new(units as u64))
    else {
        panic!("observation should suspend after the first regeneration shield");
    };
    let raw = game.save_work(&work).unwrap();
    let saved: Value = serde_json::from_str(&raw).unwrap();
    let builder = &saved["data"]["task"]["builder"];
    assert_eq!(builder["decision"]["candidates"][0]["candidate"], "stack");
    assert_eq!(
        builder["view"]["effects"][0]["effect"],
        "regeneration_shield"
    );
    game.restore_work(&raw).unwrap();
    samples.push(raw);
    samples.push(search_with_blocker_limit());
    samples.push(work_with_counter_target());
    for counter_removal in [
        chosen_counter_removal_offer(),
        chosen_mana_counter_removal_offer(),
    ] {
        let viewer = PlayerId(0);
        let units = counter_removal.observation_work_units(viewer).unwrap();
        let QueryResult::Incomplete { work, .. } =
            counter_removal.observe(viewer, Budget::new(units - 1))
        else {
            panic!("counter removal observation should suspend");
        };
        let raw = counter_removal.save_work(&work).unwrap();
        assert!(raw.contains(r#""reason":"counter_removal_cost""#));
        counter_removal.restore_work(&raw).unwrap();
        samples.push(raw);
    }
    let saga = saga_chapter();
    let viewer = PlayerId(0);
    let units = saga.observation_work_units(viewer).unwrap();
    let QueryResult::Incomplete { work, .. } = saga.observe(viewer, Budget::new(units - 1)) else {
        panic!("Saga observation should suspend");
    };
    let raw = saga.save_work(&work).unwrap();
    assert!(raw.contains(r#""counter":"lore""#));
    saga.restore_work(&raw).unwrap();
    samples.push(raw);
    for raw in &samples {
        let value: Value = serde_json::from_str(raw).unwrap();
        assert_eq!(value["work_version"], WORK_VERSION);
    }
    check(
        "SavedWork",
        "WORK_VERSION",
        WORK_VERSION,
        WORK_PIN,
        &shape_digest(&samples),
    );
}

/// CR 120.4: a kernel damage step held at its pending damage batch saves,
/// per recipient, the hits it is dealt.
fn suspended_damage_step() -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let bears = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    Driver::add_damage_activation(bears, 2.into());
    let mut g = Game::new(
        Board::new(catalog, "suspended-damage-step")
            .card("Grizzly Bears", 0, 0, Zone::Battlefield)
            .empty_libraries()
            .prepare(),
    );
    let source = Driver::object(&g, 0);
    Driver::prepare_damage_activation(
        &mut g,
        source,
        ActivatedAbilityIdentity::Printed { index: 0 },
        DamageRecipient::Player {
            player: PlayerId(1),
        },
    );
    assert!(g.snapshot().unwrap().contains(r#""progress":"damage""#));
    g
}

/// CR 608.2c: a damage step whose amount reads the player member saves the
/// members it read and one amount row per (hit, member).
fn suspended_member_damage_step() -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let bears = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    Driver::add_damage_activation(bears, 2.into());
    // "{T}: This creature deals damage to each player equal to half that
    // player's life total, rounded down."
    let program = &mut bears.activated[0].program;
    program.targets.clear();
    program.instructions = vec![
        serde_json::from_value(serde_json::json!({"op": "kernel", "source_block": 0,
            "node": {"for_each": {"var": 0,
                "over": {"over": "players", "players": {"player": "each_player"}},
                "body": {"do": {"verb": "damage", "source": {"ref": "source"},
                    "hits": [{"to": [{"to": "ref", "who": {"ref": "bound_var", "id": 0}}],
                        "amount": {"amount": "half", "of": {"amount": "life_of",
                            "player": {"player": "is", "who": {"ref": "bound_var", "id": 0}}}}}]}}}}}))
        .unwrap(),
    ];
    bears.capabilities = bears.requirements();
    let mut g = Game::new(
        Board::new(catalog, "suspended-member-damage-step")
            .card("Grizzly Bears", 0, 0, Zone::Battlefield)
            .empty_libraries()
            .prepare(),
    );
    let source = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: source,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    for _ in 0..g.live_players().len() {
        Driver::pass(&mut g);
    }
    while g.pending_damage().is_err() {
        assert_eq!(
            g.advance(Budget::new(1)),
            Advance::Suspended {
                required_minimum: 1
            }
        );
    }
    assert!(g.snapshot().unwrap().contains(r#""members":[0,1,2,3]"#));
    g
}

/// CR 120.9 and 603.2c: one group retains both kinds of committed recipient
/// alongside the quantity bound for the resolving trigger.
fn source_grouped_damage_shape() -> Game {
    use mtg_contracts::kir::{EventGroupBy, EventPattern};
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let source = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions = vec![Instruction::act(
        Verb::GainLife {
            player: PlayerExpr::you(Context::Triggered),
            amount: Amount::Var {
                of: Ref::EventAmount,
            },
        },
        0,
    )];
    source.triggered.push(TriggeredAbility {
        chapter: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition: TriggerCondition::on(EventPattern::Grouped {
            pattern: Box::new(EventPattern::DealsDamage {
                source: Pred::source(),
                combat: false,
                recipient: None,
                permanent_recipient: None,
            }),
            by: EventGroupBy::Source,
        }),
        program,
        modal: None,
    });
    source.source_labels = None;
    source.capabilities = source.requirements();
    let mut g = Game::new(
        Board::new(catalog, "source-grouped-damage-shape")
            .card("Grizzly Bears", 0, 0, Zone::Battlefield)
            .card("Grizzly Bears", 1, 1, Zone::Battlefield)
            .empty_libraries()
            .prepare(),
    );
    let source = Driver::object(&g, 0);
    let object = Driver::object(&g, 1);
    g.commit_combat_damage(
        [
            DamageRecipient::Player {
                player: PlayerId(1),
            },
            DamageRecipient::Permanent { object },
        ]
        .into_iter()
        .map(|recipient| DamageOccurrence {
            source,
            controller: PlayerId(0),
            recipient,
            amount: 1.into(),
        })
        .collect(),
    )
    .unwrap();
    let [trigger] = g.state.rules.pending_triggers.as_slice() else {
        panic!("expected one damage group")
    };
    assert!(
        matches!(&trigger.witness, TriggerEventWitness::Grouped { player: None, members } if members.len() == 2)
    );
    let sample: Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    let trigger = &sample["state"]["pending_triggers"][0];
    let facts = &trigger["binding"]["objects"]["dealt_damage"]["facts"];
    assert_eq!(facts["object"], serde_json::to_value(source).unwrap());
    for member in trigger["witness"]["members"].as_array().unwrap() {
        assert_eq!(&member["witness"]["match_source"], facts);
    }
    let amount = &trigger["order_reads"]["amount"];
    assert_eq!(amount["value"], "2");
    assert_eq!(amount["objects"].as_array().unwrap().len(), 1);
    g
}
