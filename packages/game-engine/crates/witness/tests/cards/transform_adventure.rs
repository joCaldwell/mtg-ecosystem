//! Transforming double-faced cards (CR 202.3b, 400.7, 701.27, 712.2,
//! 712.6, 712.11, 712.15) and adventurers (CR 716).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

use mtg_witness::record;

const CAPTIVE: &str = record!("0272ca81-e727-4f4b-b06e-072d70bb5558");
const FARMER: &str = record!("60d591f6-6d84-45d2-9d78-a2ef07a3e403");
const BORROWER: &str = record!("c7b044c3-3cfa-407e-bf20-2875e8e04b7b");
const SMAUG: &str = record!("fc75cfec-e1f6-4cb5-8a3c-2f7b2c39c03f");
const BOOMERANG: &str = record!("dc4a4996-108a-4aac-850f-2d9f76403446");

fn board(records: &[&str]) -> Board {
    let catalog =
        mtg_witness::catalog_defs(records.iter().copied().map(mtg_witness::lower).filter(
            |definition| {
                FixtureCatalog::Witness
                    .get()
                    .definition_by_oracle_id(&definition.oracle_id)
                    .is_none()
            },
        ));
    Board::from_catalog(catalog, "transform-adventure")
}

fn lands(mut board: Board, name: &str, count: usize) -> Board {
    board = board.battlefield_n(0, name, count);
    board
}

fn row<'a>(view: &'a Observation, oracle_id: &str) -> Option<&'a VisibleObject> {
    view.view.objects.iter().find(|o| o.oracle_id == oracle_id)
}

fn can(decision: &Decision<Rules>, action: Action<Rules>) -> bool {
    decision.index(&Candidate::Action { action }).is_some()
}

/// Declare `attackers` against seat 1 and finish combat without blocks.
fn attack(game: &mut Game, attackers: &[ObjectId]) {
    for _ in 0..64 {
        let r = game.req();
        if game.state.rules.turn.step == TurnStep::PostcombatMain {
            return;
        }
        let answer = match &r.reason {
            Reason::Attackers => r.attack(attackers.iter().map(|a| (*a, PlayerId(1))).collect()),
            Reason::Blockers => r.block(vec![]),
            Reason::Priority => default_answer(&r),
            other => panic!("unexpected decision {other:?}"),
        };
        game.reply(&r, answer);
    }
    panic!("combat did not finish");
}

#[test]
fn transform_activation_turns_the_same_permanent_over_once_then_it_attacks() {
    let printed = mtg_witness::lower(CAPTIVE);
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
    // CR 202.3b, 712.6d: no mana cost, but the front face's mana value.
    let back = printed.back_face.as_ref().unwrap();
    assert_eq!(back.name, "Ulvenwald Abomination");
    assert!(back.characteristics.mana_cost.colored.is_empty());
    assert_eq!(back.characteristics.mana_cost.generic, 0.into());
    assert_eq!(back.characteristics.printed_mana_value(), 2.into());
    assert!(back.characteristics.colors.is_empty());

    let board = lands(
        board(&[CAPTIVE, BOOMERANG]).battlefield(0, "Ulvenwald Captive"),
        "Forest",
        14,
    )
    .hand(0, "Boomerang")
    .battlefield(0, "Island")
    .battlefield(0, "Island");
    let mut game = Game::new(board.empty_libraries().prepare());
    let captive = game.obj(0);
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
        game.req();
    }
    assert_eq!(game.state.rules.stack.len(), 1);
    assert_eq!(game.current(captive).unwrap().transforms, 1);
    // The remaining activation is still the front face's ability
    // (CR 113.7a) and its transform is ignored (CR 701.27g).
    assert_recoverable((&game).into());
    let restored = restore_snapshot(&game, &game.snapshot().unwrap());
    assert_eq!(restored.state_digest(), game.state_digest());
    game.settle_stack();
    assert_eq!(game.state.rules.stack.len(), 0);

    // CR 712.15: the same object with its back face up.
    assert_eq!(game.obj(0), captive);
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
        let observed = game.observe_seat(seat);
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

    // CR 400.7, 712.11: a zone change makes a new front-face object.
    game.play_spell(15)
        .target_obj(captive)
        .pay(&[16, 17])
        .to_priority();
    game.settle_stack();
    let returned = game.obj(0);
    assert_ne!(returned, captive);
    let object = game.current(returned).unwrap();
    assert_eq!(object.zone, Zone::Hand { owner: PlayerId(0) });
    assert_eq!(object.transforms, 0);
    assert_eq!(
        game.copiable_definition(returned).unwrap().name,
        "Ulvenwald Captive"
    );
    assert_eq!(
        row(&game.observe_seat(0), &printed.oracle_id)
            .unwrap()
            .faces
            .as_ref()
            .unwrap()
            .active_face,
        Some(CardFace::Front)
    );
    assert!(row(&game.observe_seat(1), &printed.oracle_id).is_none());
}

