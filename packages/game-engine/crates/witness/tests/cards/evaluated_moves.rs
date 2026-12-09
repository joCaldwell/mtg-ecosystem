//! current-cut zone changes performed by the shared evaluator.
//! CR 110.2a, 400.3, 400.7, 401.4, 603.2, 608.2b-c, 608.2h, 701.24a:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const SWORDS: &str = record!("b1544f21-7e98-461b-aed5-e748b0168c52");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");
const EXCLUSION_MAGE: &str = record!("fd28fe55-36cd-4242-8dd4-edb58fbb9895");
const RUN_AGROUND: &str = record!("6ef9bf18-6b09-4398-a502-6867d999ab0c");
const MALANTHROPE: &str = record!("0f99e921-61e7-4fc8-8115-4162712b4737");
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
const FLICKER: &str = record!("19ea326f-45ff-4bc0-a957-7d3f22dd8c6f");
const RESTORATION_ANGEL: &str = record!("dfbd3afc-9905-4cff-a4f4-df08a4d0a7fa");
const HOARD_SMELTER: &str = record!("cf9db2be-3c95-45a2-ab85-694e3bd3bf1d");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const SILHANA_LEDGEWALKER: &str = record!("5b15dcac-38dc-4957-bc01-40153ea07559");

fn library(g: &Game, seat: u8) -> Vec<CardId> {
    g.state.rules.libraries[&PlayerId(seat)].clone()
}

#[test]
fn actual_movement_result_reenters_under_the_printed_controller() {
    for (raw, spell, controller, mana) in [
        (CLOUDSHIFT, "Cloudshift", 0, "2"),
        (FLICKER, "Flicker", 1, "2,3"),
    ] {
        let mut game = setup(
            &[raw],
            &format!(
                "any; profile=r5-evaluated-moves; seed=41; 0H {spell}; 1>0B Grizzly Bears; 0B Plains*2; empty"
            ),
        );
        let prior = game.obj(1);
        exec(&mut game, &format!("play 0 t=1 pay={mana} check"));
        assert_eq!(game.obj(1).incarnation, prior.incarnation + 2);
        check(&game, &format!("zone 1=B; ctrl 1={controller}"));
    }
}

/// CR 303.4f, 400.7, 702.11b: an exiled Aura can choose a legal host
/// with hexproof as it returns.
fn flickered_aura_chooses_a_new_host() {
    let mut game = setup(
        &[FLICKER, PACIFISM, SILHANA_LEDGEWALKER],
        "any; profile=r5-evaluated-moves; seed=41; 0H Flicker; 0H Pacifism; 0B Grizzly Bears; 1B Silhana Ledgewalker; 0B Plains*4; empty",
    );
    let next_host = game.obj(3);
    assert!(!game.targetable_by(next_host, PlayerId(0)));
    exec(&mut game, "play 1 t=2 pay=4,5 check");
    let aura = game.obj(1);
    check(&game, "attach 1=2");

    exec(&mut game, "play 0 t=1 pay=6,7 prio");
    let choice = game.next_choice();
    assert_restorable(&game);
    assert_eq!(
        (choice.player, choice.reason),
        (PlayerId(0), Reason::EntryAttachment)
    );
    check(&game, "zone 1=E");
    assert_recoverable((&game).into());
    exec(&mut game, "pickc 3; settle");
    let returned = game.obj(1);
    assert_eq!(returned.incarnation, aura.incarnation + 2);
    check(&game, "zone 1=B; attach 1=3");
    assert_recoverable((&game).into());
}

fn declining_restoration_angel_does_not_perform_either_move() {
    let mut game = setup(
        &[RESTORATION_ANGEL],
        "any; profile=r5-evaluated-moves; seed=41; 0H Restoration Angel; 0B Grizzly Bears; 0B Plains*4; empty",
    );
    let prior = game.obj(1);
    exec(&mut game, "cast 0; pay 2,3,4,5");
    assert!(matches!(game.next_choice().reason, Reason::Targets { .. }));
    exec(&mut game, "t 1");
    let ask = game.next_choice();
    assert_restorable(&game);
    assert_eq!(ask.reason, Reason::OptionalEffect);
    assert_recoverable((&game).into());
    let mut accepted = restore_snapshot(&game, &game.snapshot().unwrap());
    for (game, flag) in [(&mut game, Flag::Decline), (&mut accepted, Flag::Accept)] {
        game.reply(&ask, ask.pick_one(&Candidate::Flag { flag }).unwrap());
        exec(game, "settle");
    }
    assert_eq!(game.obj(1), prior);
    assert_eq!(accepted.obj(1).incarnation, prior.incarnation + 2);
}

#[test]
fn a_later_pump_measures_the_destroyed_targets_mana_value() {
    let mut game = setup(
        &[HOARD_SMELTER],
        "any; profile=evaluated-moves; unstarted; empty; 0B Hoard-Smelter Dragon; 1B Sol Ring; 0B Mountain; 0B Plains*3",
    );
    let source = game.obj(0);
    let target = game.obj(1);
    let mut expected = game.characteristics(source).unwrap().power.unwrap();
    expected.add(&game.characteristics(target).unwrap().printed_mana_value());
    exec(&mut game, "use 0 t=1 pay=2,3,4,5 check");
    check(&game, "zone 1=G1");
    assert_eq!(game.characteristics(source).unwrap().power, Some(expected));
}

