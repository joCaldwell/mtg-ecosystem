//! CR 302.6, 601.2h, 605.3b, 734.1: the tap symbol and the written tap
//! cost pay together, with exact-incarnation reversal on a failed payment.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_compiler::CompileResult;
use mtg_contracts::{Capability, ChosenCostAction};

const CURRENT: &str = mtg_witness::CURRENT_MANIFEST;
const SENTINEL: &str = mtg_witness::record!("e2f98813-4f39-4135-b05b-407e9eb797f6");
const DRUM: &str = mtg_witness::record!("bdeb440d-a714-40e8-9038-f651e6ae45fb");

fn board(record: &str, name: &str, in_hand: bool) -> Board {
    let result = mtg_witness::compile(CURRENT, record);
    let CompileResult::Lowered { definition } = result else {
        panic!("{name} rejected: {result:?}");
    };
    assert!(
        definition
            .capabilities
            .contains(&Capability::ChosenObjectCostV1)
    );
    assert!(
        definition
            .mana_abilities
            .iter()
            .any(|ability| ability.costs.chosen().is_some())
    );
    with_definition(*definition, name, in_hand)
}

fn with_definition(definition: Definition, name: &str, in_hand: bool) -> Board {
    let catalog = mtg_witness::catalog_defs([definition]);
    Board::from_catalog(catalog, "chosen-mana-tap-witness").permanent_or_hand(name, 0, 0, in_hand)
}

fn begin(game: &mut Game, payment: bool) {
    let object = game.obj(0);
    begin_mana_for(game, object, payment);
}

fn begin_mana_for(game: &mut Game, object: ObjectId, payment: bool) {
    let request = game.req();
    let answer = if payment {
        Answer::Pay {
            pay: PayAnswer::Activate {
                source: request
                    .index(&Candidate::Action {
                        action: Action::ActivateMana { object },
                    })
                    .unwrap(),
            },
        }
    } else {
        request.activate_mana(object)
    };
    Driver::answer(game, u64::MAX, answer);
}

fn choose_and_produce(game: &mut Game, helper: u32) {
    let choice = game.req();
    assert_eq!(
        choice.reason,
        Reason::ChosenObjectCost {
            action: CostChoiceAction::Tap
        }
    );
    let object = game.obj(helper);
    assert_eq!(choice.candidates, [Candidate::Object { object }]);
    assert!(!game.state.rules.objects[&CardId(0)].tapped);
    assert!(!game.state.rules.objects[&CardId(helper)].tapped);
    assert_recoverable((&*game).into());
    Driver::pick_object(game, object);
    let choice = game.req();
    assert!(matches!(choice.reason, Reason::ManaColor { .. }));
    assert!(game.state.rules.objects[&CardId(0)].tapped);
    assert!(game.state.rules.objects[&CardId(helper)].tapped);
    assert_recoverable((&*game).into());
    let answer = choice
        .pick_one(&Candidate::Color { color: Color::G })
        .unwrap();
    Driver::answer(game, u64::MAX, answer);
    game.req();
    assert_eq!(
        game.state.rules.players[0].mana.get(&Color::G),
        Some(&1.into())
    );
}

#[test]
fn chosen_mana_tap_accepts_a_summoning_sick_helper_and_can_reverse_both_costs() {
    for (record, name) in [(SENTINEL, "Jaspera Sentinel"), (DRUM, "Springleaf Drum")] {
        let mut game = Game::new(
            board(record, name, false)
                .hand(0, "Llanowar Elves")
                .battlefield(0, "Forest")
                .battlefield(1, "Llanowar Elves")
                .hand(0, "Colossal Dreadmaw")
                .libraries("Forest", 4)
                .prepare(),
        );
        let source = game.obj(0);
        let decision = game.req();
        assert!(
            decision
                .index(&Candidate::Action {
                    action: Action::ActivateMana { object: source },
                })
                .is_none()
        );
        game.play_spell(1).pay(&[2]).to_priority();
        for _ in 0..game.live_players().len() {
            Driver::pass(&mut game);
        }
        assert!(!game.state.rules.objects[&CardId(1)].attack_ready);
        let pool = game.state.rules.players[0].mana.clone();
        Driver::cast(&mut game, CardId(4));
        begin(&mut game, true);
        choose_and_produce(&mut game, 1);
        Driver::answer(
            &mut game,
            u64::MAX,
            Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: true,
                },
            },
        );
        game.req();
        assert!(!game.state.rules.objects[&CardId(0)].tapped);
        assert!(!game.state.rules.objects[&CardId(1)].tapped);
        assert!(game.state.rules.objects[&CardId(2)].tapped);
        assert!(game.state.rules.stack.is_empty());
        assert_eq!(game.state.rules.players[0].mana, pool);
        assert_recoverable((&game).into());
    }
}

