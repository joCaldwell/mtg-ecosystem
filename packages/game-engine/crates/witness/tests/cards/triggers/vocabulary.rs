//! CR 400.7j, 508.1m, 601.2i, 603.12, 608.2h and 903.8.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/phase1-r7/",
            "27397f31e793801f18cf4354e1a0aca53d75aaa8ffaa7bd9c635b104cb9ab3f8/",
            $id,
            ".json"
        ))
    };
}

const INSIGNIA: &str = r7!("979a5d92-1c67-4fa4-b932-638b0cc1adcd");
const FONT: &str = r7!("755230c3-0b89-4123-bed4-2f7729daa859");
const RESERVOIR: &str = r7!("5f15125e-ae89-471e-b055-226a783bc7c1");
const INSTINCT: &str = r7!("9ba89c25-5302-414f-a2ec-436b8981999d");
const INTELLIGENCE: &str = r7!("464bfcdb-a82b-4573-92a4-c5e463724fbe");
const BUTLER: &str = r7!("426fa8e8-b0f9-4b6c-b22b-04ec2073187a");
const CLAW: &str = r7!("031cfc7d-8bda-454b-b88a-15d3f5fe47e2");
const REAVER: &str = r7!("85643f9b-49ea-434b-9f27-c1431064345e");
const CREBAIN: &str = r7!("9dd755a5-0bef-4bde-92fa-14ef2a1a1410");
const LIVES: &str = record!("84dc94b2-95fb-4d53-aaa2-191cb645639f");
const DECREE: &str = r7!("e4ab5ee4-4683-4219-9e15-31975e69efbb");
const TRIBUNAL: &str = r7!("e938ee4c-d5df-4d93-bd61-9e518fb1dc30");

pub(super) fn until_reason(game: &mut Game, reason: Reason<Rules>) -> Decision<Rules> {
    for _ in 0..24 {
        let decision = Driver::request(game, 1);
        if decision.reason == reason {
            return decision;
        }
        assert_eq!(decision.reason, Reason::Priority);
        Driver::pass(game);
    }
    panic!("missing {reason:?}");
}

#[test]
fn counted_attacks_trigger_once_for_a_declaration_across_defenders() {
    for (raw, name, threshold) in [
        (INTELLIGENCE, "Military Intelligence", 2),
        (INSTINCT, "Overwhelming Instinct", 3),
    ] {
        for count in [threshold - 1, threshold] {
            let mut setup = board(&[raw], TurnStep::BeginningCombat)
                .seats(4)
                .permanent_or_hand(name, 0, 0, false);
            for _ in 0..3 {
                setup = setup.permanent_or_hand("Grizzly Bears", 0, 0, false);
            }
            let mut game = Game::new(prepare(setup));
            let attack = until_reason(&mut game, Reason::Attackers);
            let attackers = (1..=count)
                .map(|card| (Driver::object(&game, card), PlayerId(card as u8)))
                .collect();
            game.respond(attack.player, attack.id, attack.attack(attackers))
                .unwrap();
            let _ = Driver::request(&mut game, 1);
            if count == threshold {
                assert_eq!(game.state.rules.stack.len(), 1);
                assert!(matches!(&game.top().unwrap().kind,
                    StackKind::Triggered { witness: TriggerEventWitness::AttackDeclared { player, attackers }, .. }
                        if *player == PlayerId(0) && attackers.len() == count as usize));
                checked(&game);
                assert_recoverable((&game).into());
                settle(&mut game);
                assert_eq!(hand(&game, 0), 1);
            } else {
                assert!(!triggered(&game));
                assert_eq!(hand(&game, 0), 0);
            }
        }
    }
}

#[test]
fn command_zone_casts_change_both_power_and_spell_cost() {
    let mut game = Game::new(prepare(
        board(&[INSIGNIA, FONT], TurnStep::PrecombatMain)
            .card(
                "Isamaru, Hound of Konda",
                0,
                0,
                Zone::Command { owner: PlayerId(0) },
            )
            .commander(CardId(0))
            .permanent_or_hand("Commander's Insignia", 0, 0, false)
            .permanent_or_hand("Font of Magic", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Murder", 0, 0, true)
            .permanent_or_hand("Plains", 0, 0, false),
    ));
    let power = |game: &Game| {
        game.characteristics(Driver::object(game, 3))
            .unwrap()
            .power
            .unwrap()
    };
    let cost = |game: &Game| {
        let QueryResult::Complete(QueryValue::Observation(view)) =
            game.observe(PlayerId(0), Budget::unlimited())
        else {
            panic!("no observation");
        };
        let card = view
            .view
            .objects
            .iter()
            .find(|card| card.oracle_id == "938b4e2c-88d9-4637-bc00-e228920c9a78")
            .unwrap();
        game.quote_cast_cost(PlayerId(0), &card.handle, None)
            .unwrap()
            .generic
    };
    assert_eq!((power(&game), cost(&game)), (2.into(), 1.into()));
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[5]);
    settle(&mut game);
    assert_eq!((power(&game), cost(&game)), (3.into(), 0.into()));
    assert_recoverable((&game).into());
}

