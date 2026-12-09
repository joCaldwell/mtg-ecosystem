//! CR 611.2a-b, 800.4m: a resolved keyword grant may last "for as long as"
//! a bound on its source or its controller holds, and a resolved P/T change
//! may last until its controller's next turn. A bound false as the effect
//! is created starts it only if it becomes true before the resolution ends.
//! A turn-bounded effect whose controller has left ends where that
//! player's next turn would have begun.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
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

const P0: PlayerId = PlayerId(0);

fn indestructible(g: &Game, object: ObjectId) -> bool {
    g.visible_object(P0, g.current(object).unwrap())
        .unwrap()
        .unwrap()
        .keywords
        .contains(&KeywordAbility::Indestructible)
}

fn as_long_as(g: &Game) -> usize {
    g.state
        .rules
        .effects
        .iter()
        .filter(|e| matches!(e.duration.until, Until::AsLongAs { .. }))
        .count()
}

/// CR 611.2b: Aegis Angel (card 0) gives seat 1's Bears indestructible.
/// When Act of Treason takes the Angel, seat 0 no longer controls it and
/// the grant ends; it stays ended when the Angel returns at cleanup.
/// Cards: 0 Angel, 1-6 Plains, 7 Bears, 8 Act of Treason, 9-11 Mountains.
#[test]
fn aegis_angels_grant_ends_when_its_controller_loses_the_angel() {
    let mut g = setup(
        &[AEGIS_ANGEL, ACT_OF_TREASON],
        "profile=cap30-lasting-durations; seed=30; 0H Aegis Angel; 0B Plains*6; 1B Grizzly Bears; 1H Act of Treason; 1B Mountain*3; libs Island*8",
    );
    let bears = g.obj(7);
    exec(&mut g, "cast 0; pay 1,2,3,4,5,6; choice; t 7; settle");
    let angel = g.obj(0);
    assert!(indestructible(&g, bears));
    assert!(!indestructible(&g, angel));
    assert_eq!(as_long_as(&g), 1);

    exec(&mut g, "to_main 1; recover");
    assert!(indestructible(&g, bears));
    exec(&mut g, "play 8 t=0 pay=9,10,11 check");
    check(&g, "ctrl 0=1");
    assert!(!indestructible(&g, bears));
    assert_eq!(as_long_as(&g), 0);

    exec(&mut g, "to_main 0; recover");
    check(&g, "ctrl 0=0");
    assert!(!indestructible(&g, bears));
}

/// Aegis Angel's trigger, then "gain control of this permanent": a
/// synthetic program from its lowered face whose bound starts false and
/// becomes true within one resolution.
fn reclaiming_angel() -> Definition {
    let mut angel = mtg_witness::lower_tiers(AEGIS_ANGEL, Tiers::EXECUTES);
    angel.name = "Synthetic Reclaiming Angel".into();
    angel.oracle_id = "3a0e7c52-30a1-4c55-9d1e-6c1f0b0d7e30".into();
    let program = &mut angel.triggered[0].program;
    let Instruction::Kernel { source_block, .. } = program.instructions[0];
    program.instructions.push(Instruction::Kernel {
        source_block,
        node: Node::Do(Verb::Continuous {
            what: SetExpr::source(),
            changes: vec![Change::Controller {
                player: PlayerExpr::you(Context::Triggered),
            }],
            until: Until::Indefinite,
        }),
    });
    angel.source_labels = None;
    angel.capabilities = angel.requirements();
    angel.validate().unwrap();
    assert_eq!(definition_tiers(&angel).unwrap(), Tiers::EXECUTES);
    angel
}

/// CR 611.2b: the Angel is stolen in response, so its grant is created
/// pending; the same resolution then gives the Angel back, and the grant
/// starts at the end of that batch and lasts.
#[test]
fn a_pending_grant_starts_when_its_bound_holds_later_in_the_resolution() {
    let catalog = mtg_witness::catalog_defs([
        reclaiming_angel(),
        mtg_witness::lower_tiers(ACT_OF_AGGRESSION, Tiers::EXECUTES),
    ]);
    let mut g = Board::from_catalog(catalog, "cap30-lasting-durations")
        .seed([30; 32])
        .hand(0, "Synthetic Reclaiming Angel")
        .battlefield_n(0, "Plains", 6)
        .battlefield(1, "Grizzly Bears")
        .hand(1, "Act of Aggression")
        .battlefield_n(1, "Mountain", 5)
        .libraries("Island", 8)
        .start();
    let bears = g.obj(7);
    exec(&mut g, "cast 0; pay 1,2,3,4,5,6; choice; t 7; pass");
    assert_eq!(g.req().player, PlayerId(1));
    check(&g, "stack=1; zone 0=B");
    exec(&mut g, "cast 8; hyb R,R; t 0; pay 9,10,11,12,13; settle");
    check(&g, "ctrl 0=0");
    assert!(indestructible(&g, bears));
    assert_eq!(as_long_as(&g), 1);
    assert!(g.state.rules.pending_effects.is_empty());

    exec(&mut g, "to_main 1; recover");
    check(&g, "ctrl 0=0");
    assert!(indestructible(&g, bears));
}

/// CR 611.2a, 800.4a, 800.4m: Mu Yanling's +1 gives seat 1's Bears -5/-0
/// until seat 0's next turn; seat 0 concedes in seat 1's turn. The change
/// is not a control effect, so it stands through seats 1, 2 and 3's end
/// steps and ends where seat 0's next turn would have begun: as seat 1's
/// next turn begins. Cards: 0 Mu Yanling, 1-6 Islands, 7 Bears.
#[test]
fn mu_yanlings_pump_ends_where_its_departed_controllers_turn_would_have_begun() {
    let mut g = setup(
        &[MU_YANLING],
        "profile=cap30-lasting-durations; seed=30; 0H Mu Yanling, Celestial Wind; 0B Island*6; 1B Grizzly Bears; libs Island*8",
    );
    exec(&mut g, "play 0 pay=1,2,3,4,5,6 check; use 0 t=7 check");
    check(&g, "pt 7=-3/2");
    assert!(
        g.state
            .rules
            .effects
            .iter()
            .any(|e| e.duration.until == Until::ControllerNextTurn)
    );

    exec(&mut g, "to_main 1; recover");
    check(&g, "pt 7=-3/2");
    exec(&mut g, "concede 0");
    g.checked_recoverable();
    check(&g, "pt 7=-3/2");
    for script in ["to End", "to_turn 2; to End", "to_turn 3; to End"] {
        exec(&mut g, script);
        g.checked_recoverable();
        check(&g, "pt 7=-3/2");
    }
    exec(&mut g, "to_main 1; recover");
    check(&g, "pt 7=2/2");
    assert!(g.state.rules.effects.is_empty());
}
