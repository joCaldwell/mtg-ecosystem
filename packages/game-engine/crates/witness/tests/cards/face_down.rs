//! Face-down spells and permanents: morph and megamorph (CR 702.37, 708,
//! 116.2b). Witnesses are exact Archive current-cut records.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const AINOK: &str = record!("7a5dae5f-29ab-4996-b236-c754de8769bc");
const CAVERN: &str = record!("3763de30-28e1-4689-a71c-07d2fea3a466");
const AKROMA: &str = record!("2b80faaf-92fd-4fa0-a3f6-8bb263e7ff1d");
const SPHERE: &str = record!("09c96077-3804-4f12-a613-5bebc5e0413f");

fn can(decision: &Decision<Rules>, action: Action<Rules>) -> bool {
    decision.index(&Candidate::Action { action }).is_some()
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
    exec(game, "cast_down 0; req");
    assert_eq!(
        game.state.rules.stack[0].total_cost,
        ManaCost {
            generic: 3.into(),
            colored: vec![],
        }
    );
    exec(game, "pay 2,3,4; settle_stack");
    game.obj(0)
}

fn a_face_down_spell_is_a_nameless_colorless_2_2_for_three_and_stays_private() {
    let printed = mtg_witness::lower(HERMIT);
    let mut game = setup(
        &[HERMIT, AINOK],
        "any; profile=face-down; unstarted; empty; 0H Thelonite Hermit; 0H Ainok Survivalist; 0B Forest*8",
    );
    let hermit = game.obj(0);
    let ainok = game.obj(1);
    let decision = game.req();
    assert!(can(&decision, Action::Cast { card: hermit }));
    assert!(can(&decision, Action::CastFaceDown { card: hermit }));
    assert!(can(&decision, Action::CastFaceDown { card: ainok }));
    // A Forest has no morph ability (CR 702.37d).
    assert!(!can(&decision, Action::CastFaceDown { card: game.obj(2) }));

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
    exec(&mut game, "cast_down 0; pay 2,3,4");
    // CR 708.4: on the stack it is a face-down creature spell.
    let spell = game.state.rules.stack[0].source.unwrap();
    assert!(game.current(spell).unwrap().face_down);
    assert_face_down_characteristics(&game.characteristics(spell).unwrap());
    let opponent = game.observe_seat(1);
    let row = seen(&opponent, Zone::Stack);
    assert!(row.face_down);
    assert!(row.oracle_id.is_empty());
    assert!(row.faces.is_none());
    assert_face_down_characteristics(row.characteristics.as_ref().unwrap());
    assert_eq!(opponent.view.stack[0].mana_value, None);
    // CR 708.5: its controller may look at it.
    let own = seen(&game.observe_seat(0), Zone::Stack);
    assert!(own.face_down);
    assert_eq!(own.oracle_id, printed.oracle_id);
    assert_eq!((row.names, own.names), (Some(vec![]), Some(vec![])));
    assert_recoverable((&game).into());
    assert_eq!(restore(&game).state_digest(), game.state_digest());

    exec(&mut game, "settle_stack");
    let permanent = game.obj(0);
    let object = game.current(permanent).unwrap();
    assert_eq!(object.zone, Zone::Battlefield);
    assert!(object.face_down);
    // No abilities: not an Elf, and the Saproling anthem does not apply.
    assert_face_down_characteristics(&game.characteristics(permanent).unwrap());
    assert!(game.current_keywords(permanent).is_empty());
    assert!(game.state.rules.stack.is_empty());
    let row = seen(&game.observe_seat(1), Zone::Battlefield);
    assert!(row.face_down && row.oracle_id.is_empty());
    // CR 708.2a, 201.2: no name, for its controller as well; it shares no
    // name with anything and is "not named" every name.
    assert_eq!(row.names, Some(vec![]));
    assert_eq!(
        seen(&game.observe_seat(0), Zone::Battlefield).names,
        Some(vec![])
    );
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

fn opponents_see_the_same_view_for_two_different_face_down_cards() {
    let views = [
        ["Thelonite Hermit", "Ainok Survivalist"],
        ["Ainok Survivalist", "Thelonite Hermit"],
    ]
    .map(|[first, second]| {
        let mut game = setup(
            &[HERMIT, AINOK],
            &format!(
                "any; profile=face-down; unstarted; empty; 0H {first}; 0H {second}; 0B Forest*8"
            ),
        );
        exec(&mut game, "cast_down 0; pay 2,3,4");
        let on_stack = [game.observe_seat(1), game.observe_seat(0)];
        exec(&mut game, "settle_stack");
        [on_stack, [game.observe_seat(1), game.observe_seat(0)]]
    });
    let [hermit, ainok] = &views;
    for step in 0..2 {
        // Opponent observations are identical, permitted history included.
        assert_eq!(hermit[step][0], ainok[step][0]);
        // The controller can tell them apart.
        assert_ne!(hermit[step][1], ainok[step][1]);
    }
}

fn turning_face_up_is_a_special_action_that_triggers_and_keeps_the_object() {
    let printed = mtg_witness::lower(HERMIT);
    let mut game = setup(
        &[HERMIT],
        "any; profile=face-down; unstarted; empty; 0H Thelonite Hermit; 1B Grizzly Bears; 0B Forest*8",
    );
    let hermit = cast_face_down(&mut game);
    let decision = game.req();
    assert!(can(&decision, Action::TurnFaceUp { object: hermit }));
    // The opponent cannot turn it face up.
    assert!(!can(
        &decision,
        Action::TurnFaceUp {
            object: game.obj(1)
        }
    ));
    exec(&mut game, "face_up 0");
    // CR 116.2b: no stack object; the controller pays the morph cost.
    assert!(game.state.rules.stack.is_empty());
    let pay = game.req();
    let Shape::Pay { cost, .. } = &pay.shape else {
        panic!("expected the morph payment");
    };
    assert_eq!(*cost, printed.face_down.as_ref().unwrap().cost);
    let source = pay
        .index(&Candidate::Action {
            action: Action::ActivateMana {
                object: game.obj(5),
            },
        })
        .unwrap();
    game.reply(
        &pay,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    );
    // Suspended mid-payment: the special action's frame recovers exactly.
    assert_recoverable((&game).into());
    assert_eq!(restore(&game).state_digest(), game.state_digest());
    exec(&mut game, "pay 6,7,8,9");

    // CR 708.8: the same object, with its normal characteristics.
    assert_eq!(game.obj(0), hermit);
    let object = game.current(hermit).unwrap();
    assert!(!object.face_down);
    assert_eq!(object.zone, Zone::Battlefield);
    let c = game.characteristics(hermit).unwrap();
    assert_eq!(c.subtypes, ["Elf", "Shaman"]);
    assert_eq!(c.power, Some(1.into()));
    // CR 603.2, 702.37e: its "turned face up" ability triggered.
    check(&game, "stack=1");
    assert_eq!(game.state.rules.stack[0].source, Some(hermit));
    assert_eq!(game.state.rules.priority, PlayerId(0));
    // Everyone sees it now.
    assert!(
        !seen(&game.observe_seat(1), Zone::Battlefield)
            .oracle_id
            .is_empty()
    );
    exec(&mut game, "settle_stack");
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
    let decision = game.req();
    assert!(!can(&decision, Action::TurnFaceUp { object: hermit }));
    game.validate_state().unwrap();
    assert_recoverable((&game).into());
}

fn megamorph_turns_face_up_with_a_counter_and_its_trigger_targets() {
    let mut game = setup(
        &[AINOK],
        "any; profile=face-down; unstarted; empty; 0H Ainok Survivalist; 1B Glorious Anthem; 0B Forest*6",
    );
    let ainok = cast_face_down(&mut game);
    exec(&mut game, "face_up 0; pay 5,6");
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
    exec(&mut game, "t 1; settle_stack");
    check(&game, "zone 1=G1");
    assert_recoverable((&game).into());
}

fn a_face_down_permanent_is_revealed_as_it_leaves_the_battlefield() {
    let hermit = mtg_witness::lower(HERMIT);
    let ainok = mtg_witness::lower(AINOK);
    let mut game = setup(
        &[HERMIT, AINOK],
        "any; profile=face-down; unstarted; empty; 0H Thelonite Hermit; 0H Ainok Survivalist; 0B Forest*6; 0H Unsummon; 0B Island; 0H Lightning Bolt; 0B Mountain",
    );
    cast_face_down(&mut game);
    // CR 708.9 also reveals a permanent returned to its owner's hand.
    exec(&mut game, "play 8 t=0 pay=9");
    check(&game, "zone 0=H0; face_down 0=n");
    assert!(
        game.observe_seat(1)
            .view
            .known_searched_hand
            .contains(&(PlayerId(0), hermit.oracle_id.clone()))
    );
    assert_recoverable((&game).into());

    // CR 708.9: dying, it is revealed in its owner's graveyard.
    exec(&mut game, "cast_down 1; pay 5,6,7; settle_stack");
    check(&game, "face_down 1=y");
    exec(&mut game, "play 10 t=1 pay=11");
    check(&game, "zone 1=G0");
    let row = game
        .observe_seat(1)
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

fn a_land_with_morph_is_cast_as_a_creature_and_turns_face_up_into_a_land() {
    let mut game = setup(
        &[CAVERN],
        "any; profile=face-down; unstarted; empty; 0H Zoetic Cavern; 1B Grizzly Bears; 0B Forest*5",
    );
    let decision = game.req();
    let cavern = game.obj(0);
    assert!(can(&decision, Action::PlayLand { object: cavern }));
    assert!(!can(&decision, Action::Cast { card: cavern }));
    let cavern = cast_face_down(&mut game);
    assert_face_down_characteristics(&game.characteristics(cavern).unwrap());
    // A face-down permanent has no mana abilities.
    let decision = game.req();
    assert!(!can(&decision, Action::ActivateMana { object: cavern }));
    // Turning it face up is not a land play.
    let played = game.state.rules.turn.lands_played;
    exec(&mut game, "face_up 0; pay 5,6");
    assert_eq!(game.state.rules.turn.lands_played, played);
    let c = game.characteristics(cavern).unwrap();
    assert_eq!(c.kind, CardKind::Land);
    assert!(!c.has_type(CardKind::Creature));
    let decision = game.req();
    assert!(can(&decision, Action::ActivateMana { object: cavern }));
    game.validate_state().unwrap();
    assert_recoverable((&game).into());
}

fn a_face_down_legend_has_no_face_up_abilities_or_supertypes() {
    let mut game = setup(
        &[AKROMA],
        "any; profile=face-down; unstarted; empty; 0H Akroma, Angel of Fury; 0B Mountain*9",
    );
    let akroma = cast_face_down(&mut game);
    // Not legendary, no flying, trample or protection, no pump ability.
    assert_face_down_characteristics(&game.characteristics(akroma).unwrap());
    assert!(game.current_keywords(akroma).is_empty());
    let decision = game.req();
    assert!(!can(
        &decision,
        Action::ActivateAbility {
            object: akroma,
            ability: ActivatedAbilityIdentity::Printed { index: 0 }
        }
    ));
    assert!(can(&decision, Action::TurnFaceUp { object: akroma }));
    exec(&mut game, "face_up 0; pay 1,5,6,7,8,9");
    let c = game.characteristics(akroma).unwrap();
    assert!(c.legendary);
    assert!(game.has_keyword(akroma, KeywordAbility::Flying));
    assert_recoverable((&game).into());
}

fn a_reversed_face_down_cast_returns_the_card_unrevealed() {
    let mut game = setup(
        &[HERMIT],
        "any; profile=face-down; unstarted; empty; 0H Thelonite Hermit; 0B Forest*2",
    );
    let before = game.observe_seat(1);
    // Two Forests cannot pay {3}, so the attempt is reversed (CR 734.1).
    exec(&mut game, "cast_down 0; pay 1,2");
    check(&game, "stack=0; zone 0=H0; face_down 0=n");
    let after = game.observe_seat(1);
    assert!(after.view.known_searched_hand.is_empty());
    assert_eq!(after.view.objects, before.view.objects);
    game.validate_state().unwrap();
    assert_recoverable((&game).into());
}

/// CR 601.2f, 702.37c: Develop casts face down only at the rules quote,
/// {3} plus increases such as Sphere of Resistance's.
fn the_simulator_casts_face_down_only_at_the_quoted_cost() {
    use mtg_sim::policy::{Policy, Strategy};
    for taxed in [false, true] {
        let extra = if taxed {
            "; 1B Sphere of Resistance"
        } else {
            ""
        };
        let game = setup(
            &[HERMIT, SPHERE],
            &format!("any; profile=face-down; empty; 0H Thelonite Hermit; 0B Forest*3{extra}"),
        );
        let o = game.observe_seat(0);
        let d = o.decision.as_ref().unwrap();
        let card = game.handle_for(PlayerId(0), game.obj(0)).unwrap();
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
fn a_commander_is_cast_face_down_only_from_the_command_zone() {
    for (zone, offered) in [("H", false), ("C", true)] {
        let mut game = setup(
            &[AKROMA],
            &format!(
                "any; profile=face-down; empty; 0{zone}! Akroma, Angel of Fury; 0B Mountain*3"
            ),
        );
        let akroma = game.obj(0);
        let decision = game.req();
        assert_eq!(
            can(&decision, Action::CastFaceDown { card: akroma }),
            offered,
            "{zone}"
        );
        let handle = game.handle_for(PlayerId(0), akroma).unwrap();
        let quote = game.quote_face_down_cast_cost(PlayerId(0), &handle);
        if offered {
            assert_eq!(quote.unwrap().generic, 3.into());
        } else {
            assert!(quote.unwrap_err().contains("commander from a hand"));
        }
    }
}

#[test]
fn face_down_characteristics_and_privacy() {
    a_face_down_spell_is_a_nameless_colorless_2_2_for_three_and_stays_private();
    opponents_see_the_same_view_for_two_different_face_down_cards();
    a_face_down_permanent_is_revealed_as_it_leaves_the_battlefield();
    a_reversed_face_down_cast_returns_the_card_unrevealed();
}

#[test]
fn morph_and_megamorph() {
    turning_face_up_is_a_special_action_that_triggers_and_keeps_the_object();
    megamorph_turns_face_up_with_a_counter_and_its_trigger_targets();
}

#[test]
fn morph_of_a_land_or_legend() {
    a_land_with_morph_is_cast_as_a_creature_and_turns_face_up_into_a_land();
    a_face_down_legend_has_no_face_up_abilities_or_supertypes();
}

#[test]
fn face_down_cast_quotes() {
    the_simulator_casts_face_down_only_at_the_quoted_cost();
    a_commander_is_cast_face_down_only_from_the_command_zone();
}
