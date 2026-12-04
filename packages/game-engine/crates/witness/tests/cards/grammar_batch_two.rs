//! Whole-card witnesses for the additive grammar cut (CR 107.3m, 120.2a,
//! 202.3, 400.7, 601.2i, 602.2b, 603.4, 608.2c, 608.2h, 614.12).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use history_query::HistoryFact;
use mtg_compiler::CompileResult;
use mtg_contracts::kir::definition_tiers;
use mtg_core::testkit::*;
use mtg_witness::compile_pinned as compile_fixture;

macro_rules! frozen {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}
const HYDRA: &str = frozen!("b14d05c0-fe10-4079-a90e-0aea1a8fd375");
const DRUDGE: &str = frozen!("1c6a0d19-c7dd-4353-95ad-dfdef2d5d2d9");
const HELLKITE: &str = frozen!("6e64f1e0-ddd6-4ee7-8797-086e234b02e8");
const PADEEM: &str = frozen!("0c7ba712-6a99-4d2f-9242-a2163a11f69c");
const UNEARTH: &str = frozen!("4e0b647a-6e1a-421b-bca9-8d5e346bda80");
const THINK_TWICE: &str = frozen!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
const HELLSPARK: &str = frozen!("a7ba88c6-81e7-4ab7-9c9b-308831e56833");
const PYROMANCER: &str = frozen!("29b3cb3e-aeb1-43eb-8095-9f7881aa34bd");

fn lowered(raw: &str) -> mtg_contracts::Definition {
    let result = compile_fixture(raw);
    let CompileResult::Lowered { definition } = result else {
        panic!("whole-card witness did not lower: {result:?}");
    };
    definition_tiers(&definition).unwrap();
    *definition
}

fn board(card: &str, extra: Option<&str>, step: TurnStep) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in std::iter::once(card).chain(extra) {
        catalog.definitions.push(lowered(raw));
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "grammar-batch-two").step(step)
}

fn priority(game: &mut Game) -> Decision<Rules> {
    let request = Driver::request(game, 1);
    assert_eq!(request.reason, Reason::Priority);
    request
}

fn resolve(game: &mut Game) {
    for _ in 0..32 {
        priority(game);
        if game.state.rules.stack.is_empty() {
            return;
        }
        Driver::pass(game);
    }
    panic!("stack did not resolve");
}

fn choose_x(game: &mut Game, x: i64) {
    assert_eq!(Driver::request(game, 1).reason, Reason::AnnounceX);
    Driver::answer(game, 1, Answer::Number { value: x.into() });
}

#[test]
fn grammar_batch_two_hydra_enters_with_announced_x_and_uses_last_known_power() {
    let mut fixture = board(HYDRA, None, TurnStep::PrecombatMain)
        .permanent_or_hand("Lifeblood Hydra", 0, 0, true)
        .permanent_or_hand("Murder", 0, 0, true);
    for _ in 0..6 {
        fixture = fixture.permanent_or_hand("Forest", 0, 0, false);
    }
    for _ in 0..3 {
        fixture = fixture.permanent_or_hand("Swamp", 0, 0, false);
    }
    let mut game = Game::new(fixture.libraries("Island", 5).prepare());
    Driver::cast(&mut game, CardId(0));
    choose_x(&mut game, 3);
    Driver::pay(&mut game, &[2, 3, 4, 5, 6, 7]);
    resolve(&mut game);
    let hydra = Driver::object(&game, 0);
    assert_eq!(game.current(hydra).unwrap().plus_one_counters, 3.into());
    assert_eq!(game.characteristics(hydra).unwrap().power, Some(3.into()));
    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, hydra);
    Driver::pay(&mut game, &[8, 9, 10]);
    resolve(&mut game);
    assert_eq!(
        game.zone(Driver::object(&game, 0)),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    assert_eq!(game.state.rules.players[0].life, 43.into());
    assert_eq!(
        u32::try_from(
            turn_history(&game, 0)
                .filter(|fact| matches!(fact, HistoryFact::Drew {}))
                .count()
        )
        .unwrap(),
        3
    );
    assert_recoverable((&game).into());
}

