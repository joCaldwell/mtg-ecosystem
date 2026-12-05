//! CR 111.4, 111.10a–c,f,g, 601.2h, 614.6 and 707.2.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::{ChosenCostAction, PredefinedToken};
use mtg_core::HistoryFact;
use std::collections::BTreeSet;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const FOUNTAIN: &str = record!("abfa5753-8c02-4e2f-8f98-b0636907293a");
const SERVITOR: &str = record!("5a3f9c4d-20a8-46aa-9cf3-3916f56a7906");
const KISS: &str = record!("105cea6e-18e9-4dec-a533-0dca4d41320b");
const COOKBOOK: &str = record!("37d5c720-d090-44bc-91df-0a7bab79a03e");
const GILD: &str = record!("a5530fac-0bae-451d-921d-0dd4865ec91d");
const DOUBLE: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
const RIP: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");
const OOZE: &str = record!("1ff25f67-36a7-4cfa-a2b1-2135b5b6fb67");
const ALLOY_ANIMIST: &str = record!("4acacdd2-a736-43a2-ad67-891b9bd124f8");
const DRESS_DOWN: &str = record!("c1cbbda0-e02b-4b9c-8669-ea87ca629520");
const TURN_TO_FROG: &str = record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");
const WAKE: &str = record!("211868ca-662b-4054-bf50-c9e16bb58c49");
const AINOK: &str = record!("7a5dae5f-29ab-4996-b236-c754de8769bc");
const THRABEN_INSPECTOR: &str = record!("caa02547-66e3-4e27-a2d3-5e94f3e7a069");

fn activate(object: ObjectId, index: u32) -> Action<Rules> {
    Action::ActivateAbility {
        object,
        ability: ActivatedAbilityIdentity::Printed { index },
    }
}

fn observation(g: &Game, player: PlayerId) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(observation)) =
        g.observe(player, Budget::unlimited())
    else {
        panic!("expected an observation");
    };
    observation
}

fn mana_template(g: &Game, viewer: PlayerId, object: ObjectId) -> Option<PredefinedToken> {
    let handle = g.handle_for(viewer, object).unwrap();
    observation(g, viewer)
        .view
        .objects
        .into_iter()
        .find(|row| row.handle == handle)
        .unwrap()
        .token
        .unwrap()
        .mana_template
}

fn dragon_board(board: Board) -> Board {
    let mut board = board.permanent_or_hand("Rapacious Dragon", 0, 0, true);
    for _ in 0..5 {
        board = board.permanent_or_hand("Mountain", 0, 0, false);
    }
    board
}

fn dragon_treasures(g: &mut Game) -> [Object; 2] {
    Driver::cast(g, CardId(0));
    Driver::pay(g, &[1, 2, 3, 4, 5]);
    resolve(g);
    tokens(g, P0, "Treasure Token").try_into().unwrap()
}

fn animate_treasure(g: &mut Game, treasure: ObjectId, animist: u32, forests: &[u32]) {
    Driver::action(g, activate(Driver::object(g, animist), 0));
    Driver::pick_object(g, treasure);
    Driver::pay(g, forests);
    resolve(g);
    assert!(
        g.characteristics(treasure)
            .unwrap()
            .has_type(CardKind::Creature)
    );
}

#[test]
fn mana_template_tracks_layered_and_resolved_ability_loss() {
    for dress_down in [false, true] {
        let mut g = game(
            dragon_board(board(&[
                RAPACIOUS_DRAGON,
                ALLOY_ANIMIST,
                DRESS_DOWN,
                TURN_TO_FROG,
            ]))
            .permanent_or_hand("Alloy Animist", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Dress Down", 1, 1, true)
            .permanent_or_hand("Turn to Frog", 1, 1, true)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false),
        );
        let [animated, artifact] = dragon_treasures(&mut g);
        animate_treasure(&mut g, animated.id, 6, &[7, 8, 9]);
        assert_eq!(
            mana_template(&g, P0, animated.id),
            Some(PredefinedToken::Treasure)
        );
        Driver::pass(&mut g);
        Driver::cast(&mut g, CardId(if dress_down { 10 } else { 11 }));
        if !dress_down {
            Driver::pick_object(&mut g, animated.id);
        }
        Driver::pay(&mut g, &[12, 13]);
        resolve(&mut g);
        let restored = Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap();
        for viewer in [P0, P1] {
            for game in [&g, &restored] {
                assert_eq!(mana_template(game, viewer, animated.id), None);
                assert_eq!(
                    mana_template(game, viewer, artifact.id),
                    Some(PredefinedToken::Treasure)
                );
            }
        }
    }
}

