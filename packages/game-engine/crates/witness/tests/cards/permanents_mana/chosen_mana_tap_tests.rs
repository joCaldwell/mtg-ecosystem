//! CR 302.6, 601.2h, 605.3b, 733.1: the tap symbol and the written tap
//! cost pay together, with exact-incarnation reversal on a failed payment.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_compiler::CompileResult;
use mtg_contracts::{Capability, ChosenCostAction, CostTerm, ObjectCost, kir};

const CURRENT: &str = mtg_witness::CURRENT_MANIFEST;
const SENTINEL: &str =
    include_str!("../../../../../tests/fixtures/cards/e2f98813-4f39-4135-b05b-407e9eb797f6.json");
const SETTLEMENT: &str =
    include_str!("../../../../../tests/fixtures/cards/e6b77545-de5c-4f4a-b7ea-83498fb33ba8.json");
const DRUM: &str =
    include_str!("../../../../../tests/fixtures/cards/bdeb440d-a714-40e8-9038-f651e6ae45fb.json");

#[test]
fn chosen_mana_tap_validates_the_filter_before_deriving_tiers() {
    let result = mtg_witness::compile(CURRENT, SENTINEL);
    let CompileResult::Lowered { mut definition } = result else {
        panic!("Jaspera Sentinel rejected: {result:?}");
    };
    for filter in [
        kir::Pred(vec![kir::Atom::Attacking]),
        kir::Pred(vec![kir::Atom::Is {
            object: kir::Ref::Source,
        }]),
    ] {
        let [
            CostTerm::TapSource,
            CostTerm::Object {
                cost: ObjectCost::Chosen(cost),
            },
        ] = definition.mana_abilities[0].costs.0.as_mut_slice()
        else {
            panic!("expected tap symbol and a chosen tap term");
        };
        cost.filter = filter;
        assert!(definition.validate().is_err());
        assert!(kir::definition_tiers(&definition).is_err());
    }
}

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
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(definition);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "chosen-mana-tap-witness")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand(name, 0, 0, in_hand)
}

fn begin(game: &mut Game, payment: bool) {
    let object = Driver::object(game, 0);
    let request = Driver::request(game, u64::MAX);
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
    let choice = Driver::request(game, u64::MAX);
    assert_eq!(
        choice.reason,
        Reason::ChosenObjectCost {
            action: ChosenCostAction::Tap
        }
    );
    let object = Driver::object(game, helper);
    assert_eq!(choice.candidates, [Candidate::Object { object }]);
    assert!(!game.state.rules.objects[&CardId(0)].tapped);
    assert!(!game.state.rules.objects[&CardId(helper)].tapped);
    assert_recoverable((&*game).into());
    Driver::pick_object(game, object);
    let choice = Driver::request(game, u64::MAX);
    assert!(matches!(choice.reason, Reason::ManaColor { .. }));
    assert!(game.state.rules.objects[&CardId(0)].tapped);
    assert!(game.state.rules.objects[&CardId(helper)].tapped);
    assert_recoverable((&*game).into());
    let answer = choice
        .pick_one(&Candidate::Color { color: Color::G })
        .unwrap();
    Driver::answer(game, u64::MAX, answer);
    Driver::request(game, u64::MAX);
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
                .permanent_or_hand("Llanowar Elves", 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Llanowar Elves", 1, 1, false)
                .permanent_or_hand("Colossal Dreadmaw", 0, 0, true)
                .libraries("Forest", 4)
                .prepare(),
        );
        let source = Driver::object(&game, 0);
        let decision = Driver::request(&mut game, u64::MAX);
        assert!(
            decision
                .index(&Candidate::Action {
                    action: Action::ActivateMana { object: source },
                })
                .is_none()
        );
        Driver::cast(&mut game, CardId(1));
        Driver::pay(&mut game, &[2]);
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
        Driver::request(&mut game, u64::MAX);
        assert!(!game.state.rules.objects[&CardId(0)].tapped);
        assert!(!game.state.rules.objects[&CardId(1)].tapped);
        assert!(game.state.rules.objects[&CardId(2)].tapped);
        assert!(game.state.rules.stack.is_empty());
        assert_eq!(game.state.rules.players[0].mana, pool);
        assert_recoverable((&game).into());
    }
}