#[test]
fn grammar_batch_two_hydra_that_was_not_a_resolving_spell_uses_zero() {
    let mut game = Game::new(
        board(HYDRA, Some(UNEARTH), TurnStep::PrecombatMain)
            .card(
                "Lifeblood Hydra",
                0,
                0,
                Zone::Graveyard { owner: PlayerId(0) },
            )
            .permanent_or_hand("Unearth", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .libraries("Island", 3)
            .prepare(),
    );
    let old = Driver::object(&game, 0);
    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, old);
    Driver::pay(&mut game, &[2]);
    resolve(&mut game);
    let new = Driver::object(&game, 0);
    assert_eq!(new.incarnation, old.incarnation + 2);
    assert_eq!(game.zone(new), Some(Zone::Graveyard { owner: PlayerId(0) }));
    assert_eq!(game.state.rules.players[0].life, 40.into());
    assert_eq!(
        u32::try_from(
            turn_history(&game, 0)
                .filter(|fact| matches!(fact, HistoryFact::Drew {}))
                .count()
        )
        .unwrap(),
        0
    );
    assert_recoverable((&game).into());
}

/// Passes every priority and declares `attackers` until `done` holds at a
/// priority decision.
fn pass_until(game: &mut Game, attackers: &[ObjectId], done: impl Fn(&Game) -> bool) {
    for _ in 0..160 {
        let d = Driver::request(game, 1);
        let answer = match d.reason {
            Reason::Priority if done(game) => return,
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(
                attackers
                    .iter()
                    .map(|attacker| (*attacker, PlayerId(1)))
                    .collect(),
            ),
            Reason::Blockers => d.block(vec![]),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            _ => panic!("unexpected decision while passing: {d:?}"),
        };
        game.respond(d.player, d.id, answer).unwrap();
    }
    panic!("did not reach the expected priority at {:?}", game.turn());
}

fn hand(game: &Game, owner: PlayerId) -> usize {
    game.state
        .rules
        .objects
        .values()
        .filter(|object| object.zone == Zone::Hand { owner })
        .count()
}

/// Laboratory Drudge: "At the beginning of each end step, draw a card if
/// you've cast a spell from a graveyard or activated an ability of a card in
/// a graveyard this turn." The "if" follows the effect, so it is not an
/// intervening "if" (CR 603.4): the trigger always resolves and both turn
/// histories are read as it does (CR 608.2c). A flashback cast (CR 702.34a)
/// draws the card; an end step without one draws nothing.
#[test]
fn grammar_batch_two_drudge_draws_after_a_graveyard_cast() {
    let definition = lowered(DRUDGE);
    let triggered = format!("{:?}", definition.triggered);
    for fact in [
        "Cast { filter: HistoryCast { from: Some(Graveyard)",
        "Activate { from: Graveyard }",
    ] {
        assert!(triggered.contains(fact), "{fact}: {triggered}");
    }
    for flashback in [false, true] {
        let mut fixture = board(DRUDGE, Some(THINK_TWICE), TurnStep::PrecombatMain)
            .permanent_or_hand("Laboratory Drudge", 0, 0, false)
            .card("Think Twice", 0, 0, Zone::Graveyard { owner: PlayerId(0) });
        for _ in 0..3 {
            fixture = fixture.permanent_or_hand("Island", 0, 0, false);
        }
        let mut game = Game::new(fixture.libraries("Island", 5).prepare());
        let mut expected = hand(&game, PlayerId(0));
        if flashback {
            Driver::cast(&mut game, CardId(1));
            Driver::pay(&mut game, &[2, 3, 4]);
            resolve(&mut game);
            expected += 1;
            assert_eq!(game.zone(Driver::object(&game, 1)), Some(Zone::Exile));
        }
        assert_eq!(hand(&game, PlayerId(0)), expected);
        pass_until(&mut game, &[], |g| g.turn().step == TurnStep::End);
        assert_eq!(game.state.rules.stack.len(), 1);
        resolve(&mut game);
        assert_eq!(hand(&game, PlayerId(0)), expected + usize::from(flashback));
        assert_recoverable((&game).into());
    }
}

