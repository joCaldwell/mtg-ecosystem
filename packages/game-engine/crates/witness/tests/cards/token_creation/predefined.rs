//! CR 111.4, 111.10a–c,f,g, 601.2h, 614.6 and 707.2.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::PredefinedToken;
use mtg_core::HistoryFact;
use std::collections::BTreeSet;

use mtg_witness::record;

const FOUNTAIN: &str = record!("abfa5753-8c02-4e2f-8f98-b0636907293a");
const SERVITOR: &str = record!("5a3f9c4d-20a8-46aa-9cf3-3916f56a7906");
const COOKBOOK: &str = record!("37d5c720-d090-44bc-91df-0a7bab79a03e");
const DOUBLE: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
const RIP: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");
const ALLOY_ANIMIST: &str = record!("4acacdd2-a736-43a2-ad67-891b9bd124f8");
const DRESS_DOWN: &str = record!("c1cbbda0-e02b-4b9c-8669-ea87ca629520");
const TURN_TO_FROG: &str = record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");

fn activate(object: ObjectId, index: u32) -> Action<Rules> {
    Action::ActivateAbility {
        object,
        ability: ActivatedAbilityIdentity::Printed { index },
    }
}

fn mana_template(g: &Game, viewer: PlayerId, object: ObjectId) -> Option<PredefinedToken> {
    let handle = g.handle_for(viewer, object).unwrap();
    g.observe_seat(viewer.0)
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
    board
        .hand(0, "Rapacious Dragon")
        .battlefield_n(0, "Mountain", 5)
}

fn dragon_treasures(g: &mut Game) -> [Object; 2] {
    g.play_spell(0).pay(&[1, 2, 3, 4, 5]).to_priority();
    g.settle_and_recover();
    tokens(g, P0, "Treasure Token").try_into().unwrap()
}

fn animate_treasure(g: &mut Game, treasure: ObjectId, animist: u32, forests: &[u32]) {
    Driver::action(g, activate(g.obj(animist), 0));
    Driver::pick_object(g, treasure);
    Driver::pay(g, forests);
    g.settle_and_recover();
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
            .battlefield(0, "Alloy Animist")
            .battlefield_n(0, "Forest", 3)
            .hand(1, "Dress Down")
            .hand(1, "Turn to Frog")
            .battlefield(1, "Island")
            .battlefield(1, "Island"),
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
        g.settle_and_recover();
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
            action: CostChoiceAction::Discard
        },
    );
    assert_recoverable_pending(g);
    let before = g.observe_seat(P1.0);
    assert!(before.decision.is_none());
    let choice_candidate = Candidate::Object { object: discard };
    let answer = choice.pick_one(&choice_candidate).unwrap();
    assert!(g.respond(P1, choice.id, answer).is_err());
    select(g, &choice, &choice_candidate);
    assert_eq!(g.observe_seat(P1.0), before);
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
            .hand(0, "Blood Fountain")
            .battlefield(0, "Swamp")
            .battlefield(0, "Island")
            .battlefield(1, "Rest in Peace")
            .hand(0, "Grizzly Bears")
            .battlefield(1, "Swamp")
            .hand(1, "Grizzly Bears"),
    );
    g.play_spell(0).pay(&[1]).to_priority();
    g.settle_and_recover();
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
    let discard = g.obj(4);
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
    g.settle_and_recover();
    assert_eq!(hand(&g).len(), 1);
}

#[test]
fn blood_servitor_batches_doubled_blood_and_requires_a_card_to_discard() {
    let mut g = game(
        board(&[SERVITOR, DOUBLE])
            .hand(0, "Blood Servitor")
            .battlefield(0, "Doubling Season")
            .battlefield_n(0, "Island", 4)
            .hand(1, "Blood Servitor")
            .battlefield_n(1, "Island", 2)
            .battlefield(1, "Island"),
    );
    g.play_spell(0).pay(&[2, 3, 4]).to_priority();
    g.settle_and_recover();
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
        g.reply(&d, answer);
    }
    assert!(reached);
    g.play_spell(6).pay(&[7, 8, 9]).to_priority();
    g.settle_and_recover();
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
            .battlefield(0, "The Underworld Cookbook")
            .hand(0, "Grizzly Bears")
            .battlefield(0, "Island")
            .battlefield(0, "Island"),
    );
    let cookbook = g.obj(0);
    Driver::action(&mut g, activate(cookbook, 0));
    let discard = g.obj(1);
    finish_discard_cost(&mut g, discard);
    assert_eq!(
        g.state.rules.objects[&discard.card].zone,
        Zone::Graveyard { owner: P0 }
    );
    g.settle_and_recover();
    let [food]: [Object; 1] = tokens(&g, P0, "Food Token").try_into().unwrap();
    assert_token(&g, food.id, PredefinedToken::Food);
    Driver::action(&mut g, activate(food.id, 0));
    Driver::pay(&mut g, &[2, 3]);
    g.settle_and_recover();
    assert_eq!(g.state.rules.players[0].life, 43.into());
    assert!(g.object_id(food.id.card).is_none());
}
