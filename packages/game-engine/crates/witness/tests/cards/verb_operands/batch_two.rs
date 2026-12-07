//! Frozen-source checks for color predicates, player antecedents, and result
//! and counter amounts (CR 105.2, 121.2, 122.1, 400.7, 608.2b,c,h, 701.17c).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

macro_rules! frozen {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

#[track_caller]
fn rejects(raw: &str, path: &str, reason: &str) {
    crate::rejects_at(mtg_witness::CURRENT_MANIFEST, raw, path, reason);
}

fn scenario(cards: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in cards {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("frozen operand witness failed: {result:?}");
        };
        definition_tiers(&definition).unwrap();
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "lane1-operands-b2").step(TurnStep::PrecombatMain)
}

fn pick_player(game: &mut Game, player: PlayerId) {
    let request = Driver::request(game, 1);
    game.respond(
        request.player,
        request.id,
        request.player_targets(vec![player]),
    )
    .unwrap();
}

fn choice(game: &mut Game, wanted: Reason<Rules>) -> Decision<Rules> {
    for _ in 0..24 {
        let request = Driver::request(game, 1);
        if request.reason == wanted {
            assert_recoverable((&*game).into());
            return request;
        }
        assert_eq!(request.reason, Reason::Priority);
        Driver::pass(game);
    }
    panic!("no {wanted:?} decision");
}