/// CR 602.2b, 702.84a: unearth records the activation's graveyard origin
/// even after the source returns. Drudge reads its controller's actions
/// in the current turn (CR 109.5, 500.1, 608.2c).
#[test]
fn grammar_batch_two_drudge_reads_its_own_graveyard_activations_this_turn() {
    let active = PlayerId(0);
    for (unearth, controller) in [(true, active), (false, active), (true, PlayerId(1))] {
        let (fixture, name, from) = if unearth {
            (
                HELLSPARK,
                "Hellspark Elemental",
                Zone::Graveyard { owner: active },
            )
        } else {
            (PYROMANCER, "Prodigal Pyromancer", Zone::Battlefield)
        };
        let mut game = Game::new(
            board(DRUDGE, Some(fixture), TurnStep::PrecombatMain)
                .permanent_or_hand("Laboratory Drudge", controller.0, controller.0, false)
                .card(name, active.0, active.0, from)
                .permanent_or_hand("Mountain", active.0, active.0, false)
                .permanent_or_hand("Mountain", active.0, active.0, false)
                .libraries("Island", 5)
                .prepare(),
        );
        let starting_hand = hand(&game, controller);
        let source = Driver::object(&game, 1);
        Driver::action(
            &mut game,
            Action::ActivateAbility {
                object: source,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        if unearth {
            Driver::pay(&mut game, &[2, 3]);
        } else {
            let pick = Driver::request(&mut game, 1);
            game.respond(pick.player, pick.id, pick.player_targets(vec![PlayerId(1)]))
                .unwrap();
        }
        resolve(&mut game);
        assert_eq!(game.zone(Driver::object(&game, 1)), Some(Zone::Battlefield));
        assert!(
            turn_history(&game, usize::from(active.0))
                .any(|fact| matches!(fact, HistoryFact::Activated { from: zone } if *zone == from))
        );
        assert!(
            turn_history(&game, usize::from(active.0))
                .all(|fact| !matches!(fact, HistoryFact::Cast { .. }))
        );

        pass_until(&mut game, &[], |g| g.turn().step == TurnStep::End);
        resolve(&mut game);
        let expected = starting_hand + usize::from(unearth && controller == active);
        assert_eq!(hand(&game, controller), expected);
        assert_recoverable((&game).into());

        if unearth && controller == active {
            let turn = game.turn().number;
            pass_until(&mut game, &[], |g| {
                g.turn().number > turn && g.turn().step == TurnStep::End
            });
            resolve(&mut game);
            assert_eq!(hand(&game, controller), expected);
            assert_recoverable((&game).into());
        }
    }
}

/// Steel Hellkite's "{X}: Destroy each nonland permanent with mana value X
/// whose controller was dealt combat damage by this creature this turn"
/// lowers the controller history into the destroyed set (CR 120.2a, 510.2).
/// Only the damaged player's permanent with mana value X is destroyed; the
/// same activation without combat damage destroys nothing.
#[test]
fn grammar_batch_two_hellkite_destroys_only_the_damaged_controllers_permanents() {
    let definition = lowered(HELLKITE);
    assert!(crate::has_verb(&definition, |verb| matches!(
        verb,
        mtg_contracts::kir::Verb::Destroy { .. }
    )));
    let activated = format!("{:?}", definition.activated);
    assert!(
        activated.contains("Damage { source: Pred([Is { object: Source }]), combat: true }")
            && activated.contains("player: CandidateController")
            && activated.contains("NotType")
            && activated.contains("AnnouncedX"),
        "{activated}"
    );
    for attack in [false, true] {
        let mut game = Game::new(
            board(HELLKITE, None, TurnStep::PrecombatMain)
                .permanent_or_hand("Steel Hellkite", 0, 0, false)
                .permanent_or_hand("Sol Ring", 0, 0, false)
                .permanent_or_hand("Sol Ring", 1, 1, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .libraries("Island", 5)
                .prepare(),
        );
        let hellkite = Driver::object(&game, 0);
        let attackers = if attack { vec![hellkite] } else { vec![] };
        pass_until(&mut game, &attackers, |g| {
            g.turn().step == TurnStep::PostcombatMain
        });
        assert_eq!(
            game.state.rules.players[1].life,
            if attack { 35 } else { 40 }.into()
        );
        Driver::action(
            &mut game,
            Action::ActivateAbility {
                object: hellkite,
                ability: ActivatedAbilityIdentity::Printed { index: 1 },
            },
        );
        choose_x(&mut game, 1);
        Driver::pay(&mut game, &[4]);
        resolve(&mut game);
        let battlefield = |game: &Game, id| {
            matches!(game.zone(Driver::object(game, id)), Some(Zone::Battlefield))
        };
        assert!(battlefield(&game, 1), "the undamaged controller's Sol Ring");
        assert_eq!(battlefield(&game, 2), !attack, "the damaged Sol Ring");
        assert!(battlefield(&game, 3), "mana value 2 is not X");
        assert_recoverable((&game).into());
    }
}

#[test]
fn grammar_batch_two_padeem_checks_tied_mana_value_twice() {
    for remove_in_response in [false, true] {
        let mut game = Game::new(
            board(PADEEM, None, TurnStep::Untap)
                .permanent_or_hand("Padeem, Consul of Innovation", 0, 0, false)
                .permanent_or_hand("Sol Ring", 0, 0, false)
                .permanent_or_hand("Sol Ring", 1, 1, false)
                .permanent_or_hand("Shatter", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false)
                .libraries("Island", 4)
                .prepare(),
        );
        for _ in 0..=game.live_players().len() {
            priority(&mut game);
            if game.turn().step == TurnStep::Upkeep {
                break;
            }
            assert_eq!(game.turn().step, TurnStep::Untap);
            Driver::pass(&mut game);
        }
        assert_eq!(game.turn().step, TurnStep::Upkeep);
        assert_eq!(game.state.rules.stack.len(), 1, "a tied artifact qualifies");
        for (id, grants_hexproof) in [(1, true), (2, false)] {
            let ring = Driver::object(&game, id);
            assert_eq!(
                game.object_before(ring)
                    .unwrap()
                    .keywords
                    .contains(&KeywordAbility::Hexproof),
                grants_hexproof
            );
        }
        if remove_in_response {
            let ring = Driver::object(&game, 1);
            Driver::cast(&mut game, CardId(3));
            Driver::pick_object(&mut game, ring);
            Driver::pay(&mut game, &[1, 4]);
        }
        resolve(&mut game);
        assert_eq!(
            u32::try_from(
                turn_history(&game, 0)
                    .filter(|fact| matches!(fact, HistoryFact::Drew {}))
                    .count()
            )
            .unwrap(),
            u32::from(!remove_in_response)
        );
        assert_recoverable((&game).into());
    }
}

#[test]
fn grammar_batch_two_announced_x_neighbours_lower_as_whole_cards() {
    use mtg_contracts::kir::StaticEffect;
    for raw in [
        frozen!("30b5b764-478a-46fa-8f95-a1f515925a2d"),
        frozen!("32654ffa-b869-4f8b-a153-4242e8f9d92e"),
        frozen!("38517711-e570-4337-b269-addcf8bfdd74"),
        frozen!("3eb49097-42f8-4388-907d-32a738749d8a"),
        frozen!("6970f285-dc2b-437b-b099-ca1d3ef106ab"),
        frozen!("7a51780a-fa28-4ee0-94c7-4330800ca9cb"),
        frozen!("7c852dfe-8238-461e-814e-9667807f2cf5"),
        frozen!("82f3faa8-39fa-450b-843f-d60a4c36d8f7"),
        frozen!("b7daa74c-6142-4107-9355-be98af6ccf13"),
        frozen!("bb2cc0f4-6abd-48d6-b442-76eafbfd2309"),
        frozen!("cca03b76-dd3c-4228-b97a-f7fa20819b2e"),
        frozen!("ce02ef24-d53e-4025-bc45-ca27aba89fe9"),
        frozen!("d1dde190-8124-4590-9507-801ea4c8cde3"),
        frozen!("e38e3723-05f5-4a51-8364-1cda19f9cc49"),
        frozen!("fa8e5291-1a50-4c05-820c-8ae756364d33"),
    ] {
        let result = compile_fixture(raw);
        let CompileResult::Lowered { definition } = result else {
            panic!("frozen announced-X witness did not lower: {result:?}");
        };
        definition_tiers(&definition).unwrap();
        assert!(definition.static_abilities.iter().any(|ability| {
            matches!(
                ability.effect,
                StaticEffect::EntersWithAnnouncedXCounters { .. }
            )
        }));
    }
}
