//! Printed triggered keywords: prowess (double instance, noncreature only), bushido (blocked vs
//! unblocked), and afterlife (flying Spirit tokens). CR 509.3c, 702.45a, 702.108b, 702.135a.
use super::*;
use mtg_contracts::kir::Atom;
use mtg_witness::{check, exec, record, run, setup};

const THOR_ODINSON: &str = record!("ec9b74d0-e4fe-4764-b628-992a62f2a1cf");
const JADE_AVENGER: &str = record!("177248b7-f3fd-42f8-b325-2625a2bb28ff");
const MINISTRANT_OF_OBLIGATION: &str = record!("0cee5539-d10b-4de2-aee8-e02f0e24ac26");

#[test]
fn keyword_triggers_prowess_bushido_and_afterlife() {
    let mut g = setup(
        &[THOR_ODINSON],
        "0B Thor Odinson; 0H Lightning Bolt; 0H Grizzly Bears; 0B Mountain; 0B Forest*2; libs Island*6",
    );
    let thor = g.obj(0);
    let trigs = &g.definition(CardId(0)).unwrap().triggered;
    assert!(trigs.len() == 2 && trigs.iter().all(|t| matches!(
        t.condition.pattern(),
        EventPattern::Cast { spell, .. } if spell.0 == [Atom::NotType { kind: CardKind::Creature }]
    )));
    exec(&mut g, "cast 1; t p1; pay 3; order 0,1; req");
    check(&g, "stack=3");
    assert!(
        g.state.rules.stack[1..]
            .iter()
            .all(|s| s.source == Some(thor) && matches!(s.kind, StackKind::Triggered { .. }))
    );
    exec(&mut g, "restore; settle");
    check(&g, "pt 0=6/6");
    exec(&mut g, "play 2 pay=4,5 prio");
    assert_eq!(g.req().reason, Reason::Priority);
    check(&g, "stack=1");
    exec(&mut g, "settle");
    check(&g, "pt 0=6/6");

    let b = "step=BeginCombat; 0B Jade Avenger; 1B Grizzly Bears; libs Island*6";
    let mut g = setup(&[JADE_AVENGER], b);
    exec(&mut g, "atk 0->1; blk 1->0; settle");
    check(&g, "step=Blockers; pt 0=4/4");
    exec(&mut g, "to EndCombat");
    check(&g, "zone 0=B; zone 1=G1");
    run(
        &[JADE_AVENGER],
        b,
        "atk 0->1; blk -; to EndCombat",
        "zone 0=B; zone 1=B; pt 0=2/2",
    );

    let g = run(
        &[MINISTRANT_OF_OBLIGATION],
        "0B Ministrant of Obligation; 1H Lightning Bolt; 1B Mountain; libs Island*6",
        "pass; play 1 t=0 pay=2 check",
        "zone 0=G0; tok 0=2",
    );
    for id in g.tokens(0, None) {
        let c = id.card.0;
        check(
            &g,
            &format!("pt {c}=1/1; col {c}=W,B; subtypes {c}=Spirit; has_kw {c}=flying"),
        );
    }
}
