//! CR 611.2a–b, 800.4a/m: as-long-as bounds, pending grants starting mid-resolution, and until-next-turn after departure.
use mtg_contracts::kir::{
    Change, Context, Node, PlayerExpr, SetExpr, Tiers, Until, Verb, definition_tiers,
};
use mtg_contracts::{Definition, Instruction};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const AEGIS_ANGEL: &str = record!("5902e074-7154-4fc7-8776-b87e8b1925e7");
const MU_YANLING: &str = record!("5f39accf-62fd-407a-a147-781210569d33");
const ACT_OF_TREASON: &str = record!("9d08af23-9f4a-4097-9abc-3b17475ab744");
const ACT_OF_AGGRESSION: &str = record!("9d7624ea-ffff-470b-928b-bbac66ddbd1c");

fn as_long_as(g: &Game) -> usize {
    g.state
        .rules
        .effects
        .iter()
        .filter(|e| matches!(e.duration.until, Until::AsLongAs { .. }))
        .count()
}

#[test]
fn as_long_as_pending_resolution_bounds_and_departed_until_next_turn() {
    // Aegis Angel: grant ends permanently when Act of Treason steals the Angel.
    let mut g = setup(
        &[AEGIS_ANGEL, ACT_OF_TREASON],
        "profile=cap30-lasting-durations; seed=30; 0H Aegis Angel; 0B Plains*6; 1B Grizzly Bears; 1H Act of Treason; 1B Mountain*3; libs Island*8",
    );
    exec(
        &mut g,
        "cast 0; pay 1..=6; choice; t 7; settle; chk has_kw 7=Indestructible; chk no_kw 0=Indestructible",
    );
    assert_eq!(as_long_as(&g), 1);
    exec(
        &mut g,
        "to_main 1; recover; chk has_kw 7=Indestructible; play 8 t=0 pay=9..=11 check; chk ctrl 0=1; chk no_kw 7=Indestructible",
    );
    assert_eq!(as_long_as(&g), 0);
    exec(
        &mut g,
        "to_main 0; recover; chk ctrl 0=0; chk no_kw 7=Indestructible",
    );

    // Synthetic Reclaiming Angel: stolen in response -> grant created pending -> reclaimed in same resolution -> starts & lasts.
    let mut angel: Definition = mtg_witness::lower_tiers(AEGIS_ANGEL, Tiers::EXECUTES);
    (angel.name, angel.oracle_id, angel.source_labels) = (
        "Synthetic Reclaiming Angel".into(),
        "3a0e7c52-30a1-4c55-9d1e-6c1f0b0d7e30".into(),
        None,
    );
    let Instruction::Kernel { source_block, .. } = angel.triggered[0].program.instructions[0];
    angel.triggered[0]
        .program
        .instructions
        .push(Instruction::Kernel {
            source_block,
            node: Node::Do(Verb::Continuous {
                what: SetExpr::source(),
                changes: vec![Change::Controller {
                    player: PlayerExpr::you(Context::Triggered),
                }],
                until: Until::Indefinite,
            }),
        });
    angel.capabilities = angel.requirements();
    assert_eq!(definition_tiers(&angel).unwrap(), Tiers::EXECUTES);
    let cat = mtg_witness::catalog_defs([
        angel,
        mtg_witness::lower_tiers(ACT_OF_AGGRESSION, Tiers::EXECUTES),
    ]);
    let mut g = Board::from_catalog(cat, "cap30-lasting-durations")
        .seed([30; 32])
        .hand(0, "Synthetic Reclaiming Angel")
        .battlefield_n(0, "Plains", 6)
        .battlefield(1, "Grizzly Bears")
        .hand(1, "Act of Aggression")
        .battlefield_n(1, "Mountain", 5)
        .libraries("Island", 8)
        .start();
    exec(
        &mut g,
        "cast 0; pay 1..=6; choice; t 7; pass; req; chk reason=1:Priority; chk stack=1; chk zone 0=B; cast 8; hyb R,R; t 0; pay 9..=13; settle; chk ctrl 0=0; chk has_kw 7=Indestructible",
    );
    assert!(as_long_as(&g) == 1 && g.state.rules.pending_effects.is_empty());
    exec(
        &mut g,
        "to_main 1; recover; chk ctrl 0=0; chk has_kw 7=Indestructible",
    );

    // Mu Yanling -5/-0 until seat 0's next turn: seat 0 concedes in seat 1's turn -> stands through seats 1-3, ends at seat 1's next main.
    let mut g = setup(
        &[MU_YANLING],
        "profile=cap30-lasting-durations; seed=30; 0H Mu Yanling, Celestial Wind; 0B Island*6; 1B Grizzly Bears; libs Island*8",
    );
    exec(
        &mut g,
        "play 0 pay=1..=6 check; use 0 t=7 check; chk pt 7=-3/2",
    );
    assert!(
        g.state
            .rules
            .effects
            .iter()
            .any(|e| e.duration.until == Until::ControllerNextTurn)
    );
    exec(
        &mut g,
        "to_main 1; recover; chk pt 7=-3/2; concede 0; recover; chk pt 7=-3/2",
    );
    for step in ["to End", "to_turn 2; to End", "to_turn 3; to End"] {
        exec(&mut g, &format!("{step}; recover; chk pt 7=-3/2"));
    }
    exec(&mut g, "to_main 1; recover; chk pt 7=2/2");
    assert!(g.state.rules.effects.is_empty());
    check(&g, "pt 7=2/2");
}
