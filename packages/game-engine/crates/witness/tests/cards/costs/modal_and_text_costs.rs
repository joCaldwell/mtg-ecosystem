//! CR 601.2b/f–h, 702.41, 702.42, 702.96, 702.114, 702.120 and 702.138.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_sim::policy::{Policy, Strategy};

const R7: &str = mtg_witness::CURRENT_MANIFEST;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const RAIN: &str = r7!("074e467e-f574-4b44-b5a3-798b592a5a87");
const DOZEN_EYES: &str = r7!("b1fbf818-6699-4f05-9a91-19aa296526bf");
const HOSTILITY: &str = r7!("b45fc33b-0658-4fe1-89da-54a07a12ebd4");
const RESISTANCE: &str = r7!("bffdfe7b-f17a-41b6-a460-80280fe497d4");
const EFFORT: &str = r7!("a97e760a-99c8-47ea-a875-451aca913ee7");
const SOLAR_TIDE: &str = r7!("0f7a7348-3081-4fbb-9386-719a4ae7fa57");
const TWINCAST: &str = r7!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const VANDALBLAST: &str = r7!("3567c3c8-b3c7-45b7-935b-b1fdbc973720");
const RIFT: &str = r7!("d75b9c82-1b49-4c3e-a1b5-aeef57d6644b");
const ELECTRICKERY: &str = r7!("99fd4b51-1698-4168-9366-a6ea2df22361");
const SCOUT: &str = r7!("385c1208-bfea-44e2-b236-4f38bc90db9f");
const HEMORRHAGE: &str = r7!("21465dcd-c93a-4a2c-ae10-e22ebd5cae2f");
const HERALD: &str = r7!("e1890cbc-b15b-44bc-b1c0-ca3d9fd6028a");
const CLAWS: &str = r7!("499d76c1-97ff-4006-922c-be1684a7754c");
const SCALES: &str = r7!("655a2b78-6a6c-4b9e-b7c0-48d3768978f5");
const SENTINELS_EYES: &str = r7!("0a7d6489-b239-4ce8-aea3-7b5d0e436f70");
const VELOCITY: &str = r7!("2db4c197-982b-4c23-88e7-6ddf17378bb4");

const SIGNET: &str = r7!("e018773f-95b3-49a3-9674-6f04ddef2092");
const GATE: &str = r7!("e9f5feb2-2c1a-46ce-885a-4f378d7d10af");
const WASTES: &str = r7!("05d24b0c-904a-46b6-b42a-96a4d91a0dd4");
const BIRCHLORE: &str = r7!("667c5676-7a18-4fa9-b965-b26797538e23");
const AINOK: &str = r7!("7a5dae5f-29ab-4996-b236-c754de8769bc");
const WILD_GROWTH: &str = r7!("706ae742-1807-44b7-a4fa-f2e26f61519a");

fn frozen(raw: &str) -> Definition {
    match mtg_witness::compile(R7, raw) {
        mtg_compiler::CompileResult::Lowered { definition } => *definition,
        result => panic!("frozen cost witness failed: {result:?}"),
    }
}

fn fixture(records: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for &raw in records {
        let definition = frozen(raw);
        if !catalog
            .definitions
            .iter()
            .any(|d| d.oracle_id == definition.oracle_id)
        {
            catalog.definitions.push(definition);
        }
    }
    board_with_catalog(&[], catalog)
}

fn lands(board: Board, name: &str, count: usize) -> Board {
    (0..count).fold(board, |b, _| b.permanent_or_hand(name, 0, 0, false))
}

fn zone(game: &Game, card: u32) -> Option<Zone> {
    game.object_id(CardId(card))
        .and_then(|object| game.zone(object))
}

fn yard(owner: u8) -> Zone {
    Zone::Graveyard {
        owner: PlayerId(owner),
    }
}

fn hand(owner: u8) -> Zone {
    Zone::Hand {
        owner: PlayerId(owner),
    }
}

fn pending_cast_handle(game: &mut Game) -> mtg_core::ObjectHandle {
    Driver::request(game, u64::MAX);
    observation(game, 0)
        .view
        .objects
        .iter()
        .find(|o| {
            o.zone == hand(0)
                && !o
                    .characteristics
                    .as_ref()
                    .unwrap()
                    .has_type(mtg_contracts::CardKind::Land)
        })
        .unwrap()
        .handle
        .clone()
}

