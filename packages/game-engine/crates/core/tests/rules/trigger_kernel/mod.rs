use mtg_contracts::kir::{EventGroupBy, EventPattern};
use mtg_core::testkit::*;
use serde_json::json;
use std::{collections::BTreeSet, sync::Arc};

fn game() -> Game {
    let cat = FixtureCatalog::Match.get().clone();
    Game::new(witness_scenario(cat, ScenarioConfig::triggers()))
}
fn mv(g: &Game, card: u32, destination: Zone) -> ProposedEvent {
    ProposedEvent::Move {
        object: g.obj(card),
        destination,
    }
}
fn leaf(proposed: ProposedEvent) -> EventGroup {
    EventGroup::Occurrence { proposed }
}
fn commit(g: &mut Game, grp: EventGroup) -> Result<CommittedBatch, String> {
    g.commit_batch(BatchCause::Fixture, grp)
}
fn grave(g: &Game, card: u32) -> ProposedEvent {
    let owner = g.state.rules.cards[&CardId(card)].owner;
    mv(g, card, Zone::Graveyard { owner })
}
fn srcs(g: &Game) -> BTreeSet<CardId> {
    let pts = &g.state.rules.pending_triggers;
    pts.iter().map(|t| t.source.unwrap().card).collect()
}

#[test]
fn simultaneous_deaths_enters_rollback_and_overflow_trigger_collection() {
    let mut g = game();
    let facts = [1, 16].map(|c| g.object_before(g.obj(c)).unwrap());
    let occs = [1, 16].map(|c| grave(&g, c)).to_vec();
    let r = commit(&mut g, EventGroup::Simultaneous { occurrences: occs }).unwrap();
    let pts = &g.state.rules.pending_triggers;
    assert!(pts.len() == 10 && g.state.rules.next_trigger_id == 10);
    for f in facts {
        let cap: Vec<_> = pts.iter().filter(|t| t.source == Some(f.object)).collect();
        let ok = |t: &&PendingTrigger| {
            t.source_facts.as_ref() == Some(&f) && t.controller == f.controller
        };
        assert!(cap.len() == 2 && cap.iter().all(ok));
    }
    for occ in r.occurrences {
        let prev = occ.actual.movement.as_ref().unwrap().previous;
        let id = TriggerOccurrenceId::Batch(occ.id);
        let sub = |e: &Event| match e {
            Event::TriggerCollected {
                occurrence,
                witness,
                ..
            } if *occurrence == id => witness.subject(),
            _ => None,
        };
        assert_eq!(
            g.trace().diagnostics().filter_map(sub).collect::<Vec<_>>(),
            [prev; 5]
        );
    }
    g.validate_trigger_state().unwrap();
    let mut ord = game();
    let children = [1, 16].map(|c| leaf(grave(&ord, c))).to_vec();
    commit(&mut ord, EventGroup::Ordered { children }).unwrap();
    assert_eq!(ord.state.rules.pending_triggers.len(), 9);

    let init = game();
    let mut g = init.fork();
    let enter = mv(&g, 4, Zone::Battlefield);
    commit(&mut g, leaf(enter.clone())).unwrap();
    let succ = g.obj(4);
    let eq_succ = |e: &Event| match e {
        Event::TriggerCollected { witness, .. } => witness.subject().unwrap() == succ,
        _ => true,
    };
    assert!(g.trace().diagnostics().all(eq_succ) && srcs(&g) == [3, 4, 17, 29].map(CardId).into());
    let pts = &g.state.rules.pending_triggers;
    let vis = pts
        .iter()
        .find(|t| t.source.unwrap().card == CardId(4))
        .unwrap();
    assert!(
        vis.source.unwrap().incarnation == 1
            && vis.source_facts.as_ref().unwrap().zone == Zone::Battlefield
    );
    let mut g = init.fork();
    for z in [Zone::Hand { owner: PlayerId(0) }, Zone::Battlefield] {
        let ev = mv(&g, 3, z);
        commit(&mut g, leaf(ev)).unwrap();
    }
    assert_eq!(srcs(&g), [17, 29].map(CardId).into());

    let bad = ObjectId {
        face: Default::default(),
        card: CardId(999),
        incarnation: 0,
    };
    let inv = ProposedEvent::Move {
        object: bad,
        destination: Zone::Exile,
    };
    let mut g = init.fork();
    let tok = g.state_token.clone();
    let grp = EventGroup::Ordered {
        children: vec![leaf(enter.clone()), leaf(inv)],
    };
    assert!(commit(&mut g, grp).is_err());
    assert!(g.state == init.state && g.trace == init.trace && Arc::ptr_eq(&tok, &g.state_token));
    let mut g = init.fork();
    g.state.rules.next_trigger_id = u64::MAX;
    let mut before = g.fork();
    assert!(commit(&mut g, leaf(enter)).is_err());
    assert!(matches!(
        g.typed_fault(),
        Some(RuleFault::TriggerIdCapacityExceeded { .. })
    ));
    before.state.rules.typed_fault = g.state.rules.typed_fault.clone();
    assert!(g.state == before.state && g.trace == before.trace);
}