#[test]
fn mana_template_omits_a_token_copy_and_a_phased_out_original() {
    let mut g = game(
        dragon_board(board(&[
            RAPACIOUS_DRAGON,
            ALLOY_ANIMIST,
            WAKE,
            THRABEN_INSPECTOR,
        ]))
        .permanent_or_hand("Alloy Animist", 0, 0, false)
        .permanent_or_hand("Wake the Reflections", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Thraben Inspector", 0, 0, true)
        .permanent_or_hand("Plains", 0, 0, false),
    );
    let [original, _] = dragon_treasures(&mut g);
    animate_treasure(&mut g, original.id, 6, &[8, 9, 10]);
    Driver::cast(&mut g, CardId(7));
    Driver::pay(&mut g, &[11]);
    for _ in g.live_players() {
        Driver::pass(&mut g);
    }
    Driver::pick_object(&mut g, original.id);
    resolve(&mut g);
    let copy = tokens(&g, P0, "Treasure Token").pop().unwrap().id;
    let original_definition = g.copiable_definition(original.id).unwrap();
    let copy_definition = g.copiable_definition(copy).unwrap();
    assert_ne!(original.id, copy);
    assert_eq!(original_definition.name, copy_definition.name);
    assert_eq!(
        original_definition.mana_abilities,
        copy_definition.mana_abilities
    );
    assert_eq!(mana_template(&g, P0, copy), None);
    assert_eq!(
        mana_template(&g, P0, original.id),
        Some(PredefinedToken::Treasure)
    );
    Driver::cast(&mut g, CardId(12));
    Driver::pay(&mut g, &[13]);
    resolve(&mut g);
    let [clue]: [Object; 1] = tokens(&g, P0, "Clue Token").try_into().unwrap();
    assert_token(&g, clue.id, PredefinedToken::Clue);

    // CR 702.26b: use the engine phasing fixture to check the same incarnation
    // while phased out and again at the controller's untap.
    g.phase_out_permanents(phasing::PhaseSelection::Target(original.id))
        .unwrap();
    assert!(g.current(original.id).unwrap().phased_out.is_some());
    assert_eq!(mana_template(&g, P0, original.id), None);
    assert_eq!(
        g.phase_in_for_next_untap(PlayerId(3)).unwrap(),
        [original.id]
    );
    assert!(g.current(original.id).unwrap().phased_out.is_none());
    assert_eq!(
        mana_template(&g, P0, original.id),
        Some(PredefinedToken::Treasure)
    );
}

#[test]
fn mana_template_ignores_a_face_down_cards_physical_static_text() {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let mut dress_down = lowered(DRESS_DOWN);
    // Give the checked fixture a morph cost so its actual printed loss rule
    // is behind a face-down public face. Both games use this same catalog.
    dress_down.face_down = Some(mtg_contracts::FaceDownCast {
        kind: mtg_contracts::FaceDownKind::Morph,
        cost: mtg_contracts::FaceDownCast::cast_cost(),
    });
    dress_down.capabilities = dress_down.requirements();
    catalog.definitions.extend([
        dress_down,
        lowered(AINOK),
        lowered(ALLOY_ANIMIST),
        lowered(RAPACIOUS_DRAGON),
    ]);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
        .definitions
        .dedup_by(|a, b| a.oracle_id == b.oracle_id);
    let observations = ["Dress Down", "Ainok Survivalist"].map(|name| {
        let mut g = game(
            dragon_board(Board::new(catalog.clone(), "mana-template-face-down"))
                .step(TurnStep::PrecombatMain)
                .seats(4)
                .permanent_or_hand("Alloy Animist", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand(name, 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false),
        );
        let [animated, _] = dragon_treasures(&mut g);
        animate_treasure(&mut g, animated.id, 6, &[7, 8, 9]);
        let card = Driver::object(&g, 10);
        Driver::action(&mut g, Action::CastFaceDown { card });
        Driver::pay(&mut g, &[11, 12, 13]);
        resolve(&mut g);
        assert!(g.current(Driver::object(&g, 10)).unwrap().face_down);
        let restored = Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap();
        for seat in 0..4 {
            let viewer = PlayerId(seat);
            assert_eq!(
                mana_template(&restored, viewer, animated.id),
                Some(PredefinedToken::Treasure)
            );
        }
        [P1, PlayerId(2), PlayerId(3)]
            .map(|viewer| serde_json::to_vec(&observation(&restored, viewer)).unwrap())
    });
    assert_eq!(observations[0], observations[1]);
}

#[test]
fn mana_template_plan_ignores_hidden_hand_and_library_order() {
    let outcomes = [
        ("Island", ["Plains", "Forest"]),
        ("Swamp", ["Forest", "Plains"]),
    ]
    .map(|(hand, [first, second])| {
        let mut g = game(
            dragon_board(board(&[RAPACIOUS_DRAGON]))
                .permanent_or_hand(hand, 1, 1, true)
                .library_card(first, 1)
                .library_card(second, 1),
        );
        let treasures = dragon_treasures(&mut g);
        let view = observation(&g, P0).view;
        let cost = ManaCost {
            generic: 0.into(),
            colored: vec![Color::G],
        };
        let plan =
            mtg_core::mana_advice::plan_for(&g.prepared.catalog, &view, &cost, None).unwrap();
        assert_eq!(plan.len(), 1);
        let step = &plan[0];
        assert!(
            treasures
                .iter()
                .any(|row| g.handle_for(P0, row.id).unwrap() == step.source)
        );
        (
            serde_json::to_vec(&view).unwrap(),
            step.source.clone(),
            step.ability.clone(),
            step.color,
        )
    });
    assert_eq!(outcomes[0], outcomes[1]);
}

fn select(g: &mut Game, decision: &Decision<Rules>, candidate: &Candidate<Rules>) {
    g.respond(
        decision.player,
        decision.id,
        decision.pick_one(candidate).unwrap(),
    )
    .unwrap();
}

fn hand(g: &Game) -> BTreeSet<ObjectId> {
    g.state
        .rules
        .objects
        .values()
        .filter(|object| object.zone == (Zone::Hand { owner: P0 }))
        .map(|object| object.id)
        .collect()
}

fn assert_token(g: &Game, object: ObjectId, kind: PredefinedToken) {
    let c = g.characteristics(object).unwrap();
    assert_eq!(c.kind, CardKind::Artifact);
    assert_eq!(c.subtypes, [kind.name()]);
    assert!(c.power.is_none());
    assert!(c.toughness.is_none());
    assert!(c.colors.is_empty());
    let identity = &g.state.rules.tokens[&object.card];
    assert_eq!(
        identity.definition,
        kind.definition(format!("token:{}", object.card.0))
    );
    let expected = match kind {
        PredefinedToken::Gold | PredefinedToken::Treasure => Some(kind),
        PredefinedToken::Food | PredefinedToken::Clue | PredefinedToken::Blood => None,
    };
    assert_eq!(mana_template(g, P0, object), expected);
}

fn finish_discard_cost(g: &mut Game, discard: ObjectId) {
    let choice = Driver::request(g, 1);
    assert_eq!(
        choice.reason,
        Reason::ChosenObjectCost {
            action: ChosenCostAction::Discard
        },
    );
    assert_recoverable_pending(g);
    let before = observation(g, P1);
    assert!(before.decision.is_none());
    let choice_candidate = Candidate::Object { object: discard };
    let answer = choice.pick_one(&choice_candidate).unwrap();
    assert!(g.respond(P1, choice.id, answer).is_err());
    select(g, &choice, &choice_candidate);
    assert_eq!(observation(g, P1), before);
    let next = Driver::request(g, 1);
    if next.reason == Reason::OrderCosts {
        assert_recoverable_pending(g);
        select(g, &next, &next.candidates[0]);
    } else {
        assert_eq!(next.reason, Reason::Priority, "{next:?}");
    }
    assert_recoverable_pending(g);
}

#[test]
fn blood_fountain_lends_its_blood_no_card_traits_and_pays_through_exile() {
    let mut g = game(
        board(&[FOUNTAIN, RIP])
            .permanent_or_hand("Blood Fountain", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Rest in Peace", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .permanent_or_hand("Swamp", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, true),
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1]);
    resolve(&mut g);
    let [blood]: [Object; 1] = tokens(&g, P0, "Blood Token").try_into().unwrap();
    assert_token(&g, blood.id, PredefinedToken::Blood);
    let identity = &g.state.rules.tokens[&blood.id.card];
    assert_ne!(
        identity.definition.provenance,
        g.copiable_definition(identity.source).unwrap().provenance,
    );
    assert_eq!(
        (
            g.state.rules.cards[&blood.id.card].owner,
            blood.controller,
            blood.tapped
        ),
        (P0, P0, false)
    );
    let action = activate(blood.id, 0);
    let offered = Candidate::Action {
        action: action.clone(),
    };
    let decision = Driver::request(&mut g, 1);
    assert!(decision.candidates.contains(&offered));
    assert!(
        g.respond(P1, decision.id, decision.pick_one(&offered).unwrap())
            .is_err()
    );
    let mut opponent_priority = g.fork();
    select(
        &mut opponent_priority,
        &decision,
        &Candidate::Action {
            action: Action::Pass,
        },
    );
    let opponent = Driver::request(&mut opponent_priority, 1);
    assert_eq!((opponent.player, opponent.reason), (P1, Reason::Priority));
    assert!(!opponent.candidates.contains(&offered));
    let mut tapped = g.fork();
    tapped
        .state
        .rules
        .objects
        .get_mut(&blood.id.card)
        .unwrap()
        .tapped = true;
    assert!(
        tapped
            .respond(P0, decision.id, decision.pick_one(&offered).unwrap())
            .is_err()
    );
    select(&mut g, &decision, &offered);
    let discard = Driver::object(&g, 4);
    let mut unpaid = g.fork();
    Driver::pay(&mut unpaid, &[]);
    assert_eq!(Driver::request(&mut unpaid, 1).reason, Reason::Priority);
    assert_eq!(unpaid.current(blood.id).unwrap(), &blood);
    assert!(hand(&unpaid).contains(&discard));
    assert_recoverable((&unpaid).into());

    Driver::pay(&mut g, &[2]);
    finish_discard_cost(&mut g, discard);
    assert_eq!(g.state.rules.objects[&discard.card].zone, Zone::Exile);
    assert!(g.object_id(blood.id.card).is_none());
    assert_eq!(
        g.state
            .rules
            .history
            .records
            .iter()
            .filter(|row| {
                row.player == P0 && matches!(row.fact, HistoryFact::Discarded { cycled: false })
            })
            .count(),
        1
    );
    assert!(g.state.rules.history.records.iter().any(|row| matches!(
        &row.fact,
        HistoryFact::Moved { to: Some(Zone::Exile), appearance, .. }
            if appearance.object == Some(blood.id)
    )));
    assert!(hand(&g).is_empty());
    let settled = g.snapshot().unwrap();
    Game::restore(g.prepared.as_ref().clone(), &settled).unwrap();
    for (field, forged) in [
        (
            "destination",
            serde_json::json!({"zone": "graveyard", "owner": 0}),
        ),
        ("redirect", serde_json::Value::Null),
    ] {
        let mut snapshot: Snapshot = serde_json::from_str(&settled).unwrap();
        let mut stack = serde_json::to_value(&*snapshot.state.rules.stack).unwrap();
        let choice = stack[0]["chosen_payment"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["outcome"].get("moved").is_some())
            .unwrap();
        choice["outcome"]["moved"][field] = forged;
        snapshot.state.rules.stack = serde_json::from_value(stack).unwrap();
        snapshot.state_sha256 = mtg_contracts::digest(&snapshot.state).unwrap();
        assert!(matches!(
            Game::restore(g.prepared.as_ref().clone(), &mtg_contracts::canonical(&snapshot).unwrap()),
            Err(error) if error.contains("snapshot chosen-object cost outcome invariant")
        ));
    }
    resolve(&mut g);
    assert_eq!(hand(&g).len(), 1);
}

#[test]
fn restoring_predefined_tokens_checks_the_whole_recipe_and_origin() {
    let mut g = game(
        board(&[KISS, GILD])
            .permanent_or_hand("Vampire's Kiss", 0, 0, true)
            .permanent_or_hand("Gild", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false),
    );
    Driver::cast(&mut g, CardId(0));
    let d = Driver::request(&mut g, 1);
    select(&mut g, &d, &Candidate::Player { player: P1 });
    Driver::pay(&mut g, &[3, 4]);
    resolve(&mut g);
    assert_eq!(g.state.rules.players[0].life, 42.into());
    assert_eq!(g.state.rules.players[1].life, 38.into());
    let blood = tokens(&g, P0, "Blood Token");
    assert_eq!(blood.len(), 2);
    for token in &blood {
        assert_token(&g, token.id, PredefinedToken::Blood);
    }

    for edit in [
        |identity: &mut serde_json::Value| identity["spec"]["kind"] = "food".into(),
        |identity: &mut serde_json::Value| identity["origin"]["instruction"] = 0.into(),
        |identity: &mut serde_json::Value| identity["origin"]["path"] = serde_json::json!([99]),
    ] {
        let mut snapshot: Snapshot = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
        let mut identities = serde_json::to_value(&*snapshot.state.rules.tokens).unwrap();
        edit(&mut identities[&blood[0].id.card.0.to_string()]);
        snapshot.state.rules.tokens =
            std::sync::Arc::new(serde_json::from_value(identities).unwrap());
        snapshot.state_sha256 = mtg_contracts::digest(&snapshot.state).unwrap();
        assert!(matches!(
            Game::restore(g.prepared.as_ref().clone(), &mtg_contracts::canonical(&snapshot).unwrap()),
            Err(error) if error.contains("snapshot token differs from creating instruction")
        ));
    }

    Driver::cast(&mut g, CardId(1));
    let bear = Driver::object(&g, 2);
    Driver::pick_object(&mut g, bear);
    Driver::pay(&mut g, &[5, 6, 7, 8]);
    resolve(&mut g);
    assert_eq!(g.state.rules.objects[&bear.card].zone, Zone::Exile);
    let [gold]: [Object; 1] = tokens(&g, P0, "Gold Token").try_into().unwrap();
    assert_token(&g, gold.id, PredefinedToken::Gold);
    let decision = Driver::request(&mut g, 1);
    assert!(decision.candidates.contains(&Candidate::Action {
        action: Action::ActivateMana { object: gold.id },
    }));
    Driver::action(&mut g, Action::ActivateMana { object: gold.id });
    let color = Driver::request(&mut g, 1);
    select(&mut g, &color, &Candidate::Color { color: Color::G });
    Driver::request(&mut g, 1);
    assert!(g.object_id(gold.id.card).is_none());
    assert_recoverable((&g).into());
}

#[test]
fn blood_servitor_batches_doubled_blood_and_requires_a_card_to_discard() {
    let mut g = game(
        board(&[SERVITOR, DOUBLE])
            .permanent_or_hand("Blood Servitor", 0, 0, true)
            .permanent_or_hand("Doubling Season", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Blood Servitor", 1, 1, true)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false),
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[2, 3, 4]);
    resolve(&mut g);
    let blood = tokens(&g, P0, "Blood Token");
    assert_eq!(blood.len(), 2);
    assert!(tokens(&g, P1, "Blood Token").is_empty());
    assert!(hand(&g).is_empty());
    let offered = Driver::request(&mut g, 1).candidates;
    for object in blood {
        assert_token(&g, object.id, PredefinedToken::Blood);
        assert!(!offered.contains(&Candidate::Action {
            action: activate(object.id, 0)
        }));
    }

    // The next creator's token count uses that creator's replacements.
    let mut reached = false;
    for _ in 0..48 {
        let d = Driver::request(&mut g, 1);
        if d.player == P1
            && g.active_player() == Some(P1)
            && g.state.rules.turn.step == TurnStep::PrecombatMain
        {
            reached = true;
            break;
        }
        let answer = match d.reason {
            Reason::Priority => d.select(Candidate::Action {
                action: Action::Pass,
            }),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            _ => panic!("unexpected turn decision: {d:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    assert!(reached);
    Driver::cast(&mut g, CardId(6));
    Driver::pay(&mut g, &[7, 8, 9]);
    resolve(&mut g);
    let creation = g
        .trace()
        .occurrences()
        .filter_map(|row| row.actual.creation.as_ref())
        .filter(|row| row.predefined == Some(PredefinedToken::Blood))
        .map(|row| (row.controller, row.objects.len()))
        .collect::<Vec<_>>();
    assert_eq!(creation, [(P0, 2), (P1, 1)]);
    let [opposing]: [Object; 1] = tokens(&g, P1, "Blood Token").try_into().unwrap();
    assert_eq!(g.state.rules.cards[&opposing.id.card].owner, P1);
    assert_token(&g, opposing.id, PredefinedToken::Blood);
}

#[test]
fn cookbook_food_restores_from_an_activation_and_can_be_eaten() {
    let mut g = game(
        board(&[COOKBOOK])
            .permanent_or_hand("The Underworld Cookbook", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false),
    );
    let cookbook = Driver::object(&g, 0);
    Driver::action(&mut g, activate(cookbook, 0));
    let discard = Driver::object(&g, 1);
    finish_discard_cost(&mut g, discard);
    assert_eq!(
        g.state.rules.objects[&discard.card].zone,
        Zone::Graveyard { owner: P0 }
    );
    resolve(&mut g);
    let [food]: [Object; 1] = tokens(&g, P0, "Food Token").try_into().unwrap();
    assert_token(&g, food.id, PredefinedToken::Food);
    Driver::action(&mut g, activate(food.id, 0));
    Driver::pay(&mut g, &[2, 3]);
    resolve(&mut g);
    assert_eq!(g.state.rules.players[0].life, 43.into());
    assert!(g.object_id(food.id.card).is_none());
}

#[test]
fn blood_fountain_returns_up_to_two_and_keeps_the_remaining_legal_target() {
    for targets in [0, 2] {
        let mut g = game(
            board(&[FOUNTAIN, OOZE])
                .permanent_or_hand("Blood Fountain", 0, 0, false)
                .card("Grizzly Bears", 0, 0, Zone::Graveyard { owner: P0 })
                .card("Grizzly Bears", 0, 0, Zone::Graveyard { owner: P0 })
                .permanent_or_hand("Scavenging Ooze", 1, 1, false)
                .permanent_or_hand("Forest", 1, 1, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false),
        );
        let source = Driver::object(&g, 0);
        let bears = [Driver::object(&g, 1), Driver::object(&g, 2)];
        Driver::action(&mut g, activate(source, 0));
        let pick = Driver::request(&mut g, 1);
        assert!(matches!(pick.reason, Reason::Targets { .. }), "{pick:?}");
        assert_recoverable_pending(&g);
        let picks = bears[..targets]
            .iter()
            .map(|&object| pick.index(&Candidate::Object { object }).unwrap())
            .collect();
        g.respond(pick.player, pick.id, Answer::Pick { picks: vec![picks] })
            .unwrap();
        Driver::pay(&mut g, &[5, 6, 7, 8]);
        if targets > 0 {
            Driver::pass(&mut g);
            let ooze = Driver::object(&g, 3);
            Driver::action(&mut g, activate(ooze, 0));
            Driver::pick_object(&mut g, bears[0]);
            Driver::pay(&mut g, &[4]);
        }
        resolve(&mut g);
        assert_eq!(
            g.state.rules.objects[&source.card].zone,
            Zone::Graveyard { owner: P0 }
        );
        assert_eq!(hand(&g).len(), usize::from(targets > 0));
        if targets > 0 {
            assert_eq!(g.state.rules.objects[&bears[0].card].zone, Zone::Exile);
            assert_eq!(
                g.state.rules.objects[&bears[1].card].zone,
                Zone::Hand { owner: P0 }
            );
        }
    }
}
