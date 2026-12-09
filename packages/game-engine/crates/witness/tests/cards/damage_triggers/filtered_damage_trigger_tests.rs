//! Research Thief + Alpha Myr: grouped combat damage triggers, owner/damager separation, stack capacity rollback, departure.
use super::*;
use mtg_contracts::kir::{EventGroupBy, EventPattern};
use mtg_witness::{check, exec, record, setup};
use std::collections::BTreeMap;

const THIEF: &str = record!("ba5055ce-6809-47a4-bee6-fb97a5b60f8a");
const MYR: &str = record!("4caa8e68-e599-416f-b839-3d009569ff29");

fn fixture() -> Game {
    let g = setup(
        &[THIEF, MYR],
        "any; profile=step-program-domain-witness; unstarted; 2>0B Research Thief; 3>0B Alpha Myr; libs Swamp*8",
    );
    for c in [0, 1] {
        let def = g.definition(CardId(c)).unwrap();
        if let Some(ex) = FixtureCatalog::Witness
            .get()
            .definition_by_oracle_id(&def.oracle_id)
        {
            assert_eq!(ex, def);
        }
    }
    g
}

fn passive(g: &mut Game) {
    let d = g.req();
    let ans = if d.reason == Reason::OrderTriggers {
        Answer::Order {
            order: (0..d.candidates.len() as u32).collect(),
        }
    } else {
        default_answer(&d)
    };
    g.reply(&d, ans);
}

fn pending(g: &mut Game) {
    for _ in 0..500 {
        if !g.state.rules.pending_triggers.is_empty() {
            return;
        }
        match g.advance(Budget::new(1)) {
            Advance::Suspended { .. } => (),
            Advance::AwaitingDecision(_) => passive(g),
            o => panic!("missing trigger: {o:?}"),
        }
    }
    panic!("missing trigger");
}

fn place_and_resolve(g: &mut Game, count: usize) {
    loop {
        match g.req().reason {
            Reason::Priority => break,
            Reason::OrderTriggers => passive(g),
            r => panic!("{r:?}"),
        }
    }
    for _ in 0..count {
        let n = g.live_players().len();
        exec(g, &format!("pass {n}; req"));
    }
}

