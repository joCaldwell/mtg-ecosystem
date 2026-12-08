//! CR 202.3, 400.7, 712.6–8, 712.11–14, 903.4d.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const PATHWAY: &str = record!("1c633e02-95ef-445e-b4e0-fbfbc5ed9cc9");
const BOOMERANG: &str = record!("dc4a4996-108a-4aac-850f-2d9f76403446");
const BEARS: &str =
    include_str!("../../../../tests/fixtures/cards/14c8f55d-d177-4c25-a931-ebeb9e6062a0.json");
const STONE_RAIN: &str = record!("6e880df6-fc00-43d2-a9c8-f575f40b78c6");

fn lower(raw: &str) -> Definition {
    match mtg_witness::compile_pinned(raw) {
        mtg_compiler::CompileResult::Lowered { definition } => *definition,
        outcome => panic!("modal witness did not lower: {outcome:?}"),
    }
}

fn board(records: &[&str]) -> Board {
    modal_board(records.iter().map(|raw| lower(raw)))
}

fn modal_board(definitions: impl IntoIterator<Item = Definition>) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for definition in definitions {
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
    Board::new(catalog, "modal-double-faced").step(TurnStep::PrecombatMain)
}

fn view(game: &Game, seat: u8) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(view)) =
        game.observe(PlayerId(seat), Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    view
}

fn can(decision: &Decision<Rules>, action: Action<Rules>) -> bool {
    decision.index(&Candidate::Action { action }).is_some()
}

/// The names of each row `seat` sees in `zone`.
fn names_in(game: &Game, seat: u8, zone: Zone) -> Vec<Vec<String>> {
    view(game, seat)
        .view
        .objects
        .into_iter()
        .filter(|o| o.zone == zone)
        .map(|o| o.names.expect("a published row answers its names"))
        .collect()
}

fn settle_stack(game: &mut Game) {
    while !game.state.rules.stack.is_empty() {
        Driver::pass(game);
        Driver::request(game, u64::MAX);
    }
}