#[test]
fn natural_pending_trigger_snapshots_reject_rehashed_provenance_forgeries() {
    let mut g = game();
    g.play_spell(4).pay(&[8, 9]).to_priority();
    (0..4).for_each(|_| Driver::pass(&mut g));
    assert!(g.req().reason == Reason::OrderTriggers && g.state.rules.pending_triggers.len() == 4);
    let muts: [fn(&mut serde_json::Value); 14] = [
        |t| t["controller"] = json!(3),
        |t| t["ability"]["index"] = json!(99),
        |t| t["id"] = json!(99),
        |t| t["source"]["card"] = json!(999),
        |t| t["source_facts"]["owner"] = json!(3),
        |t| t["source_facts"]["controller"] = json!(3),
        |t| t["source_facts"]["default_controller"] = json!(3),
        |t| t["source_facts"]["tapped"] = json!(true),
        |t| t["source_facts"]["marked_damage"] = json!("1"),
        |t| t["source_handles"] = json!([]),
        |t| t["event"]["batch"] = json!(999),
        |t| t["event"]["path"] = json!([99]),
        |t| t["witness"]["movement"]["previous"]["incarnation"] = json!(99),
        |t| t["witness"]["movement"]["destination"] = json!({"zone": "exile"}),
    ];
    let snap = g.snapshot().unwrap();
    for m in muts {
        let mut val = serde_json::to_value(&g.state).unwrap();
        m(&mut val["pending_triggers"][0]);
        let mut saved: Snapshot = strict_read(&snap).unwrap();
        saved.state = serde_json::from_value(val).unwrap();
        saved.state_sha256 = digest(&saved.state).unwrap();
        assert!(Game::restore(g.prepared.as_ref().clone(), &canonical(&saved).unwrap()).is_err());
    }
}

#[test]
fn grouped_entry_spanning_simultaneous_occurrences_restores() {
    let mut cat = FixtureCatalog::Match.get().clone();
    let defs = &mut cat.definitions;
    let def = defs
        .iter_mut()
        .find(|d| d.name == "Essence Warden")
        .unwrap();
    let pat = Box::new(def.triggered[0].condition.pattern().clone());
    let grp = EventPattern::Grouped {
        pattern: pat,
        by: EventGroupBy::Event,
    };
    def.triggered[0].condition = TriggerCondition::on(grp);
    def.capabilities = def.requirements();
    let prep = witness_scenario(cat, ScenarioConfig::triggers());
    for mode in [
        TraceMode::Off,
        TraceMode::Compact,
        TraceMode::Stream,
        TraceMode::Detailed,
    ] {
        let mut g = Game::with_trace(prep.clone(), mode);
        let bounce = mv(&g, 5, Zone::Hand { owner: PlayerId(0) });
        commit(&mut g, leaf(bounce)).unwrap();
        assert!(g.state.rules.pending_triggers.is_empty());
        let occs = vec![mv(&g, 4, Zone::Battlefield), mv(&g, 5, Zone::Battlefield)];
        commit(&mut g, EventGroup::Simultaneous { occurrences: occs }).unwrap();
        let want = [vec![0], vec![1]];
        let ok = |t: &&PendingTrigger| {
            [3, 17, 29].contains(&t.source.unwrap().card.0)
                && matches!(&t.witness, TriggerEventWitness::Grouped { player: None, members }
                    if members.iter().map(|m| &m.id.occurrence.path).eq(want.iter()))
        };
        assert_eq!(g.state.rules.pending_triggers.iter().filter(ok).count(), 3);
        let (rest, _) = Game::read_snapshot(prep.clone(), &g.snapshot().unwrap()).unwrap();
        assert!(rest.state == g.state && rest.trace() == g.trace());
    }
}