fn choose_modes(game: &mut Game, mask: u8, expected: &[u8]) {
    let d = expect(game, 0, Reason::ChooseModes);
    let masks: Vec<_> = d
        .candidates
        .iter()
        .map(|c| match c {
            Candidate::Modes { mask, .. } => *mask,
            other => panic!("unexpected mode candidate {other:?}"),
        })
        .collect();
    assert_eq!(masks, expected);
    assert_recoverable((&*game).into());
    let chosen = d
        .candidates
        .iter()
        .find(|c| matches!(c, Candidate::Modes { mask: offered, .. } if *offered == mask))
        .unwrap();
    game.respond(d.player, d.id, d.pick_one(chosen).unwrap())
        .unwrap();
}

fn target_objects(game: &mut Game, cards: &[u32]) {
    let d = Driver::request(game, u64::MAX);
    let objects = cards.iter().map(|&id| Driver::object(game, id)).collect();
    game.respond(d.player, d.id, d.targets(objects)).unwrap();
}

fn check_paid(game: &Game, generic: i64, colored: &[Color], mv: i64) {
    let spell = game.state.rules.stack.last().unwrap();
    let paid = spell.paid.as_ref().unwrap();
    assert_eq!(paid.generic, generic.into());
    assert_eq!(paid.colored, colored);
    assert_eq!(game.stack_mana_value(spell).unwrap(), mv.into());
}

fn produce(game: &mut Game, card: u32) {
    let object = Driver::object(game, card);
    let d = Driver::request(game, u64::MAX);
    let source = d
        .index(&Candidate::Action {
            action: Action::ActivateMana { object },
        })
        .unwrap();
    game.respond(
        d.player,
        d.id,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    )
    .unwrap();
}

fn assert_paid_modes_decline_advice(game: &mut Game) {
    let d = Driver::request(game, u64::MAX);
    assert!(matches!(d.reason, Reason::Mana { source: None }));
    let view = observation(game, 0);
    assert!(mtg_core::mana_advice::payment_advice(&game.prepared.catalog, &view).is_none());
    assert_recoverable((&*game).into());
}

#[test]
fn escalate_taps_distinct_creatures_and_preserves_mana_continuations() {
    let board = fixture(&[EFFORT])
        .permanent_or_hand("Collective Effort", 0, 0, true)
        .permanent_or_hand("Colossal Dreadmaw", 0, 0, true)
        .permanent_or_hand("Llanowar Elves", 0, 0, false)
        .permanent_or_hand("Glorious Anthem", 1, 1, false);
    let board = lands(lands(board, "Plains", 3), "Forest", 6);
    let mut start = Game::new(board.libraries("Forest", 4).prepare());
    Driver::cast(&mut start, CardId(1));
    Driver::pay(&mut start, &[7, 8, 9, 10, 11, 12]);
    settle(&mut start);
    assert!(
        !start
            .current(Driver::object(&start, 1))
            .unwrap()
            .attack_ready
    );

    for (mask, count) in [(1, 0), (3, 1), (7, 2)] {
        let mut game = start.fork();
        Driver::cast(&mut game, CardId(0));
        choose_modes(&mut game, mask, &[1, 2, 3, 4, 5, 6, 7]);
        if mask == 7 {
            let d = Driver::request(&mut game, u64::MAX);
            let targets = vec![
                TargetEntity::Object {
                    object: Driver::object(&game, 1),
                },
                TargetEntity::Object {
                    object: Driver::object(&game, 3),
                },
                TargetEntity::Player {
                    player: PlayerId(0),
                },
            ];
            game.respond(d.player, d.id, d.entity_targets(targets))
                .unwrap();
            let d = Driver::request(&mut game, u64::MAX);
            let object = Driver::object(&game, 2);
            assert!(
                d.index(&Candidate::Action {
                    action: Action::ActivateMana { object }
                })
                .is_none()
            );

            let mut abandoned = game.fork();
            produce(&mut abandoned, 4);
            Driver::answer(
                &mut abandoned,
                u64::MAX,
                Answer::Pay {
                    pay: PayAnswer::Finish {
                        undo_on_failure: true,
                    },
                },
            );
            expect(&mut abandoned, 0, Reason::Priority);
            assert_eq!(zone(&abandoned, 0), Some(hand(0)));
            assert!(
                !abandoned
                    .current(Driver::object(&abandoned, 4))
                    .unwrap()
                    .tapped
            );
            assert_recoverable((&abandoned).into());
        } else {
            let targets: &[u32] = if mask == 1 { &[1] } else { &[1, 3] };
            target_objects(&mut game, targets);
        }
        for card in [4, 5, 6] {
            produce(&mut game, card);
        }
        if count > 0 {
            assert_paid_modes_decline_advice(&mut game);
        }
        Driver::pay(&mut game, &[]);
        for card in 1..=count {
            let d = expect(
                &mut game,
                0,
                Reason::ChosenObjectCost {
                    action: mtg_contracts::ChosenCostAction::Tap,
                },
            );
            assert_recoverable((&game).into());
            if card == 2 {
                let previous = Driver::object(&game, 1);
                assert!(d.index(&Candidate::Object { object: previous }).is_none());
            }
            let object = Driver::object(&game, card);
            Driver::pick_object(&mut game, object);
        }
        expect(&mut game, 0, Reason::Priority);
        for card in [1, 2] {
            assert_eq!(
                game.current(Driver::object(&game, card)).unwrap().tapped,
                card <= count
            );
        }
        assert_recoverable((&game).into());
        settle(&mut game);
        assert_eq!(zone(&game, 1), Some(yard(0)));
        assert_eq!(
            zone(&game, 3),
            Some(if mask == 1 {
                Zone::Battlefield
            } else {
                yard(1)
            })
        );
    }
}

