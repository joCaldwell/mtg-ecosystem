//! Untap interactions: combat untap fizzles Swift Response while staying attacking; departure or
//! bounce-and-flash reentry never rebinds an untap target. CR 506.4b, 608.2b, 609.3, 701.26b.
use super::*;
use mtg_witness::{check, exec, record, setup};

const BURST_OF_ENERGY: &str = record!("b795ecfd-31ac-4a2a-9679-97b088932d93");
const SWIFT_RESPONSE: &str = record!("5820d760-8ed7-4abf-a959-c06ed86a3730");
const RESEARCH_THIEF: &str = record!("ba5055ce-6809-47a4-bee6-fb97a5b60f8a");

fn completed(g: &Game, stack: StackId, expected: bool) {
    assert!(
        g.trace()
            .diagnostics()
            .any(|e| matches!(e, Event::SpellCompleted { stack_id, resolved } if *stack_id == stack && *resolved == expected)),
        "completion {stack:?}={expected}"
    );
}

fn untap_events(g: &Game, target: ObjectId) -> usize {
    g.trace()
        .occurrences()
        .filter(|e| matches!(e, OccurrenceResult { actual: EventFacts { object: Some(o), tapped: Some(false), .. }, .. } if *o == target))
        .count()
}

fn resolve_to(g: &mut Game, len: usize) {
    g.pass_until(|game, _| game.state.rules.stack.len() == len);
}

/// CR 506.4b, 608.2b, 609.3: Burst of Energy untaps attacking Bears to fizzle Swift Response while
/// staying attacking for combat damage; concession or bounce+flash reentry fizzles Burst of Energy.
#[test]
fn untap_fizzles_swift_response_and_never_rebinds_departed_or_reentered_target() {
    let mut g = setup(
        &[BURST_OF_ENERGY, SWIFT_RESPONSE],
        "any; 0B Grizzly Bears; 0H Burst of Energy; 0B Plains; 1H Swift Response; 1B Plains*2",
    );
    let attacker = g.obj(0);
    exec(&mut g, "atk 0->1; req");
    check(&g, "tap 0=y");
    exec(&mut g, "pass; play 3 t=0 pay=4,5 prio");
    let swift = g.state.rules.stack.last().unwrap().id;
    exec(&mut g, "pass 3; play 1 t=0 pay=2 prio");
    let burst = g.state.rules.stack.last().unwrap().id;
    check(&g, "stack=2");
    resolve_to(&mut g, 1);
    check(&g, "tap 0=n");
    assert!(g.current(attacker).unwrap().attack_ready);
    assert!(g.state.rules.combat.iter().any(|a| a.attacker == attacker));
    assert_eq!(g.state.rules.stack[0].id, swift);
    completed(&g, burst, true);
    assert_eq!(untap_events(&g, attacker), 1);

    resolve_to(&mut g, 0);
    completed(&g, swift, false);
    exec(&mut g, "to CombatDamage; req");
    check(
        &g,
        "zone 0=B; life 1=38; zone 1=G0; zone 3=G1; tap 2=y; tap 4=y; tap 5=y",
    );
    assert!(g.state.rules.combat.iter().any(|a| a.attacker == attacker));

    for departure in [true, false] {
        let mut g = setup(
            &[BURST_OF_ENERGY, RESEARCH_THIEF],
            "any; 1B Research Thief; 0H Burst of Energy; 0B Plains; 1H Unsummon; 1B Island*6",
        );
        let original = g.obj(0);
        exec(&mut g, "play 1 t=0 pay=2 prio");
        let burst = g.state.rules.stack.last().unwrap().id;
        if departure {
            exec(&mut g, "concede 1; req");
            assert!(g.current(original).is_err());
        } else {
            exec(&mut g, "pass; play 3 t=0 pay=4 prio");
            resolve_to(&mut g, 1);
            check(&g, "zone 0=H1");
            exec(&mut g, "pass; play 0 pay=5,6,7,8,9 prio");
            resolve_to(&mut g, 1);
            assert_ne!(g.obj(0), original);
            assert!(g.current(original).is_err());
            check(&g, "zone 0=B");
        }
        resolve_to(&mut g, 0);
        completed(&g, burst, false);
        assert_eq!(untap_events(&g, original), 0);
    }
}
