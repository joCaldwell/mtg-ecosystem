//! CR 702.40, 702.101, 702.137 and 707.10.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/phase1-r7/",
            "27397f31e793801f18cf4354e1a0aca53d75aaa8ffaa7bd9c635b104cb9ab3f8/",
            $id,
            ".json"
        ))
    };
}

const TITHE: &str = r7!("06b1fd96-a3ad-4ebd-9ea4-b3cfb4c9c43d");
const SYNDIC: &str = r7!("8f5c52d2-0583-4c94-a043-15b2118877fa");
const SKEWER: &str = r7!("c43b616e-ef87-4c12-810b-a1a3260168fa");
const JUGGLER: &str = r7!("34400cf5-b8c4-4cf2-9186-51f12037cc51");
const DEMON: &str = r7!("2e7a03ac-44bb-45f1-b209-85fc3b6e90d3");
const CHATTER: &str = r7!("7e6c7b57-bd6a-4ac8-bcab-c3a879f479c2");
const GRAPE: &str = r7!("ebd2d760-5ad8-4027-b124-171822f3edfe");
const WEATHER: &str = r7!("3a091f7b-efc9-4aaa-9da8-157ef8099a36");
const BOLT: &str = r7!("4457ed35-7c10-48c8-9776-456485fdf070");
const COUNTER: &str = r7!("cc187110-1148-4090-bbb8-e205694a39f5");
const ANGLER: &str = r7!("c6bb4b41-8dae-429a-b928-ae9d39c74711");
const BEGGAR: &str = r7!("74c9cc13-c03f-4322-82af-b7bce1f2a0d8");
const COMBER: &str = r7!("8845ba0d-c2f4-49e4-b06e-54a06a8297e0");
const LANTERN: &str = r7!("67a025eb-6e65-435c-becb-b51085175292");
const INFANTRY: &str = r7!("389bcb9f-4e66-4704-9968-a1c1574ec2c8");
const MURDER: &str = include_str!(
    "../../../../../tests/fixtures/phase1-r5/938b4e2c-88d9-4637-bc00-e228920c9a78.json"
);

fn fixture(rows: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in rows {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            let name = &serde_json::from_str::<serde_json::Value>(raw).unwrap()["source"]["name"];
            panic!("{name} failed to lower: {result:?}");
        };
        assert!(definition_tiers(&definition).is_ok());
        if !catalog
            .definitions
            .iter()
            .any(|d| d.oracle_id == definition.oracle_id)
        {
            catalog.definitions.push(*definition);
        }
    }
    board_with_catalog(&[], catalog)
}

fn game(board: Board) -> Game {
    Game::with_trace(board.libraries("Island", 3).prepare(), TraceMode::Detailed)
}

fn cast_to(game: &mut Game, card: u32, seat: u8) {
    Driver::cast(game, CardId(card));
    target_player(game, seat);
}

fn target_player(game: &mut Game, seat: u8) {
    let d = Driver::request(game, 1);
    game.respond(
        d.player,
        d.id,
        d.entity_targets(vec![TargetEntity::Player {
            player: PlayerId(seat),
        }]),
    )
    .unwrap();
}

fn pass_until(game: &mut Game, reason: Reason<Rules>) -> Decision<Rules> {
    for _ in 0..16 {
        let decision = Driver::request(game, 1);
        if decision.reason == reason {
            return decision;
        }
        assert_eq!(decision.reason, Reason::Priority, "{decision:?}");
        Driver::pass(game);
    }
    panic!("missing {reason:?}");
}

fn life(game: &Game, player: u8) -> Quantity {
    game.state.rules.players[player as usize].life.clone()
}