fn effort_funding_board(records: &[&str]) -> Board {
    fixture(records)
        .permanent_or_hand("Collective Effort", 0, 0, true)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Wastes", 0, 0, false)
        .permanent_or_hand("Colossal Dreadmaw", 0, 0, false)
        .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
}

#[test]
fn escalate_can_pay_with_a_priced_mana_source() {
    for (name, record, hybrid) in [
        ("Azorius Signet", SIGNET, false),
        ("Mystic Gate", GATE, true),
    ] {
        let mut g = Game::new(
            effort_funding_board(&[EFFORT, WASTES, record])
                .permanent_or_hand(name, 0, 0, false)
                .libraries("Forest", 12)
                .prepare(),
        );
        assert!(g.state.rules.players[0].mana.is_empty());
        Driver::cast(&mut g, CardId(0));
        choose_modes(&mut g, 5, &[1, 4, 5]);
        let prey = Driver::object(&g, 4);
        let target = Driver::request(&mut g, u64::MAX);
        g.respond(
            target.player,
            target.id,
            target.entity_targets(vec![
                TargetEntity::Object { object: prey },
                TargetEntity::Player {
                    player: PlayerId(0),
                },
            ]),
        )
        .unwrap();
        assert_paid_modes_decline_advice(&mut g);
        produce(&mut g, 5);

        if hybrid {
            let source = Driver::object(&g, 5);
            pick(
                &mut g,
                0,
                Reason::ManaAbility { source },
                &[Candidate::ManaAbility {
                    ability: mtg_core::ManaAbilityIdentity::Printed { index: 1 },
                }],
            );
            pick(
                &mut g,
                0,
                Reason::ManaCostChoices,
                &[Candidate::HybridPayment {
                    payment: HybridPayment::Mana(Color::W),
                }],
            );
        }
        assert_recoverable((&g).into());
        Driver::pay(&mut g, &[if hybrid { 1 } else { 2 }]);
        if hybrid {
            let d = Driver::request(&mut g, u64::MAX);
            assert!(matches!(d.reason, Reason::ManaColor { .. }));
            answer_candidate(
                &mut g,
                &d,
                Candidate::ManaBundle {
                    symbols: vec![Color::W, Color::W],
                },
            );
        }
        assert_recoverable((&g).into());
        let mut abandoned = g.fork();
        Driver::pay(&mut abandoned, &[]);
        expect(&mut abandoned, 0, Reason::Priority);
        assert_eq!(zone(&abandoned, 0), Some(hand(0)));
        for card in [1, 2, 3, 5] {
            assert!(
                !abandoned
                    .current(Driver::object(&abandoned, card))
                    .unwrap()
                    .tapped
            );
        }
        assert_recoverable((&abandoned).into());

        Driver::pay(&mut g, &[if hybrid { 2 } else { 1 }]);
        let payer = Driver::object(&g, 3);
        pick(
            &mut g,
            0,
            Reason::ChosenObjectCost {
                action: mtg_contracts::ChosenCostAction::Tap,
            },
            &[Candidate::Object { object: payer }],
        );
        expect(&mut g, 0, Reason::Priority);
        assert!(g.current(payer).unwrap().tapped);
        assert_recoverable((&g).into());
        settle(&mut g);
        assert_eq!(zone(&g, 4), Some(yard(1)));
    }
}

