//! Complete-source Research Thief and Alpha Myr combat/replay witnesses.
//! Standalone predicate probes below use real source facts and explicitly typed
//! patterns; they do not modify or claim new semantics for a card definition.
use super::*;
use mtg_contracts::kir::EventPattern;
use mtg_witness::{check, exec, record, setup};
const THIEF: &str = record!("ba5055ce-6809-47a4-bee6-fb97a5b60f8a");
const MYR: &str = record!("4caa8e68-e599-416f-b839-3d009569ff29");

fn fixture() -> Game {
    let g = setup(
        &[THIEF, MYR],
        "any; profile=step-program-domain-witness; unstarted; 2>0B Research Thief; 3>0B Alpha Myr; libs Swamp*8",
    );
    for card in [0, 1] {
        let definition = g.definition(CardId(card)).unwrap();
        if let Some(existing) = FixtureCatalog::Witness
            .get()
            .definition_by_oracle_id(&definition.oracle_id)
        {
            assert_eq!(existing, definition);
        }
    }
    g
}

fn passive(g: &mut Game) {
    let d = g.req();
    let answer = if d.reason == Reason::OrderTriggers {
        Answer::Order {
            order: (0..d.candidates.len() as u32).collect(),
        }
    } else {
        default_answer(&d)
    };
    g.reply(&d, answer);
}

fn placed(g: &mut Game) {
    loop {
        let d = g.req();
        match d.reason {
            Reason::Priority => return,
            Reason::OrderTriggers => passive(g),
            _ => panic!("placement {d:?}"),
        }
    }
}

fn resolve(g: &mut Game) {
    exec(g, &format!("pass {}; req", g.live_players().len()));
}

fn pending(g: &mut Game) {
    for _ in 0..500 {
        if !g.state.rules.pending_triggers.is_empty() {
            return;
        }
        match g.advance(Budget::new(1)) {
            Advance::Suspended { .. } => (),
            Advance::AwaitingDecision(_) => passive(g),
            other => panic!("missing filtered trigger: {other:?}"),
        }
    }
    panic!("missing filtered trigger");
}
fn witness(t: &PendingTrigger) -> TriggerEventWitness {
    serde_json::from_value(serde_json::to_value(t).unwrap()["witness"].clone()).unwrap()
}

