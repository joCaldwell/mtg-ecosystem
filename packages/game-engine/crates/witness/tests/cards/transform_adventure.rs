//! Transforming double-faced cards (CR 202.3b, 400.7, 701.27, 712.2,
//! 712.8, 712.14, 712.18) and adventurers (CR 715).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const CAPTIVE: &str = record!("0272ca81-e727-4f4b-b06e-072d70bb5558");
const FARMER: &str = record!("60d591f6-6d84-45d2-9d78-a2ef07a3e403");
const BORROWER: &str = record!("c7b044c3-3cfa-407e-bf20-2875e8e04b7b");
const SMAUG: &str = record!("fc75cfec-e1f6-4cb5-8a3c-2f7b2c39c03f");
const BOOMERANG: &str = record!("dc4a4996-108a-4aac-850f-2d9f76403446");

fn lower(raw: &str) -> Definition {
    match mtg_witness::compile_pinned(raw) {
        mtg_compiler::CompileResult::Lowered { definition } => *definition,
        outcome => panic!("two-part witness did not lower: {outcome:?}"),
    }
}

fn board(records: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for record in records {
        let definition = lower(record);
        if catalog
            .definition_by_oracle_id(&definition.oracle_id)
            .is_none()
        {
            catalog.definitions.push(definition);
        }
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "transform-adventure").step(TurnStep::PrecombatMain)
}

fn lands(mut board: Board, name: &str, count: usize) -> Board {
    for _ in 0..count {
        board = board.permanent_or_hand(name, 0, 0, false);
    }
    board
}

fn view(game: &Game, seat: u8) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(view)) =
        game.observe(PlayerId(seat), Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    view
}

fn row<'a>(view: &'a Observation, oracle_id: &str) -> Option<&'a VisibleObject> {
    view.view.objects.iter().find(|o| o.oracle_id == oracle_id)
}

fn can(decision: &Decision<Rules>, action: Action<Rules>) -> bool {
    decision.index(&Candidate::Action { action }).is_some()
}

fn settle_stack(game: &mut Game) {
    while !game.state.rules.stack.is_empty() {
        Driver::pass(game);
        Driver::request(game, u64::MAX);
    }
}

fn restore(game: &Game) -> Game {
    let snapshot = game.snapshot().unwrap();
    restore_snapshot(game, &snapshot)
}

/// Declare `attackers` against seat 1 and finish combat without blocks.
fn attack(game: &mut Game, attackers: &[ObjectId]) {
    for _ in 0..64 {
        let r = Driver::request(game, u64::MAX);
        if game.state.rules.turn.step == TurnStep::PostcombatMain {
            return;
        }
        let answer = match &r.reason {
            Reason::Attackers => r.attack(attackers.iter().map(|a| (*a, PlayerId(1))).collect()),
            Reason::Blockers => r.block(vec![]),
            Reason::Priority => mtg_witness::temporary::pass(&r),
            other => panic!("unexpected decision {other:?}"),
        };
        game.respond(r.player, r.id, answer).unwrap();
    }
    panic!("combat did not finish");
}

