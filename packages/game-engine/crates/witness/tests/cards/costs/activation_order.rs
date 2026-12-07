use super::*;
use mtg_contracts::kir::{Amount, PlayerExpr, Verb};
use mtg_contracts::{
    ActivatedAbility, ActivationCost, ChosenCostAction, ChosenObjectCost, CostTerm,
    FunctioningZone, Instruction, ObjectCost, SpellProgram, SpellResolution, SpellTiming,
};

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const POACHER: &str = record!("0287d541-3f73-4c8b-9a77-87f99898758d");
const MARAXUS: &str = record!("af4b67c5-53dc-4e4d-9ec4-fa51cc3cd49a");
const KRESH: &str = record!("6343cf6f-b1e3-49ce-8933-8fe6c9dc83f3");
const TOWER: &str = record!("1861e642-21d5-4232-89f3-b5557f2946c1");

fn begin(g: &mut Game) -> ObjectId {
    let source = Driver::object(g, 0);
    Driver::action(
        g,
        Action::ActivateAbility {
            object: source,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    source
}

fn sacrifice(g: &mut Game, card: u32) {
    let object = Driver::object(g, card);
    pick(g, 0, Reason::SacrificeCost, &[Candidate::Object { object }]);
}

fn order(g: &mut Game, sacrifice_first: bool) {
    let d = expect(g, 0, Reason::OrderCosts);
    assert_eq!(
        d.candidates,
        [
            Candidate::CostTerm { order: vec![0, 1] },
            Candidate::CostTerm { order: vec![1, 0] },
        ]
    );
    assert_recoverable((&*g).into());
    let choice = d.candidates[usize::from(sacrifice_first)].clone();
    answer_candidate(g, &d, choice);
}

#[test]
fn druid_can_tap_then_sacrifice_itself_without_an_order_choice() {
    let mut g = Game::new(
        board(&[(QUAGMIRE_DRUID, None)])
            .permanent_or_hand("Quagmire Druid", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Glorious Anthem", 1, 1, false)
            .empty_libraries()
            .prepare(),
    );
    begin(&mut g);
    let target = Driver::object(&g, 2);
    Driver::pick_object(&mut g, target);
    Driver::pay(&mut g, &[1]);
    sacrifice(&mut g, 0);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Some(Zone::Graveyard { owner: PlayerId(0) }));
    assert_eq!(zone(&g, 2), Some(Zone::Graveyard { owner: PlayerId(1) }));
}

fn accept_kresh(g: &mut Game, card: u32, power: i64) {
    loop {
        let d = Driver::request(g, 1);
        match d.reason {
            Reason::Priority => Driver::pass(g),
            Reason::OptionalEffect => {
                assert_eq!(d.player, PlayerId(1));
                answer_candidate(g, &d, Candidate::Flag { flag: Flag::Accept });
                break;
            }
            reason => panic!("expected Kresh's optional trigger, got {reason:?}"),
        }
    }
    settle(g);
    assert_eq!(
        g.current(Driver::object(g, card))
            .unwrap()
            .plus_one_counters,
        Quantity::from(power)
    );
}

/// CR 601.2h, 608.2h: another ability can care about the departing
/// permanent's layered look-back facts, even if the paid ability does not.
#[test]
fn druid_offers_distinct_orders_that_change_kreshs_capture() {
    for sacrifice_first in [false, true] {
        let mut g = Game::new(
            board(&[(QUAGMIRE_DRUID, None), (MARAXUS, None), (KRESH, None)])
                .permanent_or_hand("Quagmire Druid", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Maraxus of Keld", 0, 0, false)
                .permanent_or_hand("Kresh the Bloodbraided", 1, 1, false)
                .permanent_or_hand("Glorious Anthem", 1, 1, false)
                .empty_libraries()
                .prepare(),
        );
        let druid = begin(&mut g);
        let target = Driver::object(&g, 4);
        Driver::pick_object(&mut g, target);
        Driver::pay(&mut g, &[1]);
        sacrifice(&mut g, 2);
        order(&mut g, sacrifice_first);
        assert!(!g.current(druid).unwrap().tapped);
        assert_eq!(zone(&g, 2), Some(Zone::Battlefield));
        accept_kresh(&mut g, 3, if sacrifice_first { 2 } else { 1 });
    }
}

fn poacher(fodder: &str) -> Game {
    Game::new(
        board(&[(POACHER, None), (MARAXUS, None)])
            .permanent_or_hand("Bushmeat Poacher", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand(fodder, 0, 0, false)
            .libraries("Island", 2)
            .prepare(),
    )
}

/// Bushmeat Poacher reads the sacrificed creature's toughness as it left.
/// Maraxus counts each untapped artifact, creature or land once.
#[test]
fn poacher_gains_exact_life_for_either_maraxus_payment_order() {
    for sacrifice_first in [false, true] {
        let mut g = poacher("Maraxus of Keld");
        let before = life(&g, 0);
        begin(&mut g);
        Driver::pay(&mut g, &[1]);
        sacrifice(&mut g, 2);
        order(&mut g, sacrifice_first);
        settle(&mut g);
        assert_eq!(
            life(&g, 0),
            plus(&before, if sacrifice_first { 2 } else { 1 })
        );
        assert_eq!(hand_size(&g, 0), 1);
    }
}

#[test]
fn poacher_with_bears_coalesces_equivalent_orders() {
    let mut g = poacher("Grizzly Bears");
    let before = life(&g, 0);
    begin(&mut g);
    Driver::pay(&mut g, &[1]);
    sacrifice(&mut g, 2);
    settle(&mut g);
    assert_eq!(life(&g, 0), plus(&before, 2));
    assert_eq!(hand_size(&g, 0), 1);
}

#[test]
fn departing_owner_cancels_the_ordered_payment_for_its_permanent() {
    let mut g = Game::new(
        board(&[(POACHER, None), (MARAXUS, None)])
            .permanent_or_hand("Bushmeat Poacher", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Maraxus of Keld", 2, 0, false)
            .libraries("Island", 2)
            .prepare(),
    );
    let source = begin(&mut g);
    Driver::pay(&mut g, &[1]);
    sacrifice(&mut g, 2);
    expect(&mut g, 0, Reason::OrderCosts);
    g.concede(PlayerId(2)).unwrap();
    expect(&mut g, 0, Reason::Priority);
    assert!(g.state.rules.stack.is_empty());
    assert!(!g.current(source).unwrap().tapped);
    assert_recoverable((&g).into());
}

#[test]
fn restore_rejects_a_rehashed_order_outside_the_offered_representatives() {
    let mut g = poacher("Maraxus of Keld");
    begin(&mut g);
    Driver::pay(&mut g, &[1]);
    sacrifice(&mut g, 2);
    let d = expect(&mut g, 0, Reason::OrderCosts);
    answer_candidate(&mut g, &d, Candidate::CostTerm { order: vec![0, 1] });
    assert!(matches!(
        g.advance(Budget::new(1)),
        Advance::Suspended { .. }
    ));
    checked(&g);

    let mut snapshot: Snapshot = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    let mut frame = serde_json::to_value(&snapshot.state.rules.frame).unwrap();
    assert_eq!(frame["order"]["order"], serde_json::json!([0, 1]));
    frame["order"]["order"] = serde_json::json!([0, 0]);
    snapshot.state.rules.frame = serde_json::from_value(frame).unwrap();
    snapshot.state_sha256 = mtg_contracts::digest(&snapshot.state).unwrap();
    let raw = mtg_contracts::canonical(&snapshot).unwrap();
    assert!(matches!(
        Game::restore(g.prepared.as_ref().clone(), &raw),
        Err(error) if error.contains("cost order was not offered")
    ));
}

#[test]
fn tower_orders_its_costs_inside_the_poachers_mana_window() {
    let mut g = Game::new(
        board(&[
            (POACHER, None),
            (TOWER, None),
            (MARAXUS, None),
            (KRESH, None),
        ])
        .permanent_or_hand("Bushmeat Poacher", 0, 0, false)
        .permanent_or_hand("Phyrexian Tower", 0, 0, false)
        .permanent_or_hand("Maraxus of Keld", 0, 0, false)
        .permanent_or_hand("Kresh the Bloodbraided", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .libraries("Island", 2)
        .prepare(),
    );
    let before = life(&g, 0);
    begin(&mut g);
    let tower = Driver::object(&g, 1);
    let d = Driver::request(&mut g, 1);
    let source = d
        .index(&Candidate::Action {
            action: Action::ActivateMana { object: tower },
        })
        .unwrap();
    g.respond(
        d.player,
        d.id,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    )
    .unwrap();
    let d = Driver::request(&mut g, 1);
    assert!(matches!(d.reason, Reason::ManaAbility { .. }));
    answer_candidate(
        &mut g,
        &d,
        Candidate::ManaAbility {
            ability: mtg_core::ManaAbilityIdentity::Printed { index: 1 },
        },
    );
    sacrifice(&mut g, 2);
    order(&mut g, true);
    Driver::pay(&mut g, &[]);
    assert!(g.current(tower).unwrap().tapped);
    sacrifice(&mut g, 4);
    // The untapped Tower, Poacher and Bears were present with Maraxus.
    // The two captured powers are 4 for Maraxus and 2 for the Bears.
    loop {
        let d = Driver::request(&mut g, 1);
        let answer = match d.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => break,
            Reason::Priority => d
                .pick_one(&Candidate::Action {
                    action: Action::Pass,
                })
                .unwrap(),
            Reason::OrderCosts => d.pick_one(&d.candidates[0]).unwrap(),
            Reason::OrderTriggers => Answer::Order {
                order: (0..d.candidates.len() as u32).collect(),
            },
            Reason::OptionalEffect => d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
            reason => panic!("expected Kresh's optional trigger, got {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    assert_recoverable((&g).into());
    assert_eq!(
        g.current(Driver::object(&g, 3)).unwrap().plus_one_counters,
        6.into()
    );
    assert_eq!(life(&g, 0), plus(&before, 2));
}

#[test]
fn discard_and_sacrifice_costs_keep_distinct_graveyard_orders() {
    // Put Blood's costs on a nontoken so both cards stay in the graveyard.
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let artifact = catalog
        .definitions
        .iter_mut()
        .find(|definition| definition.name == "Sol Ring")
        .unwrap();
    artifact.source_labels = None;
    artifact.mana_abilities.clear();
    artifact.activated = vec![ActivatedAbility {
        functioning_zone: FunctioningZone::Battlefield,
        x_mana_cost: false,
        hybrid_mana: vec![],
        restriction: None,
        cost: ActivationCost(vec![
            CostTerm::Mana {
                cost: ManaCost {
                    generic: 1.into(),
                    colored: vec![],
                },
            },
            CostTerm::TapSource,
            CostTerm::Object {
                cost: ObjectCost::Chosen(ChosenObjectCost {
                    action: ChosenCostAction::Discard,
                    filter: Default::default(),
                    count: 1,
                    minimum_power: None,
                    another: false,
                }),
            },
            CostTerm::Object {
                cost: ObjectCost::Source {
                    action: ChosenCostAction::Sacrifice,
                },
            },
        ]),
        program: SpellProgram {
            functioning_zone: FunctioningZone::Stack,
            timing: SpellTiming::Instant,
            resolution: SpellResolution::Instructions,
            optional_additional_costs: vec![],
            additional_costs: vec![],
            variable_target_count: None,
            targets: vec![],
            instructions: vec![Instruction::act(
                Verb::Draw {
                    player: PlayerExpr::you(Context::Activated),
                    amount: Amount::fixed(1),
                },
                0,
            )],
        },
        modal: None,
        cost_changes: vec![],
    }];
    artifact.capabilities = artifact.requirements();
    artifact.validate().unwrap();
    let g = Game::new(
        board_with_catalog(&[], catalog)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .libraries("Island", 2)
            .prepare(),
    );
    for (order, pile) in [(vec![0, 1, 2], [2, 0]), (vec![0, 2, 1], [0, 2])] {
        let mut g = g.fork();
        begin(&mut g);
        Driver::pay(&mut g, &[1]);
        let discard = Driver::object(&g, 2);
        pick(
            &mut g,
            0,
            Reason::ChosenObjectCost {
                action: ChosenCostAction::Discard,
            },
            &[Candidate::Object { object: discard }],
        );
        // CR 601.2h, 404.2: the player can order the two separate costs,
        // and the last card to move ends up on top.
        let choice = Driver::request(&mut g, 1);
        assert_eq!(choice.reason, Reason::OrderCosts);
        let answer = choice.pick_one(&Candidate::CostTerm { order }).unwrap();
        g.respond(choice.player, choice.id, answer).unwrap();
        settle(&mut g);
        assert_eq!(
            g.state.rules.graveyards[0],
            pile.map(|card| Driver::object(&g, card))
        );
        assert_eq!(hand_size(&g, 0), 1);
        assert_recoverable((&g).into());
    }
}

#[test]
fn draconian_cylix_rejects_at_the_later_payment_phase_boundary() {
    let result = mtg_witness::compile_pinned(record!("0880b36a-6141-4955-b532-cf88daca0869"));
    assert!(
        matches!(result, mtg_compiler::CompileResult::Unsupported { .. })
            && format!("{result:?}")
                .contains("random discard requires the later cost-payment phase"),
        "{result:?}"
    );
}

#[test]
fn replacement_suspension_replays_the_chosen_cost_order_without_partial_payment() {
    let scales = record!("a1f3da21-af6d-450e-bf0b-985d158418e6");
    let season = record!("01546b7d-a233-4176-8843-d732074dc5b6");
    let prepared = board(&[
        (POACHER, None),
        (MARAXUS, None),
        (scales, None),
        (season, None),
    ])
    .permanent_or_hand("Bushmeat Poacher", 0, 0, false)
    .permanent_or_hand("Forest", 0, 0, false)
    .permanent_or_hand("Maraxus of Keld", 0, 0, false)
    .permanent_or_hand("Hardened Scales", 0, 0, false)
    .permanent_or_hand("Doubling Season", 0, 0, false)
    .libraries("Island", 2)
    .prepare();
    let mut g = Game::new(prepared);
    let subject = Driver::object(&g, 2);

    // Synthetic CR 616.1 request during the sacrifice. The move settlement
    // currently admits the departing source's own automatic exile only.
    with_sacrifice_replacement(subject, || {
        let before = life(&g, 0);
        let source = begin(&mut g);
        Driver::pay(&mut g, &[1]);
        sacrifice(&mut g, 2);
        order(&mut g, false);
        let affected = Some(TargetEntity::Object { object: subject });
        let d = expect(&mut g, 0, Reason::Replacement { affected });
        assert_recoverable((&g).into());
        assert!(!g.current(source).unwrap().tapped);
        assert_eq!(zone(&g, 2), Some(Zone::Battlefield));
        assert_eq!(
            g.state.rules.players[0].mana.get(&Color::G),
            Some(&1.into())
        );

        let snapshot = g.snapshot().unwrap();
        g = restore_snapshot(&g, &snapshot);
        let scales = Driver::object(&g, 3);
        answer_candidate(
            &mut g,
            &d,
            Candidate::Replacement {
                choice: ReplacementOption::Source { object: scales },
            },
        );
        settle(&mut g);
        assert!(g.current(source).unwrap().tapped);
        assert_eq!(zone(&g, 2), Some(Zone::Graveyard { owner: PlayerId(0) }));
        assert_eq!(life(&g, 0), plus(&before, 1));
        assert_eq!(hand_size(&g, 0), 1);
        assert_eq!(g.mana(PlayerId(0), Color::G).unwrap_or_default(), 0.into());
    });
}
