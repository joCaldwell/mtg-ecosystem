use super::*;
use mtg_contracts::kir::{EventPattern, Pred};
use mtg_core::HistoryFact;

const NEST: &str = record!("1f21cf59-6390-44b4-ab2e-ef290dfd8c85");
const HAPATRA: &str = record!("a8ddea1c-8d80-49c1-a5b4-630d5e51d66e");
const DOUBLING_SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
const FLOURISHING_DEFENSES: &str = record!("f1b26eb1-6337-42d6-a475-53ad6427f00f");

#[path = "per_counter_triggers.rs"]
mod per_counter;

fn zenith_game(watcher: &str, card: &str, watcher_seat: u8) -> Game {
    let prepared = board(&[
        (BLACK_SUNS_ZENITH, Some(Tiers::EXECUTES)),
        (watcher, Some(Tiers::EXECUTES)),
        (DOUBLING_SEASON, Some(Tiers::EXECUTES)),
    ])
    .permanent_or_hand("Black Sun's Zenith", 0, 0, true)
    .permanent_or_hand("Swamp", 0, 0, false)
    .permanent_or_hand("Swamp", 0, 0, false)
    .permanent_or_hand("Swamp", 0, 0, false)
    .permanent_or_hand(card, watcher_seat, watcher_seat, false)
    .permanent_or_hand("Doubling Season", 0, 0, false)
    .permanent_or_hand("Colossal Dreadmaw", 0, 0, false)
    .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
    .permanent_or_hand("Unsummon", 0, 0, true)
    .permanent_or_hand("Island", 0, 0, false)
    .libraries("Island", 2)
    .prepare();
    Game::with_trace(prepared, TraceMode::Detailed)
}

fn cast_zenith(g: &mut Game, x: i64) {
    Driver::cast(g, CardId(0));
    let d = expect(g, 0, &Reason::AnnounceX);
    g.respond(d.player, d.id, Answer::Number { value: x.into() })
        .unwrap();
    Driver::pay(g, if x == 0 { &[1, 2] } else { &[1, 2, 3] });
}

fn pending_placements(g: &mut Game, count: usize) {
    for _ in 0..128 {
        if g.state.rules.pending_triggers.len() == count {
            return;
        }
        match g.advance(Budget::new(1)) {
            Advance::Suspended { .. } => {}
            Advance::AwaitingDecision(d) => {
                assert_eq!(d.reason, Reason::Priority, "{d:?}");
                Driver::pass(g);
            }
            other => panic!("unexpected state before placement triggers: {other:?}"),
        }
    }
    panic!("missing placement triggers");
}

fn token_counts(g: &Game) -> Vec<u32> {
    g.trace()
        .occurrences()
        .filter_map(|occurrence| match &occurrence.proposed {
            ProposedEvent::CreateTokens { count, .. } => Some(*count),
            _ => None,
        })
        .collect()
}