#[test]
fn transform_activation_turns_the_same_permanent_over_once_then_it_attacks() {
    let printed = lower(CAPTIVE);
    assert_eq!(printed.layout, FaceLayout::Transforming);
    assert!(
        printed
            .capabilities
            .contains(&Capability::TransformingDoubleFacedV1)
    );
    assert!(
        printed
            .capabilities
            .contains(&Capability::TransformSourceV1)
    );
    assert_eq!(
        mtg_contracts::kir::definition_tiers(&printed).unwrap(),
        mtg_contracts::kir::Tiers::EXECUTES
    );
    // CR 202.3b, 712.8e: no mana cost, but the front face's mana value.
    let back = printed.back_face.as_ref().unwrap();
    assert_eq!(back.name, "Ulvenwald Abomination");
    assert!(back.characteristics.mana_cost.colored.is_empty());
    assert_eq!(back.characteristics.mana_cost.generic, 0.into());
    assert_eq!(back.characteristics.printed_mana_value(), 2.into());
    assert!(back.characteristics.colors.is_empty());

    let board = lands(
        board(&[CAPTIVE, BOOMERANG]).permanent_or_hand("Ulvenwald Captive", 0, 0, false),
        "Forest",
        14,
    )
    .permanent_or_hand("Boomerang", 0, 0, true)
    .permanent_or_hand("Island", 0, 0, false)
    .permanent_or_hand("Island", 0, 0, false);
    let mut game = Game::new(board.empty_libraries().prepare());
    let captive = Driver::object(&game, 0);
    let life = game.state.rules.players[1].life.clone();
    assert!(
        game.copiable_definition(captive)
            .unwrap()
            .keywords
            .contains(&KeywordAbility::Defender)
    );

    // Two activations; the second resolves first and transforms.
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: captive,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut game, &[1, 2, 3, 4, 5, 6, 7]);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: captive,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut game, &[8, 9, 10, 11, 12, 13, 14]);
    assert_eq!(game.state.rules.stack.len(), 2);
    assert!(game.state.rules.stack.iter().all(|entry| {
        entry.source == Some(captive)
            && entry.program_face() == CardFace::Front
            && entry.source_transforms == 0
    }));
    while game.state.rules.stack.len() == 2 {
        Driver::pass(&mut game);
        Driver::request(&mut game, u64::MAX);
    }
    assert_eq!(game.state.rules.stack.len(), 1);
    assert_eq!(game.current(captive).unwrap().transforms, 1);
    // The remaining activation is still the front face's ability
    // (CR 113.7a) and its transform is ignored (CR 701.27f).
    assert_recoverable((&game).into());
    let restored = restore(&game);
    assert_eq!(restored.state_digest(), game.state_digest());
    settle_stack(&mut game);
    assert_eq!(game.state.rules.stack.len(), 0);

    // CR 712.18: the same object with its back face up.
    assert_eq!(Driver::object(&game, 0), captive);
    let transformed = game.current(captive).unwrap();
    assert_eq!(transformed.transforms, 1);
    assert_eq!(transformed.face(), CardFace::Back);
    assert_eq!(
        game.copiable_definition(captive).unwrap().name,
        "Ulvenwald Abomination"
    );
    let characteristics = game.characteristics(captive).unwrap();
    assert_eq!(characteristics.power, Some(4.into()));
    assert_eq!(characteristics.toughness, Some(6.into()));
    assert_eq!(characteristics.printed_mana_value(), 2.into());
    assert!(characteristics.colors.is_empty());
    assert!(
        !game
            .copiable_definition(captive)
            .unwrap()
            .keywords
            .contains(&KeywordAbility::Defender)
    );
    for seat in [0, 1] {
        let observed = view(&game, seat);
        let faces = row(&observed, &printed.oracle_id)
            .unwrap()
            .faces
            .as_ref()
            .unwrap();
        assert_eq!(faces.layout, FaceLayout::Transforming);
        assert_eq!(faces.front_name, "Ulvenwald Captive");
        assert_eq!(faces.back_name, "Ulvenwald Abomination");
        assert_eq!(faces.active_face, Some(CardFace::Back));
    }
    assert_recoverable((&game).into());

    // The back face has no defender: it attacks for 4.
    attack(&mut game, &[captive]);
    let mut expected = life;
    expected.subtract(&4.into());
    assert_eq!(game.state.rules.players[1].life, expected);

    // CR 400.7, 712.14: a zone change makes a new front-face object.
    Driver::cast(&mut game, CardId(15));
    Driver::pick_object(&mut game, captive);
    Driver::pay(&mut game, &[16, 17]);
    settle_stack(&mut game);
    let returned = Driver::object(&game, 0);
    assert_ne!(returned, captive);
    let object = game.current(returned).unwrap();
    assert_eq!(object.zone, Zone::Hand { owner: PlayerId(0) });
    assert_eq!(object.transforms, 0);
    assert_eq!(
        game.copiable_definition(returned).unwrap().name,
        "Ulvenwald Captive"
    );
    assert_eq!(
        row(&view(&game, 0), &printed.oracle_id)
            .unwrap()
            .faces
            .as_ref()
            .unwrap()
            .active_face,
        Some(CardFace::Front)
    );
    assert!(row(&view(&game, 1), &printed.oracle_id).is_none());
}