#[test]
fn counters_follow_the_target_incarnation_through_destroy_and_exile() {
    let battlegrowth = frozen!("650bf82e-7f83-470c-bf4a-34281bfe9341");
    for (card, name, destination, life) in [
        (
            frozen!("57fd34d3-3e30-4467-bace-3f4dc2a85c80"),
            "Parting Thoughts",
            Zone::Graveyard { owner: PlayerId(0) },
            39,
        ),
        (
            frozen!("b233a9e4-0b4c-41e8-a5b8-77824241966b"),
            "Flay Essence",
            Zone::Exile,
            41,
        ),
    ] {
        let prepared = scenario(&[battlegrowth, card])
            .permanent_or_hand("Battlegrowth", 0, 0, true)
            .permanent_or_hand(name, 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .library_card("Island", 0)
            .empty_libraries()
            .prepare();
        let mut game = Game::new(prepared);
        let bear = Driver::object(&game, 2);
        Driver::cast(&mut game, CardId(0));
        Driver::pick_object(&mut game, bear);
        Driver::pay(&mut game, &[3]);
        resolve(&mut game);
        Driver::cast(&mut game, CardId(1));
        Driver::pick_object(&mut game, bear);
        Driver::pay(&mut game, &[4, 5, 6]);
        resolve(&mut game);
        assert_eq!(game.zone(Driver::object(&game, 2)), Some(destination));
        assert_eq!(game.state.rules.players[0].life, life.into());
        let drawn_card = if life == 39 {
            Zone::Hand { owner: PlayerId(0) }
        } else {
            Zone::Library { owner: PlayerId(0) }
        };
        assert_eq!(game.zone(Driver::object(&game, 7)), Some(drawn_card));
    }
}

#[test]
fn color_cardinality_is_shared_by_move_and_sacrifice() {
    for (card, name, lands, destination) in [
        (
            frozen!("0012bc78-e69d-4a67-a302-e5fe0dfd4407"),
            "Ravnica at War",
            vec![4, 5, 6, 7],
            Zone::Exile,
        ),
        (
            frozen!("c854f9e8-6a1c-4515-9912-3847978bf5d5"),
            "Renounce the Guilds",
            vec![4, 5],
            Zone::Graveyard { owner: PlayerId(0) },
        ),
    ] {
        let mut game = Game::new(
            scenario(&[card])
                .permanent_or_hand(name, 0, 0, true)
                .permanent_or_hand("Yargle and Multani", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Darksteel Myr", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .empty_libraries()
                .prepare(),
        );
        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, &lands);
        if destination != Zone::Exile {
            let request = choice(&mut game, Reason::ForcedSacrifice { previous: vec![] });
            let multicolored = Driver::object(&game, 1);
            assert_eq!(request.objects_offered(), [multicolored]);
            Driver::answer(&mut game, 1, request.pick_objects(vec![multicolored]));
        }
        resolve(&mut game);
        for (id, zone) in [
            (1, destination),
            (2, Zone::Battlefield),
            (3, Zone::Battlefield),
        ] {
            assert_eq!(game.zone(Driver::object(&game, id)), Some(zone));
        }
    }
}

/// Villainous Wrath's subject-relative count feeds its life loss.
#[test]
fn subject_relative_counts_feed_life_loss() {
    let mut game = Game::new(
        scenario(&[frozen!("1c7c1867-20cb-4035-bb2a-42760edf0a55")])
            .permanent_or_hand("Villainous Wrath", 0, 0, true)
            .permanent_or_hand("Soul's Attendant", 1, 1, false)
            .permanent_or_hand("Storm Crow", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Storm Crow", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    pick_player(&mut game, PlayerId(1));
    Driver::pay(&mut game, &[5, 6, 7, 8, 9]);
    resolve(&mut game);
    assert_eq!(game.state.rules.players[0].life, 40.into());
    assert_eq!(game.state.rules.players[1].life, 37.into());
}

/// CR 608.2c: Chaotic Backlash's "permanents they control" names the target
/// player. Its white Soul's Attendant and blue Storm Crow count; its green
/// Grizzly Bears and the caster's own Storm Crow don't: 2 × 2 damage.
#[test]
fn chaotic_backlash_counts_the_target_players_permanents() {
    for quantum in [1, u64::MAX] {
        let mut game = Game::new(
            scenario(&[frozen!("be6cb3e6-7492-4e30-83a9-9bc413e50cdc")])
                .permanent_or_hand("Chaotic Backlash", 0, 0, true)
                .permanent_or_hand("Soul's Attendant", 1, 1, false)
                .permanent_or_hand("Storm Crow", 1, 1, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Storm Crow", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .empty_libraries()
                .prepare(),
        );
        Driver::cast(&mut game, CardId(0));
        pick_player(&mut game, PlayerId(1));
        Driver::pay(&mut game, &[5, 6, 7, 8, 9]);
        resolve_at(&mut game, quantum);
        assert_eq!(game.state.rules.players[0].life, 40.into());
        assert_eq!(game.state.rules.players[1].life, 36.into());
    }
}

/// CR 608.2c: Coerced Confession's "put into their graveyard this way" is
/// the target player's graveyard. Two of the four milled cards are
/// creature cards, so the caster draws two.
#[test]
fn coerced_confession_counts_creatures_milled_into_the_targets_graveyard() {
    for quantum in [1, u64::MAX] {
        let mut game = Game::new(
            scenario(&[frozen!("49b84c50-ca0a-4947-8225-ae41aa08e1f1")])
                .permanent_or_hand("Coerced Confession", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                // Cards 6-9 are the top four of P1's library, 10 below them.
                .library_card("Grizzly Bears", 1)
                .library_card("Island", 1)
                .library_card("Grizzly Bears", 1)
                .library_card("Island", 1)
                .library_card("Island", 1)
                // Cards 11-13 are P0's library, top first.
                .library_card("Island", 0)
                .library_card("Island", 0)
                .library_card("Island", 0)
                .empty_libraries()
                .prepare(),
        );
        Driver::cast(&mut game, CardId(0));
        // CR 601.2b: the hybrid {U/B} is announced before the target.
        let hybrid = Driver::request(&mut game, 1);
        assert_eq!(hybrid.reason, Reason::ManaCostChoices);
        let blue = hybrid.pick_one(&hybrid.candidates[0]).unwrap();
        game.respond(hybrid.player, hybrid.id, blue).unwrap();
        pick_player(&mut game, PlayerId(1));
        Driver::pay(&mut game, &[1, 2, 3, 4, 5]);
        resolve_at(&mut game, quantum);
        let zone = |card| game.zone(Driver::object(&game, card));
        for card in 6..10 {
            assert_eq!(zone(card), Some(Zone::Graveyard { owner: PlayerId(1) }));
        }
        assert_eq!(zone(10), Some(Zone::Library { owner: PlayerId(1) }));
        for card in [11, 12] {
            assert_eq!(zone(card), Some(Zone::Hand { owner: PlayerId(0) }));
        }
        assert_eq!(zone(13), Some(Zone::Library { owner: PlayerId(0) }));
    }
}

#[test]
fn a_mill_destination_read_also_feeds_life_loss() {
    let mut game = Game::new(
        scenario(&[frozen!("c724dd2e-c62d-4a20-a1b9-54264d0b811a")])
            .permanent_or_hand("Liliana's Indignation", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .library_card("Grizzly Bears", 0)
            .library_card("Island", 0)
            .empty_libraries()
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    let request = Driver::request(&mut game, 1);
    assert_eq!(request.reason, Reason::AnnounceX);
    Driver::answer(&mut game, 1, Answer::Number { value: 2.into() });
    pick_player(&mut game, PlayerId(1));
    Driver::pay(&mut game, &[1, 2, 3]);
    resolve(&mut game);
    assert_eq!(game.state.rules.players[1].life, 38.into());
}

#[test]
fn draw_quantity_uses_completed_draws_and_keeps_choices_private() {
    let mut game = Game::new(
        scenario(&[frozen!("46db3dc2-9eb1-4be3-96f9-0013119fcd97")])
            .permanent_or_hand("Ancient Excavation", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .permanent_or_hand("Darksteel Myr", 0, 0, true)
            .library_card("Island", 0)
            .empty_libraries()
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1, 2, 3, 4]);
    let request = choice(&mut game, Reason::ResolveDiscard);
    assert_eq!(request.player, PlayerId(0));
    assert_eq!(request.required_count(), 1);
    let drawn = Driver::object(&game, 7);
    assert!(request.objects_offered().contains(&drawn));
    let QueryResult::Complete(QueryValue::Observation(other_seat)) =
        game.observe(PlayerId(1), Budget::unlimited())
    else {
        panic!("expected permitted observation");
    };
    assert!(other_seat.decision.is_none());
    assert!(
        !other_seat
            .view
            .objects
            .iter()
            .any(|object| object.zone == (Zone::Hand { owner: PlayerId(0) }))
    );
    Driver::answer(&mut game, 1, request.pick_objects(vec![drawn]));
    resolve(&mut game);
}

#[test]
fn draw_quantity_also_feeds_life_loss_in_the_selected_mode() {
    let mut game = Game::new(
        scenario(&[frozen!("57ea9f63-8267-4303-a3dd-9ded220294dc")])
            .permanent_or_hand("Rise of the Deathbringer", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .libraries("Forest", 4)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    let request = Driver::request(&mut game, 1);
    assert_eq!(request.reason, Reason::ChooseModes);
    let mode = request
        .candidates
        .iter()
        .find(|candidate| matches!(candidate, Candidate::Modes { mask: 1, .. }))
        .unwrap();
    Driver::answer(&mut game, 1, request.pick_one(mode).unwrap());
    Driver::pay(&mut game, &[2, 3, 4, 5, 6]);
    resolve(&mut game);
    assert_eq!(game.state.rules.players[0].life, 38.into());
    assert_eq!(game.zone(Driver::object(&game, 1)), Some(Zone::Battlefield));
}

#[test]
fn filtered_public_graveyard_sets_can_move_or_supply_an_actual_count() {
    let own = Zone::Graveyard { owner: PlayerId(0) };
    let opponent = Zone::Graveyard { owner: PlayerId(1) };
    for (card, name, exile) in [
        (
            frozen!("a69a24d0-ca58-4a44-8af1-a3bd1608d2f9"),
            "Raise the Past",
            false,
        ),
        (
            frozen!("ce00e0d0-c6f4-4fe8-97c3-7279b06d8fdb"),
            "Crypt Incursion",
            true,
        ),
    ] {
        let mut game = Game::new(
            scenario(&[card])
                .permanent_or_hand(name, 0, 0, true)
                .card("Grizzly Bears", 0, 0, own)
                .card("Storm Crow", 0, 0, own)
                .card("Darksteel Myr", 0, 0, own)
                .card("Llanowar Elves", 1, 1, opponent)
                .card("Forest", 0, 0, own)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .empty_libraries()
                .prepare(),
        );
        Driver::cast(&mut game, CardId(0));
        if exile {
            pick_player(&mut game, PlayerId(0));
            Driver::pay(&mut game, &[6, 7, 8]);
        } else {
            Driver::pay(&mut game, &[6, 7, 8, 9]);
        }
        resolve(&mut game);
        let destination = if exile {
            Zone::Exile
        } else {
            Zone::Battlefield
        };
        for id in 1..=2 {
            assert_eq!(game.zone(Driver::object(&game, id)), Some(destination));
        }
        assert_eq!(
            game.zone(Driver::object(&game, 3)),
            Some(if exile { Zone::Exile } else { own })
        );
        assert_eq!(game.zone(Driver::object(&game, 4)), Some(opponent));
        assert_eq!(game.zone(Driver::object(&game, 5)), Some(own));
        assert_eq!(
            game.state.rules.players[0].life,
            (if exile { 49 } else { 40 }).into()
        );
    }
}

#[test]
fn that_player_discards_after_their_damage() {
    let mut game = Game::new(
        scenario(&[frozen!("aba5c046-2f8c-4749-b347-9a7d8cb1c865")])
            .permanent_or_hand("Ozai's Cruelty", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, true)
            .permanent_or_hand("Forest", 1, 1, true)
            .permanent_or_hand("Forest", 0, 0, true)
            .empty_libraries()
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    pick_player(&mut game, PlayerId(1));
    Driver::pay(&mut game, &[1, 2, 3]);
    let request = choice(&mut game, Reason::ResolveDiscard);
    assert_eq!(request.player, PlayerId(1));
    assert_eq!(game.state.rules.players[1].life, 38.into());
    let selected = [4, 5].map(|id| Driver::object(&game, id));
    assert_eq!(request.objects_offered(), selected);
    Driver::answer(&mut game, 1, request.pick_objects(selected.into()));
    resolve(&mut game);
    assert_eq!(
        game.zone(Driver::object(&game, 6)),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
}

#[test]
fn unproved_result_and_player_shapes_are_located() {
    for (card, path, reason) in [
        (
            frozen!("90e46d04-9d53-4a24-aff0-f8c61e1db97d"),
            "operand",
            "operand:filter:per_player_controller",
        ),
        (
            frozen!("b17ea905-0696-4e58-b564-557e87236e27"),
            "operand",
            "operand:filter:relation",
        ),
        (
            frozen!("e5223a09-f732-4747-8914-e6546ab0ef4c"),
            "operand",
            "operand:set:graveyard_entry_owner",
        ),
        (
            frozen!("a46f9136-b904-403e-b263-e99c9a2fe2ec"),
            "account",
            "account:vocabulary:effect=double-counters",
        ),
    ] {
        rejects(card, path, reason);
    }
}
