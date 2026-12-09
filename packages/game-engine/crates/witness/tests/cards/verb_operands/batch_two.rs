//! Frozen-source checks for color predicates, player antecedents, and result
//! and counter amounts (CR 105.2, 121.2, 122.1, 400.7, 608.2b,c,h, 701.17c).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

use mtg_witness::record as frozen;

fn scenario(cards: &[&str]) -> Board {
    let catalog = mtg_witness::catalog_defs(cards.iter().copied().map(|raw| {
        let definition = mtg_witness::lower(raw);
        definition_tiers(&definition).unwrap();
        definition
    }));
    Board::from_catalog(catalog, "lane1-operands-b2")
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
                .hand(0, name)
                .battlefield(0, "Yargle and Multani")
                .battlefield(0, "Grizzly Bears")
                .battlefield(0, "Darksteel Myr")
                .battlefield_n(0, "Plains", 2)
                .battlefield_n(0, "Forest", 2)
                .empty_libraries()
                .prepare(),
        );
        game.play_spell(0).pay(&lands).to_priority();
        if destination != Zone::Exile {
            let request = choice(&mut game, Reason::ForcedSacrifice { previous: vec![] });
            let multicolored = game.obj(1);
            assert_eq!(request.objects_offered(), [multicolored]);
            Driver::answer(&mut game, 1, request.pick_objects(vec![multicolored]));
        }
        resolve(&mut game);
        for (id, zone) in [
            (1, destination),
            (2, Zone::Battlefield),
            (3, Zone::Battlefield),
        ] {
            assert_eq!(game.zone(game.obj(id)), Some(zone));
        }
    }
}

/// CR 608.2c: Chaotic Backlash's "permanents they control" names the target
/// player. Its white Soul's Attendant and blue Storm Crow count; its green
/// Grizzly Bears and the caster's own Storm Crow don't: 2 × 2 damage.
#[test]
fn chaotic_backlash_counts_the_target_players_permanents() {
    for quantum in [1, u64::MAX] {
        let mut game = Game::new(
            scenario(&[frozen!("be6cb3e6-7492-4e30-83a9-9bc413e50cdc")])
                .hand(0, "Chaotic Backlash")
                .battlefield(1, "Soul's Attendant")
                .battlefield(1, "Storm Crow")
                .battlefield(1, "Grizzly Bears")
                .battlefield(0, "Storm Crow")
                .battlefield_n(0, "Mountain", 5)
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
                .hand(0, "Coerced Confession")
                .battlefield(0, "Island")
                .battlefield_n(0, "Forest", 4)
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
        game.reply(&hybrid, blue);
        pick_player(&mut game, PlayerId(1));
        Driver::pay(&mut game, &[1, 2, 3, 4, 5]);
        resolve_at(&mut game, quantum);
        let zone = |card| game.zone(game.obj(card));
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
fn draw_quantity_uses_completed_draws_and_keeps_choices_private() {
    let mut game = Game::new(
        scenario(&[frozen!("46db3dc2-9eb1-4be3-96f9-0013119fcd97")])
            .hand(0, "Ancient Excavation")
            .battlefield(0, "Swamp")
            .battlefield(0, "Island")
            .battlefield_n(0, "Forest", 2)
            .hand(0, "Grizzly Bears")
            .hand(0, "Darksteel Myr")
            .library_card("Island", 0)
            .empty_libraries()
            .prepare(),
    );
    game.play_spell(0).pay(&[1, 2, 3, 4]).to_priority();
    let request = choice(&mut game, Reason::ResolveDiscard);
    assert_eq!(request.player, PlayerId(0));
    assert_eq!(request.required_count(), 1);
    let drawn = game.obj(7);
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