#[test]
fn transform_trigger_turns_the_permanent_over_and_the_back_face_attacks() {
    let printed = mtg_witness::lower(FARMER);
    let mut game = Game::new(
        board(&[FARMER])
            .battlefield(0, "Desperate Farmer")
            .battlefield(0, "Grizzly Bears")
            .hand(0, "Lightning Bolt")
            .battlefield(0, "Mountain")
            .empty_libraries()
            .prepare(),
    );
    let farmer = game.obj(0);
    let bears = game.obj(1);
    game.play_spell(2).target_obj(bears).pay(&[3]).to_priority();
    game.settle_stack();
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
        row(&game.observe_seat(1), &printed.oracle_id)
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
    let printed = mtg_witness::lower(BORROWER);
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
        lands(board(&[BORROWER]).hand(0, "Brazen Borrower"), "Island", 5)
            .battlefield(1, "Grizzly Bears")
            .empty_libraries()
            .prepare(),
    );
    let card = game.obj(0);
    let bears = game.obj(6);
    let decision = game.req();
    assert!(can(&decision, Action::Cast { card }));
    assert!(can(&decision, Action::CastBackFace { card }));
    assert!(!can(&decision, Action::PlayLand { object: card }));
    // The adventurer in hand is hidden from the opponent (CR 712.5 analog
    // for a hidden zone: no name or face is published).
    assert!(row(&game.observe_seat(1), &printed.oracle_id).is_none());
    assert_eq!(
        row(&game.observe_seat(0), &printed.oracle_id)
            .unwrap()
            .faces
            .as_ref()
            .unwrap()
            .active_face,
        Some(CardFace::Front)
    );

    Driver::action(&mut game, Action::CastBackFace { card });
    // A face-related decision: the target of the Adventure spell.
    let targets = game.req();
    assert!(matches!(targets.reason, Reason::Targets { .. }));
    let before = [game.observe_seat(0), game.observe_seat(1)];
    let mut game = restore_snapshot(&game, &game.snapshot().unwrap());
    let owner = game.observe_seat(0);
    let opponent = game.observe_seat(1);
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
    // CR 716.3b: on the stack only the Adventure's characteristics exist.
    for observed in [&owner, &opponent] {
        let spell = row(observed, &printed.oracle_id).unwrap();
        assert_eq!(spell.zone, Zone::Stack);
        let faces = spell.faces.as_ref().unwrap();
        assert_eq!(faces.active_face, Some(CardFace::Back));
        assert_eq!(faces.back_name, "Petty Theft");
        let c = spell.characteristics.as_ref().unwrap();
        assert_eq!(c.kind, CardKind::Instant);
        assert_eq!(c.printed_mana_value(), 2.into());
        // CR 716.3b, 201.2: only the Adventure's name.
        assert_eq!(spell.names, Some(vec!["Petty Theft".to_owned()]));
    }
    Driver::pick_object(&mut game, bears);
    Driver::pay(&mut game, &[1, 2]);
    assert_eq!(
        game.observe_seat(1).view.stack[0].mana_value,
        Some(2.into())
    );
    game.settle_stack();
    assert_eq!(
        game.current(game.obj(6)).unwrap().zone,
        Zone::Hand { owner: PlayerId(1) }
    );

    // CR 716.3d: exiled with permission; the opponent sees it on an adventure.
    let exiled = game.obj(0);
    let object = game.current(exiled).unwrap();
    assert_eq!(object.zone, Zone::Exile);
    assert_eq!(object.id.face, CardFace::Front);
    assert_eq!(object.adventure_player, Some(PlayerId(0)));
    for seat in [0, 1] {
        let observed = game.observe_seat(seat);
        let faces = row(&observed, &printed.oracle_id)
            .unwrap()
            .faces
            .as_ref()
            .unwrap();
        assert!(faces.on_adventure);
        assert_eq!(faces.active_face, Some(CardFace::Front));
        // CR 716.4: outside the stack, only the normal name.
        assert_eq!(
            row(&observed, &printed.oracle_id).unwrap().names,
            Some(vec!["Brazen Borrower".to_owned()])
        );
    }
    assert_recoverable((&game).into());
    let decision = game.req();
    assert!(can(&decision, Action::Cast { card: exiled }));
    assert!(!can(&decision, Action::CastBackFace { card: exiled }));
    Driver::action(&mut game, Action::Cast { card: exiled });
    Driver::pay(&mut game, &[3, 4, 5]);
    game.settle_stack();
    let creature = game.obj(0);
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
    let printed = mtg_witness::lower(SMAUG);
    assert!(printed.characteristics.legendary);
    let source: serde_json::Value = serde_json::from_str(&printed.provenance.source_json).unwrap();
    let facts = mtg_contracts::bulk_catalog::BulkCardFacts::from_source(&source).unwrap();
    assert!(facts.commander);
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
        .battlefield(1, "Grizzly Bears")
        .empty_libraries()
        .prepare(),
    );
    let smaug = game.obj(0);
    let decision = game.req();
    assert!(can(&decision, Action::CastBackFace { card: smaug }));
    Driver::action(&mut game, Action::CastBackFace { card: smaug });
    let bears = game.obj(6);
    Driver::pick_object(&mut game, bears);
    Driver::pay(&mut game, &[1, 2, 3, 4, 5]);
    for _ in 0..16 {
        let r = game.req();
        let answer = match &r.reason {
            // CR 903.9a: keep the commander in exile on its adventure.
            Reason::CommanderReturn { .. } => r
                .pick_one(&Candidate::Flag {
                    flag: Flag::Destination,
                })
                .unwrap(),
            Reason::Priority if game.state.rules.stack.is_empty() => break,
            _ => default_answer(&r),
        };
        game.reply(&r, answer);
    }
    assert_eq!(
        game.current(game.obj(6)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(1) }
    );
    let exiled = game.obj(0);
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
        mtg_witness::lower(PIGEONS),
        *mtg_witness::lower(CAPTIVE).back_face.unwrap(),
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
    let setup = Board::from_catalog(catalog, "delayed-transform")
        .hand(0, "Carrier Pigeons")
        .battlefield_n(0, "Plains", 4);
    let mut game = Game::new(setup.libraries("Plains", 2).prepare());
    let card = game.obj(0);
    Driver::action(&mut game, Action::Cast { card });
    Driver::pay(&mut game, &[1, 2, 3, 4]);
    // Resolve the creature spell, then its enters trigger, which creates a
    // delayed trigger for the next turn's upkeep (CR 603.7).
    game.settle_stack();
    let pigeons = game.obj(0);
    assert_eq!(game.current(pigeons).unwrap().zone, Zone::Battlefield);
    assert_eq!(game.state.rules.resolution_triggers.len(), 1);
    // Private fixture action: no admitted ability transforms this test-only
    // card. Turn it over before the delayed trigger fires (CR 712.15).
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
        let r = game.req();
        if game.state.rules.turn.number == 2 && game.state.rules.turn.step == TurnStep::Draw {
            break;
        }
        let answer = match &r.reason {
            Reason::Attackers => r.attack(vec![]),
            _ => default_answer(&r),
        };
        game.reply(&r, answer);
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
            .battlefield(0, "Ulvenwald Oddity")
            .battlefield(0, "Grizzly Bears")
            .hand(0, "Mystic Subdual"),
        "Island",
        2,
    );
    let mut game = Game::new(
        lands(prepared, "Forest", 7)
            .libraries("Island", 2)
            .prepare(),
    );
    let (source, bears) = (game.obj(0), game.obj(1));
    let time = |game: &Game, object| game.object_before(object).unwrap().keyword_timestamp;
    game.play_spell(2)
        .target_obj(bears)
        .pay(&[3, 4])
        .to_priority();
    game.settle_stack();
    let aura = game.obj(2);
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
    game.settle_stack();
    assert_eq!(game.current(source).unwrap().face(), CardFace::Back);
    assert!(time(&game, source) > time(&game, aura));
    let keywords = game.current_keywords(bears);
    assert!(keywords.contains(&KeywordAbility::Haste));
    assert!(keywords.contains(&KeywordAbility::Trample));
    assert_recoverable((&game).into());
}
