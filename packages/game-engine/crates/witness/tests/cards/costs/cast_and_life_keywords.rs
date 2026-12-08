//! CR 702.40, 702.101, 702.137 and 707.10.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const TITHE: &str = r7!("06b1fd96-a3ad-4ebd-9ea4-b3cfb4c9c43d");
const SYNDIC: &str = r7!("8f5c52d2-0583-4c94-a043-15b2118877fa");
const SKEWER: &str = r7!("c43b616e-ef87-4c12-810b-a1a3260168fa");
const JUGGLER: &str = r7!("34400cf5-b8c4-4cf2-9186-51f12037cc51");
const CHATTER: &str = r7!("7e6c7b57-bd6a-4ac8-bcab-c3a879f479c2");
const GRAPE: &str = r7!("ebd2d760-5ad8-4027-b124-171822f3edfe");
const WEATHER: &str = r7!("3a091f7b-efc9-4aaa-9da8-157ef8099a36");
const BOLT: &str = r7!("4457ed35-7c10-48c8-9776-456485fdf070");
const COUNTER: &str = r7!("cc187110-1148-4090-bbb8-e205694a39f5");
const BEGGAR: &str = r7!("74c9cc13-c03f-4322-82af-b7bce1f2a0d8");
const WAKE_THE_REFLECTIONS: &str = r7!("211868ca-662b-4054-bf50-c9e16bb58c49");
const LANTERN: &str = r7!("67a025eb-6e65-435c-becb-b51085175292");
const INFANTRY: &str = r7!("389bcb9f-4e66-4704-9968-a1c1574ec2c8");
const LIGHT_UP_THE_STAGE: &str = r7!("8d286376-f386-43ab-a9bd-8478fb9e2497");
const MURDER: &str =
    include_str!("../../../../../tests/fixtures/cards/938b4e2c-88d9-4637-bc00-e228920c9a78.json");

fn fixture_catalog(rows: &[&str]) -> Catalog {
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
    catalog
}

fn fixture(rows: &[&str]) -> Board {
    board_with_catalog(&[], fixture_catalog(rows))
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
        let off_color = HybridPayment::Mana(mtg_contracts::Color::U);
        assert!(
            d.pick_one(&Candidate::HybridPayment { payment: off_color })
                .is_err()
        );
        assert!(
            game.quote_resolution_hybrid_payment(d.player, off_color)
                .is_err()
        );
        let answer = d
            .pick_one(&Candidate::HybridPayment {
                payment: HybridPayment::Mana(color),
            })
            .unwrap();
        assert!(game.respond(PlayerId(1), d.id, answer.clone()).is_err());
        game.respond(d.player, d.id, answer).unwrap();
        Driver::pay(&mut game, &[3]);
        settle(&mut game);
        assert_eq!(life(&game, 0), 43.into());
        assert_eq!(life(&game, 1), 39.into());
        assert_eq!(life(&game, 2), 36.into());
        assert_eq!(life(&game, 3), 39.into());
    }
}

