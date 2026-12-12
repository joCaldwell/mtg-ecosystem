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

const FATHOM_MAGE: &str = record!("93d0e129-e3b5-4aff-9e50-f34771ed00ff");
const GYRE_SAGE: &str = record!("e3aa16cf-079b-4737-9ffd-7bfdffef0cb2");
const ENCHANTMENTIZE: &str = record!("c1ad6624-ec54-48ce-b874-528a62e593a9");

// CR 702.100a, 603.4: the entrant is compared at the trigger and again on
// resolution, as it last existed once it leaves (CR 608.2h).
#[test]
fn fathom_mage_evolves_from_a_bigger_entrant_and_draws() {
    for script in [
        "pass 4; req; chk ctr 0:+1=1; chk pt 0=2/2",
        "play 4 t=1 pay=5 prio; pass 4; req; chk zone 1=H0; pass 4; req; chk ctr 0:+1=1",
    ] {
        let mut g = setup(
            &[FATHOM_MAGE],
            "0B Fathom Mage; 0H Grizzly Bears; 0B Forest*2; 0H Unsummon; 0B Island",
        );
        exec(
            &mut g,
            "play 1 pay=2,3 prio; pass 4; req; chk stack=1; restore",
        );
        exec(&mut g, script);
        // Unsummon or the returned entrant, plus the drawn card.
        exec(&mut g, "pass 4; opt y; settle; chk hand 0=2");
    }
}

// CR 702.100a, 603.4: a pump in response fails the recheck. CR 702.100c:
// a noncreature evolve permanent never evolves.
#[test]
fn gyre_sage_fails_the_recheck_and_never_evolves_as_a_noncreature() {
    run(
        &[GYRE_SAGE],
        "0B Gyre Sage; 0H Grizzly Bears; 0H Giant Growth; 0B Forest*3",
        "play 1 pay=3,4 prio; pass 4; play 2 t=0 pay=5 prio; pass 4; req; chk pt 0=4/5; settle",
        "ctr 0:+1=0; zone 1=B",
    );
    run(
        &[GYRE_SAGE, ENCHANTMENTIZE],
        "0B Gyre Sage; 0H Enchantmentize; 0H Grizzly Bears; 0B Island*4; 0B Forest*2",
        "play 1 t=0 pay=3..=6 check; play 2 pay=7,8 check",
        "ctr 0:+1=0; zone 2=B",
    );
}
