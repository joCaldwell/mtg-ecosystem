//! Per-player "they" control/sacrifice, opponent-controlled damage and
//! per-player target picks.
//! CR 101.4, 108.3, 120.3c, 120.4, 601.2c, 608.2b-c, 610.3, 613.1b/4c/7, 701.21a.
use mtg_contracts::Instruction;
use mtg_contracts::kir::{Node, PlayerExpr, Tiers, Verb, definition_tiers};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, setup};

const CHAINWHIRLER: &str = record!("0342b085-be20-475a-bc38-59b9cb6012e8");
const HOMEWARD_PATH: &str = record!("cb8ec2e4-8223-4172-8f2c-37c918a573fa");
const TROSTANI: &str = record!("9a2fdc0e-e0de-47fc-95e4-04e725ddf060");
const DEATH_PIT_OFFERING: &str = record!("d445032b-b243-4203-9c88-a0ac357fb9b5");
const HELIOD: &str = record!("4ea488b2-5ba0-4565-b928-570c8e03b926");
const AKROMA: &str = record!("107f204c-9fd3-490d-8887-be63d14fc6a4");
const GRASP_OF_FATE: &str = record!("1b26a54f-6c27-4940-b77e-2a66175c5eff");

/// CR 108.3, 608.2c/f, 611.2c, 613.1b/4c/7b: Homeward Path and Trostani Discordant return each
/// creature to its owner in one effect (leaving noncreatures and already-owned creatures unchanged,
/// and dropping anthem buffs). Akroma's return makes Heliod a creature only afterwards, so it stays.
#[test]
fn each_player_gains_control_of_the_creatures_they_own() {
    let mut g = run(
        &[HOMEWARD_PATH, HELIOD, AKROMA],
        "seed=37; any; 0B Homeward Path; 1>0B Grizzly Bears; 1>0B Island; 1>0B Heliod, God of the Sun; 0B Soul's Attendant; 0>1B Akroma, Angel of Wrath; 2B Island; libs Forest*8",
        "use 0 check",
        "ctrl 1=1; ctrl 2=0; ctrl 3=0; ctrl 5=0; has_type 3=Creature",
    );
    assert_eq!(g.state.rules.effects.len(), 1);
    // CR 800.4a: an owner leaving takes their members; the rest stay returned.
    exec(&mut g, "concede 1; req; chk ctrl 5=0; recover");

    let mut g = setup(
        &[TROSTANI],
        "seed=37; 0B Trostani Discordant; 1>0B Grizzly Bears; libs Forest*8",
    );
    check(&g, "pt 1=3/3");
    g.pass_until(|game, _| {
        game.state.rules.turn.step == TurnStep::End && !game.state.rules.stack.is_empty()
    });
    exec(&mut g, "recover; settle");
    check(&g, "ctrl 1=1; ctrl 0=0; pt 1=2/2");
}

/// CR 101.4, 120.3c, 120.4, 701.21a: simultaneous each-player sacrifice (widened Death Pit Offering)
/// and Chainwhirler's single damage event hitting current opponents, their creatures, and planeswalkers.
#[test]
fn each_player_sacrifices_all_and_chainwhirler_hits_current_opponents() {
    let mut offering = mtg_witness::lower_tiers(DEATH_PIT_OFFERING, Tiers::EXECUTES);
    let mut widened = 0;
    for ability in &mut offering.triggered {
        for instr in &mut ability.program.instructions {
            if let Instruction::Kernel {
                node:
                    Node::Do(Verb::Sacrifice {
                        player,
                        count: None,
                        ..
                    }),
                ..
            } = instr
            {
                *player = PlayerExpr::EachPlayer;
                widened += 1;
            }
        }
    }
    assert_eq!(widened, 1);
    offering.capabilities = offering.requirements();
    assert_eq!(definition_tiers(&offering).unwrap(), Tiers::EXECUTES);
    let mut g = Board::from_catalog(mtg_witness::catalog_defs([offering]), "per-player")
        .seed([37; 32])
        .hand(0, "Death Pit Offering")
        .battlefield(0, "Grizzly Bears")
        .battlefield(1, "Typhoid Rats")
        .battlefield(1, "Llanowar Elves")
        .battlefield_n(0, "Swamp", 4)
        .libraries("Forest", 8)
        .start();
    exec(&mut g, "play 0 pay=4,5,6,7 check");
    check(&g, "zone 1=G0; zone 2=G1; zone 3=G1");

    let g = run(
        &[CHAINWHIRLER, super::planeswalker::JACE],
        "seed=37; 0H Goblin Chainwhirler; 0B Mountain*3; 1B Jace Beleren; 0>1B Grizzly Bears; 1>0B Grizzly Bears; 1B Sol Ring; libs Forest*8",
        "play 0 pay=1,2,3 check",
        "life 1=39; ctr 4:loyalty=2; dmg 5=1; dmg 6=0; dmg 7=0",
    );
    assert_eq!(
        g.trace()
            .batches()
            .flat_map(|b| &b.occurrences)
            .filter(|r| matches!(r.proposed, ProposedEvent::Damage { .. }))
            .count(),
        1
    );
}

/// CR 601.2c, 608.2b, 610.3: "for each opponent, exile up to one target
/// ... that player controls" offers one optional pick per opponent. A
/// picked creature stolen by another opponent before resolution is no
/// longer controlled by its pick's player, so only the other pick is exiled.
#[test]
fn each_opponent_picks_one_target_that_player_controls() {
    use crate::token_controllers::{ACT_OF_AGGRESSION, aggression};
    let mut g = setup(
        &[GRASP_OF_FATE, ACT_OF_AGGRESSION],
        "any; 0H Grasp of Fate; 0B Plains*3; 1B Grizzly Bears; 2B Sol Ring; \
         3B Grizzly Bears; 2H Act of Aggression; 2B Mountain*5; libs Island*8",
    );
    exec(&mut g, "play 0 pay=1,2,3 prio; to_choice; t 4|5|-; pass 2");
    mtg_witness::reject_forged(
        &g,
        |s| s["stack"][0]["target_players"][0] = u8::MAX.into(),
        "target",
    );
    let stolen = g.obj(4);
    aggression(&mut g, 7, stolen, &[8, 9, 10, 11, 12]);
    exec(&mut g, "settle");
    check(&g, "ctrl 4=2; zone 4=B; zone 5=E; zone 6=B");
}
