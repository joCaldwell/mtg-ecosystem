//! Per-player "they" (CR 608.2c): "each player gains control of all
//! creatures they own" gives each player control of their own cards (CR
//! 108.3, 613.1b, 613.7), one effect per player, and "sacrifice all
//! creatures you control" sacrifices every qualifying permanent at once
//! without a choice (CR 701.21a). Witnessed from pinned Oracle text; every
//! decision replays in all trace modes at quanta 1 and u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{Node, PlayerExpr, Tiers, Verb, definition_tiers};
use mtg_contracts::{Definition, Instruction};
use mtg_core::testkit::*;

use mtg_witness::record as r7;

const CHAINWHIRLER: &str = r7!("0342b085-be20-475a-bc38-59b9cb6012e8");

const HOMEWARD_PATH: &str = r7!("cb8ec2e4-8223-4172-8f2c-37c918a573fa");
const TROSTANI: &str = r7!("9a2fdc0e-e0de-47fc-95e4-04e725ddf060");
const DEATH_PIT_OFFERING: &str = r7!("d445032b-b243-4203-9c88-a0ac357fb9b5");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn board_with(definitions: Vec<Definition>) -> Board {
    let catalog = mtg_witness::catalog_defs(definitions);
    Board::from_catalog(catalog, "per-player").seed([37; 32])
}

/// `cards` are (name, owner, controller, in hand).
fn game(definitions: Vec<Definition>, cards: &[(&str, u8, u8, bool)]) -> Game {
    let mut board = board_with(definitions);
    for &(name, owner, controller, hand) in cards {
        board = board.permanent_or_hand(name, owner, controller, hand);
    }
    let mut g = Game::new(board.libraries("Forest", 8).prepare());
    g.req();
    g
}

fn controller(g: &Game, id: u32) -> PlayerId {
    g.current(g.obj(id)).unwrap().controller
}

fn on_battlefield(g: &Game, id: u32) -> bool {
    g.zone(g.obj(id)) == Some(Zone::Battlefield)
}

