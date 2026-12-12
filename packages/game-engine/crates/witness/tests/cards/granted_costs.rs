//! CR 106.6, 113.7a, 113.10a, 602.2, 603.2, 605.3, 611.3a, 613.1f: granted abilities with a
//! sacrifice cost, a spend restriction or a condition.
use super::granted_activated::{act_grant, grant_of};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const GOLDSPAN: &str = record!("716b3ea2-45b7-4a8f-af72-de7f4e510eff");
const GALAZETH: &str = record!("f9217532-f7cf-4436-b476-72d97a3147dc");
const TYRANTS_FAMILIAR: &str = record!("63394e24-a456-4cc6-9885-8c62447b050a");
const FALLEN_IDEAL: &str = record!("4b8183e6-4ff2-4254-9ee0-0ebbf8cef4a3");

#[test]
fn granted_sacrifice_costs_spend_restrictions_and_conditions() {
    // Goldspan's Treasure sacrifices itself for two mana of one colour; the
    // receipt survives recovery mid-payment.
    let mut g = setup(
        &[GOLDSPAN, GALAZETH],
        "any; 0B Goldspan Dragon; 0H Galazeth Prismari; 0B Island; 0B Mountain; 0H Storm Crow; \
         0H Lightning Bolt; libs Island*6",
    );
    exec(&mut g, "to BeginCombat; atk 0->1; settle_stack; to_main 0");
    exec(
        &mut g,
        "cast 1; mana T0; pick 1; col U; recover; mana 2; mana 3; finish; settle_stack",
    );
    check(&g, "zone 1=B; zone T0=gone");
    // Galazeth's grant on the new noncreature Treasure: instant or sorcery
    // mana cannot pay for Storm Crow (the payment undoes) but pays for Bolt.
    exec(&mut g, "cast 4; mana T1; pick 2; col U; finish_undo");
    check(&g, "stack=0; zone 4=H0; tap T1=n");
    exec(
        &mut g,
        "cast 5; t p1; mana T1; pick 2; col R; finish_undo; settle_stack; recover",
    );
    check(&g, "life 1=33; zone T1=B; tap T1=y; zone 5=G0");

    // Lieutenant: the trigger exists only while the commander is controlled.
    let familiar = "any; 0B Tyrant's Familiar; 1B Colossal Dreadmaw;";
    run_cases(&[
        (
            "with commander",
            &[TYRANTS_FAMILIAR],
            &format!("{familiar} 0B! Grizzly Bears"),
            "to BeginCombat; atk 0->1; t 1; settle_stack",
            "pt 0=7/7; zone 1=G1",
        ),
        (
            "without commander",
            &[TYRANTS_FAMILIAR],
            &format!("{familiar} 0C! Grizzly Bears"),
            "to BeginCombat; atk 0->1",
            "pt 0=5/5; stack=0; zone 1=B",
        ),
    ]);

    // Fallen Ideal: the enchanted creature sacrifices another creature.
    let mut g = setup(
        &[FALLEN_IDEAL],
        "any; 0H Fallen Ideal; 0B Swamp*3; 0B Grizzly Bears; 0B Storm Crow; libs Swamp*4",
    );
    exec(&mut g, "play 0 t=4 pay=1..=3");
    let (bears, grant) = (g.obj(4), grant_of(&g, 0));
    Driver::action(&mut g, act_grant(bears, grant));
    exec(&mut g, "pickc 5; recover; settle_stack");
    check(&g, "pt 4=4/3; has_kw 4=flying; zone 5=G0; zone 0=B");
}