#[test]
fn nest_of_scarabs_binds_each_holders_settled_placement_amount() {
    let mut g = zenith_game(NEST, "Nest of Scarabs", 0);
    cast_zenith(&mut g, 1);
    pending_placements(&mut g, 2);
    assert_recoverable_pending(&g);
    let json: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    for (holder, amount) in [(6, 2), (7, 1)] {
        assert!(
            g.state
                .rules
                .pending_triggers
                .iter()
                .enumerate()
                .any(|(i, row)| {
                    matches!(&row.witness, TriggerEventWitness::CounterChanged { change, .. }
                if matches!(change.holder, CounterHolder::Permanent { object, .. }
                    if object == Driver::object(&g, holder))
                    && change.placed_by == [PlayerId(0)])
                        && json["state"]["pending_triggers"][i]["binding"]["amounts"]["occurrence"]
                            == serde_json::to_value(Quantity::from(amount)).unwrap()
                })
        );
    }
    for lie in [
        "amount",
        "omit",
        "holder",
        "placer",
        "missing_receipt",
        "receipt_amount",
    ] {
        let mut json: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
        let triggers = json["state"]["pending_triggers"].as_array_mut().unwrap();
        match lie {
            "amount" => {
                triggers[0]["binding"]["amounts"] = triggers[1]["binding"]["amounts"].clone();
            }
            "omit" => {
                triggers[0]["binding"]
                    .as_object_mut()
                    .unwrap()
                    .remove("amounts");
            }
            "holder" => {
                triggers[0]["witness"]["change"]["holder"] =
                    triggers[1]["witness"]["change"]["holder"].clone();
            }
            "placer" => triggers[0]["witness"]["change"]["placed_by"] = serde_json::json!([1]),
            "missing_receipt" => {
                json["state"]["history"]["records"]
                    .as_array_mut()
                    .unwrap()
                    .retain(|row| row["fact"]["fact"] != "counters_placed");
            }
            "receipt_amount" => {
                let receipt = json["state"]["history"]["records"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|row| row["fact"]["fact"] == "counters_placed")
                    .expect("committed placement receipt");
                receipt["fact"]["change"]["current"] = "9".into();
            }
            _ => unreachable!(),
        }
        let forged: Snapshot = serde_json::from_value(json).unwrap();
        let mut branch = g.fork();
        branch.state = forged.state;
        assert!(branch.validate_state().is_err(), "accepted {lie}");
    }
    let d = expect(&mut g, 0, &Reason::OrderTriggers);
    g.respond(d.player, d.id, Answer::Order { order: vec![1, 0] })
        .unwrap();
    let d = Driver::request(&mut g, 1);
    assert_eq!(d.reason, Reason::Priority);
    assert_eq!(g.state.rules.stack.len(), 2);
    assert_recoverable_pending(&g);
    Driver::cast(&mut g, CardId(8));
    let removed = Driver::object(&g, 6);
    Driver::pick_object(&mut g, removed);
    Driver::pay(&mut g, &[9]);
    settle(&mut g);
    assert_eq!(zone(&g, 6), Zone::Hand { owner: PlayerId(0) });
    let mut counts = token_counts(&g);
    counts.sort();
    assert_eq!(counts, [1, 2]);
}

#[test]
fn nest_ignores_zero_and_other_players_placements() {
    for (watcher_seat, x) in [(0, 0), (1, 1)] {
        let mut g = zenith_game(NEST, "Nest of Scarabs", watcher_seat);
        cast_zenith(&mut g, x);
        settle(&mut g);
        assert!(token_counts(&g).is_empty());
    }
}

#[test]
fn hapatra_creates_one_snake_per_holder_even_when_a_placement_is_doubled() {
    let mut g = zenith_game(HAPATRA, "Hapatra, Vizier of Poisons", 0);
    cast_zenith(&mut g, 1);
    pending_placements(&mut g, 3);
    let d = expect(&mut g, 0, &Reason::OrderTriggers);
    assert_eq!(d.candidates.len(), 3);
    g.respond(
        d.player,
        d.id,
        Answer::Order {
            order: vec![0, 1, 2],
        },
    )
    .unwrap();
    settle(&mut g);
    assert_eq!(token_counts(&g), [1, 1, 1]);
}

fn general_watcher(counter: CounterKind, extras: &[&str], step: TurnStep) -> Board {
    fn lower(raw: &str) -> Definition {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("fixture did not lower: {result:?}");
        };
        *definition
    }

    let mut catalog = FixtureCatalog::Witness.get().clone();
    for definition in extras.iter().map(|raw| lower(raw)) {
        if catalog
            .definition_by_oracle_id(&definition.oracle_id)
            .is_none()
        {
            catalog.definitions.push(definition);
        }
    }
    let watch = catalog
        .definitions
        .iter_mut()
        .find(|definition| definition.name == "Sol Ring")
        .unwrap();
    let mut trigger = lower(NEST).triggered.remove(0);
    trigger.condition = TriggerCondition::on(EventPattern::CountersPlaced {
        object: Pred::default(),
        counter,
        placer: Some(PlayerExpr::you(Context::Triggered)),
        per_counter: false,
    });
    watch.triggered.push(trigger);
    watch.source_labels = None;
    watch.capabilities = watch.requirements();
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "general-counter-placement")
        .step(step)
        .permanent_or_hand("Sol Ring", 0, 0, false)
}