#[test]
fn cast_amount_reads_turn_history_when_each_trigger_resolves() {
    let mut game = Game::new(prepare(
        board(&[RESERVOIR], TurnStep::PrecombatMain)
            .life(PlayerId(0), 60.into())
            .permanent_or_hand("Aetherflux Reservoir", 0, 0, false)
            .permanent_or_hand("Giant Growth", 0, 0, true)
            .permanent_or_hand("Giant Growth", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false),
    ));
    let creature = Driver::object(&game, 3);
    for (spell, land) in [(1, 4), (2, 5)] {
        Driver::cast(&mut game, CardId(spell));
        let d = Driver::request(&mut game, 1);
        Driver::answer(&mut game, 1, d.pick_object(creature));
        Driver::pay(&mut game, &[land]);
    }
    settle(&mut game);
    assert_eq!(game.state.rules.players[0].life, 64.into());
    let reservoir = Driver::object(&game, 0);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: reservoir,
            ability: 0,
        },
    );
    let target = Driver::request(&mut game, 1);
    assert_eq!(game.state.rules.players[0].life, 64.into());
    let answer = target.entity_targets(vec![TargetEntity::Player {
        player: PlayerId(1),
    }]);
    game.respond(target.player, target.id, answer).unwrap();
    let _ = Driver::request(&mut game, 1);
    assert_eq!(game.state.rules.players[0].life, 14.into());
    assert_recoverable((&game).into());
}

#[test]
fn reflexive_exile_only_creates_the_child_on_acceptance() {
    for accept in [true, false] {
        let mut game = Game::new(prepare(
            board_with(compiled(&[BUTLER], false), TurnStep::PrecombatMain)
                .permanent_or_hand("Undead Butler", 0, 0, false)
                .permanent_or_hand("Murder", 0, 0, true)
                .card(
                    "Grizzly Bears",
                    0,
                    0,
                    Zone::Graveyard { owner: PlayerId(0) },
                )
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false),
        ));
        let butler = Driver::object(&game, 0);
        let bears = Driver::object(&game, 2);
        Driver::cast(&mut game, CardId(1));
        let d = Driver::request(&mut game, 1);
        Driver::answer(&mut game, 1, d.pick_object(butler));
        Driver::pay(&mut game, &[3, 4, 5]);
        let choice = until_reason(&mut game, Reason::OptionalEffect);
        assert!(game.top().unwrap().targets.is_empty());
        assert_recoverable((&game).into());
        let flag = if accept { Flag::Accept } else { Flag::Decline };
        let answer = choice.pick_one(&Candidate::Flag { flag }).unwrap();
        game.respond(choice.player, choice.id, answer).unwrap();
        if accept {
            let target = Driver::request(&mut game, 1);
            assert_eq!(target.objects_offered(), [bears]);
            assert_recoverable((&game).into());
            Driver::answer(&mut game, 1, target.pick_object(bears));
        }
        settle(&mut game);
        let current = Driver::object(&game, 0);
        assert_eq!(
            game.current(current).unwrap().zone,
            if accept {
                Zone::Exile
            } else {
                Zone::Graveyard { owner: PlayerId(0) }
            }
        );
        assert_eq!(hand(&game, 0), usize::from(accept));
        assert_recoverable((&game).into());
    }
}

#[test]
fn qualified_attack_card_retains_its_unread_activation_boundary() {
    assert!(matches!(mtg_witness::compile_pinned(CLAW),
        mtg_compiler::CompileResult::Unsupported { path, reason }
            if path == "restriction" && reason == "unsupported activation restriction"));
}

#[test]
fn monarch_and_linked_exile_stop_at_their_missing_rules() {
    for (raw, expected) in [
        (
            DECREE,
            "vocabulary:effect=become-monarch:designation-and-source-independent-triggers",
        ),
        (
            TRIBUNAL,
            "vocabulary:effect=exile-until:immediate-linked-return-on-departure",
        ),
    ] {
        assert!(matches!(mtg_witness::compile_pinned(raw),
            mtg_compiler::CompileResult::Unsupported { path, reason }
                if !path.is_empty() && reason.contains(expected)));
    }
}

#[test]
fn amass_chooses_an_army_in_resolution_and_adds_a_second_subtype() {
    let mut game = Game::new(prepare(
        board(&[REAVER, CREBAIN, LIVES], TurnStep::PrecombatMain)
            .permanent_or_hand("Dunland Crebain", 0, 0, true)
            .permanent_or_hand("Lazotep Reaver", 0, 0, true)
            .permanent_or_hand("Parallel Lives", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false),
    ));
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[3, 4, 5]);
    let choice = until_reason(&mut game, Reason::ResolveObjectChoice);
    let armies = choice.objects_offered();
    assert_eq!(armies.len(), 2);
    assert!(game.top().unwrap().targets.is_empty());
    assert_recoverable((&game).into());
    let (army, unchosen) = (armies[0], armies[1]);
    Driver::answer(&mut game, 1, choice.pick_object(army));
    settle(&mut game);
    let orc = game.characteristics(army).unwrap();
    assert!(orc.has_subtype("Army") && orc.has_subtype("Orc"));
    assert_eq!(orc.power, Some(2.into()));
    assert!(game.current(unchosen).is_err());

    Driver::cast(&mut game, CardId(1));
    Driver::pay(&mut game, &[6, 7]);
    let choice = until_reason(&mut game, Reason::ResolveObjectChoice);
    assert_eq!(choice.objects_offered(), [army]);
    Driver::answer(&mut game, 1, choice.pick_object(army));
    settle(&mut game);
    let zombie_orc = game.characteristics(army).unwrap();
    assert!(
        zombie_orc.has_subtype("Army")
            && zombie_orc.has_subtype("Orc")
            && zombie_orc.has_subtype("Zombie")
    );
    assert_eq!(zombie_orc.power, Some(3.into()));
    assert_eq!(game.state.rules.tokens.len(), 2);
    assert_recoverable((&game).into());
}