#[test]
fn grouped_combat_damage_keeps_one_trigger_per_recipient_and_only_matching_members() {
    // Synthetic KIR for the event in the frozen Thopter Spy Network text.
    // Use Research Thief's existing draw program and artifact-creature filter.
    let mut catalog = mtg_witness::catalog(&[THIEF, MYR]);
    let definition = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Research Thief")
        .unwrap();
    let trigger = &mut definition.triggered[0];
    trigger.condition = TriggerCondition::on(EventPattern::Grouped {
        pattern: Box::new(trigger.condition.pattern().clone()),
        by: mtg_contracts::kir::EventGroupBy::Recipient,
    });
    definition.capabilities = definition.requirements();
    let mut board = Board::from_catalog(catalog, "grouped-combat-damage")
        .battlefield(0, "Research Thief")
        .battlefield_n(0, "Alpha Myr", 3)
        .battlefield(0, "Grizzly Bears");
    let mut attacks = vec![(1, 1), (2, 1), (3, 2), (4, 1)];
    for source in 5..21 {
        board = board.battlefield(0, "Alpha Myr");
        attacks.push((source, 1));
    }
    let prepared = limit_stack(board.libraries("Swamp", 8).prepare(), 2);
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let script = attacks
        .iter()
        .map(|(source, seat)| format!("{source}->{seat}"))
        .collect::<Vec<_>>()
        .join(",");
    exec(&mut g, &format!("atk {script}"));
    pending(&mut g);
    let grouped = g
        .state
        .rules
        .pending_triggers
        .iter()
        .map(|trigger| {
            let TriggerEventWitness::Grouped {
                player: Some(player),
                members,
            } = &trigger.witness
            else {
                panic!("missing grouped witness: {:?}", trigger.witness);
            };
            assert!(members.windows(2).all(|pair| pair[0].id < pair[1].id));
            let mut sources = members
                .iter()
                .map(|member| member.witness.subject().unwrap().card.0)
                .collect::<Vec<_>>();
            sources.sort_unstable();
            (*player, sources)
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(g.state.rules.pending_triggers.len(), 2);
    assert_eq!(
        grouped,
        [
            (PlayerId(1), vec![1, 2].into_iter().chain(5..21).collect()),
            (PlayerId(2), vec![3])
        ]
        .into()
    );
    let before = g.state.rules.libraries[&PlayerId(0)].len();
    placed(&mut g);
    resolve(&mut g);
    resolve(&mut g);
    assert_eq!(g.state.rules.libraries[&PlayerId(0)].len(), before - 2);
    assert_recoverable((&g).into());
}
#[test]
fn filtered_damage_exact_sources_separate_observer_damager_and_owner() {
    let mut g = fixture();
    exec(&mut g, "atk 1->1");
    pending(&mut g);
    assert_eq!(g.state.rules.pending_triggers.len(), 1);
    let trigger = &g.state.rules.pending_triggers[0];
    assert_eq!(trigger.source, Some(g.obj(0)));
    assert_eq!(trigger.controller, PlayerId(0));
    assert_eq!(trigger.source_facts.as_ref().unwrap().owner, PlayerId(2));
    assert!(
        matches!(witness(trigger),TriggerEventWitness::DamageDealt {damage,..} if damage.source.object==g.obj(1) && damage.source.owner==PlayerId(3) && damage.source.controller==PlayerId(0))
    );

    placed(&mut g);

    let count = g.state.rules.libraries[&PlayerId(0)].len();
    resolve(&mut g);
    assert_eq!(g.state.rules.libraries[&PlayerId(0)].len(), count - 1);
}
#[test]
fn trigger_capacity_fault_rolls_back_last_simultaneous_member_and_replays() {
    let base = setup(
        &[THIEF, MYR],
        "any; profile=step-program-domain-witness; unstarted; 0B Research Thief; 0B Alpha Myr*2; libs Swamp*8",
    );
    let mut game = Game::with_trace(
        limit_stack(base.prepared.as_ref().clone(), 1),
        TraceMode::Detailed,
    );
    exec(&mut game, "atk 1->1,2->1");
    for _ in 0..100 {
        let before = game.fork();
        match game.advance(Budget::new(1)) {
            Advance::Suspended { .. } => (),
            Advance::AwaitingDecision(_) => passive(&mut game),
            Advance::Fault(fault) => {
                assert_eq!(fault, "stack capacity exceeded");
                assert_eq!(
                    game.state.rules.typed_fault,
                    Some(RuleFault::StackCapacityExceeded {
                        capacity: 1,
                        requested: 2
                    })
                );
                assert_eq!(game.state.rules.next_trigger_id, 0);
                assert!(game.state.rules.pending_triggers.is_empty());
                check(&game, "life 1=40");
                assert_recoverable((&before).into());
                let mut restored =
                    Game::restore(game.prepared.as_ref().clone(), &before.snapshot().unwrap())
                        .unwrap();
                assert_eq!(restored.advance(Budget::new(1)), Advance::Fault(fault));
                assert_eq!(restored.state, game.state);
                assert_eq!(restored.trace, game.trace);
                let fault_snapshot = game.snapshot().unwrap();
                let restored = restore_snapshot(&game, &fault_snapshot);
                assert_eq!(restored.snapshot().unwrap(), fault_snapshot);
                return;
            }
            other => panic!("expected stack capacity fault, got {other:?}"),
        }
    }
    panic!("combat did not reach the capacity boundary");
}

#[test]
fn filtered_damage_observer_and_damager_departure_preserve_frozen_witness() {
    for departing in [vec![2], vec![3], vec![2, 3]] {
        let mut g = fixture();
        exec(&mut g, "atk 1->1");
        pending(&mut g);
        let frozen = witness(&g.state.rules.pending_triggers[0]);
        for player in departing {
            g.concede(PlayerId(player)).unwrap();
        }
        placed(&mut g);

        assert!(
            matches!(&g.top().unwrap().kind,StackKind::Triggered {witness,..} if witness==&frozen)
        );
        let count = g.state.rules.libraries[&PlayerId(0)].len();
        resolve(&mut g);
        assert_eq!(g.state.rules.libraries[&PlayerId(0)].len(), count - 1);
    }
}