/// CR 400.3, 608.2h: exiling a creature another player owns puts it in
/// exile; its last-known controller gains life equal to its last-known
/// power after it has left the battlefield.
fn swords_reads_the_exiled_creatures_last_known_controller_and_power() {
    let mut g = setup(
        &[SWORDS],
        "any; profile=r5-evaluated-moves; seed=41; 0H Swords to Plowshares; 1>0B Grizzly Bears; 0B Plains; empty",
    );
    let life = |g: &Game, seat: usize| g.state.rules.players[seat].life.clone();
    let before = (life(&g, 0), life(&g, 1));
    exec(&mut g, "play 0 t=1 pay=2 check");
    check(&g, "zone 1=E");
    let mut gained = before.0.clone();
    gained.add(&Quantity::from(2));
    assert_eq!((life(&g, 0), life(&g, 1)), (gained, before.1));
}

/// CR 110.2a, 603.2, 400.3: Reanimate puts an opponent's creature card
/// onto the battlefield under its caster's control, whose entry trigger
/// is that player's. Returning it later sends it to its owner's hand.
fn reanimated_creature_triggers_for_its_controller_and_returns_to_its_owner() {
    let mut g = setup(
        &[REANIMATE, EXCLUSION_MAGE],
        "any; profile=r5-evaluated-moves; seed=41; 0H Reanimate; 1G Exclusion Mage; 1B Grizzly Bears; 0B Swamp; 0H Unsummon; 0B Island; empty",
    );
    let life = g.state.rules.players[0].life.clone();
    exec(&mut g, "play 0 t=1 pay=3 prio");
    let trigger = g.next_choice();
    assert_restorable(&g);
    // The entry trigger's controller chooses its target: the opponent's
    // creature (CR 603.3d).
    assert_eq!(trigger.player, PlayerId(0));
    exec(&mut g, "t 2; settle");
    check(&g, "zone 1=B; ctrl 1=0; zone 2=H1");
    let mut lost = life;
    lost.subtract(&Quantity::from(3));
    assert_eq!(g.state.rules.players[0].life, lost);
    // CR 400.3: the stolen permanent goes to its owner's hand.
    exec(&mut g, "play 4 t=1 pay=5 check");
    check(&g, "zone 1=H1");
}

/// CR 400.2, 401.2, 402.3: in a four-player game a move from the battlefield
/// to a library tells every seat the same thing, and worlds that differ
/// only in another player's hand stay indistinguishable to the others.
#[test]
fn four_seat_moves_reveal_nothing_about_other_hidden_cards() {
    let world = |hidden: &str| {
        let mut g = setup(
            &[RUN_AGROUND],
            &format!(
                "any; profile=r5-evaluated-moves; seed=41; 0H Run Aground; 1B Grizzly Bears; 0B Island*4; libs Forest*2; 2H {hidden}"
            ),
        );
        exec(&mut g, "play 0 t=1 pay=2,3,4,5 check");
        assert_eq!(library(&g, 1).first(), Some(&CardId(1)));
        g
    };
    let (island, swamp) = (world("Island"), world("Swamp"));
    for viewer in [0, 1, 3] {
        assert_eq!(
            island.observe_seat(viewer),
            swamp.observe_seat(viewer),
            "viewer {viewer}"
        );
    }
    assert_ne!(island.observe_seat(2), swamp.observe_seat(2));
}

/// CR 608.2c, 608.2h, 406.2: "for each creature card exiled this way" reads
/// the cards the earlier step actually exiled, by their characteristics in
/// exile, once the whole graveyard has moved. A land card does not count.
fn malanthrope_counts_the_creature_cards_exiled_this_way() {
    let mut g = setup(
        &[MALANTHROPE],
        "any; profile=r5-evaluated-moves; seed=41; 0H Malanthrope; 1G Grizzly Bears*2; 1G Forest; 0B Forest*2; 0B Island; empty",
    );
    exec(&mut g, "cast 0; pay 4,5,6");
    let target = g.next_choice();
    assert_restorable(&g);
    assert_eq!(target.player, PlayerId(0));
    exec(&mut g, "t p1; settle");
    check(&g, "zone 1=E; zone 2=E; zone 3=E; ctr 0:+1=2");
}

#[test]
fn returning_a_card_obeys_its_controller_and_attachment_rules() {
    flickered_aura_chooses_a_new_host();
    declining_restoration_angel_does_not_perform_either_move();
    reanimated_creature_triggers_for_its_controller_and_returns_to_its_owner();
}

#[test]
fn exile_preserves_the_facts_needed_by_later_instructions() {
    swords_reads_the_exiled_creatures_last_known_controller_and_power();
    malanthrope_counts_the_creature_cards_exiled_this_way();
}
