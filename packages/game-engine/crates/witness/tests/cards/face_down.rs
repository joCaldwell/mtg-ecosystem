//! Face-down spells and permanents: morph and megamorph (CR 702.37, 708,
//! 116.2b). Witnesses are exact Archive current-cut records.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Scope, StaticRule};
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
fn morph_and_megamorph_lower_to_face_down_casts() {
    let hermit = lower(HERMIT);
    assert_eq!(
        hermit.face_down,
        Some(FaceDownCast {
            kind: FaceDownKind::Morph,
            cost: ManaCost {
                generic: 3.into(),
                colored: vec![Color::G, Color::G],
            },
        })
    );
    assert!(hermit.capabilities.contains(&Capability::FaceDownCastV1));
    assert_eq!(
        hermit.triggered[0].condition.pattern(),
        &mtg_contracts::kir::EventPattern::self_turned_face_up()
    );
    assert_eq!(
        mtg_contracts::kir::definition_tiers(&hermit).unwrap(),
        mtg_contracts::kir::Tiers::EXECUTES
    );
    let ainok = lower(AINOK);
    assert_eq!(ainok.face_down.unwrap().kind, FaceDownKind::Megamorph);
    // A land card with morph is cast face down as a creature spell.
    let cavern = lower(CAVERN);
    assert_eq!(cavern.characteristics.kind, CardKind::Land);
    assert!(cavern.spell.is_none());
    assert!(cavern.face_down.is_some());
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
fn decision_labels_hide_either_face_down_counterspell_target() {
    let views = ["Thelonite Hermit", "Ainok Survivalist"].map(|name| {
        let mut game = Game::new(
            lands(
                board()
                    .permanent_or_hand(name, 0, 0, true)
                    .permanent_or_hand("Counterspell", 1, 1, true)
                    .permanent_or_hand("Island", 1, 1, false)
                    .permanent_or_hand("Island", 1, 1, false),
                "Forest",
                3,
            )
            .empty_libraries()
            .prepare(),
        );
        let card = Driver::object(&game, 0);
        Driver::action(&mut game, Action::CastFaceDown { card });
        Driver::pay(&mut game, &[4, 5, 6]);
        Driver::pass(&mut game);
        Driver::cast(&mut game, CardId(1));
        let choice = Driver::request(&mut game, 1);
        let [candidate @ Candidate::Stack { .. }] = choice.candidates.as_slice() else {
            panic!("{choice:?}");
        };
        let seen = view(&game, 1);
        let public = seen.decision.as_ref().unwrap();
        assert!(matches!(
            public.candidates.as_slice(),
            [Candidate::Stack { .. }]
        ));
        let [label] = seen
            .decision_context
            .as_ref()
            .unwrap()
            .candidates
            .as_slice()
        else {
            panic!("expected a label for the sole target");
        };
        assert_eq!(label.text, "Face-down spell");
        assert_eq!(label.source, None);
        assert_recoverable((&game).into());
        game = restore(&game);
        assert_eq!(view(&game, 1), seen);
        assert_eq!(Driver::request(&mut game, 1), choice);
        game.respond(
            choice.player,
            choice.id,
            choice.pick_one(candidate).unwrap(),
        )
        .unwrap();
        Driver::pay(&mut game, &[2, 3]);
        settle_stack(&mut game);
        assert_eq!(
            game.zone(Driver::object(&game, 0)),
            Some(Zone::Graveyard { owner: PlayerId(0) })
        );
        seen
    });
    assert_eq!(views[0], views[1]);
}

#[test]
fn decision_labels_name_only_the_identified_object_targets() {
    let mut game = Game::new(
        lands(
            board()
                .permanent_or_hand("Thelonite Hermit", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Unsummon", 1, 1, true)
                .permanent_or_hand("Island", 1, 1, false),
            "Forest",
            3,
        )
        .empty_libraries()
        .prepare(),
    );
    let card = Driver::object(&game, 0);
    Driver::action(&mut game, Action::CastFaceDown { card });
    Driver::pay(&mut game, &[4, 5, 6]);
    settle_stack(&mut game);
    Driver::pass(&mut game);
    Driver::cast(&mut game, CardId(2));
    let choice = Driver::request(&mut game, 1);
    let seen = view(&game, 1);
    let public = seen.decision.as_ref().unwrap();
    let labels = &seen.decision_context.as_ref().unwrap().candidates;
    assert_eq!(labels.len(), 2);
    for (card, expected) in [(0, "Face-down permanent"), (1, "Grizzly Bears")] {
        let object = game
            .handle_for(PlayerId(1), Driver::object(&game, card))
            .unwrap();
        let index = public
            .index(&Candidate::Object {
                object: object.clone(),
            })
            .unwrap() as usize;
        assert_eq!(labels[index].text, expected);
        assert!(!labels[index].text.contains(&object.0));
        assert_eq!(labels[index].source, None);
    }
    assert_recoverable((&game).into());
    game = restore(&game);
    assert_eq!(Driver::request(&mut game, 1), choice);
    assert_eq!(view(&game, 1), seen);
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
fn an_unpaid_morph_cost_abandons_the_special_action() {
    let mut game = Game::new(
        lands(
            board().permanent_or_hand("Thelonite Hermit", 0, 0, true),
            "Forest",
            4,
        )
        .empty_libraries()
        .prepare(),
    );
    let hermit = cast_face_down(&mut game);
    Driver::action(&mut game, Action::TurnFaceUp { object: hermit });
    // One Forest cannot pay {3}{G}{G}; the tap is reversed (CR 733.1).
    let offer = Driver::request(&mut game, u64::MAX);
    crate::payment_advice::assert_no_advice(&game, offer.player);
    Driver::pay(&mut game, &[1]);
    assert!(game.current(hermit).unwrap().face_down);
    assert!(!game.current(Driver::object(&game, 1)).unwrap().tapped);
    let decision = Driver::request(&mut game, u64::MAX);
    assert_eq!(decision.reason, Reason::Priority);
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

/// CR 608.2h, 708.8: turning the target face up changes its mana value
/// without changing its identity. Subdue reads X after that change.
#[test]
fn subdue_reads_mana_value_after_the_target_turns_face_up() {
    let mut game = Game::new(
        lands(
            board()
                .permanent_or_hand("Ainok Survivalist", 0, 0, true)
                .permanent_or_hand("Subdue", 0, 0, true),
            "Forest",
            7,
        )
        .empty_libraries()
        .prepare(),
    );
    let ainok = cast_face_down(&mut game);
    assert_eq!(
        game.characteristics(ainok).unwrap().printed_mana_value(),
        0.into()
    );
    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, ainok);
    Driver::pay(&mut game, &[5, 6]);
    Driver::action(&mut game, Action::TurnFaceUp { object: ainok });
    Driver::pay(&mut game, &[7, 8]);
    let face_up = game.characteristics(ainok).unwrap();
    assert_eq!(face_up.printed_mana_value(), 2.into());
    assert_eq!(face_up.toughness, Some(2.into()));
    settle_stack(&mut game);
    assert_eq!(
        game.characteristics(ainok).unwrap().toughness,
        Some(4.into())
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
fn snapshots_reject_impossible_face_down_objects() {
    let mut game = Game::new(
        lands(
            board()
                .permanent_or_hand("Thelonite Hermit", 0, 0, true)
                .permanent_or_hand("Ainok Survivalist", 0, 0, true),
            "Forest",
            5,
        )
        .empty_libraries()
        .prepare(),
    );
    let hermit = cast_face_down(&mut game);
    game.validate_state().unwrap();
    // A Forest has no morph ability.
    let mut forged = game.fork();
    forged
        .state
        .rules
        .objects
        .get_mut(&CardId(5))
        .unwrap()
        .face_down = true;
    assert!(
        forged
            .validate_state()
            .unwrap_err()
            .contains("face-down object")
    );
    // A face-down card cannot be in a hand.
    let mut forged = game.fork();
    forged
        .state
        .rules
        .objects
        .get_mut(&CardId(1))
        .unwrap()
        .face_down = true;
    assert!(
        forged
            .validate_state()
            .unwrap_err()
            .contains("face-down object")
    );
    // Face-up facts never become face down without the zone change.
    let mut forged = game.fork();
    forged
        .state
        .rules
        .objects
        .get_mut(&hermit.card)
        .unwrap()
        .transforms = 1;
    assert!(forged.validate_state().is_err());
}

#[test]
fn a_land_turned_face_up_while_attacking_is_removed_from_combat() {
    let mut game = Game::new(
        lands(
            board().permanent_or_hand("Zoetic Cavern", 0, 0, false),
            "Forest",
            2,
        )
        .empty_libraries()
        .prepare(),
    );
    // A face-down Cavern that has been under its controller's control since
    // the turn began (CR 302.6).
    let cavern = Driver::object(&game, 0);
    game.state
        .rules
        .objects
        .get_mut(&cavern.card)
        .unwrap()
        .face_down = true;
    game.validate_state().unwrap();
    let life = game.state.rules.players[1].life.clone();
    let mut turned = false;
    for _ in 0..64 {
        let r = Driver::request(&mut game, u64::MAX);
        if game.state.rules.turn.step == TurnStep::PostcombatMain {
            break;
        }
        match &r.reason {
            Reason::Attackers => {
                let answer = r.attack(vec![(cavern, PlayerId(1))]);
                game.respond(r.player, r.id, answer).unwrap();
            }
            Reason::Blockers => {
                let answer = r.block(vec![]);
                game.respond(r.player, r.id, answer).unwrap();
            }
            Reason::Priority
                if !turned && game.state.rules.combat.iter().any(|a| a.attacker == cavern) =>
            {
                turned = true;
                Driver::action(&mut game, Action::TurnFaceUp { object: cavern });
                Driver::pay(&mut game, &[1, 2]);
                // CR 506.4: a land is not a creature; it leaves combat.
                assert!(game.state.rules.combat.is_empty());
                assert!(
                    !game
                        .characteristics(cavern)
                        .unwrap()
                        .has_type(CardKind::Creature)
                );
                // A private board start is not a replayable journal, so
                // only the state invariants are checked here.
                game.validate_state().unwrap();
            }
            Reason::Priority => {
                let answer = mtg_witness::temporary::pass(&r);
                game.respond(r.player, r.id, answer).unwrap();
            }
            other => panic!("unexpected decision {other:?}"),
        }
    }
    assert!(turned);
    assert_eq!(game.state.rules.players[1].life, life);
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
    // Two Forests cannot pay {3}: the attempt is reversed (CR 733.1).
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

#[test]
fn a_face_down_card_has_no_characteristic_defining_power_and_toughness() {
    let mut game = Game::new(
        lands(
            board().permanent_or_hand("Nameless One", 0, 0, true),
            "Island",
            6,
        )
        .permanent_or_hand("Azure Mage", 1, 1, false)
        .permanent_or_hand("Temporal Adept", 1, 1, false)
        .empty_libraries()
        .prepare(),
    );
    // CR 708.2, 604.3: face down it has no ability defining its P/T.
    let nameless = cast_face_down(&mut game);
    assert_face_down_characteristics(&game.characteristics(nameless).unwrap());
    Driver::action(&mut game, Action::TurnFaceUp { object: nameless });
    Driver::pay(&mut game, &[1, 5, 6]);
    // Face up, it counts the Wizards: itself, Azure Mage and Temporal Adept (CR 208.2a).
    let c = game.characteristics(nameless).unwrap();
    assert_eq!((c.power, c.toughness), (Some(3.into()), Some(3.into())));
    assert_eq!(c.subtypes, ["Wizard", "Avatar"]);
    assert_recoverable((&game).into());
}

/// CR 708.5-708.6: two face-down creatures cast in the same public order
/// look the same to an opponent choosing a target among them, whichever
/// physical card came first; only public facts order the candidates.
#[test]
fn an_opponents_target_decision_does_not_order_face_down_cards_by_identity() {
    let views = [[0, 1], [1, 0]].map(|order| {
        let mut game = Game::new(
            lands(
                board()
                    .permanent_or_hand("Thelonite Hermit", 0, 0, true)
                    .permanent_or_hand("Ainok Survivalist", 0, 0, true),
                "Forest",
                6,
            )
            .permanent_or_hand("Unsummon", 1, 1, true)
            .permanent_or_hand("Island", 1, 1, false)
            .empty_libraries()
            .prepare(),
        );
        for (card, lands) in order.into_iter().zip([[2, 3, 4], [5, 6, 7]]) {
            let card = Driver::object(&game, card);
            Driver::action(&mut game, Action::CastFaceDown { card });
            Driver::pay(&mut game, &lands);
            settle_stack(&mut game);
        }
        Driver::pass(&mut game);
        Driver::cast(&mut game, CardId(8));
        let targets = Driver::request(&mut game, u64::MAX);
        assert!(matches!(targets.reason, Reason::Targets { .. }));
        assert_eq!(targets.player, PlayerId(1));
        let opponent = view(&game, 1);
        assert!(opponent.decision.is_some());
        opponent
    });
    assert_eq!(views[0], views[1]);
}

/// CR 708.9: a player leaving the game reveals the face-down spells and
/// permanents they own to the remaining players, each named by that
/// viewer's own handle for it, so a viewer knows which card each was.
#[test]
fn a_departing_player_reveals_their_face_down_cards() {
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
        .empty_libraries()
        .prepare(),
    );
    for (card, lands) in [(0, [2, 3, 4]), (1, [5, 6, 7])] {
        let card = Driver::object(&game, card);
        Driver::action(&mut game, Action::CastFaceDown { card });
        Driver::pay(&mut game, &lands);
        settle_stack(&mut game);
    }
    let objects = [0, 1].map(|card| Driver::object(&game, card));
    let handles = [1, 2].map(|seat| objects.map(|o| game.handle_for(PlayerId(seat), o).unwrap()));
    assert!(view(&game, 1).view.revealed_face_down.is_empty());
    game.concede(PlayerId(0)).unwrap();
    Driver::settle(&mut game, u64::MAX);
    for (seat, [h, a]) in [1, 2].into_iter().zip(handles) {
        let mut expected = vec![
            RevealedFaceDown {
                handle: Some(h),
                owner: PlayerId(0),
                oracle_id: hermit.oracle_id.clone(),
            },
            RevealedFaceDown {
                handle: Some(a),
                owner: PlayerId(0),
                oracle_id: ainok.oracle_id.clone(),
            },
        ];
        expected.sort_by_key(|r| {
            let handle = r.handle.as_ref().unwrap().0.clone();
            (handle.len(), handle)
        });
        let mut seen = view(&game, seat).view.revealed_face_down;
        seen.sort_by_key(|r| {
            let handle = r.handle.as_ref().unwrap().0.clone();
            (handle.len(), handle)
        });
        assert_eq!(seen, expected);
    }
    game.validate_state().unwrap();
    assert_recoverable((&game).into());
}

/// CR 122.2, 708.8: a counter put on a face-down land stays when it turns
/// face up; snapshots accept a noncreature permanent with counters that was
/// a face-down creature, and recovery replays it.
#[test]
fn a_counter_on_a_face_down_land_survives_turning_face_up_and_recovers() {
    let mut game = Game::new(
        lands(
            board()
                .permanent_or_hand("Zoetic Cavern", 0, 0, true)
                .permanent_or_hand("Battlegrowth", 0, 0, true),
            "Forest",
            6,
        )
        .empty_libraries()
        .prepare(),
    );
    let cavern = cast_face_down(&mut game);
    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, cavern);
    Driver::pay(&mut game, &[5]);
    settle_stack(&mut game);
    assert_eq!(game.current(cavern).unwrap().plus_one_counters, 1.into());
    Driver::action(&mut game, Action::TurnFaceUp { object: cavern });
    Driver::pay(&mut game, &[6, 7]);
    let object = game.current(cavern).unwrap();
    assert!(!object.face_down);
    assert_eq!(object.plus_one_counters, 1.into());
    assert_eq!(game.characteristics(cavern).unwrap().kind, CardKind::Land);
    game.validate_state().unwrap();
    assert_eq!(restore(&game).state_digest(), game.state_digest());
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

/// CR 708.5-708.6: attack and block declarations offering two face-down
/// creatures, cast in the same public order from swapped physical cards,
/// are the same decision for the attacker and the same observation for the
/// blocking opponent: slots and candidates follow public order alone.
#[test]
fn combat_declarations_do_not_order_face_down_cards_by_identity() {
    let runs = [[0, 1], [1, 0]].map(|order| {
        let mut game = Game::new(
            lands(
                board()
                    .permanent_or_hand("Thelonite Hermit", 0, 0, true)
                    .permanent_or_hand("Ainok Survivalist", 0, 0, true),
                "Forest",
                6,
            )
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .libraries("Island", 4)
            .prepare(),
        );
        for (card, lands) in order.into_iter().zip([[2, 3, 4], [5, 6, 7]]) {
            let card = Driver::object(&game, card);
            Driver::action(&mut game, Action::CastFaceDown { card });
            Driver::pay(&mut game, &lands);
            settle_stack(&mut game);
        }
        let attackers: Vec<_> = [0, 1].map(|card| Driver::object(&game, card)).to_vec();
        let (mut attack, mut block) = (None, None);
        for _ in 0..256 {
            let r = Driver::request(&mut game, u64::MAX);
            let answer = match &r.reason {
                Reason::Attackers
                    if r.player == PlayerId(0) && game.state.rules.turn.number > 1 =>
                {
                    attack = view(&game, 0).decision;
                    r.attack(attackers.iter().map(|a| (*a, PlayerId(1))).collect())
                }
                Reason::Attackers => r.attack(vec![]),
                Reason::Blockers => {
                    block = Some(view(&game, 1));
                    r.block(vec![])
                }
                Reason::Priority => mtg_witness::temporary::pass(&r),
                other => panic!("unexpected decision {other:?}"),
            };
            game.respond(r.player, r.id, answer).unwrap();
            if block.is_some() {
                break;
            }
        }
        (
            attack.expect("attack declaration"),
            block.expect("block declaration"),
        )
    });
    let [(attack_a, block_a), (attack_b, block_b)] = runs;
    assert_eq!(attack_a, attack_b);
    assert_eq!(block_a, block_b);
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

/// Pass priority until seat 0's next precombat main phase, calling `each` at
/// once and then at the first decision of every later turn.
fn each_turn_until_own_main(game: &mut Game, mut each: impl FnMut(&Game)) {
    let start = game.state.rules.turn.number;
    let mut seen = start;
    each(game);
    for _ in 0..1024 {
        let d = Driver::request(game, u64::MAX);
        let turn = game.state.rules.turn.number;
        if turn != seen {
            seen = turn;
            each(game);
        }
        if turn > start
            && game.state.rules.active == Some(PlayerId(0))
            && game.state.rules.turn.step == TurnStep::PrecombatMain
            && d.reason == Reason::Priority
        {
            return;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            ref other => panic!("unexpected {other:?}"),
        };
        game.respond(d.player, d.id, answer).unwrap();
    }
    panic!("seat 0's next main phase was not reached");
}

/// Card 0 (`creator`) is cast face down, card 1 (Presence of Gond) enchants
/// it, and on seat 0's next turn its granted ability is put on the stack.
/// Forests are cards 2-12.
fn face_down_creator_activates_presence(
    creator: &str,
    extra: impl FnOnce(Board) -> Board,
) -> (Game, ObjectId) {
    let mut game = Game::new(
        extra(lands(
            board()
                .permanent_or_hand(creator, 0, 0, true)
                .permanent_or_hand("Presence of Gond", 0, 0, true),
            "Forest",
            11,
        ))
        .libraries("Forest", 4)
        .prepare(),
    );
    let creator = cast_face_down(&mut game);
    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, creator);
    Driver::pay(&mut game, &[5, 6, 7]);
    settle_stack(&mut game);
    // CR 302.6: the face-down creature taps on its controller's next turn.
    each_turn_until_own_main(&mut game, |_| {});
    let d = Driver::request(&mut game, u64::MAX);
    let activate = d
        .candidates
        .iter()
        .find_map(|c| match c {
            Candidate::Action {
                action: a @ Action::ActivateAbility { object, .. },
            } if *object == creator => Some(a.clone()),
            _ => None,
        })
        .expect("the granted token ability is offered");
    Driver::action(&mut game, activate);
    Driver::request(&mut game, u64::MAX);
    assert_eq!(game.state.rules.stack.len(), 1);
    (game, creator)
}

/// The battlefield tokens with `subtypes`, as their controller sees them.
fn tokens(game: &Game, subtypes: &[&str]) -> Vec<Characteristics> {
    game.state
        .rules
        .tokens
        .keys()
        .filter_map(|card| game.state.rules.objects.get(card))
        .filter(|o| o.zone == Zone::Battlefield)
        .map(|o| game.characteristics(o.id).unwrap())
        .filter(|c| c.subtypes == subtypes)
        .collect()
}

/// CR 111.3-4: the Elf Warrior is its recipe's 1/1 green creature, whatever
/// its creator's face.
fn assert_elf_warrior(game: &Game) {
    let elves = tokens(game, &["Elf", "Warrior"]);
    assert_eq!(elves.len(), 1);
    let elf = &elves[0];
    assert_eq!(elf.kind, CardKind::Creature);
    assert_eq!(elf.colors, vec![Color::G]);
    assert_eq!(
        (elf.power.clone(), elf.toughness.clone()),
        (Some(1.into()), Some(1.into()))
    );
    assert_eq!(elf.printed_mana_value(), 0.into());
}

/// CR 708.2a, 708.5, 708.9: before the creator is turned face up, no
/// opponent's view names it or carries its Oracle id, the token's included.
fn assert_creator_hidden(game: &Game, name: &str, oracle_id: &str) {
    for seat in 1..4 {
        let seen = format!("{:?}", view(game, seat));
        assert!(!seen.contains(name), "seat {seat} sees {name}");
        assert!(!seen.contains(oracle_id), "seat {seat} sees {oracle_id}");
    }
}

fn checkpoint(game: &Game) {
    assert_restorable(game);
}

#[test]
fn a_token_made_by_a_face_down_creator_restores_after_it_turns_face_up() {
    // Thelonite Hermit (morph {3}{G}{G}) and Zoetic Cavern (morph {2}): two
    // unrelated creators through the same granted ability.
    for (creator, oracle_id, morph) in [
        (
            "Thelonite Hermit",
            "69d2e5f3-2f4d-4a36-bcd5-181164ecd894",
            &[8, 9, 10, 11, 12][..],
        ),
        (
            "Zoetic Cavern",
            "3763de30-28e1-4689-a71c-07d2fea3a466",
            &[8, 9][..],
        ),
    ] {
        let (mut game, object) = face_down_creator_activates_presence(creator, |b| b);
        settle_stack(&mut game);
        assert_elf_warrior(&game);
        // Every seat's turn from the token's creation to the face-up turn.
        each_turn_until_own_main(&mut game, |game| {
            assert!(game.current(object).unwrap().face_down);
            assert_creator_hidden(game, creator, oracle_id);
            assert_elf_warrior(game);
            checkpoint(game);
        });
        Driver::action(&mut game, Action::TurnFaceUp { object });
        Driver::pay(&mut game, morph);
        settle_stack(&mut game);
        Driver::request(&mut game, u64::MAX);
        assert!(!game.current(object).unwrap().face_down);
        if creator == "Thelonite Hermit" {
            // Its own printed trigger, from the face now up.
            assert_eq!(tokens(&game, &["Saproling"]).len(), 4);
        }
        // Every seat's turn after the face change.
        each_turn_until_own_main(&mut game, |game| {
            assert_elf_warrior(game);
            checkpoint(game);
        });
        assert_recoverable((&game).into());
    }
}

#[test]
fn a_face_down_creator_turned_face_up_in_response_still_makes_its_recipe_token() {
    let (mut game, hermit) = face_down_creator_activates_presence("Thelonite Hermit", |b| b);
    checkpoint(&game);
    // CR 602.2a, 116.2b: the ability on the stack is fixed; turning its
    // source face up in response doesn't change the token it makes.
    Driver::action(&mut game, Action::TurnFaceUp { object: hermit });
    Driver::pay(&mut game, &[8, 9, 10, 11, 12]);
    Driver::request(&mut game, u64::MAX);
    assert!(!game.current(hermit).unwrap().face_down);
    checkpoint(&game);
    settle_stack(&mut game);
    Driver::request(&mut game, u64::MAX);
    assert_elf_warrior(&game);
    assert_eq!(tokens(&game, &["Saproling"]).len(), 4);
    checkpoint(&game);
    assert_recoverable((&game).into());
}

#[test]
fn a_token_made_by_a_face_down_creator_restores_after_it_dies_face_down() {
    let (mut game, hermit) = face_down_creator_activates_presence("Thelonite Hermit", |b| {
        b.permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
    });
    settle_stack(&mut game);
    assert_elf_warrior(&game);
    // A face-down 2/2 dies to Lightning Bolt without turning face up.
    Driver::cast(&mut game, CardId(14));
    Driver::pick_object(&mut game, hermit);
    Driver::pay(&mut game, &[13]);
    settle_stack(&mut game);
    Driver::request(&mut game, u64::MAX);
    assert!(
        game.current(hermit).is_err(),
        "the face-down creator has died"
    );
    // Every seat's turn after the death, through seat 0's next turn.
    each_turn_until_own_main(&mut game, |game| {
        assert_elf_warrior(game);
        checkpoint(game);
    });
    assert_recoverable((&game).into());
}

const HERMIT_ID: &str = "69d2e5f3-2f4d-4a36-bcd5-181164ecd894";

/// Card 0 (Thelonite Hermit) is cast face down, card 1 (Dragon Mantle)
/// enchants it, and its granted "{R}: This creature gets +1/+0 until end of
/// turn." is put on the stack, paid with card 6. Forests 2-4 and 7-11,
/// Mountains 5-6.
fn face_down_hermit_activates_mantle(extra: impl FnOnce(Board) -> Board) -> (Game, ObjectId) {
    let board = board()
        .permanent_or_hand("Thelonite Hermit", 0, 0, true)
        .permanent_or_hand("Dragon Mantle", 0, 0, true);
    let board = lands(lands(lands(board, "Forest", 3), "Mountain", 2), "Forest", 5);
    let mut game = Game::new(extra(board).libraries("Forest", 4).prepare());
    let hermit = cast_face_down(&mut game);
    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, hermit);
    Driver::pay(&mut game, &[5]);
    settle_stack(&mut game);
    let d = Driver::request(&mut game, u64::MAX);
    let activate = d
        .candidates
        .iter()
        .find_map(|c| match c {
            Candidate::Action {
                action: a @ Action::ActivateAbility { object, .. },
            } if *object == hermit => Some(a.clone()),
            _ => None,
        })
        .expect("the granted pump is offered");
    Driver::action(&mut game, activate);
    Driver::request(&mut game, u64::MAX);
    Driver::pay(&mut game, &[6]);
    assert_eq!(game.state.rules.stack.len(), 1);
    assert!(game.current(hermit).unwrap().face_down);
    (game, hermit)
}

/// The Oracle id each seat's effect list gives as the source of every
/// effect, in seat order.
fn effect_source_ids(game: &Game) -> Vec<Vec<String>> {
    (0..4)
        .map(|seat| {
            view(game, seat)
                .view
                .effects
                .iter()
                .map(|effect| {
                    let row = serde_json::to_value(effect).unwrap();
                    row["origin"]["oracle_id"].as_str().unwrap().to_owned()
                })
                .collect()
        })
        .collect()
}

/// Save and restore, then carry on from the restored game, after checking
/// that every seat sees the same game in both.
fn save_and_restore(game: Game) -> Game {
    checkpoint(&game);
    let restored = restore(&game);
    for seat in 0..4 {
        assert_eq!(view(&restored, seat), view(&game, seat), "seat {seat}");
    }
    restored
}

#[test]
fn an_effect_names_its_face_down_source_only_once_it_turns_face_up() {
    let (game, hermit) = face_down_hermit_activates_mantle(|b| b);
    // The ability on the stack: no opponent's view names its source.
    assert_creator_hidden(&game, "Thelonite Hermit", HERMIT_ID);
    let mut game = save_and_restore(game);
    settle_stack(&mut game);
    Driver::request(&mut game, u64::MAX);

    // CR 708.2a, 708.5: the effect is in place and its source is still face
    // down. Every seat's view gives the stack view's answer, no card, and
    // no opponent's view names the Hermit anywhere.
    assert!(game.current(hermit).unwrap().face_down);
    assert_eq!(effect_source_ids(&game), vec![vec![String::new()]; 4]);
    assert_creator_hidden(&game, "Thelonite Hermit", HERMIT_ID);
    let mut game = save_and_restore(game);
    assert_eq!(effect_source_ids(&game), vec![vec![String::new()]; 4]);

    // Turned face up while the effect lasts, the Hermit is named to every
    // seat, through its own trigger's resolution.
    Driver::action(&mut game, Action::TurnFaceUp { object: hermit });
    Driver::pay(&mut game, &[7, 8, 9, 10, 11]);
    Driver::request(&mut game, u64::MAX);
    assert!(!game.current(hermit).unwrap().face_down);
    assert_eq!(
        effect_source_ids(&game),
        vec![vec![HERMIT_ID.to_owned()]; 4]
    );
    let mut game = save_and_restore(game);
    settle_stack(&mut game);
    Driver::request(&mut game, u64::MAX);
    assert_eq!(tokens(&game, &["Saproling"]).len(), 4);
    assert_eq!(
        effect_source_ids(&game),
        vec![vec![HERMIT_ID.to_owned()]; 4]
    );
    let game = save_and_restore(game);
    assert_recoverable((&game).into());
}

#[test]
fn an_effect_from_a_face_down_source_is_revealed_only_as_the_source_leaves_face_down() {
    let (mut game, hermit) = face_down_hermit_activates_mantle(|b| {
        b.permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
    });
    settle_stack(&mut game);
    Driver::request(&mut game, u64::MAX);
    assert_eq!(effect_source_ids(&game), vec![vec![String::new()]; 4]);
    assert_creator_hidden(&game, "Thelonite Hermit", HERMIT_ID);
    let mut game = save_and_restore(game);

    // Lightning Bolt targets the face-down 3/2: on the stack, still hidden.
    Driver::cast(&mut game, CardId(13));
    Driver::pick_object(&mut game, hermit);
    Driver::pay(&mut game, &[12]);
    Driver::request(&mut game, u64::MAX);
    assert_eq!(effect_source_ids(&game), vec![vec![String::new()]; 4]);
    assert_creator_hidden(&game, "Thelonite Hermit", HERMIT_ID);
    let mut game = save_and_restore(game);

    // CR 708.9: it dies face down and is revealed, so the effect, which
    // lasts until end of turn, now names it to every seat.
    settle_stack(&mut game);
    Driver::request(&mut game, u64::MAX);
    assert!(
        game.current(hermit).is_err(),
        "the face-down Hermit has died"
    );
    assert_eq!(
        effect_source_ids(&game),
        vec![vec![HERMIT_ID.to_owned()]; 4]
    );
    let game = save_and_restore(game);
    assert_eq!(
        effect_source_ids(&game),
        vec![vec![HERMIT_ID.to_owned()]; 4]
    );
    assert_recoverable((&game).into());
}

/// CR 708.4, 601.3: reader test, not a card witness. No pinned morph,
/// megamorph or disguise card has a stack static of its own that permits a
/// cast; the only one with a "this spell" static, Akroma's "can't be
/// countered", reads the live stack spell. So Thelonite Hermit is given "you
/// may cast this spell as though it had flash" (`unadmitted_definition`,
/// never admitted). In seat 0's upkeep the face-up cast reads it and is
/// offered; the face-down cast reads the face-down spell's values, which
/// have no abilities, and is not. In the main phase both are offered.
#[test]
fn a_face_down_cast_proposal_reads_no_printed_stack_static() {
    let oracle_id = lower(HERMIT).oracle_id;
    for step in [TurnStep::Upkeep, TurnStep::PrecombatMain] {
        let prepared = lands(
            board()
                .step(step)
                .permanent_or_hand("Thelonite Hermit", 0, 0, true),
            "Forest",
            5,
        )
        .empty_libraries()
        .prepare();
        let prepared = unadmitted_definition(&prepared, &oracle_id, |d| {
            d.static_abilities.push(StaticAbility {
                functioning_zone: FunctioningZone::Stack,
                effect: StaticEffect::rule(StaticRule::CastAsThoughFlash {
                    affects: Scope::Source,
                    caster: PlayerExpr::static_controller(),
                }),
            });
        });
        let mut game = Game::new(prepared);
        let hermit = Driver::object(&game, 0);
        let decision = Driver::request(&mut game, u64::MAX);
        assert!(can(&decision, Action::Cast { card: hermit }), "{step:?}");
        assert_eq!(
            can(&decision, Action::CastFaceDown { card: hermit }),
            step == TurnStep::PrecombatMain,
            "{step:?}"
        );
    }
}
