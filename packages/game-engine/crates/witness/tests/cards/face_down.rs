//! Face-down spells and permanents: morph and megamorph (CR 702.37, 708,
//! 116.2b). Witnesses are exact Archive current-cut records.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const AINOK: &str = record!("7a5dae5f-29ab-4996-b236-c754de8769bc");
const CAVERN: &str = record!("3763de30-28e1-4689-a71c-07d2fea3a466");
const AKROMA: &str = record!("2b80faaf-92fd-4fa0-a3f6-8bb263e7ff1d");
const NAMELESS: &str = record!("bd8d0498-53f9-484c-a59a-78daca468859");
const BATTLEGROWTH: &str = record!("650bf82e-7f83-470c-bf4a-34281bfe9341");
const SPHERE: &str = record!("09c96077-3804-4f12-a613-5bebc5e0413f");
const SUBDUE: &str = record!("81bac4b8-277b-415a-9064-a80a68fd7051");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const PRESENCE: &str = record!("ab42398c-f0a1-4b94-ac5f-b8768e1b4e05");
const MANTLE: &str = record!("0cc5aaa1-07bf-4872-ac72-303cef9fb143");

fn lower(raw: &str) -> Definition {
    match mtg_witness::compile_pinned(raw) {
        mtg_compiler::CompileResult::Lowered { definition } => *definition,
        outcome => panic!("morph witness did not lower: {outcome:?}"),
    }
}

fn board() -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for record in [
        HERMIT,
        AINOK,
        CAVERN,
        AKROMA,
        NAMELESS,
        BATTLEGROWTH,
        SPHERE,
        SUBDUE,
        COUNTERSPELL,
        PRESENCE,
        MANTLE,
    ] {
        catalog.definitions.push(lower(record));
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "face-down").step(TurnStep::PrecombatMain)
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

/// The one card of the stack or the one Thelonite Hermit row the viewer
/// sees in `zone`, face down or not.
fn seen(view: &Observation, zone: Zone) -> VisibleObject {
    let rows: Vec<_> = view
        .view
        .objects
        .iter()
        .filter(|o| {
            o.zone == zone
                && (zone == Zone::Stack
                    || o.face_down
                    || o.characteristics
                        .as_ref()
                        .is_some_and(|c| c.subtypes == ["Elf", "Shaman"]))
        })
        .collect();
    assert_eq!(rows.len(), 1, "{zone:?}");
    rows[0].clone()
}

/// CR 708.2a: a 2/2 creature with no name, text, subtypes or mana cost.
fn assert_face_down_characteristics(c: &Characteristics) {
    assert_eq!(c.kind, CardKind::Creature);
    assert!(c.additional_types.is_empty());
    assert!(c.subtypes.is_empty());
    assert!(c.colors.is_empty());
    assert!(!c.legendary);
    assert_eq!(c.printed_mana_value(), 0.into());
    assert_eq!(c.power, Some(2.into()));
    assert_eq!(c.toughness, Some(2.into()));
}

/// Cast card 0 face down from hand with three Forests (cards 2-4) and let
/// it resolve.
fn cast_face_down(game: &mut Game) -> ObjectId {
    let card = Driver::object(game, 0);
    Driver::action(game, Action::CastFaceDown { card });
    Driver::request(game, u64::MAX);
    assert_eq!(
        game.state.rules.stack[0].total_cost,
        ManaCost {
            generic: 3.into(),
            colored: vec![],
        }
    );
    Driver::pay(game, &[2, 3, 4]);
    settle_stack(game);
    Driver::object(game, 0)
}