/// Activate Homeward Path's "{T}: Each player gains control of all
/// creatures they own." and resolve it.
fn activate_path(g: &mut Game, path: u32) {
    let object = g.obj(path);
    Driver::action(
        g,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    g.checked_recoverable();
    g.settle_stack();
}

/// Pass priority until the trigger of P0's end step is on the stack.
fn to_end_step_trigger(g: &mut Game) {
    for _ in 0..40 {
        let r = g.req();
        if g.state.rules.turn.step == TurnStep::End && !g.state.rules.stack.is_empty() {
            return;
        }
        let answer = match r.reason {
            Reason::Priority => default_answer(&r),
            Reason::Attackers => r.attack(vec![]),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.reply(&r, answer);
    }
    panic!("no end step trigger");
}

/// Homeward Path (activated) and Trostani Discordant (end step trigger):
/// each player gains control of the creatures they own; a creature a player
/// already controls and owns, and a noncreature permanent, keep their
/// controller. One effect is created per player whose cards change hands.
#[test]
fn each_player_gains_control_of_the_creatures_they_own() {
    // 0 Homeward Path, 1 Grizzly Bears (P1's), 2 Llanowar Elves (P0's,
    // under P1), 3 Island (P1's), 4 Typhoid Rats (P0's).
    let mut g = game(
        vec![mtg_witness::lower_tiers(
            HOMEWARD_PATH,
            mtg_contracts::kir::Tiers::EXECUTES,
        )],
        &[
            ("Homeward Path", 0, 0, false),
            ("Grizzly Bears", 1, 0, false),
            ("Llanowar Elves", 0, 1, false),
            ("Island", 1, 0, false),
            ("Typhoid Rats", 0, 0, false),
        ],
    );
    assert_eq!(controller(&g, 1), P0);
    assert_eq!(controller(&g, 2), P1);
    activate_path(&mut g, 0);
    assert_eq!(controller(&g, 1), P1);
    assert_eq!(controller(&g, 2), P0);
    assert_eq!(controller(&g, 3), P0);
    assert_eq!(controller(&g, 4), P0);
    assert_eq!(g.state.rules.effects.len(), 2);
    g.checked_recoverable();

    // 0 Trostani Discordant, 1 Grizzly Bears (P1's, under P0).
    let mut g = game(
        vec![mtg_witness::lower_tiers(
            TROSTANI,
            mtg_contracts::kir::Tiers::EXECUTES,
        )],
        &[
            ("Trostani Discordant", 0, 0, false),
            ("Grizzly Bears", 1, 0, false),
        ],
    );
    let bears = g.obj(1);
    assert_eq!(g.characteristics(bears).unwrap().power, Some(3.into()));
    to_end_step_trigger(&mut g);
    g.checked_recoverable();
    g.settle_stack();
    assert_eq!(controller(&g, 1), P1);
    assert_eq!(controller(&g, 0), P0);
    // CR 613.4c: "other creatures you control" no longer includes it.
    assert_eq!(g.characteristics(bears).unwrap().power, Some(2.into()));
    g.checked_recoverable();
}

/// Each player's part of "each player sacrifices all creatures they
/// control" (CR 101.4, 701.21a): with Death Pit Offering's player widened
/// to each player, every creature on the battlefield is sacrificed in one
/// simultaneous event.
#[test]
fn each_player_sacrifices_all_they_control_at_once() {
    let mut offering =
        mtg_witness::lower_tiers(DEATH_PIT_OFFERING, mtg_contracts::kir::Tiers::EXECUTES);
    let mut widened = 0;
    for ability in &mut offering.triggered {
        for instruction in &mut ability.program.instructions {
            if let Instruction::Kernel {
                node:
                    Node::Do(Verb::Sacrifice {
                        player,
                        count: None,
                        ..
                    }),
                ..
            } = instruction
            {
                *player = PlayerExpr::EachPlayer;
                widened += 1;
            }
        }
    }
    assert_eq!(widened, 1);
    offering.capabilities = offering.requirements();
    assert_eq!(definition_tiers(&offering).unwrap(), Tiers::EXECUTES);
    let mut g = game(
        vec![offering],
        &[
            ("Death Pit Offering", 0, 0, true),
            ("Grizzly Bears", 0, 0, false),
            ("Typhoid Rats", 1, 1, false),
            ("Llanowar Elves", 1, 1, false),
            ("Swamp", 0, 0, false),
            ("Swamp", 0, 0, false),
            ("Swamp", 0, 0, false),
            ("Swamp", 0, 0, false),
        ],
    );
    g.play_spell(0).pay(&[4, 5, 6, 7]).resolve();
    for id in 1..=3 {
        assert!(!on_battlefield(&g, id));
    }
    g.checked_recoverable();
}

/// CR 120.3c, 120.4: the damage uses the permanent's controller at
/// resolution. Creatures, planeswalkers and players share one damage event.
#[test]
fn chainwhirler_damages_current_opponents_and_their_creatures_and_planeswalkers() {
    let prepared = board_with(vec![
        mtg_witness::lower_tiers(CHAINWHIRLER, mtg_contracts::kir::Tiers::EXECUTES),
        mtg_witness::lower_tiers(
            super::planeswalker::JACE,
            mtg_contracts::kir::Tiers::EXECUTES,
        ),
    ])
    .hand(0, "Goblin Chainwhirler")
    .battlefield_n(0, "Mountain", 3)
    .battlefield(1, "Jace Beleren")
    .permanent_or_hand("Grizzly Bears", 0, 1, false)
    .permanent_or_hand("Grizzly Bears", 1, 0, false)
    .battlefield(1, "Sol Ring")
    .libraries("Forest", 8)
    .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let mut expected_life = g.state.rules.players[1].life.clone();
    expected_life.subtract(&1.into());
    g.play_spell(0).pay(&[1, 2, 3]).resolve();

    assert_eq!(g.state.rules.players[1].life, expected_life);
    assert_eq!(g.current(g.obj(4)).unwrap().loyalty_counters, 2.into());
    for (card, damage) in [(5, 1), (6, 0), (7, 0)] {
        assert_eq!(g.current(g.obj(card)).unwrap().marked_damage, damage.into());
    }
    assert_eq!(
        g.trace()
            .batches()
            .flat_map(|batch| &batch.occurrences)
            .filter(|row| matches!(row.proposed, ProposedEvent::Damage { .. }))
            .count(),
        1
    );
    g.checked_recoverable();
}