#[test]
fn grouped_combat_damage_and_stack_capacity_rollback() {
    // Grouped by recipient: 18 artifact creatures hit seat 1, 1 hits seat 2, non-artifact Bears ignored -> 2 triggers, 2 draws.
    let mut cat = mtg_witness::catalog(&[THIEF, MYR]);
    let def = cat
        .definitions
        .iter_mut()
        .find(|d| d.name == "Research Thief")
        .unwrap();
    let pat = def.triggered[0].condition.pattern().clone();
    def.triggered[0].condition = TriggerCondition::on(EventPattern::Grouped {
        pattern: Box::new(pat),
        by: EventGroupBy::Recipient,
    });
    def.capabilities = def.requirements();
    let b = Board::from_catalog(cat, "grouped-combat-damage")
        .battlefield(0, "Research Thief")
        .battlefield_n(0, "Alpha Myr", 3)
        .battlefield(0, "Grizzly Bears")
        .battlefield_n(0, "Alpha Myr", 16);
    let mut g = Game::with_trace(
        limit_stack(b.libraries("Swamp", 8).prepare(), 2),
        TraceMode::Detailed,
    );
    let script = [(1, 1), (2, 1), (3, 2), (4, 1)]
        .into_iter()
        .chain((5..21).map(|s| (s, 1)))
        .map(|(s, p)| format!("{s}->{p}"))
        .collect::<Vec<_>>()
        .join(",");
    exec(&mut g, &format!("atk {script}"));
    pending(&mut g);
    let grouped: BTreeMap<_, _> = g
        .state
        .rules
        .pending_triggers
        .iter()
        .map(|t| {
            let TriggerEventWitness::Grouped {
                player: Some(p),
                members,
            } = &t.witness
            else {
                panic!("grouped")
            };
            assert!(members.windows(2).all(|w| w[0].id < w[1].id));
            let mut srcs: Vec<_> = members
                .iter()
                .map(|m| m.witness.subject().unwrap().card.0)
                .collect();
            srcs.sort_unstable();
            (*p, srcs)
        })
        .collect();
    assert_eq!(g.state.rules.pending_triggers.len(), 2);
    assert_eq!(
        grouped,
        BTreeMap::from([
            (PlayerId(1), [1, 2].into_iter().chain(5..21).collect()),
            (PlayerId(2), vec![3])
        ])
    );
    let before = g.state.rules.libraries[&PlayerId(0)].len();
    place_and_resolve(&mut g, 2);
    assert_eq!(g.state.rules.libraries[&PlayerId(0)].len(), before - 2);
    exec(&mut g, "recover");

    // Stack capacity 1 exceeded by 2 simultaneous triggers: rolls back cleanly and replays deterministically.
    let base = setup(
        &[THIEF, MYR],
        "any; profile=step-program-domain-witness; unstarted; 0B Research Thief; 0B Alpha Myr*2; libs Swamp*8",
    );
    let mut g = Game::with_trace(
        limit_stack(base.prepared.as_ref().clone(), 1),
        TraceMode::Detailed,
    );
    exec(&mut g, "atk 1->1,2->1");
    for _ in 0..100 {
        let before = g.fork();
        match g.advance(Budget::new(1)) {
            Advance::Suspended { .. } => (),
            Advance::AwaitingDecision(_) => passive(&mut g),
            Advance::Fault(fault) => {
                assert!(
                    fault == "stack capacity exceeded"
                        && g.state.rules.typed_fault
                            == Some(RuleFault::StackCapacityExceeded {
                                capacity: 1,
                                requested: 2
                            })
                        && g.state.rules.next_trigger_id == 0
                        && g.state.rules.pending_triggers.is_empty()
                );
                check(&g, "life 1=40");
                assert_recoverable((&before).into());
                let mut restored =
                    Game::restore(g.prepared.as_ref().clone(), &before.snapshot().unwrap())
                        .unwrap();
                assert!(
                    restored.advance(Budget::new(1)) == Advance::Fault(fault)
                        && restored.state == g.state
                        && restored.trace == g.trace
                );
                let snap = g.snapshot().unwrap();
                assert_eq!(restore_snapshot(&g, &snap).snapshot().unwrap(), snap);
                return;
            }
            o => panic!("expected fault, got {o:?}"),
        }
    }
    panic!("did not hit capacity fault");
}

#[test]
fn filtered_damage_observer_damager_owner_and_departures() {
    let mut g = fixture();
    exec(&mut g, "atk 1->1");
    pending(&mut g);
    let t = &g.state.rules.pending_triggers[0];
    assert!(
        g.state.rules.pending_triggers.len() == 1
            && t.source == Some(g.obj(0))
            && t.controller == PlayerId(0)
            && t.source_facts.as_ref().unwrap().owner == PlayerId(2)
    );
    assert!(
        matches!(&t.witness, TriggerEventWitness::DamageDealt { damage, .. } if damage.source.object == g.obj(1) && damage.source.owner == PlayerId(3) && damage.source.controller == PlayerId(0))
    );
    let n = g.state.rules.libraries[&PlayerId(0)].len();
    place_and_resolve(&mut g, 1);
    assert_eq!(g.state.rules.libraries[&PlayerId(0)].len(), n - 1);

    for departing in [&[2u8][..], &[3], &[2, 3]] {
        let mut g = fixture();
        exec(&mut g, "atk 1->1");
        pending(&mut g);
        let frozen = g.state.rules.pending_triggers[0].witness.clone();
        for &p in departing {
            g.concede(PlayerId(p)).unwrap();
        }
        loop {
            match g.req().reason {
                Reason::Priority => break,
                Reason::OrderTriggers => passive(&mut g),
                r => panic!("{r:?}"),
            }
        }
        assert!(
            matches!(&g.top().unwrap().kind, StackKind::Triggered { witness, .. } if witness == &frozen)
        );
        let n = g.state.rules.libraries[&PlayerId(0)].len();
        let live = g.live_players().len();
        exec(&mut g, &format!("pass {live}; req"));
        assert_eq!(g.state.rules.libraries[&PlayerId(0)].len(), n - 1);
    }
}