const RELIC: &str = mtg_witness::record!("4d9554de-c005-41ab-a941-39328ebff9de");
const MINES: &str = mtg_witness::record!("583cdebe-0195-45be-bd2e-5765f07cb902");

fn choose_mana_ability(game: &mut Game, index: u32) {
    let choice = game.req();
    let answer = choice
        .pick_one(&Candidate::ManaAbility {
            ability: mtg_core::ManaAbilityIdentity::Printed { index },
        })
        .unwrap();
    Driver::answer(game, u64::MAX, answer);
}

// CR 302.6: written tap uses the legendary creature's untapped state,
// including a helper that entered this turn. The Relic has no symbol cost.
#[test]
fn relic_of_legends_taps_a_legendary_creature_with_the_source_already_tapped() {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [RELIC, MINES] {
        let CompileResult::Lowered { definition } = mtg_witness::compile_pinned(raw) else {
            panic!("legendary permanent must lower");
        };
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    for nested in [false, true] {
        let prepared = Board::from_catalog(catalog.clone(), "relic-written-tap")
            .battlefield(0, "Relic of Legends")
            .hand(0, "Isamaru, Hound of Konda")
            .battlefield(0, "Plains")
            .battlefield(0, "Mines of Moria")
            .battlefield(0, "Grizzly Bears")
            .battlefield(1, "Isamaru, Hound of Konda")
            .hand(0, "Colossal Dreadmaw")
            .empty_libraries()
            .prepare();
        let mut game = Game::new(prepared);
        game.play_spell(1).pay(&[2]).to_priority();
        for _ in game.live_players() {
            Driver::pass(&mut game);
        }
        game.req();
        let helper = game.obj(1);
        assert!(!game.current(helper).unwrap().attack_ready);
        assert_eq!(game.current(helper).unwrap().zone, Zone::Battlefield);
        begin(&mut game, false);
        choose_mana_ability(&mut game, 0);
        let color = game.req();
        let answer = color
            .pick_one(&Candidate::Color { color: Color::G })
            .unwrap();
        Driver::answer(&mut game, u64::MAX, answer);

        if nested {
            Driver::cast(&mut game, CardId(6));
        }
        begin(&mut game, nested);
        choose_mana_ability(&mut game, 1);
        let tap = game.req();
        assert_eq!(tap.candidates, [Candidate::Object { object: helper }]);
        assert!(game.state.rules.objects[&CardId(0)].tapped);
        assert_recoverable((&game).into());
        Driver::pick_object(&mut game, helper);
        let color = game.req();
        assert_recoverable((&game).into());
        let answer = color
            .pick_one(&Candidate::Color { color: Color::U })
            .unwrap();
        Driver::answer(&mut game, u64::MAX, answer);
        let request = game.req();
        assert!(game.current(helper).unwrap().tapped);
        assert_eq!(
            game.state.rules.players[0].mana.get(&Color::U),
            Some(&1.into())
        );
        let source = game.obj(0);
        assert!(
            request
                .index(&Candidate::Action {
                    action: Action::ActivateMana { object: source }
                })
                .is_none()
        );
        if nested {
            forged_relic_receipts_reject(&game, helper);

            Driver::answer(
                &mut game,
                u64::MAX,
                Answer::Pay {
                    pay: PayAnswer::Finish {
                        undo_on_failure: true,
                    },
                },
            );
            game.req();
            assert!(game.current(source).unwrap().tapped);
            assert!(!game.current(helper).unwrap().tapped);
            assert!(
                game.state.rules.players[0]
                    .mana
                    .get(&Color::U)
                    .is_none_or(|n| *n == 0.into())
            );
        }
        assert_recoverable((&game).into());
    }
}

/// CR 602.2b, 605.3a: the open Relic receipt names its ability and the
/// legendary creature its written tap used. A receipt whose paying
/// permanent is a nonlegendary creature, or which names the Relic's other
/// ability (which has no written tap), fails state validation and restore.
fn forged_relic_receipts_reject(game: &Game, helper: ObjectId) {
    let edit = |forge: &dyn Fn(&mut mtg_core::ManaActivationReceipt), board: &dyn Fn(&mut Game)| {
        let mut forged = game.fork();
        let (Frame::Mana { cast } | Frame::Payment { cast, .. }) = &mut forged.state.rules.frame
        else {
            panic!("an open payment");
        };
        let receipt = cast
            .mana_activations
            .iter_mut()
            .find(|a| a.written_taps.iter().any(|tap| tap.object == helper))
            .expect("the Relic's receipt");
        assert_eq!(receipt.written_taps.len(), 1);
        forge(receipt);
        board(&mut forged);
        let err = forged.validate_state().unwrap_err();
        let mut snapshot: serde_json::Value =
            serde_json::from_str(&forged.snapshot().unwrap()).unwrap();
        snapshot["state_sha256"] = mtg_contracts::digest(&snapshot["state"]).unwrap().into();
        let restored = Game::restore(forged.prepared.as_ref().clone(), &snapshot.to_string());
        assert_eq!(restored.err(), Some(err.clone()));
        err
    };
    // Grizzly Bears, tapped as if the written tap had used it.
    let bears = game.obj(4);
    let before = game.object_before(bears).unwrap();
    let err = edit(
        &|receipt| {
            receipt.written_taps[0].object = bears;
            receipt.written_taps[0].before = Some(Box::new(before.clone()));
        },
        &|g| {
            g.state.rules.objects.get_mut(&CardId(4)).unwrap().tapped = true;
            g.state.rules.objects.get_mut(&helper.card).unwrap().tapped = false;
        },
    );
    assert_eq!(err, "mana receipt ability evidence");
    let err = edit(
        &|receipt| receipt.ability = ManaAbilityIdentity::Printed { index: 0 },
        &|_| {},
    );
    assert_eq!(err, "mana receipt ability evidence");
}

use mtg_witness::record as frozen;

const HERITAGE: &str = frozen!("0b7f9c71-6f3c-4056-9bed-04b9f2296f3b");
const BAYLEN: &str = frozen!("73dc28a7-37ac-4b16-aa00-967c9c44d979");
const DRAGON: &str = frozen!("0944ec2e-1dd9-459f-8f1d-667242cf52fe");
const COOKBOOK: &str = frozen!("37d5c720-d090-44bc-91df-0a7bab79a03e");
const FOUNTAIN: &str = frozen!("abfa5753-8c02-4e2f-8f98-b0636907293a");

fn cohort_catalog(records: &[&str]) -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for record in records {
        let result = mtg_witness::compile(CURRENT, record);
        let CompileResult::Lowered { definition } = result else {
            panic!("frozen cohort card did not lower: {result:?}");
        };
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

fn cohort_board(records: &[&str]) -> Board {
    Board::from_catalog(cohort_catalog(records), "fixed-count-written-tap")
}

fn offer(game: &mut Game, action: ChosenCostAction) -> Decision<Rules> {
    let next = game.req();
    assert_eq!(
        next.reason,
        Reason::ChosenObjectCost {
            action: action.into()
        }
    );
    assert_restorable(game);
    next
}

fn offer_taps(game: &mut Game, objects: &[ObjectId]) -> Decision<Rules> {
    let next = offer(game, ChosenCostAction::Tap);
    assert_eq!(
        next.candidates,
        objects
            .iter()
            .map(|&object| Candidate::Object { object })
            .collect::<Vec<_>>()
    );
    next
}

fn select_taps(game: &mut Game, objects: &[ObjectId]) {
    for &object in objects {
        offer(game, ChosenCostAction::Tap);
        Driver::pick_object(game, object);
    }
}

fn choose_color(game: &mut Game, color: Color) {
    let next = game.req();
    assert!(matches!(next.reason, Reason::ManaColor { .. }));
    assert_restorable(game);
    let answer = next.pick_one(&Candidate::Color { color }).unwrap();
    game.reply(&next, answer);
    game.req();
    assert_restorable(game);
}

fn resolve_cohort_spell(game: &mut Game) {
    for _ in 0..24 {
        let next = game.req();
        assert_eq!(next.reason, Reason::Priority);
        if game.state.rules.stack.is_empty() {
            break;
        }
        Driver::pass(game);
    }
    assert!(game.state.rules.stack.is_empty());
    assert_restorable(game);
}

fn activate_printed(game: &mut Game, card: u32, index: u32) {
    let object = game.obj(card);
    Driver::action(
        game,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index },
        },
    );
}