fn saw_placement(
    g: &Game,
    object: ObjectId,
    player: PlayerId,
    kind: CounterKind,
    route_name: &str,
) {
    assert!(
        g.state.rules.history.records.iter().any(|row| {
            matches!(&row.fact, HistoryFact::CountersPlaced { change, route, .. }
            if change.counter == kind && change.placed_by == [player]
                && serde_json::to_value(route).unwrap() == route_name
                && matches!(change.holder, CounterHolder::Permanent { object: holder, .. }
                    if holder == object))
        }),
        "no {route_name} placement for {object:?} by {player:?}"
    );
}

#[test]
fn entry_and_positive_loyalty_cost_reach_the_general_matcher() {
    let prepared = general_watcher(
        CounterKind::Loyalty,
        &[crate::planeswalker::JACE],
        TurnStep::PrecombatMain,
    )
    .permanent_or_hand("Jace Beleren", 0, 0, true)
    .permanent_or_hand("Island", 0, 0, false)
    .permanent_or_hand("Island", 0, 0, false)
    .permanent_or_hand("Island", 0, 0, false)
    .libraries("Island", 8)
    .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let jace = Driver::object(&g, 1);
    Driver::cast(&mut g, jace.card);
    Driver::pay(&mut g, &[2, 3, 4]);
    settle(&mut g);
    let jace = Driver::object(&g, 1);
    saw_placement(&g, jace, PlayerId(0), CounterKind::Loyalty, "entry");
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: jace,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    settle(&mut g);
    assert_eq!(token_counts(&g), [3, 2]);
    saw_placement(&g, jace, PlayerId(0), CounterKind::Loyalty, "cost");
    // Entry and cost placements on a noncreature planeswalker.
    assert!(!crate::placed_on_creature(&g, 0));
}

#[test]
fn intrinsic_counters_are_placed_by_the_reanimated_objects_controller() {
    let prepared = general_watcher(
        CounterKind::PlusOnePlusOne,
        &[
            SPIKE_FEEDER,
            record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0"),
        ],
        TurnStep::PrecombatMain,
    )
    .permanent_or_hand("Reanimate", 0, 0, true)
    .permanent_or_hand("Swamp", 0, 0, false)
    .card("Spike Feeder", 1, 1, Zone::Graveyard { owner: PlayerId(1) })
    .libraries("Island", 8)
    .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let feeder = Driver::object(&g, 3);
    Driver::cast(&mut g, CardId(1));
    Driver::pick_object(&mut g, feeder);
    Driver::pay(&mut g, &[2]);
    settle(&mut g);
    let feeder = Driver::object(&g, 3);
    assert_eq!(g.state.rules.cards[&feeder.card].owner, PlayerId(1));
    assert_eq!(g.current(feeder).unwrap().controller, PlayerId(0));
    saw_placement(
        &g,
        feeder,
        PlayerId(0),
        CounterKind::PlusOnePlusOne,
        "entry",
    );
    assert_eq!(token_counts(&g), [2]);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: feeder,
            ability: ActivatedAbilityIdentity::Printed { index: 1 },
        },
    );
    settle(&mut g);
    assert_eq!(g.current(feeder).unwrap().plus_one_counters, 1.into());
    assert_eq!(token_counts(&g), [2]);
}