#[test]
fn extort_offers_either_color_and_counts_each_actual_loss() {
    for (raw, name, basic, color) in [
        (TITHE, "Tithe Drinker", "Plains", mtg_contracts::Color::W),
        (SYNDIC, "Syndic of Tithes", "Swamp", mtg_contracts::Color::B),
    ] {
        let mut game = game(
            fixture(&[raw, BOLT])
                .seats(4)
                .permanent_or_hand(name, 0, 0, false)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand(basic, 0, 0, false),
        );
        cast_to(&mut game, 1, 2);
        Driver::pay(&mut game, &[2]);
        let d = pass_until(&mut game, Reason::OptionalEffect);
        assert_eq!(d.player, PlayerId(0));
        assert!(observation(&game, 1).decision.is_none());
        checked(&game);
        assert_recoverable((&game).into());
        let answer = d
            .pick_one(&Candidate::HybridPayment {
                payment: HybridPayment::Mana(color),
            })
            .unwrap();
        game.respond(d.player, d.id, answer).unwrap();
        Driver::pay(&mut game, &[3]);
        settle(&mut game);
        assert_eq!(life(&game, 0), 43.into());
        assert_eq!(life(&game, 1), 39.into());
        assert_eq!(life(&game, 2), 36.into());
        assert_eq!(life(&game, 3), 39.into());
    }
}

#[test]
fn spectacle_requires_an_opponent_to_have_lost_life() {
    let mut game = game(
        fixture(&[SKEWER, JUGGLER, BOLT])
            .permanent_or_hand("Skewer the Critics", 0, 0, true)
            .permanent_or_hand("Blade Juggler", 0, 0, true)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false),
    );
    cast_to(&mut game, 2, 0);
    Driver::pay(&mut game, &[4]);
    settle(&mut game);
    let quote = |game: &Game| {
        let o = observation(game, 0);
        let card = o
            .view
            .objects
            .iter()
            .find(|o| o.oracle_id == "c43b616e-ef87-4c12-810b-a1a3260168fa")
            .unwrap();
        game.quote_alternative_cast_cost(PlayerId(0), &card.handle)
            .unwrap()
    };
    assert!(quote(&game).is_none());
    cast_to(&mut game, 3, 1);
    Driver::pay(&mut game, &[5]);
    settle(&mut game);
    assert_eq!(quote(&game).unwrap().0, "spectacle");
    Driver::cast(&mut game, CardId(0));
    let d = expect(&mut game, 0, Reason::AdditionalCosts);
    let candidate = d
        .candidates
        .iter()
        .find(|c| matches!(c, Candidate::AdditionalCost { id, .. } if id == "spectacle"))
        .unwrap();
    let choice = d.pick_one(candidate).unwrap();
    game.respond(d.player, d.id, choice).unwrap();
    target_player(&mut game, 1);
    Driver::pay(&mut game, &[6]);
    settle(&mut game);
    assert_eq!(life(&game, 0), 37.into());
    assert_eq!(life(&game, 1), 34.into());
    assert_recoverable((&game).into());
}

#[test]
fn storm_copies_the_spell_even_if_the_original_is_countered() {
    let mut game = game(
        fixture(&[CHATTER, WEATHER, BOLT, COUNTER])
            .permanent_or_hand("Lightning Bolt", 1, 1, true)
            .permanent_or_hand("Chatterstorm", 0, 0, true)
            .permanent_or_hand("Counterspell", 1, 1, true)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false),
    );
    Driver::pass(&mut game);
    cast_to(&mut game, 0, 0);
    Driver::pay(&mut game, &[3]);
    settle(&mut game);
    Driver::cast(&mut game, CardId(1));
    Driver::pay(&mut game, &[4, 5]);
    Driver::pass(&mut game);
    let id = game
        .state
        .rules
        .stack
        .iter()
        .find(|entry| entry.source.unwrap().card == CardId(1) && entry.kind.is_spell())
        .unwrap()
        .id;
    Driver::cast(&mut game, CardId(2));
    let reason = Driver::request(&mut game, 1).reason;
    pick(&mut game, 1, reason, &[Candidate::Stack { stack: id }]);
    Driver::pay(&mut game, &[6, 7]);
    settle(&mut game);
    assert_eq!(
        game.state
            .rules
            .tokens
            .values()
            .filter(|identity| identity.definition.name == "Squirrel Token")
            .count(),
        1
    );
    let stack = game.state.rules.objects.get(&CardId(1)).unwrap().zone;
    assert_eq!(stack, Zone::Graveyard { owner: PlayerId(0) });
    assert_recoverable((&game).into());
}

