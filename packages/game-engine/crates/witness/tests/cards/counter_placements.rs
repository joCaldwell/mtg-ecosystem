//! Counter placement triggers: per-counter binding, forged pending-trigger lies, Hapatra per-holder, and Saga main-phase lore.
use super::*;
use mtg_contracts::kir::{EventPattern, Pred};
use mtg_core::HistoryFact;
use mtg_witness::{check, exec, setup};

const NEST: &str = record!("1f21cf59-6390-44b4-ab2e-ef290dfd8c85");
const HAPATRA: &str = record!("a8ddea1c-8d80-49c1-a5b4-630d5e51d66e");
const DOUBLING_SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
const HISTORY_BENALIA: &str = record!("c15bb7eb-aaaa-4468-9641-8f706d6137e8");

fn zenith_game(watcher: &str, card: &str) -> Game {
    let mut g = setup(
        &[BLACK_SUNS_ZENITH, watcher, DOUBLING_SEASON],
        &format!(
            "0H Black Sun's Zenith; 0B Swamp*3; 0B {card}; 0B Doubling Season; 0B Colossal Dreadmaw; 1B Colossal Dreadmaw; 0H Unsummon; 0B Island; libs Island*2"
        ),
    );
    exec(&mut g, "cast 0; x 1; pay 1..=3");
    for _ in 0..128 {
        if !g.state.rules.pending_triggers.is_empty() {
            return g;
        }
        match g.advance(Budget::new(1)) {
            Advance::Suspended { .. } => {}
            Advance::AwaitingDecision(d) if d.reason == Reason::Priority => exec(&mut g, "pass"),
            o => panic!("unexpected {o:?}"),
        }
    }
    panic!("missing pending triggers");
}

fn token_counts(g: &Game) -> Vec<u32> {
    g.trace()
        .occurrences()
        .filter_map(|o| match o.proposed {
            ProposedEvent::CreateTokens { count, .. } => Some(count),
            _ => None,
        })
        .collect()
}

#[test]
fn nest_of_scarabs_and_hapatra_counter_placement_bindings() {
    let mut g = zenith_game(NEST, "Nest of Scarabs");
    assert_eq!(g.state.rules.pending_triggers.len(), 2);
    assert_recoverable_pending(&g);
    let json: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    for (holder, amt) in [(6, 2), (7, 1)] {
        assert!(g.state.rules.pending_triggers.iter().enumerate().any(|(i, row)| {
            matches!(&row.witness, TriggerEventWitness::CounterChanged { change, .. }
                if matches!(change.holder, CounterHolder::Permanent { object, .. } if object == g.obj(holder)) && change.placed_by == [PlayerId(0)])
            && json["state"]["pending_triggers"][i]["binding"]["amounts"]["occurrence"] == serde_json::to_value(Quantity::from(amt)).unwrap()
        }));
    }
    for lie in [
        "amount",
        "omit",
        "holder",
        "placer",
        "missing_receipt",
        "receipt_amount",
    ] {
        let mut j: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
        let t = j["state"]["pending_triggers"].as_array_mut().unwrap();
        match lie {
            "amount" => t[0]["binding"]["amounts"] = t[1]["binding"]["amounts"].clone(),
            "omit" => {
                t[0]["binding"].as_object_mut().unwrap().remove("amounts");
            }
            "holder" => {
                t[0]["witness"]["change"]["holder"] = t[1]["witness"]["change"]["holder"].clone()
            }
            "placer" => t[0]["witness"]["change"]["placed_by"] = serde_json::json!([1]),
            "missing_receipt" => j["state"]["history"]["records"]
                .as_array_mut()
                .unwrap()
                .retain(|r| r["fact"]["fact"] != "counters_placed"),
            _ => {
                j["state"]["history"]["records"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|r| r["fact"]["fact"] == "counters_placed")
                    .unwrap()["fact"]["change"]["current"] = "9".into()
            }
        }
        let forged: Snapshot = serde_json::from_value(j).unwrap();
        let mut branch = g.fork();
        branch.state = forged.state;
        assert!(branch.validate_state().is_err(), "accepted {lie}");
    }
    exec(
        &mut g,
        "req; chk reason=0:OrderTriggers; order 1,0; req; chk reason=Priority; chk stack=2",
    );
    assert_recoverable_pending(&g);
    exec(&mut g, "cast 8; t 6; pay 9; settle; chk zone 6=H0");
    let mut counts = token_counts(&g);
    counts.sort();
    assert_eq!(counts, [1, 2]);

    let mut g = zenith_game(HAPATRA, "Hapatra, Vizier of Poisons");
    assert_eq!(g.state.rules.pending_triggers.len(), 3);
    exec(
        &mut g,
        "req; chk reason=0:OrderTriggers; chk offer_count=3; order 0,1,2; settle",
    );
    assert_eq!(token_counts(&g), [1, 1, 1]);
}