#[test]
fn chosen_mana_tap_requires_the_source_to_be_ready() {
    let mut game = Game::new(
        board(SENTINEL, "Jaspera Sentinel", true)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .libraries("Forest", 4)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[2]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    let decision = Driver::request(&mut game, u64::MAX);
    assert!(!game.state.rules.objects[&CardId(0)].attack_ready);
    assert!(!game.state.rules.objects[&CardId(1)].tapped);
    let source = Driver::object(&game, 0);
    assert!(
        decision
            .index(&Candidate::Action {
                action: Action::ActivateMana { object: source },
            })
            .is_none()
    );
    assert_recoverable((&game).into());
}

#[test]
fn chosen_mana_tap_keeps_an_independent_fixed_color_ability() {
    let prepare = || board(SETTLEMENT, "Holdout Settlement", false);
    for helper in [false, true] {
        let board = prepare();
        let board = if helper {
            board.permanent_or_hand("Llanowar Elves", 0, 0, false)
        } else {
            board
        };
        let mut game = Game::new(board.libraries("Forest", 4).prepare());
        begin(&mut game, false);
        let choice = Driver::request(&mut game, u64::MAX);
        let ability = if helper { 1 } else { 0 };
        assert_eq!(choice.candidates.len(), if helper { 2 } else { 1 });
        let answer = choice
            .pick_one(&Candidate::ManaAbility {
                ability: mtg_core::ManaAbilityIdentity::Printed { index: ability },
            })
            .unwrap();
        Driver::answer(&mut game, u64::MAX, answer);
        if helper {
            choose_and_produce(&mut game, 1);
        } else {
            Driver::request(&mut game, u64::MAX);
            assert_eq!(
                game.state.rules.players[0].mana.get(&Color::C),
                Some(&1.into())
            );
        }
        assert_recoverable((&game).into());
    }
}

const RELIC: &str =
    include_str!("../../../../../tests/fixtures/cards/4d9554de-c005-41ab-a941-39328ebff9de.json");
const STALWART: &str =
    include_str!("../../../../../tests/fixtures/cards/ce291948-125d-493d-8770-8b3aac515f9b.json");
const MINES: &str =
    include_str!("../../../../../tests/fixtures/cards/583cdebe-0195-45be-bd2e-5765f07cb902.json");

fn choose_mana_ability(game: &mut Game, index: u32) {
    let choice = Driver::request(game, u64::MAX);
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
        let prepared = Board::new(catalog.clone(), "relic-written-tap")
            .seats(2)
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Relic of Legends", 0, 0, false)
            .permanent_or_hand("Isamaru, Hound of Konda", 0, 0, true)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Mines of Moria", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Isamaru, Hound of Konda", 1, 1, false)
            .permanent_or_hand("Colossal Dreadmaw", 0, 0, true)
            .prepare();
        let mut game = Game::new(prepared);
        Driver::cast(&mut game, CardId(1));
        Driver::pay(&mut game, &[2]);
        for _ in game.live_players() {
            Driver::pass(&mut game);
        }
        Driver::request(&mut game, u64::MAX);
        let helper = Driver::object(&game, 1);
        assert!(!game.current(helper).unwrap().attack_ready);
        assert_eq!(game.current(helper).unwrap().zone, Zone::Battlefield);
        begin(&mut game, false);
        choose_mana_ability(&mut game, 0);
        let color = Driver::request(&mut game, u64::MAX);
        let answer = color
            .pick_one(&Candidate::Color { color: Color::G })
            .unwrap();
        Driver::answer(&mut game, u64::MAX, answer);

        if nested {
            Driver::cast(&mut game, CardId(6));
        }
        begin(&mut game, nested);
        choose_mana_ability(&mut game, 1);
        let tap = Driver::request(&mut game, u64::MAX);
        assert_eq!(tap.candidates, [Candidate::Object { object: helper }]);
        assert!(game.state.rules.objects[&CardId(0)].tapped);
        assert_recoverable((&game).into());
        Driver::pick_object(&mut game, helper);
        let color = Driver::request(&mut game, u64::MAX);
        assert_recoverable((&game).into());
        let answer = color
            .pick_one(&Candidate::Color { color: Color::U })
            .unwrap();
        Driver::answer(&mut game, u64::MAX, answer);
        let request = Driver::request(&mut game, u64::MAX);
        assert!(game.current(helper).unwrap().tapped);
        assert_eq!(
            game.state.rules.players[0].mana.get(&Color::U),
            Some(&1.into())
        );
        let source = Driver::object(&game, 0);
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
            Driver::request(&mut game, u64::MAX);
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
    let bears = Driver::object(game, 4);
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

#[test]
fn citanul_stalwart_offers_each_creature_or_artifact_once() {
    let mut game = Game::new(
        board(STALWART, "Citanul Stalwart", false)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Darksteel Myr", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .prepare(),
    );
    begin(&mut game, false);
    let tap = Driver::request(&mut game, u64::MAX);
    let helper = Driver::object(&game, 3);
    assert_eq!(
        tap.candidates,
        [1, 2, 3].map(|i| Candidate::Object {
            object: Driver::object(&game, i)
        })
    );
    assert_recoverable((&game).into());
    Driver::pick_object(&mut game, helper);
    let color = Driver::request(&mut game, u64::MAX);
    assert_recoverable((&game).into());
    let answer = color
        .pick_one(&Candidate::Color { color: Color::U })
        .unwrap();
    Driver::answer(&mut game, u64::MAX, answer);
    Driver::request(&mut game, u64::MAX);
    assert!(game.current(Driver::object(&game, 0)).unwrap().tapped);
    assert!(game.current(helper).unwrap().tapped);
    assert_eq!(
        game.state.rules.players[0].mana.get(&Color::U),
        Some(&1.into())
    );
    assert_recoverable((&game).into());
}

#[test]
fn a_written_mana_tap_can_use_its_own_summoning_sick_source() {
    let CompileResult::Lowered { mut definition } = mtg_witness::compile(CURRENT, SENTINEL) else {
        panic!("Jaspera Sentinel must lower");
    };
    // Checked synthetic: Jaspera Sentinel's written tap without the
    // separate {T} symbol or "another", so CR 302.6 permits self-payment.
    let costs = &mut definition.mana_abilities[0].costs.0;
    assert_eq!(costs.remove(0), CostTerm::TapSource);
    let [
        CostTerm::Object {
            cost: ObjectCost::Chosen(cost),
        },
    ] = costs.as_mut_slice()
    else {
        panic!("expected one written tap");
    };
    cost.another = false;
    definition.source_labels = None;
    definition.capabilities = definition.requirements();
    definition.validate().unwrap();
    let mut game = Game::new(
        with_definition(*definition, "Jaspera Sentinel", true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Colossal Dreadmaw", 0, 0, true)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1]);
    for _ in game.live_players() {
        Driver::pass(&mut game);
    }
    assert!(!game.state.rules.objects[&CardId(0)].attack_ready);
    Driver::cast(&mut game, CardId(2));
    begin(&mut game, true);
    choose_and_produce(&mut game, 0);
    Driver::answer(
        &mut game,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    Driver::request(&mut game, u64::MAX);
    assert!(!game.state.rules.objects[&CardId(0)].tapped);
    assert!(
        game.state.rules.players[0]
            .mana
            .values()
            .all(|n| *n == 0.into())
    );
    assert_recoverable((&game).into());
}