fn forge_active_cost(game: &Game, edit: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut snapshot: serde_json::Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    edit(&mut snapshot["state"]["frame"]["activation"]);
    snapshot["state_sha256"] = mtg_contracts::digest(&snapshot["state"]).unwrap().into();
    Game::restore(game.prepared.as_ref().clone(), &snapshot.to_string())
        .err()
        .expect("forged activation restores")
}

fn forge_order(game: &Game, selected: &[ObjectId]) -> String {
    forge_active_cost(game, |activation| {
        activation.as_object_mut().unwrap().remove("chosen_prefix");
        activation["stage"] = serde_json::json!("order");
        activation["order"] = serde_json::json!({
            "spending": {}, "restricted": [], "selected": selected, "order": null,
        });
    })
}

#[test]
fn written_mana_tap_cannot_count_the_reserved_tap_symbol_source() {
    let mut game = Game::new(
        board(SENTINEL, "Jaspera Sentinel", false)
            .battlefield(0, "Llanowar Elves")
            .libraries("Forest", 4)
            .prepare(),
    );
    let source = game.obj(0);
    let helper = game.obj(1);
    begin(&mut game, false);
    offer_taps(&mut game, &[helper]);
    assert!(forge_order(&game, &[source]).contains("unpayable chosen mana cost"));
}