#[test]
fn modal_double_faced_land_choice_uses_one_land_play_and_resets_on_bounce() {
    let printed = lower(PATHWAY);
    assert_eq!(printed.characteristics.color_identity, [Color::B, Color::W]);
    let back = printed.back_face.as_ref().unwrap();
    assert_eq!(back.characteristics.color_identity, [Color::B, Color::W]);
    assert_eq!(
        mtg_contracts::kir::definition_tiers(&printed).unwrap(),
        mtg_contracts::kir::Tiers::EXECUTES
    );
    let mut game = Game::new(
        board(&[PATHWAY, BOOMERANG])
            .permanent_or_hand("Brightclimb Pathway", 0, 0, true)
            .permanent_or_hand("Boomerang", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let hand = Driver::object(&game, 0);
    let decision = Driver::request(&mut game, 1);
    assert!(can(&decision, Action::PlayLand { object: hand }));
    assert!(can(&decision, Action::PlayLandBackFace { object: hand }));
    assert!(!can(&decision, Action::CastBackFace { card: hand }));
    let mine = view(&game, 0);
    let hand_row = mine
        .view
        .objects
        .iter()
        .find(|o| o.oracle_id == printed.oracle_id)
        .unwrap();
    let faces = hand_row.faces.as_ref().unwrap();
    assert_eq!(faces.front_name, "Brightclimb Pathway");
    assert_eq!(faces.back_name, "Grimclimb Pathway");
    assert_eq!(faces.active_face, Some(CardFace::Front));
    let public = view(&game, 1);
    assert!(
        public
            .view
            .objects
            .iter()
            .all(|o| o.oracle_id != printed.oracle_id)
    );
    assert!(public.decision.is_none());

    // Choose through the public decision's local index.
    let allowed = mine.decision.as_ref().unwrap();
    let answer = allowed
        .pick_one(&Candidate::Action {
            action: Action::PlayLandBackFace {
                object: hand_row.handle.clone(),
            },
        })
        .unwrap();
    let response =
        game.check_player_response(PlayerId(0), allowed.id.clone(), answer, Budget::unlimited());
    let QueryResult::Complete(QueryValue::Validated(receipt)) = response else {
        panic!("back-face land choice did not validate");
    };
    game.submit(receipt).unwrap();
    Driver::request(&mut game, 1);
    let land = Driver::object(&game, 0);
    assert_ne!(land, hand);
    assert_eq!(land.face, CardFace::Back);
    assert_eq!(
        game.copiable_definition(land).unwrap().name,
        "Grimclimb Pathway"
    );
    assert_eq!(game.mana_abilities(land).unwrap(), [Color::B]);
    assert_eq!(game.turn().lands_played, 1);
    let visible = view(&game, 1);
    let row = visible
        .view
        .objects
        .iter()
        .find(|o| o.oracle_id == printed.oracle_id)
        .unwrap();
    assert_eq!(
        row.faces.as_ref().unwrap().active_face,
        Some(CardFace::Back)
    );
    assert_eq!(
        row.characteristics.as_ref().unwrap().printed_mana_value(),
        0.into()
    );
    assert_recoverable((&game).into());

    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, land);
    Driver::pay(&mut game, &[2, 3]);
    settle_stack(&mut game);
    let returned = Driver::object(&game, 0);
    assert_eq!(returned.face, CardFace::Front);
    assert_eq!(
        game.current(returned).unwrap().zone,
        Zone::Hand { owner: PlayerId(0) }
    );
    let decision = Driver::request(&mut game, 1);
    assert!(!can(&decision, Action::PlayLand { object: returned }));
    assert!(!can(
        &decision,
        Action::PlayLandBackFace { object: returned }
    ));
    assert!(
        view(&game, 1)
            .view
            .objects
            .iter()
            .all(|o| o.oracle_id != printed.oracle_id)
    );
}

/// Pair two checked spells to exercise choosing a face in a private scenario.
fn dual_spell_definition(back: &str) -> Definition {
    crate::pair_faces(FaceLayout::ModalDoubleFaced, lower(STONE_RAIN), lower(back))
}

#[test]
fn modal_double_faced_cast_choice_uses_the_selected_spell_and_cost() {
    let mut game = Game::new(
        modal_board([dual_spell_definition(BOOMERANG)])
            .step(TurnStep::Upkeep)
            .permanent_or_hand("Stone Rain", 0, 0, true)
            .permanent_or_hand("Forest", 1, 1, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let hand = Driver::object(&game, 0);
    let front = game.copiable_definition(hand).unwrap();
    assert_eq!(front.characteristics.printed_mana_value(), 3.into());
    let priority = Driver::request(&mut game, 1);
    assert!(!can(&priority, Action::Cast { card: hand }));
    assert!(can(&priority, Action::CastBackFace { card: hand }));

    Driver::action(&mut game, Action::CastBackFace { card: hand });
    let target = Driver::object(&game, 1);
    Driver::pick_object(&mut game, target);
    let payment = Driver::request(&mut game, 1);
    let Shape::Pay { cost, .. } = payment.shape else {
        panic!("expected back-face payment");
    };
    assert_eq!(cost.generic, 0.into());
    assert_eq!(cost.colored, [Color::U, Color::U]);
    assert_eq!(
        game.state.rules.stack[0].source.unwrap().face,
        CardFace::Back
    );
    assert_eq!(view(&game, 1).view.stack[0].mana_value, Some(2.into()));
    assert_recoverable((&game).into());

    // Reversing this cast restores the same hidden front incarnation.
    let mut reversed = game.fork();
    Driver::answer(
        &mut reversed,
        1,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    Driver::request(&mut reversed, 1);
    assert_eq!(Driver::object(&reversed, 0), hand);
    assert!(view(&reversed, 1).view.stack.is_empty());

    Driver::pay(&mut game, &[2, 3]);
    settle_stack(&mut game);
    let card = Driver::object(&game, 0);
    assert_eq!(card.face, CardFace::Front);
    assert_eq!(
        game.current(card).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
    assert_eq!(
        game.characteristics(card).unwrap().printed_mana_value(),
        3.into()
    );
    assert_eq!(
        game.current(Driver::object(&game, 1)).unwrap().zone,
        Zone::Hand { owner: PlayerId(1) }
    );
}

#[test]
fn modal_double_faced_permanent_spell_enters_with_the_cast_face() {
    let mut game = Game::new(
        modal_board([dual_spell_definition(BEARS)])
            .permanent_or_hand("Stone Rain", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let card = Driver::object(&game, 0);
    let priority = Driver::request(&mut game, 1);
    assert!(can(&priority, Action::Cast { card }));
    assert!(can(&priority, Action::CastBackFace { card }));
    // CR 712.8a: in the hand it has only its front face's name. CR 402.3:
    // the opponent is shown no row for it at all.
    assert_eq!(
        names_in(&game, 0, Zone::Hand { owner: PlayerId(0) }),
        [vec!["Stone Rain"]]
    );
    assert!(names_in(&game, 1, Zone::Hand { owner: PlayerId(0) }).is_empty());
    Driver::action(&mut game, Action::CastBackFace { card });
    Driver::pay(&mut game, &[1, 2]);
    // CR 712.8d: on the stack, the name of the face that is up.
    for seat in [0, 1] {
        assert_eq!(names_in(&game, seat, Zone::Stack), [vec!["Grizzly Bears"]]);
    }
    settle_stack(&mut game);
    let permanent = Driver::object(&game, 0);
    assert_eq!(permanent.face, CardFace::Back);
    assert_eq!(game.current(permanent).unwrap().zone, Zone::Battlefield);
    assert_eq!(
        game.copiable_definition(permanent).unwrap().name,
        "Grizzly Bears"
    );
    // CR 712.8e: on the battlefield too.
    assert!(
        names_in(&game, 1, Zone::Battlefield)
            .iter()
            .any(|names| names == &["Grizzly Bears"])
    );
    let facts = game.object_facts(game.current(permanent).unwrap());
    let front = kir::Atom::Named {
        name: "Stone Rain".into(),
    };
    assert_eq!(
        query::matches_atom(&facts, PlayerId(0), &front),
        query::Tri::No
    );
    let characteristics = game.characteristics(permanent).unwrap();
    assert_eq!(characteristics.kind, CardKind::Creature);
    assert_eq!(characteristics.power, Some(2.into()));
    assert_eq!(characteristics.toughness, Some(2.into()));
    assert_recoverable((&game).into());
}