#[test]
fn escalate_funding_offer_uses_public_faces_and_payment_sources() {
    for with_signet in [false, true] {
        for face in ["Ainok Survivalist", "Birchlore Rangers"] {
            for private in ["Forest", "Wild Growth"] {
                let board =
                    effort_funding_board(&[EFFORT, WASTES, SIGNET, AINOK, BIRCHLORE, WILD_GROWTH])
                        .permanent_or_hand(face, 0, 0, true)
                        .permanent_or_hand(private, 1, 1, true);
                let mut board = lands(board, "Forest", 3);
                if with_signet {
                    board = board.permanent_or_hand("Azorius Signet", 0, 0, false);
                }
                let mut g = Game::new(board.libraries("Forest", 12).prepare());
                let card = Driver::object(&g, 5);
                Driver::action(&mut g, Action::CastFaceDown { card });
                Driver::pay(&mut g, &[7, 8, 9]);
                settle(&mut g);
                assert!(g.current(Driver::object(&g, 5)).unwrap().face_down);
                assert!(
                    g.state.rules.players[0]
                        .mana
                        .values()
                        .all(|n| *n == Quantity::zero())
                );

                Driver::cast(&mut g, CardId(0));
                choose_modes(&mut g, 1, if with_signet { &[1, 4, 5] } else { &[1, 4] });
            }
        }
    }
}