#[test]
fn heritage_druid_uses_a_fixed_cohort_and_restarts_a_departed_prefix() {
    let mut g = Game::new(
        cohort_board(&[HERITAGE])
            .battlefield(0, "Heritage Druid")
            .permanent_or_hand("Llanowar Elves", 1, 0, false)
            .battlefield(0, "Llanowar Elves")
            .hand(0, "Llanowar Elves")
            .battlefield(0, "Forest")
            .battlefield(2, "Llanowar Elves")
            .battlefield(0, "Llanowar Elves")
            .libraries("Forest", 4)
            .prepare(),
    );
    let [source, stolen, ready, new_elf, tapped] = [0, 1, 2, 3, 6].map(|n| g.obj(n));
    Driver::action(&mut g, Action::ActivateMana { object: tapped });
    g.play_spell(3).pay(&[]).to_priority();
    resolve_cohort_spell(&mut g);
    let new_elf = g.object_id(new_elf.card).unwrap();
    assert!(!g.current(new_elf).unwrap().attack_ready);

    begin(&mut g, false);
    offer_taps(&mut g, &[source, stolen]);
    Driver::pick_object(&mut g, stolen);
    offer_taps(&mut g, &[ready]);
    forge_active_cost(&g, |activation| {
        activation["chosen_prefix"] = serde_json::json!([stolen, ready, new_elf]);
    });
    forge_active_cost(&g, |activation| {
        activation["chosen_prefix"] = serde_json::json!([g.obj(5)]);
    });
    forge_active_cost(&g, |activation| {
        activation["chosen_prefix"][0]["incarnation"] = serde_json::json!(99);
    });
    forge_active_cost(&g, |activation| {
        activation["stage"] = serde_json::json!("payment");
    });
    forge_active_cost(&g, |activation| {
        activation["order"] = serde_json::json!({
            "spending": {}, "restricted": [], "selected": [stolen], "order": null,
        });
    });
    assert!(forge_order(&g, &[stolen]).contains("unpayable chosen mana cost"));
    let mut completed = g.fork();
    Driver::pick_object(&mut completed, ready);
    offer_taps(&mut completed, &[new_elf]);
    Driver::pick_object(&mut completed, new_elf);
    completed.req();
    assert_eq!(completed.mana(PlayerId(0), Color::G), Some(3.into()));
    assert!(completed.current(stolen).unwrap().tapped);
    assert!(completed.current(new_elf).unwrap().tapped);
    assert!(!completed.current(source).unwrap().tapped);
    assert_restorable(&completed);

    g.concede(PlayerId(1)).unwrap();
    offer_taps(&mut g, &[source]);
    assert_ne!(g.zone(stolen), Some(Zone::Battlefield));
    Driver::pick_object(&mut g, source);
    offer_taps(&mut g, &[ready]);
    Driver::pick_object(&mut g, ready);
    offer_taps(&mut g, &[new_elf]);
    Driver::pick_object(&mut g, new_elf);
    g.req();
    assert_eq!(g.mana(PlayerId(0), Color::G), Some(3.into()));
    assert!(g.current(source).unwrap().tapped);
    assert_restorable(&g);
}