#[test]
fn lore_from_the_turn_action_uses_the_active_player_and_keeps_chapter_crossings() {
    let history = record!("c15bb7eb-aaaa-4468-9641-8f706d6137e8");
    let prepared = general_watcher(CounterKind::Lore, &[history], TurnStep::PrecombatMain)
        .permanent_or_hand("History of Benalia", 0, 0, false)
        .permanent_or_hand("History of Benalia", 1, 1, false)
        .libraries("Island", 8)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let [own, other] = [1, 2].map(|card| Driver::object(&g, card));
    let mut opponent_chapter = false;
    for _ in 0..160 {
        let d = Driver::request(&mut g, 1);
        let answer = match d.reason {
            Reason::Priority if !g.state.rules.stack.is_empty() => {
                if g.state.rules.active == Some(PlayerId(1))
                    && g.turn().step == TurnStep::PrecombatMain
                {
                    assert_eq!(g.state.rules.stack.len(), 1);
                    assert_eq!(g.top().unwrap().source, Some(other));
                    saw_placement(&g, other, PlayerId(1), CounterKind::Lore, "main_phase_lore");
                    // CR 714.3b: a lore counter on a noncreature Saga.
                    assert!(!crate::placed_on_creature(&g, 1));
                    opponent_chapter = true;
                }
                // Seats 2 and 3 have no Saga: neither chapter goes on the
                // stack on their turns.
                if matches!(g.state.rules.active, Some(PlayerId(2) | PlayerId(3))) {
                    assert!(
                        g.state
                            .rules
                            .stack
                            .iter()
                            .all(|entry| entry.source != Some(own) && entry.source != Some(other))
                    );
                }
                if g.turn().number > 1
                    && g.state.rules.active == Some(PlayerId(0))
                    && g.turn().step == TurnStep::PrecombatMain
                {
                    assert_eq!(g.state.rules.stack.len(), 2);
                    assert!(
                        g.state
                            .rules
                            .stack
                            .iter()
                            .any(|row| row.source == Some(own))
                    );
                    assert!(
                        g.state
                            .rules
                            .stack
                            .iter()
                            .any(|row| row.source == Some(Driver::object(&g, 0)))
                    );
                    saw_placement(&g, own, PlayerId(0), CounterKind::Lore, "main_phase_lore");
                    assert!(!crate::placed_on_creature(&g, 0));
                    assert!(opponent_chapter);
                    assert_recoverable_pending(&g);
                    settle(&mut g);
                    return;
                }
                mtg_witness::temporary::pass(&d)
            }
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::OrderTriggers => Answer::Order { order: vec![0, 1] },
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            _ => panic!("unexpected decision while passing: {d:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("did not reach seat 1's chapter crossing and return");
}

#[test]
fn the_general_permanent_filter_includes_an_uncrewed_artifact() {
    let dreadmobile = record!("51cc270d-55c8-4b6b-a6d7-f98d7b8e5185");
    let prepared = general_watcher(
        CounterKind::PlusOnePlusOne,
        &[dreadmobile],
        TurnStep::PrecombatMain,
    )
    .permanent_or_hand("Dreadmobile", 0, 0, false)
    .permanent_or_hand("Grizzly Bears", 0, 0, false)
    .permanent_or_hand("Swamp", 0, 0, false)
    .libraries("Island", 8)
    .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let vehicle = Driver::object(&g, 1);
    let bears = Driver::object(&g, 2);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: vehicle,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    loop {
        let d = Driver::request(&mut g, 1);
        if !matches!(d.reason, Reason::ChosenObjectCost { .. }) {
            break;
        }
        let answer = d
            .pick_one(&Candidate::Object { object: bears })
            .unwrap_or(Answer::Pick {
                picks: vec![vec![]],
            });
        g.respond(d.player, d.id, answer).unwrap();
    }
    Driver::pay(&mut g, &[3]);
    let d = Driver::request(&mut g, 1);
    if d.reason == Reason::SacrificeCost {
        g.respond(
            d.player,
            d.id,
            d.pick_one(&Candidate::Object { object: bears }).unwrap(),
        )
        .unwrap();
    }
    settle(&mut g);
    assert!(
        !g.characteristics(vehicle)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    assert_eq!(g.current(vehicle).unwrap().plus_one_counters, 1.into());
    saw_placement(
        &g,
        vehicle,
        PlayerId(0),
        CounterKind::PlusOnePlusOne,
        "instruction",
    );
    assert_eq!(token_counts(&g), [1]);
}