#[test]
fn saga_main_phase_lore_uses_active_player_and_keeps_chapter_crossings() {
    let mut cat = mtg_witness::catalog(&[HISTORY_BENALIA]);
    let mut trig = mtg_witness::lower(NEST).triggered.remove(0);
    trig.condition = TriggerCondition::on(EventPattern::CountersPlaced {
        object: Pred::default(),
        counter: CounterKind::Lore,
        placer: Some(PlayerExpr::you(Context::Triggered)),
        per_counter: false,
    });
    let watch = cat
        .definitions
        .iter_mut()
        .find(|d| d.name == "Sol Ring")
        .unwrap();
    watch.triggered.push(trig);
    (watch.source_labels, watch.capabilities) = (None, watch.requirements());
    let mut g = Board::new(cat, "general-counter-placement")
        .step(TurnStep::PrecombatMain)
        .battlefield(0, "Sol Ring")
        .battlefield(0, "History of Benalia")
        .battlefield(1, "History of Benalia")
        .libraries("Island", 8)
        .game(TraceMode::Detailed);
    let [own, other] = [g.obj(1), g.obj(2)];
    let saw_lore = |g: &Game, obj: ObjectId, p: u8| {
        assert!(g.state.rules.history.records.iter().any(|r| matches!(&r.fact, HistoryFact::CountersPlaced { change, route, .. }
        if change.counter == CounterKind::Lore && change.placed_by == [PlayerId(p)] && serde_json::to_value(route).unwrap() == "main_phase_lore"
        && matches!(change.holder, CounterHolder::Permanent { object, .. } if object == obj))))
    };
    let mut opp = false;
    for _ in 0..160 {
        let d = Driver::request(&mut g, 1);
        let ans = match d.reason {
            Reason::Priority if !g.state.rules.stack.is_empty() => {
                if g.state.rules.active == Some(PlayerId(1))
                    && g.turn().step == TurnStep::PrecombatMain
                {
                    check(&g, "stack=1");
                    assert!(
                        g.top().unwrap().source == Some(other) && !crate::placed_on_creature(&g, 1)
                    );
                    saw_lore(&g, other, 1);
                    opp = true;
                }
                if matches!(g.state.rules.active, Some(PlayerId(2) | PlayerId(3))) {
                    assert!(
                        g.state
                            .rules
                            .stack
                            .iter()
                            .all(|e| e.source != Some(own) && e.source != Some(other))
                    );
                }
                if g.turn().number > 1
                    && g.state.rules.active == Some(PlayerId(0))
                    && g.turn().step == TurnStep::PrecombatMain
                {
                    check(&g, "stack=2");
                    assert!(
                        opp && !crate::placed_on_creature(&g, 0)
                            && g.state.rules.stack.iter().any(|r| r.source == Some(own))
                            && g.state
                                .rules
                                .stack
                                .iter()
                                .any(|r| r.source == Some(g.obj(0)))
                    );
                    saw_lore(&g, own, 0);
                    assert_recoverable_pending(&g);
                    exec(&mut g, "settle");
                    return;
                }
                default_answer(&d)
            }
            Reason::Priority => default_answer(&d),
            Reason::OrderTriggers => Answer::Order { order: vec![0, 1] },
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            o => panic!("unexpected {o:?}"),
        };
        g.reply(&d, ans);
    }
    panic!("never returned to seat 0 main phase");
}