#[test]
fn a_face_down_spell_is_a_nameless_colorless_2_2_for_three_and_stays_private() {
    let printed = lower(HERMIT);
    let mut game = Game::new(
        lands(
            board()
                .permanent_or_hand("Thelonite Hermit", 0, 0, true)
                .permanent_or_hand("Ainok Survivalist", 0, 0, true),
            "Forest",
            8,
        )
        .empty_libraries()
        .prepare(),
    );
    let hermit = Driver::object(&game, 0);
    let ainok = Driver::object(&game, 1);
    let decision = Driver::request(&mut game, u64::MAX);
    assert!(can(&decision, Action::Cast { card: hermit }));
    assert!(can(&decision, Action::CastFaceDown { card: hermit }));
    assert!(can(&decision, Action::CastFaceDown { card: ainok }));
    // A Forest has no morph ability (CR 702.37d).
    assert!(!can(
        &decision,
        Action::CastFaceDown {
            card: Driver::object(&game, 2)
        }
    ));

    // CR 702.37c, 601.2f: the quote prices the face-down spell, not the card.
    let handle = game.handle_for(PlayerId(0), hermit).unwrap();
    assert_eq!(
        game.quote_face_down_cast_cost(PlayerId(0), &handle)
            .unwrap(),
        ManaCost {
            generic: 3.into(),
            colored: vec![],
        }
    );
    Driver::action(&mut game, Action::CastFaceDown { card: hermit });
    Driver::pay(&mut game, &[2, 3, 4]);
    // CR 708.4: on the stack it is a face-down creature spell.
    let spell = game.state.rules.stack[0].source.unwrap();
    assert!(game.current(spell).unwrap().face_down);
    assert_face_down_characteristics(&game.characteristics(spell).unwrap());
    let opponent = view(&game, 1);
    let row = seen(&opponent, Zone::Stack);
    assert!(row.face_down);
    assert!(row.oracle_id.is_empty());
    assert!(row.faces.is_none());
    assert_face_down_characteristics(row.characteristics.as_ref().unwrap());
    assert_eq!(opponent.view.stack[0].mana_value, None);
    // CR 708.5: its controller may look at it.
    let own = seen(&view(&game, 0), Zone::Stack);
    assert!(own.face_down);
    assert_eq!(own.oracle_id, printed.oracle_id);
    assert_eq!((row.names, own.names), (Some(vec![]), Some(vec![])));
    assert_recoverable((&game).into());
    assert_eq!(restore(&game).state_digest(), game.state_digest());

    settle_stack(&mut game);
    let permanent = Driver::object(&game, 0);
    let object = game.current(permanent).unwrap();
    assert_eq!(object.zone, Zone::Battlefield);
    assert!(object.face_down);
    // No abilities: not an Elf, and the Saproling anthem does not apply.
    assert_face_down_characteristics(&game.characteristics(permanent).unwrap());
    assert!(game.current_keywords(permanent).is_empty());
    assert!(game.state.rules.stack.is_empty());
    let row = seen(&view(&game, 1), Zone::Battlefield);
    assert!(row.face_down && row.oracle_id.is_empty());
    // CR 708.2a, 201.2: no name, for its controller as well; it shares no
    // name with anything and is "not named" every name.
    assert_eq!(row.names, Some(vec![]));
    assert_eq!(seen(&view(&game, 0), Zone::Battlefield).names, Some(vec![]));
    let facts = game.object_facts(object);
    for (name, tri) in [("Thelonite Hermit", query::Tri::No), ("", query::Tri::No)] {
        let atom = kir::Atom::Named { name: name.into() };
        assert_eq!(query::matches_atom(&facts, PlayerId(0), &atom), tri);
    }
    let atom = kir::Atom::NotNamed {
        name: "Thelonite Hermit".into(),
    };
    assert_eq!(
        query::matches_atom(&facts, PlayerId(0), &atom),
        query::Tri::Yes
    );
    game.validate_state().unwrap();
    assert_recoverable((&game).into());
}

#[test]
fn opponents_see_the_same_view_for_two_different_face_down_cards() {
    let views = [
        ["Thelonite Hermit", "Ainok Survivalist"],
        ["Ainok Survivalist", "Thelonite Hermit"],
    ]
    .map(|[first, second]| {
        let mut game = Game::new(
            lands(
                board()
                    .permanent_or_hand(first, 0, 0, true)
                    .permanent_or_hand(second, 0, 0, true),
                "Forest",
                8,
            )
            .empty_libraries()
            .prepare(),
        );
        let card = Driver::object(&game, 0);
        Driver::action(&mut game, Action::CastFaceDown { card });
        Driver::pay(&mut game, &[2, 3, 4]);
        let on_stack = [view(&game, 1), view(&game, 0)];
        settle_stack(&mut game);
        [on_stack, [view(&game, 1), view(&game, 0)]]
    });
    let [hermit, ainok] = &views;
    for step in 0..2 {
        // Opponent observations are identical, permitted history included.
        assert_eq!(hermit[step][0], ainok[step][0]);
        // The controller can tell them apart.
        assert_ne!(hermit[step][1], ainok[step][1]);
    }
}