#[test]
fn entwine_sacrifices_two_lands_even_if_used_for_mana() {
    let board = || {
        fixture(&[SOLAR_TIDE, TWINCAST])
            .permanent_or_hand("Solar Tide", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
    };
    let mut insufficient = Game::new(lands(board(), "Plains", 1).libraries("Forest", 4).prepare());
    Driver::cast(&mut insufficient, CardId(0));
    choose_modes(&mut insufficient, 1, &[1, 2]);

    let funded = lands(board(), "Plains", 6).permanent_or_hand("Twincast", 0, 0, true);
    let mut game = Game::new(lands(funded, "Island", 2).libraries("Forest", 4).prepare());
    Driver::cast(&mut game, CardId(0));
    choose_modes(&mut game, 3, &[1, 2, 3]);
    for card in 3..=8 {
        produce(&mut game, card);
    }
    assert_paid_modes_decline_advice(&mut game);
    Driver::pay(&mut game, &[]);
    for card in [3, 4] {
        let d = expect(&mut game, 0, Reason::SacrificeCost);
        assert_recoverable((&game).into());
        if card == 4 {
            assert!(
                d.index(&Candidate::Object {
                    object: Driver::object(&game, 3)
                })
                .is_none()
            );
        }
        let land = Driver::object(&game, card);
        assert!(game.current(land).unwrap().tapped);
        Driver::pick_object(&mut game, land);
    }
    expect(&mut game, 0, Reason::Priority);
    assert_recoverable((&game).into());
    assert_eq!(
        (zone(&game, 3), zone(&game, 4)),
        (Some(yard(0)), Some(yard(0)))
    );
    let original = game.state.rules.stack.last().unwrap().id;
    Driver::cast(&mut game, CardId(9));
    let d = Driver::request(&mut game, 1);
    answer_candidate(&mut game, &d, Candidate::Stack { stack: original });
    Driver::pay(&mut game, &[10, 11]);
    for _ in game.live_players() {
        Driver::pass(&mut game);
    }
    expect(&mut game, 0, Reason::Priority);
    let copy = game.state.rules.stack.last().unwrap();
    assert_ne!(copy.id, original);
    assert_eq!(copy.mode_mask, Some(3));
    assert!(copy.paid.is_none() && copy.sacrificed_set.is_empty());
    assert_recoverable((&game).into());
    settle(&mut game);
    assert_eq!(
        (zone(&game, 1), zone(&game, 2)),
        (Some(yard(1)), Some(yard(1)))
    );
}

#[test]
fn entwine_selects_all_modes_and_adds_its_colored_cost_once() {
    for (mask, mana, tokens) in [(1, 6, 1), (3, 9, 6)] {
        let board = fixture(&[DOZEN_EYES]).permanent_or_hand("One Dozen Eyes", 0, 0, true);
        let mut game = Game::new(
            lands(board, "Forest", mana)
                .libraries("Forest", 4)
                .prepare(),
        );
        Driver::cast(&mut game, CardId(0));
        choose_modes(&mut game, mask, &[1, 2, 3]);
        Driver::pay(&mut game, &(1..=mana as u32).collect::<Vec<_>>());
        check_paid(&game, 5, &vec![Color::G; mana - 5], 6);
        settle(&mut game);
        assert_eq!(game.state.rules.tokens.len(), tokens);
    }
}

#[test]
fn entwined_modes_announce_each_legal_target_before_locking_mana() {
    let board = fixture(&[RAIN])
        .permanent_or_hand("Rain of Rust", 0, 0, true)
        .permanent_or_hand("Sol Ring", 1, 1, false)
        .permanent_or_hand("Forest", 1, 1, false);
    let mut game = Game::new(lands(board, "Mountain", 9).libraries("Forest", 4).prepare());
    Driver::cast(&mut game, CardId(0));
    choose_modes(&mut game, 3, &[1, 2, 3]);
    target_objects(&mut game, &[1, 2]);
    Driver::pay(&mut game, &(3..=11).collect::<Vec<_>>());
    check_paid(&game, 6, &[Color::R; 3], 5);
    settle(&mut game);
    assert_eq!(
        (zone(&game, 1), zone(&game, 2)),
        (Some(yard(1)), Some(yard(1)))
    );
}

#[test]
fn copied_entwined_spell_keeps_its_modes_and_per_mode_targets() {
    // CR 700.2, 702.42, 707.10: choose targets for both copied modes. The
    // original controller paid for both modes, while the copy pays nothing.
    let board = fixture(&[RAIN, TWINCAST])
        .permanent_or_hand("Rain of Rust", 0, 0, true)
        .permanent_or_hand("Twincast", 0, 0, true)
        .permanent_or_hand("Sol Ring", 1, 1, false)
        .permanent_or_hand("Forest", 1, 1, false)
        .permanent_or_hand("Sol Ring", 1, 1, false)
        .permanent_or_hand("Forest", 1, 1, false);
    let board = lands(lands(board, "Mountain", 9), "Island", 2);
    let mut game = Game::new(board.libraries("Forest", 4).prepare());
    Driver::cast(&mut game, CardId(0));
    choose_modes(&mut game, 3, &[1, 2, 3]);
    target_objects(&mut game, &[2, 3]);
    Driver::pay(&mut game, &(6..=14).collect::<Vec<_>>());
    let original = game.state.rules.stack.last().unwrap().id;

    Driver::cast(&mut game, CardId(1));
    let decision = Driver::request(&mut game, 1);
    answer_candidate(&mut game, &decision, Candidate::Stack { stack: original });
    Driver::pay(&mut game, &[15, 16]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    for card in [4, 5] {
        let decision = Driver::request(&mut game, 1);
        assert_eq!(decision.reason, Reason::ResolveEntityChoice);
        let target = Driver::object(&game, card);
        answer_candidate(&mut game, &decision, Candidate::Object { object: target });
    }
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    let copy = game.state.rules.stack.last().unwrap();
    assert_ne!(copy.id, original);
    assert_eq!(copy.mode_mask, Some(3));
    assert!(copy.paid.is_none());
    assert_recoverable((&game).into());
    settle(&mut game);
    for card in 2..=5 {
        assert_eq!(zone(&game, card), Some(yard(1)));
    }
}

#[test]
fn escalate_charges_for_each_mode_beyond_the_first() {
    for (mask, cards, extra) in [(1, &[1][..], 0), (7, &[1, 2, 3][..], 2)] {
        let board = fixture(&[RESISTANCE])
            .permanent_or_hand("Collective Resistance", 0, 0, true)
            .permanent_or_hand("Sol Ring", 1, 1, false)
            .permanent_or_hand("Glorious Anthem", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false);
        let mut game = Game::new(lands(board, "Forest", 4).libraries("Forest", 4).prepare());
        Driver::cast(&mut game, CardId(0));
        choose_modes(&mut game, mask, &[1, 2, 3, 4, 5, 6, 7]);
        target_objects(&mut game, cards);
        Driver::pay(&mut game, &(4..(6 + extra as u32)).collect::<Vec<_>>());
        check_paid(&game, 1, &vec![Color::G; 1 + extra], 2);
        settle(&mut game);
        assert_eq!(zone(&game, 1), Some(yard(1)));
        assert_eq!(
            zone(&game, 2),
            Some(if extra == 0 {
                Zone::Battlefield
            } else {
                yard(1)
            })
        );
    }
}

#[test]
fn escalated_modes_can_target_the_same_creature_independently() {
    let board = fixture(&[HOSTILITY])
        .permanent_or_hand("Borrowed Hostility", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 0, 0, false);
    let mut game = Game::new(lands(board, "Mountain", 4).libraries("Forest", 4).prepare());
    Driver::cast(&mut game, CardId(0));
    choose_modes(&mut game, 3, &[1, 2, 3]);
    target_objects(&mut game, &[1, 1]);
    Driver::pay(&mut game, &[2, 3, 4, 5]);
    check_paid(&game, 3, &[Color::R], 1);
    settle(&mut game);
    let view = observation(&game, 0).view;
    let bear = view
        .objects
        .iter()
        .find(|o| {
            o.zone == Zone::Battlefield
                && o.characteristics
                    .as_ref()
                    .unwrap()
                    .has_type(mtg_contracts::CardKind::Creature)
        })
        .unwrap();
    assert_eq!(bear.characteristics.as_ref().unwrap().power, Some(5.into()));
    assert!(
        bear.keywords
            .contains(&mtg_contracts::KeywordAbility::FirstStrike)
    );
}

fn choose_overload(game: &mut Game, pay: bool, required: bool) {
    let d = expect(game, 0, Reason::AdditionalCosts);
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("missing cost slots")
    };
    assert_eq!(slots[0].min, u32::from(required));
    assert!(matches!(d.candidates.as_slice(),
        [Candidate::AdditionalCost { id, .. }] if id == mtg_contracts::OVERLOAD_COST));
    if required {
        assert!(
            game.respond(
                d.player,
                d.id,
                Answer::Pick {
                    picks: vec![vec![]]
                }
            )
            .is_err()
        );
    }
    assert_recoverable((&*game).into());
    game.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: vec![if pay { vec![0] } else { vec![] }],
        },
    )
    .unwrap();
}

