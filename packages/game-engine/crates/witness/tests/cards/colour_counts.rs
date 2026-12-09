//! CR 105.2, 202.2, 608.2h: "put a +1/+1 counter on Ramos for each of that
//! spell's colors" counts the spell's colours once, as the trigger resolves:
//! from the spell on the stack, or as it last existed there once it has left.
//! A colourless spell gives none; a hybrid card has both its colours
//! (CR 202.2d). Ramos's mana ability removes five counters once each turn.
//! Soul of Ravnica's "draw a card for each color among permanents you
//! control", from the battlefield or exiled from the graveyard, and
//! Luminollusk's life gain count the colours among a battlefield set as the
//! ability resolves.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{ExecutionTier, definition_tiers};
use mtg_core::testkit::*;

use mtg_witness::{check, exec, record, setup};

const RAMOS: &str = record!("3ed41d2d-211b-4013-8562-8c64d54cc43a");
const HEROES: &str = record!("9f2f12cc-0adb-482d-bbce-05e4ce8850c4");
const BOROS_RECRUIT: &str = record!("00abb43b-550f-42d2-9049-61ac56ff5d8d");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");

fn ramos_board() -> Game {
    let cards = [RAMOS, HEROES, BOROS_RECRUIT, COUNTERSPELL];
    for raw in cards {
        assert!(
            definition_tiers(&mtg_witness::lower(raw))
                .unwrap()
                .admits(ExecutionTier::Executes)
        );
    }
    setup(
        &cards,
        "any; 0B Ramos, Dragon Engine; 0H Lightning Bolt; 0H Boros Recruit; 0H Sol Ring; \
         0H Heroes in a Half Shell; 0B Plains; 0B Island; 0B Swamp; 0B Mountain; 0B Forest; \
         1H Counterspell; 1B Island*2; libs Island*6",
    )
}

fn ramos_trigger_pending(game: &Game) -> bool {
    let ramos = game.obj(0);
    game.state
        .rules
        .stack
        .iter()
        .any(|entry| entry.source == Some(ramos))
}

/// Pass priority until Ramos's trigger has resolved and seat 0 has
/// priority again, leaving the spell.
fn resolve_trigger(game: &mut Game) {
    for _ in 0..8 {
        let decision = Driver::request(game, 1);
        assert_eq!(decision.reason, Reason::Priority);
        if !ramos_trigger_pending(game) && decision.player == PlayerId(0) {
            return;
        }
        let pass = default_answer(&decision);
        game.reply(&decision, pass);
    }
    panic!("Ramos's trigger did not resolve");
}

#[test]
fn ramos_counts_each_colour_of_the_spell_on_the_stack() {
    for (script, ending) in [
        ("play 1 t=p1 pay=8 prio", "ctr 0:+1=1"),
        ("cast 2; hyb R; pay 8; req", "ctr 0:+1=2"),
        ("play 3 pay=9 prio", "ctr 0:+1=0"),
        ("play 4 pay=5,6,7,8,9 prio", "ctr 0:+1=5"),
    ] {
        let mut g = ramos_board();
        exec(&mut g, script);
        assert!(ramos_trigger_pending(&g), "{script}");
        resolve_trigger(&mut g);
        check(&g, ending);
        check(&g, "stack=1");
        assert_recoverable((&g).into());
    }
}

/// CR 608.2h: seat 1 counters the Bolt above which Ramos's trigger waits.
/// The trigger reads the Bolt as it last existed on the stack, across a
/// restore with the trigger still on the stack.
#[test]
fn ramos_reads_a_countered_spell_as_it_last_existed_on_the_stack() {
    let mut game = ramos_board();
    let bolt = game.obj(1);
    exec(&mut game, "play 1 t=p1 pay=8 prio");
    assert!(ramos_trigger_pending(&game));
    exec(&mut game, "pass; cast 10; t s0; pay 11,12");
    // Every seat passes and Counterspell resolves; the trigger stays.
    for _ in 0..8 {
        if game.state.rules.stack.len() == 1 {
            break;
        }
        let decision = Driver::request(&mut game, 1);
        let pass = default_answer(&decision);
        game.reply(&decision, pass);
    }
    assert!(game.current(bolt).is_err());
    assert!(ramos_trigger_pending(&game));
    check(&game, "stack=1");
    assert_recoverable_pending(&game);
    game = restore_snapshot(&game, &game.snapshot().unwrap());
    resolve_trigger(&mut game);
    check(&game, "ctr 0:+1=1; stack=0");
    assert_recoverable((&game).into());
}

const SOUL: &str = record!("eb014442-5935-4333-8078-ee4896dce653");
/// Seat 0 activates Soul's one ability its zone offers and pays {5}{U}{U}.
fn activate_soul(game: &mut Game) {
    let soul = game.obj(0);
    let decision = game.req();
    let offered: Vec<_> = decision
        .candidates
        .iter()
        .filter_map(|candidate| match candidate {
            Candidate::Action {
                action: action @ Action::ActivateAbility { object, .. },
            } if *object == soul => Some(action.clone()),
            _ => None,
        })
        .collect();
    let [activation] = offered.as_slice() else {
        panic!("Soul offers {offered:?}");
    };
    Driver::action(game, activation.clone());
    exec(game, "pay 7,8,9,10,11,12,13; req");
}

/// "{5}{U}{U}: Draw a card for each color among permanents you control."
/// Two blue permanents count blue once, the white enchantment counts, Sol
/// Ring is colourless and the opponent's black permanent is not yours:
/// four cards.
/// A restore with the ability on the stack keeps the count.
#[test]
fn soul_draws_for_each_colour_among_permanents_you_control() {
    assert!(
        definition_tiers(&mtg_witness::lower(SOUL))
            .unwrap()
            .admits(ExecutionTier::Executes)
    );
    let mut game = setup(
        &[SOUL],
        "any; 0B Soul of Ravnica; 0B Storm Crow; 0B Grizzly Bears; 0B Kamahl, Pit Fighter; 0B Sol Ring; \
         0H Lightning Bolt; 0B Mountain; 0B Island*7; 1B Isamaru, Hound of Konda; 1B Typhoid Rats; \
         0B Glorious Anthem; 0H Giant Growth; 0B Forest; libs Island*6",
    );
    activate_soul(&mut game);
    check(&game, "stack=1");
    assert_recoverable_pending(&game);
    game = restore_snapshot(&game, &game.snapshot().unwrap());
    exec(&mut game, "settle");
    check(&game, "hand 0=6; hand 1=0");
}
