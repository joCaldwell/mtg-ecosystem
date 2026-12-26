//! Recovery corpus witnesses at named rules boundaries, including mid-step continuations.
use mtg_core::testkit::*;

fn game(cat: FixtureCatalog, cfg: ScenarioConfig) -> Game {
    Game::new(cat.admit(cfg))
}

#[test]
fn mana_payment_and_priority_over_stack() {
    let mut g = game(FixtureCatalog::Base, ScenarioConfig::land_return());
    for inp in crate::support::payment_inputs().into_iter().take(5) {
        let req = g.req();
        if inp.decision_id == 4 {
            assert!(matches!(req.reason, Reason::SpendMana { .. }));
            assert_recoverable_matrix((&g).into());
        }
        g.respond(inp.player, inp.decision_id, inp.answer).unwrap();
    }
    assert_eq!(
        (g.req().reason, g.state.rules.stack.len()),
        (Reason::Priority, 1)
    );
    assert_recoverable_matrix((&g).into());
}

#[test]
fn combat_declaration() {
    let mut g = game(FixtureCatalog::Base, ScenarioConfig::combat_interactions());
    for _ in 0..32 {
        match g.req().reason {
            Reason::Attackers => return assert_recoverable_matrix((&g).into()),
            Reason::Priority => Driver::pass(&mut g),
            o => panic!("unexpected {o:?}"),
        }
    }
    panic!("journal never reached combat");
}

#[test]
fn simultaneous_trigger_ordering() {
    let mut g = Game::new(witness_scenario(
        FixtureCatalog::Match.get().clone(),
        ScenarioConfig::triggers(),
    ));
    Driver::cast(&mut g, CardId(4));
    Driver::pay(&mut g, &[8, 9]);
    for _ in 0..4 {
        Driver::pass(&mut g);
    }
    assert_eq!(g.req().reason, Reason::OrderTriggers);
    assert_recoverable_matrix((&g).into());
}

#[test]
fn terminal() {
    let mut g = game(FixtureCatalog::Base, ScenarioConfig::commander_foundation());
    Driver::pass(&mut g);
    for s in [1, 2, 3] {
        g.concede(PlayerId(s)).unwrap();
    }
    assert_eq!(
        Driver::settle(&mut g, u64::MAX),
        Advance::Finished {
            winner: PlayerId(0)
        }
    );
    assert_recoverable_matrix((&g).into());
}