#[test]
fn overload_preserves_the_ordinary_target_and_changes_only_the_paid_cast() {
    for overload in [false, true] {
        let board = fixture(&[VANDALBLAST])
            .permanent_or_hand("Vandalblast", 0, 0, true)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Sol Ring", 1, 1, false)
            .permanent_or_hand("Sol Ring", 1, 1, false);
        let mut game = Game::new(lands(board, "Mountain", 5).libraries("Forest", 4).prepare());
        let card = pending_cast_handle(&mut game);
        let quote = game
            .quote_alternative_cast_cost(PlayerId(0), &card)
            .unwrap()
            .unwrap();
        assert_eq!(quote.1.generic, 4.into());
        Driver::cast(&mut game, CardId(0));
        choose_overload(&mut game, overload, false);
        if !overload {
            target_objects(&mut game, &[2]);
        }
        Driver::pay(&mut game, if overload { &[4, 5, 6, 7, 8] } else { &[4] });
        check_paid(&game, if overload { 4 } else { 0 }, &[Color::R], 1);
        settle(&mut game);
        assert_eq!(zone(&game, 1), Some(Zone::Battlefield));
        assert_eq!(zone(&game, 2), Some(yard(1)));
        assert_eq!(
            zone(&game, 3),
            Some(if overload { yard(1) } else { Zone::Battlefield })
        );
    }
}