#[test]
fn disturb_casts_only_the_back_from_graveyard_and_exiles_it_when_countered() {
    let graveyard = Zone::Graveyard { owner: PlayerId(0) };
    let mut game = game(
        fixture(&[ANGLER, COUNTER])
            .card("Baithook Angler", 0, 0, graveyard)
            .permanent_or_hand("Baithook Angler", 0, 0, true)
            .permanent_or_hand("Counterspell", 1, 1, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false),
    );
    let grave = game.state.rules.objects[&CardId(0)].id;
    let hand = game.state.rules.objects[&CardId(1)].id;
    let d = Driver::request(&mut game, 1);
    let offers = |action| d.candidates.contains(&Candidate::Action { action });
    assert!(offers(Action::CastBackFace { card: grave }));
    assert!(!offers(Action::Cast { card: grave }));
    assert!(!offers(Action::CastBackFace { card: hand }));
    let public = observation(&game, 0)
        .view
        .objects
        .into_iter()
        .find(|object| {
            object.zone == graveyard && object.oracle_id == "c6bb4b41-8dae-429a-b928-ae9d39c74711"
        })
        .unwrap();
    assert_eq!(
        game.quote_face_cast_cost(PlayerId(0), &public.handle, CardFace::Back, None)
            .unwrap(),
        ManaCost {
            generic: 1.into(),
            colored: vec![mtg_contracts::Color::U]
        }
    );
    Driver::action(&mut game, Action::CastBackFace { card: grave });
    let _ = Driver::request(&mut game, 1);
    checked(&game);
    assert_recoverable((&game).into());
    Driver::pay(&mut game, &[3, 4]);
    Driver::pass(&mut game);
    let id = game.state.rules.stack.last().unwrap().id;
    assert_eq!(
        game.state.rules.stack.last().unwrap().source.unwrap().face,
        CardFace::Back
    );
    Driver::cast(&mut game, CardId(2));
    let reason = Driver::request(&mut game, 1).reason;
    pick(&mut game, 1, reason, &[Candidate::Stack { stack: id }]);
    Driver::pay(&mut game, &[5, 6]);
    settle(&mut game);
    let exiled = &game.state.rules.objects[&CardId(0)];
    assert_eq!(
        (exiled.zone, exiled.id.face),
        (Zone::Exile, CardFace::Front)
    );
    checked(&game);
}

#[test]
fn disturb_back_enters_transformed_and_replaces_its_battlefield_move() {
    let graveyard = Zone::Graveyard { owner: PlayerId(0) };
    let mut game = game(
        fixture(&[BEGGAR, MURDER])
            .card("Beloved Beggar", 0, 0, graveyard)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Murder", 1, 1, true)
            .permanent_or_hand("Swamp", 1, 1, false)
            .permanent_or_hand("Swamp", 1, 1, false)
            .permanent_or_hand("Swamp", 1, 1, false),
    );
    let card = game.state.rules.objects[&CardId(0)].id;
    Driver::action(&mut game, Action::CastBackFace { card });
    Driver::pay(&mut game, &[1, 2, 3, 4, 5, 6]);
    settle(&mut game);
    let permanent = &game.state.rules.objects[&CardId(0)];
    assert_eq!(
        (permanent.zone, permanent.id.face),
        (Zone::Battlefield, CardFace::Back)
    );
    let permanent = permanent.id;
    checked(&game);
    Driver::pass(&mut game);
    Driver::cast(&mut game, CardId(7));
    let reason = Driver::request(&mut game, 1).reason;
    pick(
        &mut game,
        1,
        reason,
        &[Candidate::Object { object: permanent }],
    );
    Driver::pay(&mut game, &[8, 9, 10]);
    settle(&mut game);
    let exiled = &game.state.rules.objects[&CardId(0)];
    assert_eq!(
        (exiled.zone, exiled.id.face),
        (Zone::Exile, CardFace::Front)
    );
    checked(&game);
    assert_recoverable((&game).into());
}

#[test]
fn disturb_aura_neighbour_rejects_at_a_located_boundary() {
    assert!(matches!(mtg_witness::compile_pinned(COMBER),
        mtg_compiler::CompileResult::Unsupported { path, .. } if !path.is_empty()));
}

