//! Simultaneous trigger occurrences: per-source lifelink triggers & duplicate-occurrence forgery.
//! CR 119.9, 120.3f, 510.2, 603.3b, 702.15e.
use super::*;
use mtg_witness::{check, exec, record, setup};

const SPEAKER: &str = record!("e4bacf1b-0a45-4c73-857d-dffadb7e6fa5");
const VITO: &str = record!("7336a541-3ae9-4ab2-acb8-f574c0a5b3a9");

fn gain(w: &TriggerEventWitness) -> (Quantity, &mtg_core::EventId) {
    let TriggerEventWitness::LifeChanged { amount, member, .. } = w else {
        panic!("{w:?}")
    };
    (amount.clone(), member)
}

#[test]
fn simultaneous_lifelink_occurrences_and_duplicate_forgery() {
    for (second, pwr) in [("Vampire Nighthawk", 2i64), ("Speaker of the Heavens", 1)] {
        let b = format!(
            "step=BeginCombat; 0B Speaker of the Heavens; 0B {second}; 0B Vito, Thorn of the Dusk Rose; libs Island*6"
        );
        let mut g = setup(&[VITO, SPEAKER], &b);
        exec(&mut g, "atk 0->1,1->1; blk -");
        drive(&mut g, &[], |g| {
            matches!(
                g.state.rules.frame,
                Frame::TriggerOrder { .. } | Frame::TriggerTargets { .. }
            )
        });
        // Equal gains read the same amount: no order to choose (CR 603.3b).
        let ord = g.req();
        assert_eq!(ord.reason == Reason::OrderTriggers, pwr != 1);
        let ordered: Vec<_> = (g.state.rules.stack.iter())
            .filter_map(|e| match &e.kind {
                StackKind::Triggered { witness, .. } => Some(witness),
                _ => None,
            })
            .chain(g.state.rules.pending_triggers.iter().map(|t| &t.witness))
            .map(gain)
            .collect();
        let [(g0, m0), (g1, m1)] = ordered.as_slice() else {
            panic!()
        };
        assert!(m0.occurrence == m1.occurrence && m0 != m1);
        let mut gs = [g0.clone(), g1.clone()];
        gs.sort();
        assert_eq!(gs, [1.into(), pwr.into()]);
        assert_recoverable_pending(&g);
        let dmg = 1 + pwr;
        exec(
            &mut g,
            if pwr == 1 {
                "t p1; t p1"
            } else {
                "order 0,1; t p1; t p1"
            },
        );
        assert_eq!(g.req().reason, Reason::Priority);
        assert_forgery_rejected(&g, dup_trigger(&g, 0), "duplicate trigger occurrence");
        exec(&mut g, "settle");
        check(&g, &format!("life 0={}; life 1={}", 40 + dmg, 40 - 2 * dmg));
    }
}