#[path = "chosen_mana_sacrifice_tests.rs"]
mod chosen_mana_sacrifice_tests;

fn baylen_board() -> (Game, [ObjectId; 4]) {
    let mut g = Game::new(
        cohort_board(&[BAYLEN, DRAGON, COOKBOOK, FOUNTAIN])
            .battlefield(0, "Baylen, the Haymaker")
            .hand(0, "Rapacious Dragon")
            .battlefield(0, "The Underworld Cookbook")
            .hand(0, "Grizzly Bears")
            .hand(0, "Blood Fountain")
            .battlefield(0, "Swamp")
            .hand(0, "Llanowar Elves")
            .hand(0, "Colossal Dreadmaw")
            .battlefield_n(0, "Mountain", 5)
            .libraries("Forest", 4)
            .prepare(),
    );
    activate_printed(&mut g, 2, 0);
    let discard = g.obj(3);
    offer(&mut g, ChosenCostAction::Discard);
    Driver::pick_object(&mut g, discard);
    resolve_cohort_spell(&mut g);
    g.play_spell(1).pay(&[8, 9, 10, 11, 12]).to_priority();
    resolve_cohort_spell(&mut g);
    g.play_spell(4).pay(&[5]).to_priority();
    resolve_cohort_spell(&mut g);
    let [food, treasure, other_treasure, blood] = g
        .state
        .rules
        .tokens
        .keys()
        .map(|&card| g.object_id(card).unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .expect("Food, two Treasures, and Blood");
    (g, [food, treasure, other_treasure, blood])
}

#[test]
fn baylen_reuses_the_tap_selector_for_mana_draw_and_counters() {
    let (g, tokens) = baylen_board();
    let source = g.obj(0);
    let mut draw = g.fork();
    activate_printed(&mut draw, 0, 0);
    select_taps(&mut draw, &tokens[..3]);
    let before = draw.state.rules.libraries[&PlayerId(0)].len();
    resolve_cohort_spell(&mut draw);
    assert_eq!(draw.state.rules.libraries[&PlayerId(0)].len() + 1, before);
    let only_one = draw.req();
    assert!(
        only_one
            .index(&Candidate::Action {
                action: Action::ActivateMana { object: source }
            })
            .is_none()
    );

    let mut counters = g.fork();
    activate_printed(&mut counters, 0, 1);
    select_taps(&mut counters, &tokens);
    resolve_cohort_spell(&mut counters);
    assert_eq!(
        counters.current(source).unwrap().plus_one_counters,
        3.into()
    );
    assert!(
        counters
            .current_keywords(source)
            .contains(&mtg_contracts::KeywordAbility::Trample)
    );

    let mut advice = g.fork();
    begin(&mut advice, false);
    select_taps(&mut advice, &tokens[1..3]);
    choose_color(&mut advice, Color::U);
    Driver::cast(&mut advice, CardId(6));
    advice.req();
    crate::payment_advice::assert_no_advice(&advice, PlayerId(0));
    begin(&mut advice, true);
    select_taps(&mut advice, &[tokens[0], tokens[3]]);
    choose_color(&mut advice, Color::G);
    Driver::pay(&mut advice, &[]);
    resolve_cohort_spell(&mut advice);
    assert_eq!(
        advice.current(advice.obj(6)).unwrap().zone,
        Zone::Battlefield
    );
}