/// The spectacle condition is the declaration's data (CR 702.137a), read
/// the same from the hand and from an exile play permission (Light Up the
/// Stage, CR 118.9).
#[test]
fn spectacle_requires_an_opponent_to_have_lost_life() {
    let mut game = game(
        fixture(&[SKEWER, JUGGLER, BOLT, LIGHT_UP_THE_STAGE])
            .permanent_or_hand("Skewer the Critics", 0, 0, true)
            .permanent_or_hand("Blade Juggler", 0, 0, true)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Light Up the Stage", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .library_card("Skewer the Critics", 0),
    );
    Driver::cast(&mut game, CardId(7));
    Driver::pay(&mut game, &[8, 9, 10]);
    settle(&mut game);
    assert_eq!(game.zone(Driver::object(&game, 11)), Some(Zone::Exile));
    cast_to(&mut game, 2, 0);
    Driver::pay(&mut game, &[4]);
    settle(&mut game);
    let quote = |game: &Game, zone: Zone| {
        let o = observation(game, 0);
        let card = o
            .view
            .objects
            .iter()
            .find(|o| o.oracle_id == "c43b616e-ef87-4c12-810b-a1a3260168fa" && o.zone == zone)
            .unwrap();
        game.quote_alternative_cast_cost(PlayerId(0), &card.handle)
            .unwrap()
    };
    let hand = Zone::Hand { owner: PlayerId(0) };
    assert!(quote(&game, hand).is_none());
    assert!(quote(&game, Zone::Exile).is_none());
    cast_to(&mut game, 3, 1);
    Driver::pay(&mut game, &[5]);
    settle(&mut game);
    assert_eq!(quote(&game, hand).unwrap().0, "spectacle");
    assert_eq!(quote(&game, Zone::Exile).unwrap().0, "spectacle");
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

const DUALCASTER: &str = r7!("8eb7c0a5-6190-40de-b473-2d1daa3bbe28");
const CHAIN: &str = r7!("ea14c26b-bf2f-48b4-b879-6e63069ded1f");
const TWINCAST: &str = r7!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");

#[test]
fn chain_of_smog_lets_its_target_copy_the_current_invocation() {
    let mut game = game(
        fixture(&[CHAIN])
            .permanent_or_hand("Chain of Smog", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false),
    );
    cast_to(&mut game, 0, 1);
    Driver::pay(&mut game, &[1, 2]);
    let original = game.state.rules.stack.last().unwrap().id;

    for (copier, replacement) in [(1, 0), (0, 1)] {
        let decision = pass_until(&mut game, Reason::OptionalEffect);
        assert_eq!(decision.player, PlayerId(copier));
        checked(&game);
        answer_candidate(&mut game, &decision, Candidate::Flag { flag: Flag::Accept });

        let decision = Driver::request(&mut game, 1);
        assert_eq!(decision.reason, Reason::ResolveEntityChoice);
        assert_eq!(decision.player, PlayerId(copier));
        checked(&game);
        assert_recoverable((&game).into());
        answer_candidate(
            &mut game,
            &decision,
            Candidate::Player {
                player: PlayerId(replacement),
            },
        );

        let decision = Driver::request(&mut game, 1);
        assert_eq!(decision.reason, Reason::Priority);
        let copy = game.state.rules.stack.last().unwrap();
        assert!(copy.id > original);
        assert_eq!(copy.controller, PlayerId(copier));
        assert_eq!(copy.player_targets, [PlayerId(replacement)]);
        assert_eq!(game.state.rules.stack.len(), 1);
        checked(&game);
    }

    let decision = pass_until(&mut game, Reason::OptionalEffect);
    assert_eq!(decision.player, PlayerId(1));
    answer_candidate(
        &mut game,
        &decision,
        Candidate::Flag {
            flag: Flag::Decline,
        },
    );
    settle(&mut game);
}

#[test]
fn dualcaster_copies_a_live_target_but_cannot_copy_one_that_left() {
    for countered in [false, true] {
        let mut game = game(
            fixture(&[DUALCASTER, BOLT, COUNTER])
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Dualcaster Mage", 0, 0, true)
                .permanent_or_hand("Counterspell", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false),
        );
        cast_to(&mut game, 0, 1);
        Driver::pay(&mut game, &[3]);
        let original = game.state.rules.stack.last().unwrap().id;
        Driver::cast(&mut game, CardId(1));
        Driver::pay(&mut game, &[4, 5, 6]);

        loop {
            let decision = Driver::request(&mut game, 1);
            if decision.reason == Reason::Priority {
                Driver::pass(&mut game);
            } else {
                assert!(
                    matches!(decision.reason, Reason::Targets { .. }),
                    "{decision:?}"
                );
                answer_candidate(&mut game, &decision, Candidate::Stack { stack: original });
                break;
            }
        }
        if countered {
            Driver::cast(&mut game, CardId(2));
            let decision = Driver::request(&mut game, 1);
            answer_candidate(&mut game, &decision, Candidate::Stack { stack: original });
            Driver::pay(&mut game, &[7, 8]);
        } else {
            let decision = pass_until(&mut game, Reason::ResolveEntityChoice);
            checked(&game);
            assert_recoverable((&game).into());
            game.respond(
                decision.player,
                decision.id,
                Answer::Pick {
                    picks: vec![vec![]],
                },
            )
            .unwrap();
        }
        settle(&mut game);
        assert_eq!(life(&game, 1), if countered { 40 } else { 34 }.into());
    }
}

fn cast_synthetic_permanent_copier(game: &mut Game, original: StackId) -> ObjectId {
    Driver::cast(game, CardId(1));
    let decision = Driver::request(game, 1);
    answer_candidate(game, &decision, Candidate::Stack { stack: original });
    Driver::pay(game, &[9, 10]);
    for _ in 0..game.live_players().len() {
        Driver::pass(game);
    }
    assert_eq!(Driver::request(game, 1).reason, Reason::Priority);
    let copy = game.state.rules.stack.last().unwrap();
    assert_ne!(copy.id, original);
    assert!(copy.paid.is_none());
    copy.source.unwrap()
}

fn copy_permanent_spell_board_with(name: &str, raws: &[&str], zone: Zone) -> Board {
    let mut catalog = fixture_catalog(&[raws, &[TWINCAST, COUNTER]].concat());
    let copier = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Twincast")
        .unwrap();
    copier.oracle_id = "c6b478b9-c6e0-4cbc-a21a-0dc774570448".into();
    copier.name = "Synthetic Permanent Spell Copier".into();
    copier.spell.as_mut().unwrap().targets[0].domain = TargetDomain::stack_spells();
    assert_eq!(definition_tiers(copier).unwrap(), Tiers::EXECUTES);
    let mut board = board_with_catalog(&[], catalog)
        .step(TurnStep::PrecombatMain)
        .card(name, 0, 0, zone)
        .permanent_or_hand("Synthetic Permanent Spell Copier", 0, 0, true)
        .permanent_or_hand("Counterspell", 0, 0, true);
    for _ in 0..6 {
        board = board.permanent_or_hand("Plains", 0, 0, false);
    }
    for _ in 0..4 {
        board = board.permanent_or_hand("Island", 0, 0, false);
    }
    board
}

#[test]
fn a_double_faced_permanent_spell_copy_keeps_both_faces_and_its_back_up() {
    // CR 707.10g: the copy of the back-face permanent has both faces and
    // enters with the same face up as the spell it copies.
    // Wake the Reflections ({W} sorcery, "Populate.") is card 13, paid by
    // the Plains that is card 14.
    let mut game = game(
        copy_permanent_spell_board_with(
            "Beloved Beggar",
            &[BEGGAR, WAKE_THE_REFLECTIONS],
            Zone::Graveyard { owner: PlayerId(0) },
        )
        .permanent_or_hand("Wake the Reflections", 0, 0, true)
        .permanent_or_hand("Plains", 0, 0, false),
    );
    let card = Driver::object(&game, 0);
    Driver::action(&mut game, Action::CastBackFace { card });
    Driver::pay(&mut game, &[3, 4, 5, 6, 7, 8]);
    let original = game.state.rules.stack.last().unwrap().id;
    let copy = cast_synthetic_permanent_copier(&mut game, original);
    assert_eq!(copy.face, CardFace::Back);
    let token = &game.state.rules.tokens[&copy.card];
    assert_eq!(token.definition.name, "Beloved Beggar");
    assert_eq!(
        token.definition.face(CardFace::Back).unwrap().name,
        "Generous Soul",
    );
    checked(&game);
    assert_recoverable((&game).into());
    let mut countered = game.fork();
    let copy_id = countered.state.rules.stack.last().unwrap().id;
    Driver::cast(&mut countered, CardId(2));
    let decision = Driver::request(&mut countered, 1);
    answer_candidate(
        &mut countered,
        &decision,
        Candidate::Stack { stack: copy_id },
    );
    Driver::pay(&mut countered, &[11, 12]);
    for _ in 0..countered.live_players().len() {
        Driver::pass(&mut countered);
    }
    for _ in 0..50 {
        if matches!(&countered.state.rules.frame, Frame::Resolve { frame } if frame.cursor == 1) {
            break;
        }
        countered.advance(Budget::new(1));
    }
    let Frame::Resolve { frame } = &countered.state.rules.frame else {
        panic!("counter outcome missing");
    };
    assert!(matches!(
        frame.outcomes.as_slice(),
        [InstructionOutcome::Countered { target, movement: Some(movement) }]
            if *target == copy_id && movement.previous == copy
    ));
    checked(&countered);
    assert_recoverable((&countered).into());
    settle(&mut countered);
    assert_ne!(
        countered
            .state
            .rules
            .objects
            .get(&copy.card)
            .map(|object| object.zone),
        Some(Zone::Battlefield),
    );
    settle(&mut game);
    let permanent = &game.state.rules.objects[&copy.card];
    assert_eq!(
        (permanent.zone, permanent.face()),
        (Zone::Battlefield, CardFace::Back)
    );

    // CR 701.36a, 707.8a: populating the back-up token creates a token with
    // both faces that enters with its back face up.
    let original = game.object_id(copy.card).unwrap();
    Driver::cast(&mut game, CardId(13));
    Driver::pay(&mut game, &[14]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    let decision = Driver::request(&mut game, 1);
    assert_eq!(decision.reason, Reason::ResolveObjectChoice, "{decision:?}");
    answer_candidate(&mut game, &decision, Candidate::Object { object: original });
    settle(&mut game);
    let populated = game
        .state
        .rules
        .tokens
        .keys()
        .copied()
        .find(|card| *card != copy.card)
        .and_then(|card| game.object_id(card))
        .expect("populate created no token");
    assert_eq!(game.zone(populated), Some(Zone::Battlefield));
    assert_eq!((populated.face, populated.incarnation), (CardFace::Back, 0));
    let token = &game.state.rules.tokens[&populated.card];
    assert_eq!(token.definition.name, "Beloved Beggar");
    assert_eq!(
        token.definition.face(CardFace::Back).unwrap().name,
        "Generous Soul",
    );
    assert_eq!(
        game.copiable_definition(populated).unwrap().name,
        "Generous Soul"
    );
    checked(&game);
    assert_recoverable((&game).into());
}
