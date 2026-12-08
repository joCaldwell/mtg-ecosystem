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
const DEMON: &str = r7!("2e7a03ac-44bb-45f1-b209-85fc3b6e90d3");
const CHATTER: &str = r7!("7e6c7b57-bd6a-4ac8-bcab-c3a879f479c2");
const GRAPE: &str = r7!("ebd2d760-5ad8-4027-b124-171822f3edfe");
const WEATHER: &str = r7!("3a091f7b-efc9-4aaa-9da8-157ef8099a36");
const BOLT: &str = r7!("4457ed35-7c10-48c8-9776-456485fdf070");
const COUNTER: &str = r7!("cc187110-1148-4090-bbb8-e205694a39f5");
const ANGLER: &str = r7!("c6bb4b41-8dae-429a-b928-ae9d39c74711");
const BEGGAR: &str = r7!("74c9cc13-c03f-4322-82af-b7bce1f2a0d8");
const WAKE_THE_REFLECTIONS: &str = r7!("211868ca-662b-4054-bf50-c9e16bb58c49");
/// Mondronen Shaman // Tovolar's Magehunter: "At the beginning of each
/// upkeep, if no spells were cast last turn, transform this creature." //
/// "At the beginning of each upkeep, if a player cast two or more spells
/// last turn, transform Tovolar's Magehunter."
const MONDRONEN_SHAMAN: &str = r7!("f94cb722-7e46-4569-b474-9654ecf7ec14");
const COMBER: &str = r7!("8845ba0d-c2f4-49e4-b06e-54a06a8297e0");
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

const DUALCASTER: &str = r7!("8eb7c0a5-6190-40de-b473-2d1daa3bbe28");
const CHAIN: &str = r7!("ea14c26b-bf2f-48b4-b879-6e63069ded1f");
const TWINCAST: &str = r7!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");

#[test]
fn copy_exceptions_and_forced_fanout_keep_located_rejections() {
    // CR 707.9, 707.10d–e: changed copiable values and prescribed changes
    // to targets have different rules from choosing optional new targets.
    for raw in [
        r7!("50c53ae0-51ba-4046-ac74-87c65e688032"), // Fork
        r7!("2e5163bd-9b8a-4d1e-9ba9-8666c7348dfd"), // Radiate
        r7!("9f7d5e1c-bf5b-4ab9-bd6e-2627b4d22b36"), // Zada, Hedron Grinder
    ] {
        match mtg_witness::compile_pinned(raw) {
            mtg_compiler::CompileResult::Unsupported { path, reason } => {
                assert!(!path.is_empty());
                assert!(!reason.is_empty());
            }
            result => panic!("expected a located copy-family rejection: {result:?}"),
        }
    }
}

#[test]
fn checked_spell_copy_rejects_an_ability_target() {
    // CR 707.10: ability copies retain their original source. The checked
    // spell-copy action has no ability-producing path.
    let mut catalog = fixture_catalog(&[TWINCAST]);
    let spell = catalog
        .definitions
        .iter_mut()
        .find(|def| def.name == "Twincast")
        .unwrap();
    spell.spell.as_mut().unwrap().targets[0].domain = TargetDomain::stack_abilities();
    let rejected = definition_tiers(spell).unwrap_err().to_string();
    assert!(rejected.contains("copy"), "{rejected}");
}