#[test]
fn overloaded_rift_uses_current_control_to_return_cards_to_their_owners() {
    let board = fixture(&[RIFT])
        .permanent_or_hand("Cyclonic Rift", 0, 0, true)
        .permanent_or_hand("Sol Ring", 0, 1, false)
        .permanent_or_hand("Grizzly Bears", 1, 0, false)
        .permanent_or_hand("Forest", 1, 1, false);
    let mut game = Game::new(lands(board, "Island", 7).libraries("Forest", 4).prepare());
    Driver::cast(&mut game, CardId(0));
    choose_overload(&mut game, true, false);
    Driver::pay(&mut game, &(4..=10).collect::<Vec<_>>());
    check_paid(&game, 6, &[Color::U], 2);
    settle(&mut game);
    assert_eq!(zone(&game, 1), Some(hand(0)));
    assert_eq!(zone(&game, 2), Some(Zone::Battlefield));
    assert_eq!(zone(&game, 3), Some(Zone::Battlefield));
}

#[test]
fn overload_is_legal_without_a_target_and_damages_a_hexproof_creature() {
    let board = fixture(&[ELECTRICKERY, SCOUT])
        .permanent_or_hand("Electrickery", 0, 0, true)
        .permanent_or_hand("Gladecover Scout", 1, 1, false);
    let mut game = Game::new(lands(board, "Mountain", 2).libraries("Forest", 4).prepare());
    let card = pending_cast_handle(&mut game);
    assert!(game.quote_cast_cost(PlayerId(0), &card, None).is_err());
    assert!(
        game.quote_alternative_cast_cost(PlayerId(0), &card)
            .unwrap()
            .is_some()
    );
    Driver::cast(&mut game, CardId(0));
    choose_overload(&mut game, true, true);
    Driver::pay(&mut game, &[2, 3]);
    check_paid(&game, 1, &[Color::R], 1);
    settle(&mut game);
    assert_eq!(zone(&game, 1), Some(yard(1)));
}

#[test]
fn develop_uses_the_alternative_quote_when_only_overload_can_cast() {
    let board = fixture(&[ELECTRICKERY, SCOUT])
        .permanent_or_hand("Electrickery", 0, 0, true)
        .permanent_or_hand("Gladecover Scout", 1, 1, false);
    let mut game = Game::new(lands(board, "Mountain", 2).libraries("Forest", 4).prepare());
    let catalog = game.prepared.catalog.clone();
    let mut strategy = Strategy::new(&catalog, Policy::Develop, [0; 4]);
    for reason in [Reason::Priority, Reason::AdditionalCosts] {
        let d = expect(&mut game, 0, reason);
        let answer = strategy
            .choose_with_game(&observation(&game, 0), &game)
            .unwrap();
        assert!(
            matches!(&answer, Answer::Pick { picks } if picks.len() == 1 && picks[0].len() == 1
            && matches!(d.candidates[picks[0][0] as usize],
                Candidate::Action { action: Action::Cast { .. } } | Candidate::AdditionalCost { .. }))
        );
        game.respond(d.player, d.id, answer).unwrap();
    }
    Driver::pay(&mut game, &[2, 3]);
    check_paid(&game, 1, &[Color::R], 1);
    settle(&mut game);
    assert_eq!(zone(&game, 1), Some(yard(1)));
}

#[test]
fn devoid_preserves_identity_and_qualifies_for_colorless_spell_reduction() {
    let herald = frozen(HERALD);
    assert!(herald.characteristics.colors.is_empty());
    assert_eq!(herald.characteristics.color_identity, [Color::R, Color::U]);
    let board = fixture(&[HERALD, HEMORRHAGE])
        .permanent_or_hand("Reality Hemorrhage", 0, 0, true)
        .permanent_or_hand("Herald of Kozilek", 0, 0, false);
    let mut game = Game::new(
        lands(board, "Mountain", 1)
            .life(PlayerId(1), 40.into())
            .libraries("Forest", 4)
            .prepare(),
    );
    let card = pending_cast_handle(&mut game);
    let quote = game.quote_cast_cost(PlayerId(0), &card, None).unwrap();
    assert_eq!(quote.generic, 0.into());
    assert_eq!(quote.colored, [Color::R]);
    Driver::cast(&mut game, CardId(0));
    let d = Driver::request(&mut game, u64::MAX);
    let target = d.entity_targets(vec![TargetEntity::Player {
        player: PlayerId(1),
    }]);
    game.respond(d.player, d.id, target).unwrap();
    Driver::pay(&mut game, &[2]);
    check_paid(&game, 0, &[Color::R], 2);
    settle(&mut game);
    assert_eq!(game.state.rules.players[1].life, 38.into());
}