#[test]
fn turning_face_up_is_a_special_action_that_triggers_and_keeps_the_object() {
    let printed = lower(HERMIT);
    let mut game = Game::new(
        lands(
            board()
                .permanent_or_hand("Thelonite Hermit", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 1, 1, false),
            "Forest",
            8,
        )
        .empty_libraries()
        .prepare(),
    );
    let hermit = cast_face_down(&mut game);
    let decision = Driver::request(&mut game, u64::MAX);
    assert!(can(&decision, Action::TurnFaceUp { object: hermit }));
    // The opponent cannot turn it face up.
    assert!(!can(
        &decision,
        Action::TurnFaceUp {
            object: Driver::object(&game, 1)
        }
    ));
    Driver::action(&mut game, Action::TurnFaceUp { object: hermit });
    // CR 116.2b: no stack object; the controller pays the morph cost.
    assert!(game.state.rules.stack.is_empty());
    let pay = Driver::request(&mut game, u64::MAX);
    let Shape::Pay { cost, .. } = &pay.shape else {
        panic!("expected the morph payment");
    };
    assert_eq!(*cost, printed.face_down.as_ref().unwrap().cost);
    let source = pay
        .index(&Candidate::Action {
            action: Action::ActivateMana {
                object: Driver::object(&game, 5),
            },
        })
        .unwrap();
    game.respond(
        pay.player,
        pay.id,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    )
    .unwrap();
    // Suspended mid-payment: the special action's frame recovers exactly.
    assert_recoverable((&game).into());
    assert_eq!(restore(&game).state_digest(), game.state_digest());
    Driver::pay(&mut game, &[6, 7, 8, 9]);

    // CR 708.8: the same object, with its normal characteristics.
    assert_eq!(Driver::object(&game, 0), hermit);
    let object = game.current(hermit).unwrap();
    assert!(!object.face_down);
    assert_eq!(object.zone, Zone::Battlefield);
    let c = game.characteristics(hermit).unwrap();
    assert_eq!(c.subtypes, ["Elf", "Shaman"]);
    assert_eq!(c.power, Some(1.into()));
    // CR 603.2, 702.37e: its "turned face up" ability triggered.
    assert_eq!(game.state.rules.stack.len(), 1);
    assert_eq!(game.state.rules.stack[0].source, Some(hermit));
    assert_eq!(game.state.rules.priority, PlayerId(0));
    // Everyone sees it now.
    assert!(
        !seen(&view(&game, 1), Zone::Battlefield)
            .oracle_id
            .is_empty()
    );
    settle_stack(&mut game);
    let saprolings: Vec<_> = game
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield && o.controller == PlayerId(0))
        .filter(|o| {
            game.characteristics(o.id)
                .is_ok_and(|c| c.subtypes == ["Saproling"])
        })
        .map(|o| o.id)
        .collect();
    assert_eq!(saprolings.len(), 4);
    for token in saprolings {
        // All Saprolings get +1/+1 now that the Hermit is face up.
        assert_eq!(game.characteristics(token).unwrap().power, Some(2.into()));
    }
    let decision = Driver::request(&mut game, u64::MAX);
    assert!(!can(&decision, Action::TurnFaceUp { object: hermit }));
    game.validate_state().unwrap();
    assert_recoverable((&game).into());
}

#[test]
fn megamorph_turns_face_up_with_a_counter_and_its_trigger_targets() {
    let mut game = Game::new(
        lands(
            board()
                .permanent_or_hand("Ainok Survivalist", 0, 0, true)
                .permanent_or_hand("Glorious Anthem", 1, 1, false),
            "Forest",
            6,
        )
        .empty_libraries()
        .prepare(),
    );
    let ainok = cast_face_down(&mut game);
    let anthem = Driver::object(&game, 1);
    Driver::action(&mut game, Action::TurnFaceUp { object: ainok });
    Driver::pay(&mut game, &[5, 6]);
    // CR 702.37b: the megamorph cost adds a +1/+1 counter.
    let object = game.current(ainok).unwrap();
    assert!(!object.face_down);
    assert_eq!(object.plus_one_counters, 1.into());
    assert!(game.state.rules.history.records.iter().any(|row| {
        matches!(&row.fact, mtg_core::HistoryFact::CountersPlaced { change, route, .. }
            if change.placed_by == [PlayerId(0)] && change.delta() == 1.into()
                && serde_json::to_value(route).unwrap() == "megamorph"
                && matches!(change.holder, CounterHolder::Permanent { object, .. } if object == ainok))
    }));
    let c = game.characteristics(ainok).unwrap();
    assert_eq!((c.power, c.toughness), (Some(3.into()), Some(2.into())));
    assert!(crate::placed_on_creature(&game, 0));
    assert!(!crate::placed_on_creature(&game, 1));
    Driver::pick_object(&mut game, anthem);
    settle_stack(&mut game);
    assert_eq!(
        game.current(Driver::object(&game, 1)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(1) }
    );
    assert_recoverable((&game).into());
}

