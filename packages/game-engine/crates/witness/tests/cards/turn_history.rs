//! Turn history predicates: opponent life loss (damage vs prevention vs life payment), previous
//! table turn ("last turn") aging out, and discard history vs plain hand moves.
//! CR 602.5, 603.4.
use mtg_core::{HistoryFact, testkit::*};
use mtg_witness::{check, exec, record, setup};

const VULTURE: &str = record!("169d24f3-a308-4a2e-ae25-85dae448994e");
const CLAW: &str = record!("031cfc7d-8bda-454b-b88a-15d3f5fe47e2");
const RESPONSE: &str = record!("0fe66bc0-8eda-4625-a068-6a5de826466f");
const MIRAGE: &str = record!("60733a3a-dfc9-429a-af2d-f0ce9a58d533");
const PROWLER: &str = record!("63e86054-5e9c-48fe-92a1-b71aeb6ee57f");
const SALVE: &str = record!("8da8644c-75a1-4fe9-8e94-900d948d631c");
const GREED: &str = record!("1ff62220-be95-4901-b8d8-812b9a1a1b0a");
const NEONATE: &str = record!("a9a1d92d-150b-48e1-b41b-dd746b7c1626");

fn checkpoint(g: &mut Game, card: u32, triggers: bool) {
    let src = g.obj(card);
    assert_eq!(
        g.state.rules.stack.iter().any(|e| e.source == Some(src)),
        triggers
    );
    assert_recoverable_pending(g);
    *g = restore_snapshot(g, &g.snapshot().unwrap());
}

fn tokens_created(g: &Game) -> usize {
    turn_history(g, 0)
        .filter(|f| matches!(f, HistoryFact::CreatedToken {}))
        .count()
}

#[test]
fn turn_history_life_loss_last_turn_and_discard() {
    // Opponent life loss: damage triggers; prevented damage or self-damage does not; Greed life payment does.
    for (salve, payment, victim, triggers, life1) in [
        (false, false, 1, true, 37),
        (true, false, 1, false, 40),
        (false, false, 0, false, 40),
        (true, true, 1, true, 38),
    ] {
        let mut g = setup(
            &[VULTURE, CLAW, SALVE, GREED],
            "0B Lion Vulture; 0B Hired Claw; 0H Lightning Bolt; 0H Healing Salve; \
             0B Mountain; 0B Plains; 1B Greed; 1B Swamp; 0B Mountain; 0B Sol Ring; libs Island*6",
        );
        check(&g, "can_act 1=n");
        if salve {
            exec(&mut g, "cast 3; mode 1; t p1; pay 5; settle");
        }
        exec(&mut g, &format!("play 2 t=p{victim} pay=4; settle"));
        if payment {
            exec(&mut g, "pass; use 6 pay=7; settle");
        }
        check(
            &g,
            &format!(
                "can_act 1={}; life 1={life1}",
                if triggers { "y" } else { "n" }
            ),
        );
        exec(&mut g, "to End");
        checkpoint(&mut g, 0, triggers);
        exec(&mut g, "settle");
        check(&g, &format!("ctr 0:+1={}", i64::from(triggers)));
        assert_eq!(
            turn_history(&g, 0)
                .filter(|f| matches!(f, HistoryFact::Drew {}))
                .count(),
            usize::from(triggers)
        );
        g.checked_recoverable();
    }

    // First Response ("last turn"): triggers on turn 2 after turn 1 self-Bolt, ages out on turn 3,
    // triggers on turn 4 after seat 1's Bolt on turn 3.
    let mut g = setup(
        &[RESPONSE],
        "0B First Response; 0H Lightning Bolt; 1H Lightning Bolt; 0B Mountain; 1B Mountain; libs Island*6",
    );
    exec(&mut g, "play 1 t=p0 pay=3; settle; to Upkeep");
    checkpoint(&mut g, 0, true);
    exec(&mut g, "settle");
    assert_eq!(tokens_created(&g), 1);
    g.pass_until(|g, d| {
        d.reason == Reason::Priority && g.turn().number == 3 && g.turn().step == TurnStep::Upkeep
    });
    checkpoint(&mut g, 0, false);
    g.pass_until(|_, d| d.reason == Reason::Priority && d.player == PlayerId(1));
    exec(&mut g, "play 2 t=p0 pay=4; settle");
    assert_eq!(tokens_created(&g), 0);
    g.pass_until(|g, d| {
        d.reason == Reason::Priority && g.turn().number == 4 && g.turn().step == TurnStep::Upkeep
    });
    checkpoint(&mut g, 0, true);
    exec(&mut g, "settle; recover");
    assert_eq!(tokens_created(&g), 1);

    // Discard history: playing a land doesn't count; Neonate discard unlocks Prowler & Mirage,
    // survives restore, and ages out by seat 0's next end step (turn 5).
    for discarded in [false, true] {
        let mut g = setup(
            &[MIRAGE, PROWLER, NEONATE],
            "0B Mysterio's Mirage; 0B Gilt-Blade Prowler; 0B Insolent Neonate; \
             0H Mountain; 0B Swamp; libs Forest*6",
        );
        check(&g, "can_act 1=n");
        if discarded {
            exec(&mut g, "act 2; pickc 3");
            let d = g.expect_decision(0, Reason::OrderCosts);
            let ans = d
                .pick_one(&Candidate::CostTerm { order: vec![0, 1] })
                .unwrap();
            g.reply(&d, ans);
            exec(&mut g, "settle");
        } else {
            exec(&mut g, "land 3");
        }
        check(
            &g,
            &format!("can_act 1={}", if discarded { "y" } else { "n" }),
        );
        exec(&mut g, "to End");
        checkpoint(&mut g, 0, discarded);
        exec(&mut g, "settle");
        assert_eq!(tokens_created(&g), usize::from(discarded));
        g.pass_until(|g, d| {
            d.reason == Reason::Priority && g.turn().number == 5 && g.turn().step == TurnStep::End
        });
        checkpoint(&mut g, 0, false);
        assert_eq!(tokens_created(&g), 0);
        g.checked_recoverable();
    }
}