#[test]
fn qualified_affinity_counts_current_permanents_of_the_printed_subtype() {
    for (record, name, cat, expected) in [
        (CLAWS, "Claws Out", true, 2),
        (SCALES, "Scales of Shale", false, 2),
    ] {
        let board = fixture(&[record])
            .permanent_or_hand(name, 0, 0, true)
            .permanent_or_hand("Leonin Snarecaster", 0, 0, false)
            .permanent_or_hand("Leonin Snarecaster", 1, 1, false);
        let mut game = Game::new(
            lands(board, if cat { "Plains" } else { "Swamp" }, 4)
                .libraries("Forest", 4)
                .prepare(),
        );
        let handle = pending_cast_handle(&mut game);
        let quote = game.quote_cast_cost(PlayerId(0), &handle, None).unwrap();
        assert_eq!(quote.generic, expected.into());
        Driver::cast(&mut game, CardId(0));
        if !cat {
            target_objects(&mut game, &[1]);
        }
        Driver::pay(&mut game, if cat { &[3, 4, 5, 6] } else { &[3, 4, 5] });
        settle(&mut game);
    }
}

#[test]
fn compound_escape_exiles_only_other_cards_from_the_casters_graveyard() {
    for (record, name, land, mana) in [
        (SENTINELS_EYES, "Sentinel's Eyes", "Plains", &[5][..]),
        (VELOCITY, "Escape Velocity", "Mountain", &[5, 6][..]),
    ] {
        let board = fixture(&[record])
            .card(name, 0, 0, yard(0))
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .card("Forest", 0, 0, yard(0))
            .card("Island", 0, 0, yard(0))
            .card("Forest", 1, 1, yard(1));
        let mut game = Game::new(lands(board, land, 2).libraries("Forest", 4).prepare());
        Driver::cast(&mut game, CardId(0));
        target_objects(&mut game, &[1]);
        Driver::pay(&mut game, mana);
        for card in [2, 3] {
            let d = expect(
                &mut game,
                0,
                Reason::ChosenObjectCost {
                    action: mtg_contracts::ChosenCostAction::ExileFromGraveyard,
                },
            );
            assert_eq!(d.candidates.len(), 1);
            assert!(
                d.index(&Candidate::Object {
                    object: Driver::object(&game, 4)
                })
                .is_none()
            );
            let object = Driver::object(&game, card);
            Driver::pick_object(&mut game, object);
        }
        settle(&mut game);
        assert_eq!(zone(&game, 0), Some(Zone::Battlefield));
        assert_eq!(
            (zone(&game, 2), zone(&game, 3)),
            (Some(Zone::Exile), Some(Zone::Exile))
        );
        assert_eq!(zone(&game, 4), Some(yard(1)));
    }
}

#[test]
fn deferred_cost_keywords_reject_with_their_missing_machinery() {
    for (record, detail) in [
        (
            r7!("116ee88e-9e13-4f21-bc6a-efa994b5bf75"),
            "discard-replacement",
        ),
        (
            r7!("aedcd2fb-813a-4915-b7b9-ac7479863462"),
            "cast-characteristics",
        ),
        (r7!("d3d61a6a-7870-44df-92e5-513dac2c2c3e"), "private-exile"),
        (
            r7!("22a78443-db21-4656-b38a-e3e3186fd94b"),
            "cell:modal:mode_cost_term:discard",
        ),
        (
            r7!("43cee9b6-9853-4337-869a-45540c9db10f"),
            "empty selection or mixed creature/player target domains",
        ),
        (
            r7!("02d998a6-0afd-4be1-a209-05618fcc43ea"),
            "target-text-change",
        ),
    ] {
        let output = mtg_witness::compile(R7, record);
        assert!(
            matches!(output, mtg_compiler::CompileResult::Unsupported { ref path, ref reason }
            if !path.is_empty() && reason.contains(detail)),
            "{output:?}"
        );
    }
}