#[test]
fn departed_cast_restore_checks_the_exact_frozen_announcement() {
    // CR 707.10: a cast trigger reads the original choices after the spell
    // is countered. An attacker who rewrites the snapshot hash still can't
    // substitute the witness's ordered target handles or mode.
    let mut catalog = fixture_catalog(&[
        RETURN_TO_DUST,
        GRAPE,
        COUNTER,
        r7!("2f6f5054-4a48-458e-969e-3a0f0e507354"), // Heartfire
    ]);
    let storm = catalog
        .definitions
        .iter()
        .find(|def| def.name == "Grapeshot")
        .unwrap()
        .triggered
        .clone();
    // This synthetic combines a copied modal announcement with Heartfire's
    // exact printed creature-or-planeswalker payment.
    let sacrifice = catalog
        .definitions
        .iter()
        .find(|def| def.name == "Heartfire")
        .unwrap()
        .spell
        .as_ref()
        .unwrap()
        .additional_costs
        .clone();
    let spell = catalog
        .definitions
        .iter_mut()
        .find(|def| def.name == "Return to Dust")
        .unwrap();
    spell.name = "Synthetic Cast Observer".into();
    spell.oracle_id = "53f314dc-a8fd-47dd-8658-e3d5e18715ce".into();
    spell.source_labels = None;
    spell.triggered = storm;
    spell.spell.as_mut().unwrap().additional_costs = sacrifice;
    let Instruction::Kernel {
        node: mtg_contracts::kir::Node::Do(mtg_contracts::kir::Verb::CopySpell { count, .. }),
        ..
    } = &mut spell.triggered[0].program.instructions[0]
    else {
        panic!("Grapeshot expansion contains spell copy");
    };
    *count = mtg_contracts::kir::Amount::fixed(1);
    spell.capabilities = spell.requirements();
    assert_eq!(definition_tiers(spell).unwrap(), Tiers::EXECUTES);
    let mut game = game(
        board_with_catalog(&[], catalog)
            .permanent_or_hand("Synthetic Cast Observer", 0, 0, true)
            .permanent_or_hand("Counterspell", 0, 0, true)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Sol Ring", 1, 1, false)
            .permanent_or_hand("Sol Ring", 1, 1, false)
            .permanent_or_hand("Sol Ring", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false),
    );
    Driver::cast(&mut game, CardId(0));
    let decision = Driver::request(&mut game, 1);
    let picks = [8, 9].map(|card| {
        decision
            .index(&Candidate::Object {
                object: Driver::object(&game, card),
            })
            .unwrap()
    });
    game.respond(
        decision.player,
        decision.id,
        Answer::Pick {
            picks: picks.into_iter().map(|index| vec![index]).collect(),
        },
    )
    .unwrap();
    Driver::pay(&mut game, &[2, 3, 4, 5]);
    expect(&mut game, 0, Reason::SacrificeCost);
    let bears = Driver::object(&game, 11);
    Driver::pick_object(&mut game, bears);
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    let original = game.state.rules.stack.first().unwrap().id;
    Driver::cast(&mut game, CardId(1));
    let decision = Driver::request(&mut game, 1);
    answer_candidate(&mut game, &decision, Candidate::Stack { stack: original });
    Driver::pay(&mut game, &[6, 7]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    assert!(
        game.state
            .rules
            .stack
            .iter()
            .all(|entry| entry.id != original)
    );
    checked(&game);

    let raw = game.snapshot().unwrap();
    for change in ["retarget", "reorder", "mode", "receipt", "sacrifice"] {
        let mut forgery: serde_json::Value = serde_json::from_str(&raw).unwrap();
        if change == "receipt" {
            let receipt = forgery["state"]["history"]["records"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|row| row["id"]["cast"] == serde_json::json!(original))
                .unwrap();
            assert!(
                receipt["fact"]["cast"]
                    .as_object_mut()
                    .unwrap()
                    .remove("announcement_sha256")
                    .is_some()
            );
        } else {
            let announcement =
                &mut forgery["state"]["stack"][0]["kind"]["witness"]["cast"]["announcement"];
            assert!(
                announcement.is_object(),
                "the only entry has a frozen announcement"
            );
            match change {
                "retarget" => {
                    announcement["targets"][0]["object"] =
                        serde_json::json!(Driver::object(&game, 10))
                }
                "reorder" => announcement["targets"].as_array_mut().unwrap().swap(0, 1),
                "mode" => announcement["mode_mask"] = 1.into(),
                "sacrifice" => {
                    // The controller and both digests agree. The printed
                    // cost itself still rules out a land.
                    announcement["sacrificed"] =
                        serde_json::json!(game.object_before(Driver::object(&game, 2)).unwrap());
                    let hash = mtg_contracts::digest(announcement).unwrap();
                    let receipt = forgery["state"]["history"]["records"]
                        .as_array_mut()
                        .unwrap()
                        .iter_mut()
                        .find(|row| row["id"]["cast"] == serde_json::json!(original))
                        .unwrap();
                    receipt["fact"]["cast"]["announcement_sha256"] = hash.into();
                }
                _ => unreachable!(),
            }
        }
        let mut forgery: Snapshot = serde_json::from_value(forgery).unwrap();
        forgery.state_sha256 = mtg_contracts::digest(&forgery.state).unwrap();
        let forgery = mtg_contracts::canonical(&forgery).unwrap();
        let Err(error) = Game::read_snapshot(game.prepared.as_ref().clone(), &forgery) else {
            panic!("accepted {change}");
        };
        if change == "sacrifice" {
            assert!(
                error.contains("snapshot sacrificed cost predicate invariant"),
                "{error}"
            );
        }
    }

    let decision = pass_until(&mut game, Reason::ResolveEntityChoice);
    game.respond(
        decision.player,
        decision.id,
        Answer::Pick {
            picks: vec![vec![0], vec![1]],
        },
    )
    .unwrap();
    expect(&mut game, 0, Reason::Priority);
    let paid = game
        .state
        .rules
        .stack
        .last()
        .unwrap()
        .sacrificed
        .as_ref()
        .unwrap();
    assert_eq!((paid.object, paid.controller), (bears, PlayerId(0)));
    assert_recoverable((&game).into());
    settle(&mut game);
    assert!(!game.snapshot().unwrap().contains("announcement_sha256"));
}
const RETURN_TO_DUST: &str = r7!("3029df1d-d02a-4fed-8ab4-000a2096f823");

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

#[test]
fn return_to_dust_announces_two_distinct_targets_outside_the_main_phase() {
    // CR 115.3, 601.2c, 707.10. The Return to Dust entry in the Time
    // Spiral Remastered release notes confirms that either phase allows
    // two targets, and a copy only exiles the first target.
    // https://media.wizards.com/2021/downloads/TSR_Release_Notes/EN_MTGTSR_FAQ_20210118.pdf#page=70
    let mut game = game(
        fixture(&[RETURN_TO_DUST, TWINCAST])
            .step(TurnStep::Draw)
            .permanent_or_hand("Return to Dust", 0, 0, true)
            .permanent_or_hand("Twincast", 1, 1, true)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Sol Ring", 1, 1, false)
            .permanent_or_hand("Sol Ring", 1, 1, false),
    );
    Driver::cast(&mut game, CardId(0));
    let decision = Driver::request(&mut game, 1);
    checked(&game);
    let first = decision
        .index(&Candidate::Object {
            object: Driver::object(&game, 8),
        })
        .unwrap();
    let second = decision
        .index(&Candidate::Object {
            object: Driver::object(&game, 9),
        })
        .unwrap();
    let invalid = Answer::Pick {
        picks: vec![vec![first], vec![first]],
    };
    assert!(decision.shape.check(&invalid).is_err());
    game.respond(
        decision.player,
        decision.id,
        Answer::Pick {
            picks: vec![vec![first], vec![second]],
        },
    )
    .unwrap();
    Driver::pay(&mut game, &[2, 3, 4, 5]);
    let original = game.state.rules.stack.last().unwrap().id;

    Driver::pass(&mut game);
    Driver::cast(&mut game, CardId(1));
    let decision = Driver::request(&mut game, 1);
    answer_candidate(&mut game, &decision, Candidate::Stack { stack: original });
    Driver::pay(&mut game, &[6, 7]);
    let decision = pass_until(&mut game, Reason::ResolveEntityChoice);
    assert_eq!(decision.player, PlayerId(1));
    checked(&game);
    assert_recoverable((&game).into());
    let first = decision
        .index(&Candidate::Object {
            object: Driver::object(&game, 8),
        })
        .unwrap();
    let second = decision
        .index(&Candidate::Object {
            object: Driver::object(&game, 9),
        })
        .unwrap();
    game.respond(
        decision.player,
        decision.id,
        Answer::Pick {
            picks: vec![vec![second], vec![first]],
        },
    )
    .unwrap();
    // Finish creating the copy, then resolve only it.
    for _ in 0..game.live_players().len() {
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
        Driver::pass(&mut game);
    }
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    assert_eq!(game.state.rules.stack.len(), 1);
    assert_eq!(game.state.rules.objects[&CardId(8)].zone, Zone::Battlefield);
    assert_eq!(game.state.rules.objects[&CardId(9)].zone, Zone::Exile);
    settle(&mut game);
    assert_eq!(game.state.rules.objects[&CardId(8)].zone, Zone::Exile);
    assert_eq!(game.state.rules.objects[&CardId(9)].zone, Zone::Exile);
}

#[test]
fn copying_a_spell_preserves_opponent_targets_without_copying_mana_spent() {
    use mtg_contracts::kir::{Cmp, HistoryAggregate, HistoryField, HistoryQuery, Node};
    // The frozen Desecrate Reality has further zone/permission semantics.
    // Exercise its opponent-relative slots and actual colorless-spent read
    // with a checked synthetic two-slot spell (CR 601.2c, 707.10).
    let mut catalog = fixture_catalog(&[RETURN_TO_DUST, TWINCAST]);
    let spell = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Return to Dust")
        .unwrap();
    spell.name = "Synthetic Colorless Spent".into();
    spell.oracle_id = "c234b1f4-0fac-4d70-a6ad-c2dd3be9fb34".into();
    spell.source_labels = None;
    spell.characteristics.mana_cost = ManaCost {
        generic: 3.into(),
        colored: vec![],
    };
    let program = spell.spell.as_mut().unwrap();
    for slot in &mut program.targets {
        slot.filter.as_mut().unwrap().opponent = true;
    }
    let Instruction::Kernel {
        node: Node::If { condition, .. },
        ..
    } = &mut program.instructions[1]
    else {
        panic!("second target is conditional");
    };
    *condition = HistoryQuery {
        aggregate: HistoryAggregate::Sum {
            field: HistoryField::ManaSpent {
                color: mtg_contracts::Color::C,
            },
        },
        ..HistoryQuery::own_cast()
    }
    .compare(Cmp::AtLeast, 3.into());
    spell.capabilities = spell.requirements();
    assert_eq!(definition_tiers(spell).unwrap(), Tiers::EXECUTES);

    for should_pay_colorless in [false, true] {
        let mut game = game(
            board_with_catalog(&[], catalog.clone())
                .step(TurnStep::PrecombatMain)
                .permanent_or_hand("Synthetic Colorless Spent", 0, 0, true)
                .permanent_or_hand("Twincast", 0, 0, true)
                .permanent_or_hand("Sol Ring", 0, 0, false)
                .permanent_or_hand(
                    if should_pay_colorless {
                        "Sol Ring"
                    } else {
                        "Plains"
                    },
                    0,
                    0,
                    false,
                )
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Sol Ring", 1, 1, false)
                .permanent_or_hand("Sol Ring", 1, 1, false)
                .permanent_or_hand("Sol Ring", 1, 1, false),
        );
        Driver::cast(&mut game, CardId(0));
        let decision = Driver::request(&mut game, 1);
        let candidate = |card| Candidate::Object {
            object: Driver::object(&game, card),
        };
        assert!(decision.index(&candidate(2)).is_none());
        let a = decision.index(&candidate(6)).unwrap();
        let b = decision.index(&candidate(7)).unwrap();
        game.respond(
            decision.player,
            decision.id,
            Answer::Pick {
                picks: vec![vec![a], vec![b]],
            },
        )
        .unwrap();
        Driver::pay(&mut game, &[2, 3]);
        let original = game.state.rules.stack.last().unwrap().id;

        Driver::cast(&mut game, CardId(1));
        let decision = Driver::request(&mut game, 1);
        answer_candidate(&mut game, &decision, Candidate::Stack { stack: original });
        Driver::pay(&mut game, &[4, 5]);
        let decision = pass_until(&mut game, Reason::ResolveEntityChoice);
        let candidate = |card| Candidate::Object {
            object: Driver::object(&game, card),
        };
        assert!(decision.index(&candidate(2)).is_none());
        let c = decision.index(&candidate(8)).unwrap();
        let b = decision.index(&candidate(7)).unwrap();
        game.respond(
            decision.player,
            decision.id,
            Answer::Pick {
                picks: vec![vec![c], vec![b]],
            },
        )
        .unwrap();
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
        for _ in 0..game.live_players().len() {
            Driver::pass(&mut game);
        }
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
        assert_eq!(game.state.rules.stack.last().unwrap().id, original);
        assert_eq!(game.state.rules.objects[&CardId(8)].zone, Zone::Exile);
        assert_eq!(game.state.rules.objects[&CardId(7)].zone, Zone::Battlefield);
        if should_pay_colorless {
            let decision = pass_until(&mut game, Reason::OptionalEffect);
            answer_candidate(&mut game, &decision, Candidate::Flag { flag: Flag::Accept });
        }
        settle(&mut game);
        assert_eq!(game.state.rules.objects[&CardId(6)].zone, Zone::Exile);
        assert_eq!(
            game.state.rules.objects[&CardId(7)].zone,
            if should_pay_colorless {
                Zone::Exile
            } else {
                Zone::Battlefield
            }
        );
    }
}

#[test]
fn a_copied_spell_can_keep_a_departed_target() {
    // CR 707.10c, 608.2b: Twincast may leave the old target intact after
    // Unsummon moves it. The copy then has no legal target on resolution.
    let mut game = game(
        fixture(&[TWINCAST, BOLT])
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Twincast", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false),
    );
    let old = Driver::object(&game, 3);
    Driver::cast(&mut game, CardId(0));
    let decision = Driver::request(&mut game, 1);
    let entity = TargetEntity::Object { object: old };
    game.respond(
        decision.player,
        decision.id,
        decision.entity_targets(vec![entity]),
    )
    .unwrap();
    Driver::pay(&mut game, &[4]);
    let original = game.state.rules.stack.last().unwrap().id;

    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, old);
    Driver::pay(&mut game, &[5]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    assert_eq!(game.zone(old), None);

    Driver::cast(&mut game, CardId(2));
    let decision = Driver::request(&mut game, 1);
    answer_candidate(&mut game, &decision, Candidate::Stack { stack: original });
    Driver::pay(&mut game, &[6, 7]);
    let decision = pass_until(&mut game, Reason::ResolveEntityChoice);
    assert!(decision.index(&Candidate::Object { object: old }).is_none());
    assert!(
        decision
            .shape
            .check(&Answer::Pick {
                picks: vec![vec![u32::MAX]]
            })
            .is_err()
    );
    game.respond(
        decision.player,
        decision.id,
        Answer::Pick {
            picks: vec![vec![]],
        },
    )
    .unwrap();
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    assert_eq!(
        game.state.rules.stack.last().unwrap().entity_targets,
        [entity]
    );
    checked(&game);
    assert_recoverable((&game).into());
    settle(&mut game);
    assert_eq!((life(&game, 0), life(&game, 1)), (40.into(), 40.into()));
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

fn copy_permanent_spell_board(name: &str, raw: &str, zone: Zone) -> Board {
    copy_permanent_spell_board_with(name, &[raw], zone)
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
fn self_entry_mana_is_zero_for_a_copy_of_a_green_paid_plaxmanta() {
    const PLAXMANTA: &str = r7!("36780340-824d-420b-b41b-182f88d944de");
    let mut game = game(
        copy_permanent_spell_board("Plaxmanta", PLAXMANTA, Zone::Hand { owner: PlayerId(0) })
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false),
    );
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[13, 14]);
    let original = game.state.rules.stack.last().unwrap().id;
    let copy = cast_synthetic_permanent_copier(&mut game, original);
    assert_recoverable((&game).into());

    for (card, retained) in [(copy.card, false), (CardId(0), true)] {
        for _ in 0..game.live_players().len() {
            Driver::pass(&mut game);
        }
        let ordering = Driver::request(&mut game, 1);
        assert_eq!(ordering.reason, Reason::OrderTriggers);
        let source = game.object_id(card).unwrap();
        assert_eq!(game.zone(source), Some(Zone::Battlefield));
        game.respond(
            ordering.player,
            ordering.id,
            Answer::Order { order: vec![0, 1] },
        )
        .unwrap();
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
        assert_recoverable((&game).into());
        for _ in 0..2 {
            assert_eq!(game.state.rules.stack.last().unwrap().source, Some(source));
            for _ in 0..game.live_players().len() {
                Driver::pass(&mut game);
            }
            assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
        }
        // CR 707.10: the copy enters but was never cast, so it sacrifices
        // itself while the original paid permanent survives its own trigger.
        assert_eq!(game.zone(source), retained.then_some(Zone::Battlefield));
    }
    settle(&mut game);
}

#[test]
fn a_face_down_spell_copy_retains_its_values_after_the_original_leaves() {
    // CR 707.2, 708.2: the original is face down, while the copy is a face-up
    // unnamed 2/2. Countering the original must not change the copy's values.
    const HERMIT: &str = r7!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
    let mut game = game(copy_permanent_spell_board(
        "Thelonite Hermit",
        HERMIT,
        Zone::Hand { owner: PlayerId(0) },
    ));
    let card = Driver::object(&game, 0);
    Driver::action(&mut game, Action::CastFaceDown { card });
    Driver::pay(&mut game, &[3, 4, 5]);
    let original = game.state.rules.stack.last().unwrap().id;
    let copy = cast_synthetic_permanent_copier(&mut game, original);
    assert!(!game.current(copy).unwrap().face_down);

    // A normal copy enters the graveyard before CR 704.5e makes it cease.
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
    let [
        InstructionOutcome::Countered {
            target,
            movement: Some(movement),
        },
    ] = frame.outcomes.as_slice()
    else {
        panic!("expected the copy's countered movement");
    };
    assert_eq!((*target, movement.previous), (copy_id, copy));
    let Zone::Graveyard { owner } = movement.destination else {
        panic!("countered copy did not enter a graveyard");
    };
    let copy_owner = usize::from(owner.0);
    assert_eq!(
        countered.state.rules.graveyards[copy_owner].last(),
        Some(&movement.successor)
    );
    checked(&countered);
    assert_recoverable((&countered).into());
    settle(&mut countered);
    assert!(
        countered.state.rules.graveyards[copy_owner]
            .iter()
            .all(|id| id.card != copy.card)
    );

    Driver::cast(&mut game, CardId(2));
    let decision = Driver::request(&mut game, 1);
    answer_candidate(&mut game, &decision, Candidate::Stack { stack: original });
    Driver::pay(&mut game, &[11, 12]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    assert_eq!(
        game.state.rules.objects[&CardId(0)].zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
    assert_eq!(game.state.rules.graveyards[0][1], Driver::object(&game, 0));
    assert_eq!(game.zone(copy).unwrap(), Zone::Stack);
    let values = game.characteristics(copy).unwrap();
    assert_eq!(
        (values.power, values.toughness),
        (Some(2.into()), Some(2.into()))
    );
    assert!(values.subtypes.is_empty());
    checked(&game);
    assert_recoverable((&game).into());

    let mut forged: Snapshot = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let token = std::sync::Arc::make_mut(&mut forged.state.rules.tokens)
        .get_mut(&copy.card)
        .unwrap();
    let mut spec = serde_json::to_value(&token.spec).unwrap();
    spec["original_face_down"] = false.into();
    token.spec = serde_json::from_value(spec).unwrap();
    forged.state_sha256 = mtg_contracts::digest(&forged.state).unwrap();
    let forged = mtg_contracts::canonical(&forged).unwrap();
    assert!(
        matches!(Game::read_snapshot(game.prepared.as_ref().clone(), &forged),
        Err(error) if error.contains("spell copy provenance"))
    );
    settle(&mut game);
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

fn pass_through_turns(
    game: &mut Game,
    stop: impl Fn(&Game, &Decision<Rules>) -> bool,
) -> Decision<Rules> {
    for _ in 0..200 {
        let decision = Driver::request(game, 1);
        if stop(game, &decision) {
            return decision;
        }
        let answer = match decision.reason {
            Reason::Priority => decision
                .pick_one(&Candidate::Action {
                    action: Action::Pass,
                })
                .unwrap(),
            Reason::Attackers => decision.attack(vec![]),
            Reason::Blockers => decision.block(vec![]),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(decision.candidates.len()).unwrap()).collect(),
            },
            _ => panic!("unexpected decision: {decision:?} at {:?}", game.turn()),
        };
        game.respond(decision.player, decision.id, answer).unwrap();
    }
    panic!("expected decision was not reached at {:?}", game.turn());
}

fn main_phase(game: &mut Game, turn: u64) {
    pass_through_turns(game, |game, decision| {
        decision.reason == Reason::Priority
            && game.active_player() == Some(decision.player)
            && game.state.rules.stack.is_empty()
            && game.turn().number == turn
            && game.turn().step == TurnStep::PrecombatMain
    });
}

/// CR 707.8a, 712.18: a populated copy that entered back face up can
/// transform to its front. Four seats, seat 0 active on turns 1 and 5;
/// every library holds 10 Plains and then 3 Islands. Turn 1: Mondronen Shaman and a
/// spell-copy token of it enter (two spells cast). Turn 2: spells were
/// cast last turn, so nothing transforms. Turn 3: none were, so both
/// transform. Turns 4 and 5: Tovolar's Magehunter needs two spells, so
/// neither transforms. Turn 5: two Wake the Reflections populate the token
/// twice; both copies enter back face up. Turn 6: two spells were cast, so
/// every Magehunter transforms back, the back-entered copies included.
#[test]
fn a_back_entered_token_copy_transforms_to_its_front() {
    let mut game = game(
        copy_permanent_spell_board_with(
            "Mondronen Shaman",
            &[MONDRONEN_SHAMAN, WAKE_THE_REFLECTIONS],
            Zone::Hand { owner: PlayerId(0) },
        )
        .permanent_or_hand("Wake the Reflections", 0, 0, true)
        .permanent_or_hand("Wake the Reflections", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, false)
        .libraries("Plains", 10),
    );
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[15, 3, 4, 5]);
    let original = game.state.rules.stack.last().unwrap().id;
    let copy = cast_synthetic_permanent_copier(&mut game, original);
    main_phase(&mut game, 1);

    let token = game.object_id(copy.card).unwrap();
    let shaman = Driver::object(&game, 0);
    let faces = |game: &Game, ids: &[ObjectId]| -> Vec<CardFace> {
        ids.iter()
            .map(|id| game.state.rules.objects[&id.card].face())
            .collect()
    };
    assert_eq!(game.live_players().len(), 4);
    for (turn, face) in [
        (1, CardFace::Front),
        (2, CardFace::Front),
        (3, CardFace::Back),
        (4, CardFace::Back),
        (5, CardFace::Back),
    ] {
        main_phase(&mut game, turn);
        assert_eq!(faces(&game, &[shaman, token]), [face; 2], "turn {turn}");
    }

    let mut populated = Vec::new();
    for (wake, plains) in [(13, 3), (14, 4)] {
        Driver::cast(&mut game, CardId(wake));
        Driver::pay(&mut game, &[plains]);
        let decision = pass_through_turns(&mut game, |_, decision| {
            decision.reason == Reason::ResolveObjectChoice
        });
        answer_candidate(&mut game, &decision, Candidate::Object { object: token });
        main_phase(&mut game, 5);
        let created = game
            .state
            .rules
            .tokens
            .keys()
            .copied()
            .find(|card| {
                *card != copy.card && populated.iter().all(|id: &ObjectId| id.card != *card)
            })
            .and_then(|card| game.object_id(card))
            .expect("populate created no token");
        assert_eq!((created.face, created.incarnation), (CardFace::Back, 0));
        populated.push(created);
    }
    assert_eq!(faces(&game, &populated), [CardFace::Back; 2]);
    checked(&game);
    assert_recoverable((&game).into());

    main_phase(&mut game, 6);
    let all = [shaman, token, populated[0], populated[1]];
    assert_eq!(faces(&game, &all), [CardFace::Front; 4]);
    for id in populated {
        let object = &game.state.rules.objects[&id.card];
        assert_eq!((object.id, object.transforms), (id, 1));
        assert_eq!(
            game.copiable_definition(id).unwrap().name,
            "Mondronen Shaman"
        );
    }
    checked(&game);
    assert_recoverable((&game).into());
}

/// CR 702.40a: storm reads the original cast invocation. A neighboring
/// cast trigger that does not use that invocation has no stack read.
#[test]
fn cor14_storm_option_names_the_original_cast_entry() {
    use mtg_core::{Budget, QueryResult, QueryValue, TriggerEventRead};

    const GUTTERSNIPE: &str = r7!("c6bdaf76-6a03-4695-9c4b-f040e73435af");
    let mut game = game(
        fixture(&[GRAPE, GUTTERSNIPE])
            .permanent_or_hand("Grapeshot", 0, 0, true)
            .permanent_or_hand("Guttersnipe", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false),
    );
    cast_to(&mut game, 0, 1);
    Driver::pay(&mut game, &[2, 3]);
    let order = pass_until(&mut game, Reason::OrderTriggers);
    let observe = |g: &Game| {
        let QueryResult::Complete(QueryValue::Observation(obs)) =
            g.observe(order.player, Budget::unlimited())
        else {
            panic!("expected the cast-trigger options");
        };
        obs
    };
    let obs = observe(&game);
    let [entry] = obs.view.stack.as_slice() else {
        panic!("expected the original spell");
    };
    assert!(entry.spell.is_some());
    assert!(!entry.spell_copy);
    let handle = entry.handle.as_ref().unwrap();
    let candidates = &obs.decision_context.as_ref().unwrap().candidates;
    assert_eq!(candidates.len(), 2);
    let storm = candidates
        .iter()
        .find(|label| label.text.contains("Storm"))
        .expect("the printed storm line");
    let reads = candidates
        .iter()
        .flat_map(|label| &label.event_reads)
        .filter(|read| matches!(read, TriggerEventRead::Stack { .. }))
        .collect::<Vec<_>>();
    let expected = TriggerEventRead::Stack {
        stack: handle.clone(),
        gone: false,
    };
    assert_eq!(reads, [&expected]);
    assert!(storm.event_reads.contains(&expected));
    let restored = restore_snapshot(&game, &game.snapshot().unwrap());
    assert_eq!(observe(&restored), obs);
    assert_recoverable((&game).into());
}