#[test]
fn transform_trigger_turns_the_permanent_over_and_the_back_face_attacks() {
    let printed = lower(FARMER);
    let mut game = Game::new(
        board(&[FARMER])
            .permanent_or_hand("Desperate Farmer", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let farmer = Driver::object(&game, 0);
    let bears = Driver::object(&game, 1);
    Driver::cast(&mut game, CardId(2));
    Driver::pick_object(&mut game, bears);
    Driver::pay(&mut game, &[3]);
    settle_stack(&mut game);
    assert_eq!(game.current(farmer).unwrap().transforms, 1);
    assert_eq!(
        game.copiable_definition(farmer).unwrap().name,
        "Depraved Harvester"
    );
    let characteristics = game.characteristics(farmer).unwrap();
    assert_eq!(characteristics.power, Some(4.into()));
    assert_eq!(characteristics.toughness, Some(3.into()));
    assert_eq!(characteristics.printed_mana_value(), 3.into());
    assert_eq!(
        row(&view(&game, 1), &printed.oracle_id)
            .unwrap()
            .faces
            .as_ref()
            .unwrap()
            .active_face,
        Some(CardFace::Back)
    );
    let mut life = game.state.rules.players[0].life.clone();
    attack(&mut game, &[farmer]);
    // Lifelink from the back face (CR 702.15b).
    life.add(&4.into());
    assert_eq!(game.state.rules.players[0].life, life);
    assert_recoverable((&game).into());
}

#[test]
fn adventure_resolves_to_exile_and_its_creature_is_cast_from_exile() {
    let printed = lower(BORROWER);
    assert_eq!(printed.layout, FaceLayout::Adventurer);
    assert!(printed.capabilities.contains(&Capability::AdventurerV1));
    let adventure = printed.back_face.as_ref().unwrap();
    assert_eq!(adventure.name, "Petty Theft");
    assert_eq!(adventure.characteristics.kind, CardKind::Instant);
    assert_eq!(adventure.characteristics.subtypes, ["Adventure"]);
    assert_eq!(adventure.characteristics.colors, [Color::U]);
    assert_eq!(printed.characteristics.colors, [Color::U]);
    assert_eq!(
        mtg_contracts::kir::definition_tiers(&printed).unwrap(),
        mtg_contracts::kir::Tiers::EXECUTES
    );

    let mut game = Game::new(
        lands(
            board(&[BORROWER]).permanent_or_hand("Brazen Borrower", 0, 0, true),
            "Island",
            5,
        )
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .empty_libraries()
        .prepare(),
    );
    let card = Driver::object(&game, 0);
    let bears = Driver::object(&game, 6);
    let decision = Driver::request(&mut game, u64::MAX);
    assert!(can(&decision, Action::Cast { card }));
    assert!(can(&decision, Action::CastBackFace { card }));
    assert!(!can(&decision, Action::PlayLand { object: card }));
    // The adventurer in hand is hidden from the opponent (CR 712.7 analog
    // for a hidden zone: no name or face is published).
    assert!(row(&view(&game, 1), &printed.oracle_id).is_none());
    assert_eq!(
        row(&view(&game, 0), &printed.oracle_id)
            .unwrap()
            .faces
            .as_ref()
            .unwrap()
            .active_face,
        Some(CardFace::Front)
    );

    Driver::action(&mut game, Action::CastBackFace { card });
    // A face-related decision: the target of the Adventure spell.
    let targets = Driver::request(&mut game, u64::MAX);
    assert!(matches!(targets.reason, Reason::Targets { .. }));
    let before = [view(&game, 0), view(&game, 1)];
    let mut game = restore(&game);
    let owner = view(&game, 0);
    let opponent = view(&game, 1);
    assert_eq!(owner, before[0]);
    assert_eq!(opponent, before[1]);
    assert!(opponent.decision.is_none());
    assert!(opponent.decision_context.is_none());
    let source = owner
        .decision_context
        .as_ref()
        .unwrap()
        .source
        .as_ref()
        .unwrap();
    assert_eq!(
        source.text,
        "Return target nonland permanent an opponent controls to its owner's hand."
    );
    // CR 715.3b: on the stack only the Adventure's characteristics exist.
    for observed in [&owner, &opponent] {
        let spell = row(observed, &printed.oracle_id).unwrap();
        assert_eq!(spell.zone, Zone::Stack);
        let faces = spell.faces.as_ref().unwrap();
        assert_eq!(faces.active_face, Some(CardFace::Back));
        assert_eq!(faces.back_name, "Petty Theft");
        let c = spell.characteristics.as_ref().unwrap();
        assert_eq!(c.kind, CardKind::Instant);
        assert_eq!(c.printed_mana_value(), 2.into());
        // CR 715.3b, 201.2: only the Adventure's name.
        assert_eq!(spell.names, Some(vec!["Petty Theft".to_owned()]));
    }
    Driver::pick_object(&mut game, bears);
    Driver::pay(&mut game, &[1, 2]);
    assert_eq!(view(&game, 1).view.stack[0].mana_value, Some(2.into()));
    settle_stack(&mut game);
    assert_eq!(
        game.current(Driver::object(&game, 6)).unwrap().zone,
        Zone::Hand { owner: PlayerId(1) }
    );

    // CR 715.3d: exiled with permission; the opponent sees it on an adventure.
    let exiled = Driver::object(&game, 0);
    let object = game.current(exiled).unwrap();
    assert_eq!(object.zone, Zone::Exile);
    assert_eq!(object.id.face, CardFace::Front);
    assert_eq!(object.adventure_player, Some(PlayerId(0)));
    for seat in [0, 1] {
        let observed = view(&game, seat);
        let faces = row(&observed, &printed.oracle_id)
            .unwrap()
            .faces
            .as_ref()
            .unwrap();
        assert!(faces.on_adventure);
        assert_eq!(faces.active_face, Some(CardFace::Front));
        // CR 715.4: outside the stack, only the normal name.
        assert_eq!(
            row(&observed, &printed.oracle_id).unwrap().names,
            Some(vec!["Brazen Borrower".to_owned()])
        );
    }
    assert_recoverable((&game).into());
    let decision = Driver::request(&mut game, u64::MAX);
    assert!(can(&decision, Action::Cast { card: exiled }));
    assert!(!can(&decision, Action::CastBackFace { card: exiled }));
    Driver::action(&mut game, Action::Cast { card: exiled });
    Driver::pay(&mut game, &[3, 4, 5]);
    settle_stack(&mut game);
    let creature = Driver::object(&game, 0);
    let object = game.current(creature).unwrap();
    assert_eq!(object.zone, Zone::Battlefield);
    assert_eq!(object.adventure_player, None);
    let characteristics = game.characteristics(creature).unwrap();
    assert_eq!(characteristics.kind, CardKind::Creature);
    assert_eq!(characteristics.power, Some(3.into()));
    assert!(game.has_keyword(creature, KeywordAbility::Flying));
    assert_recoverable((&game).into());
}

#[test]
fn adventurer_commander_casts_its_adventure_from_the_command_zone() {
    let printed = lower(SMAUG);
    assert!(printed.characteristics.legendary);
    let source: serde_json::Value = serde_json::from_str(&printed.provenance.source_json).unwrap();
    let facts = mtg_contracts::bulk_catalog::BulkCardFacts::from_source(&source).unwrap();
    assert!(facts.legendary_creature);
    let mut game = Game::new(
        lands(
            board(&[SMAUG])
                .card(
                    "Smaug, the Great Calamity",
                    0,
                    0,
                    Zone::Command { owner: PlayerId(0) },
                )
                .commander(CardId(0)),
            "Mountain",
            5,
        )
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .empty_libraries()
        .prepare(),
    );
    let smaug = Driver::object(&game, 0);
    let decision = Driver::request(&mut game, u64::MAX);
    assert!(can(&decision, Action::CastBackFace { card: smaug }));
    Driver::action(&mut game, Action::CastBackFace { card: smaug });
    let bears = Driver::object(&game, 6);
    Driver::pick_object(&mut game, bears);
    Driver::pay(&mut game, &[1, 2, 3, 4, 5]);
    for _ in 0..16 {
        let r = Driver::request(&mut game, u64::MAX);
        let answer = match &r.reason {
            // CR 903.9a: keep the commander in exile on its adventure.
            Reason::CommanderReturn { .. } => r
                .pick_one(&Candidate::Flag {
                    flag: Flag::Destination,
                })
                .unwrap(),
            Reason::Priority if game.state.rules.stack.is_empty() => break,
            _ => mtg_witness::temporary::pass(&r),
        };
        game.respond(r.player, r.id, answer).unwrap();
    }
    assert_eq!(
        game.current(Driver::object(&game, 6)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(1) }
    );
    let exiled = Driver::object(&game, 0);
    assert_eq!(game.current(exiled).unwrap().zone, Zone::Exile);
    assert_eq!(
        game.current(exiled).unwrap().adventure_player,
        Some(PlayerId(0))
    );
}

const PIGEONS: &str = record!("2d30a634-43c6-4e78-ba10-7ef7ee17ac40");

/// Pair the already lowered Pigeons trigger with a transform back face.
fn delayed_transform_definition() -> Definition {
    crate::pair_faces(
        FaceLayout::Transforming,
        lower(PIGEONS),
        *lower(CAPTIVE).back_face.unwrap(),
    )
}

#[test]
fn delayed_trigger_keeps_the_face_that_created_it() {
    let printed = delayed_transform_definition();
    assert_eq!(printed.layout, FaceLayout::Transforming);
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(printed);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut setup = Board::new(catalog, "delayed-transform")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Carrier Pigeons", 0, 0, true);
    for _ in 0..4 {
        setup = setup.permanent_or_hand("Plains", 0, 0, false);
    }
    let mut game = Game::new(setup.libraries("Plains", 2).prepare());
    let card = Driver::object(&game, 0);
    Driver::action(&mut game, Action::Cast { card });
    Driver::pay(&mut game, &[1, 2, 3, 4]);
    // Resolve the creature spell, then its enters trigger, which creates a
    // delayed trigger for the next turn's upkeep (CR 603.7).
    settle_stack(&mut game);
    let pigeons = Driver::object(&game, 0);
    assert_eq!(game.current(pigeons).unwrap().zone, Zone::Battlefield);
    assert_eq!(game.state.rules.resolution_triggers.len(), 1);
    // Private fixture action: no admitted ability transforms this test-only
    // card. Turn it over before the delayed trigger fires (CR 712.18).
    game.state
        .rules
        .objects
        .get_mut(&pigeons.card)
        .unwrap()
        .transforms = 1;
    assert_eq!(
        game.copiable_definition(pigeons).unwrap().name,
        "Ulvenwald Abomination"
    );
    // Replay cannot reproduce the fixture action; state validation checks
    // the delayed trigger's recorded face and baseline instead.
    game.validate_state().unwrap();
    let hand = |game: &Game| {
        game.state
            .rules
            .objects
            .values()
            .filter(|o| o.zone == Zone::Hand { owner: PlayerId(0) })
            .count()
    };
    let before = hand(&game);
    for _ in 0..64 {
        let r = Driver::request(&mut game, u64::MAX);
        if game.state.rules.turn.number == 2 && game.state.rules.turn.step == TurnStep::Draw {
            break;
        }
        let answer = match &r.reason {
            Reason::Attackers => r.attack(vec![]),
            _ => mtg_witness::temporary::pass(&r),
        };
        game.respond(r.player, r.id, answer).unwrap();
    }
    // CR 113.7a: the front face's delayed draw still resolves for its creator.
    assert_eq!(hand(&game), before + 1);
    game.validate_state().unwrap();
}

/// CR 613.7a,g: Mystic Subdual's removal predates the refreshed timestamp
/// on Ulvenwald Behemoth. Its grant of haste and trample to the enchanted
/// creature therefore survives the removal.
#[test]
fn pre_e2_transform_timestamp_refresh_changes_layer_order() {
    const ODDITY: &str = record!("90379825-1894-4b79-bf72-445175e97ffb");
    const SUBDUAL: &str = record!("fdd423d5-f19b-4bb2-98ca-75cc3c058d32");
    let prepared = lands(
        board(&[ODDITY, SUBDUAL])
            .permanent_or_hand("Ulvenwald Oddity", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Mystic Subdual", 0, 0, true),
        "Island",
        2,
    );
    let mut game = Game::new(
        lands(prepared, "Forest", 7)
            .libraries("Island", 2)
            .prepare(),
    );
    let (source, bears) = (Driver::object(&game, 0), Driver::object(&game, 1));
    let time = |game: &Game, object| game.object_before(object).unwrap().keyword_timestamp;
    Driver::cast(&mut game, CardId(2));
    Driver::pick_object(&mut game, bears);
    Driver::pay(&mut game, &[3, 4]);
    settle_stack(&mut game);
    let aura = Driver::object(&game, 2);
    assert!(time(&game, source) < time(&game, aura));
    assert!(game.current_keywords(bears).is_empty());

    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: source,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut game, &[5, 6, 7, 8, 9, 10, 11]);
    settle_stack(&mut game);
    assert_eq!(game.current(source).unwrap().face(), CardFace::Back);
    assert!(time(&game, source) > time(&game, aura));
    let keywords = game.current_keywords(bears);
    assert!(keywords.contains(&KeywordAbility::Haste));
    assert!(keywords.contains(&KeywordAbility::Trample));
    assert_recoverable((&game).into());
}