#[test]
fn a_face_down_permanent_is_revealed_as_it_leaves_the_battlefield() {
    let hermit = lower(HERMIT);
    let ainok = lower(AINOK);
    let mut game = Game::new(
        lands(
            board()
                .permanent_or_hand("Thelonite Hermit", 0, 0, true)
                .permanent_or_hand("Ainok Survivalist", 0, 0, true),
            "Forest",
            6,
        )
        .permanent_or_hand("Unsummon", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Lightning Bolt", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, false)
        .empty_libraries()
        .prepare(),
    );
    let face_down = cast_face_down(&mut game);
    // CR 708.9: bounced to its owner's hand, it is revealed to everyone.
    Driver::cast(&mut game, CardId(8));
    Driver::pick_object(&mut game, face_down);
    Driver::pay(&mut game, &[9]);
    settle_stack(&mut game);
    let returned = game.current(Driver::object(&game, 0)).unwrap();
    assert_eq!(returned.zone, Zone::Hand { owner: PlayerId(0) });
    assert!(!returned.face_down);
    assert!(
        view(&game, 1)
            .view
            .known_searched_hand
            .contains(&(PlayerId(0), hermit.oracle_id.clone()))
    );
    assert_recoverable((&game).into());

    // CR 708.9: dying, it is revealed in its owner's graveyard.
    let card = Driver::object(&game, 1);
    Driver::action(&mut game, Action::CastFaceDown { card });
    Driver::pay(&mut game, &[5, 6, 7]);
    settle_stack(&mut game);
    let target = Driver::object(&game, 1);
    assert!(game.current(target).unwrap().face_down);
    Driver::cast(&mut game, CardId(10));
    Driver::pick_object(&mut game, target);
    Driver::pay(&mut game, &[11]);
    settle_stack(&mut game);
    let dead = Driver::object(&game, 1);
    assert_eq!(
        game.current(dead).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
    let row = view(&game, 1)
        .view
        .objects
        .into_iter()
        .find(|o| {
            o.zone == Zone::Graveyard { owner: PlayerId(0) } && o.oracle_id == ainok.oracle_id
        })
        .unwrap();
    assert!(!row.face_down);
    assert_eq!(row.names, Some(vec!["Ainok Survivalist".to_owned()]));
    game.validate_state().unwrap();
}

#[test]
fn a_land_with_morph_is_cast_as_a_creature_and_turns_face_up_into_a_land() {
    let mut game = Game::new(
        lands(
            board()
                .permanent_or_hand("Zoetic Cavern", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 1, 1, false),
            "Forest",
            5,
        )
        .empty_libraries()
        .prepare(),
    );
    let decision = Driver::request(&mut game, u64::MAX);
    let cavern = Driver::object(&game, 0);
    assert!(can(&decision, Action::PlayLand { object: cavern }));
    assert!(!can(&decision, Action::Cast { card: cavern }));
    let cavern = cast_face_down(&mut game);
    assert_face_down_characteristics(&game.characteristics(cavern).unwrap());
    // A face-down permanent has no mana abilities.
    let decision = Driver::request(&mut game, u64::MAX);
    assert!(!can(&decision, Action::ActivateMana { object: cavern }));
    // Turning it face up is not a land play.
    let played = game.state.rules.turn.lands_played;
    Driver::action(&mut game, Action::TurnFaceUp { object: cavern });
    Driver::pay(&mut game, &[5, 6]);
    assert_eq!(game.state.rules.turn.lands_played, played);
    let c = game.characteristics(cavern).unwrap();
    assert_eq!(c.kind, CardKind::Land);
    assert!(!c.has_type(CardKind::Creature));
    let decision = Driver::request(&mut game, u64::MAX);
    assert!(can(&decision, Action::ActivateMana { object: cavern }));
    game.validate_state().unwrap();
    assert_recoverable((&game).into());
}

#[test]
fn a_face_down_legend_has_no_face_up_abilities_or_supertypes() {
    let mut game = Game::new(
        lands(
            board().permanent_or_hand("Akroma, Angel of Fury", 0, 0, true),
            "Mountain",
            9,
        )
        .empty_libraries()
        .prepare(),
    );
    let akroma = cast_face_down(&mut game);
    // Not legendary, no flying, trample or protection, no pump ability.
    assert_face_down_characteristics(&game.characteristics(akroma).unwrap());
    assert!(game.current_keywords(akroma).is_empty());
    let decision = Driver::request(&mut game, u64::MAX);
    assert!(!can(
        &decision,
        Action::ActivateAbility {
            object: akroma,
            ability: ActivatedAbilityIdentity::Printed { index: 0 }
        }
    ));
    assert!(can(&decision, Action::TurnFaceUp { object: akroma }));
    Driver::action(&mut game, Action::TurnFaceUp { object: akroma });
    Driver::pay(&mut game, &[1, 5, 6, 7, 8, 9]);
    let c = game.characteristics(akroma).unwrap();
    assert!(c.legendary);
    assert!(game.has_keyword(akroma, KeywordAbility::Flying));
    assert_recoverable((&game).into());
}

#[test]
fn a_reversed_face_down_cast_returns_the_card_unrevealed() {
    let mut game = Game::new(
        lands(
            board().permanent_or_hand("Thelonite Hermit", 0, 0, true),
            "Forest",
            2,
        )
        .empty_libraries()
        .prepare(),
    );
    let before = view(&game, 1);
    let card = Driver::object(&game, 0);
    Driver::action(&mut game, Action::CastFaceDown { card });
    // Two Forests cannot pay {3}: the attempt is reversed (CR 734.1).
    Driver::pay(&mut game, &[1, 2]);
    assert!(game.state.rules.stack.is_empty());
    let object = game.current(Driver::object(&game, 0)).unwrap();
    assert_eq!(object.zone, Zone::Hand { owner: PlayerId(0) });
    assert!(!object.face_down);
    let after = view(&game, 1);
    assert!(after.view.known_searched_hand.is_empty());
    assert_eq!(after.view.objects, before.view.objects);
    game.validate_state().unwrap();
    assert_recoverable((&game).into());
}

/// CR 601.2f, 702.37c: Develop casts face down only at the rules quote,
/// {3} plus increases such as Sphere of Resistance's.
#[test]
fn the_simulator_casts_face_down_only_at_the_quoted_cost() {
    use mtg_sim::policy::{Policy, Strategy};
    for taxed in [false, true] {
        let mut board = lands(
            board().permanent_or_hand("Thelonite Hermit", 0, 0, true),
            "Forest",
            3,
        );
        if taxed {
            board = board.permanent_or_hand("Sphere of Resistance", 1, 1, false);
        }
        let mut game = Game::new(board.empty_libraries().prepare());
        Driver::request(&mut game, u64::MAX);
        let o = view(&game, 0);
        let d = o.decision.as_ref().unwrap();
        let card = game
            .handle_for(PlayerId(0), Driver::object(&game, 0))
            .unwrap();
        let cost = game.quote_face_down_cast_cost(PlayerId(0), &card).unwrap();
        assert_eq!(cost.generic, (3 + i64::from(taxed)).into());
        let expected = if taxed {
            Action::Pass
        } else {
            Action::CastFaceDown { card }
        };
        let mut strategy = Strategy::new(&game.prepared.catalog, Policy::Develop, [0; 4]);
        assert_eq!(
            strategy.choose_with_game(&o, &game).unwrap(),
            d.pick_one(&Candidate::Action { action: expected }).unwrap()
        );
    }
}

/// CR 708.5, 903.10a: the public commander-damage tally would identify a
/// commander cast face down from a hand, so that cast is not offered; from
/// the command zone, which card left is already public.
#[test]
fn a_commander_is_cast_face_down_only_from_the_command_zone() {
    for zone in [
        Zone::Hand { owner: PlayerId(0) },
        Zone::Command { owner: PlayerId(0) },
    ] {
        let mut game = Game::new(
            lands(
                board()
                    .card("Akroma, Angel of Fury", 0, 0, zone)
                    .commander(CardId(0)),
                "Mountain",
                3,
            )
            .empty_libraries()
            .prepare(),
        );
        let akroma = Driver::object(&game, 0);
        let decision = Driver::request(&mut game, u64::MAX);
        let offered = can(&decision, Action::CastFaceDown { card: akroma });
        assert_eq!(offered, matches!(zone, Zone::Command { .. }), "{zone:?}");
        let handle = game.handle_for(PlayerId(0), akroma).unwrap();
        let quote = game.quote_face_down_cast_cost(PlayerId(0), &handle);
        if offered {
            assert_eq!(quote.unwrap().generic, 3.into());
        } else {
            assert!(quote.unwrap_err().contains("commander from a hand"));
        }
    }
}