#[test]
fn disturb_aura_announces_its_host_and_exiles_when_the_host_leaves() {
    for (raw, name, land, count) in [
        (LANTERN, "Lantern Bearer", "Island", 3),
        (INFANTRY, "Drogskol Infantry", "Plains", 4),
    ] {
        let graveyard = Zone::Graveyard { owner: PlayerId(0) };
        let mut board = fixture(&[raw, MURDER])
            .card(name, 0, 0, graveyard)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Murder", 1, 1, true)
            .permanent_or_hand("Swamp", 1, 1, false)
            .permanent_or_hand("Swamp", 1, 1, false)
            .permanent_or_hand("Swamp", 1, 1, false);
        for _ in 0..count {
            board = board.permanent_or_hand(land, 0, 0, false);
        }
        let mut game = game(board);
        let card = Driver::object(&game, 0);
        let host = Driver::object(&game, 1);
        Driver::action(&mut game, Action::CastBackFace { card });
        let reason = Driver::request(&mut game, 1).reason;
        pick(&mut game, 0, reason, &[Candidate::Object { object: host }]);
        Driver::pay(&mut game, &(6..6 + count).collect::<Vec<_>>());
        settle(&mut game);
        let aura = &game.state.rules.objects[&CardId(0)];
        assert_eq!(aura.zone, Zone::Battlefield);
        assert_eq!(aura.id.face, CardFace::Back);
        assert_eq!(aura.attached_to, Some(AttachmentHost::Object(host)));
        checked(&game);
        Driver::pass(&mut game);
        Driver::cast(&mut game, CardId(2));
        let reason = Driver::request(&mut game, 1).reason;
        pick(&mut game, 1, reason, &[Candidate::Object { object: host }]);
        Driver::pay(&mut game, &[3, 4, 5]);
        settle(&mut game);
        let exiled = &game.state.rules.objects[&CardId(0)];
        assert_eq!(
            (exiled.zone, exiled.id.face),
            (Zone::Exile, CardFace::Front)
        );
        assert_recoverable((&game).into());
    }
}

#[test]
fn storm_allows_new_targets_and_does_not_count_its_copies_again() {
    let mut game = game(
        fixture(&[GRAPE, WEATHER, BOLT])
            .seats(3)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Grapeshot", 0, 0, true)
            .permanent_or_hand("Weather the Storm", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 2, 2, false),
    );
    cast_to(&mut game, 0, 1);
    Driver::pay(&mut game, &[3]);
    settle(&mut game);
    cast_to(&mut game, 8, 2);
    Driver::pay(&mut game, &[9]);
    settle(&mut game);
    cast_to(&mut game, 1, 1);
    Driver::pay(&mut game, &[4, 5]);
    let d = pass_until(&mut game, Reason::ResolveEntityChoice);
    assert!(
        d.index(&Candidate::Player {
            player: PlayerId(1)
        })
        .is_none()
    );
    checked(&game);
    assert_recoverable((&game).into());
    let bear = Driver::object(&game, 10);
    let answer = d.pick_one(&Candidate::Object { object: bear }).unwrap();
    game.respond(d.player, d.id, answer).unwrap();
    let d = Driver::request(&mut game, 1);
    assert_eq!(d.reason, Reason::ResolveEntityChoice);
    checked(&game);
    assert_recoverable((&game).into());
    let answer = d
        .pick_one(&Candidate::Player {
            player: PlayerId(2),
        })
        .unwrap();
    game.respond(d.player, d.id, answer).unwrap();
    settle(&mut game);
    assert_eq!(life(&game, 1), 36.into());
    assert_eq!(life(&game, 2), 36.into());
    assert_eq!(game.state.rules.objects[&bear.card].marked_damage, 1.into());

    Driver::cast(&mut game, CardId(2));
    Driver::pay(&mut game, &[6, 7]);
    settle(&mut game);
    assert_eq!(life(&game, 0), 52.into());
}

#[test]
fn alternative_payment_condition_neighbour_rejects_at_its_own_boundary() {
    match mtg_witness::compile_pinned(DEMON) {
        mtg_compiler::CompileResult::Unsupported { path, reason } => {
            assert!(!path.is_empty());
            assert!(
                reason.contains("vocabulary:condition=keyword-choice"),
                "{reason}"
            );
        }
        result => panic!("expected located condition rejection: {result:?}"),
    }
}
