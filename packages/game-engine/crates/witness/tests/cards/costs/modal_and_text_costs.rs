//! CR 601.2b/f–h, 702.41, 702.42, 702.96, 702.114, 702.120 and 702.138.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

const R7: &str = mtg_witness::CURRENT_MANIFEST;

use mtg_witness::record as r7;

const RAIN: &str = r7!("074e467e-f574-4b44-b5a3-798b592a5a87");
const DOZEN_EYES: &str = r7!("b1fbf818-6699-4f05-9a91-19aa296526bf");
const RESISTANCE: &str = r7!("bffdfe7b-f17a-41b6-a460-80280fe497d4");
const EFFORT: &str = r7!("a97e760a-99c8-47ea-a875-451aca913ee7");
const TWINCAST: &str = r7!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const RIFT: &str = r7!("d75b9c82-1b49-4c3e-a1b5-aeef57d6644b");
const HEMORRHAGE: &str = r7!("21465dcd-c93a-4a2c-ae10-e22ebd5cae2f");
const HERALD: &str = r7!("e1890cbc-b15b-44bc-b1c0-ca3d9fd6028a");
const SENTINELS_EYES: &str = r7!("0a7d6489-b239-4ce8-aea3-7b5d0e436f70");
const VELOCITY: &str = r7!("2db4c197-982b-4c23-88e7-6ddf17378bb4");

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

fn zone(game: &Game, card: u32) -> Option<Zone> {
    game.object_id(CardId(card))
        .and_then(|object| game.zone(object))
}

fn yard(owner: u8) -> Zone {
    Zone::Graveyard {
        owner: PlayerId(owner),
    }
}

fn pending_cast_handle(game: &mut Game) -> mtg_core::ObjectHandle {
    game.req();
    game.observe_seat(0)
        .view
        .objects
        .iter()
        .find(|o| {
            o.zone == Zone::Hand { owner: PlayerId(0) }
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
    let d = game.expect_decision(0, Reason::ChooseModes);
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
    game.reply(&d, d.pick_one(chosen).unwrap());
}

fn target_objects(game: &mut Game, cards: &[u32]) {
    let d = game.req();
    let objects = cards.iter().map(|&id| game.obj(id)).collect();
    game.reply(&d, d.targets(objects));
}

fn check_paid(game: &Game, generic: i64, colored: &[Color], mv: i64) {
    let spell = game.state.rules.stack.last().unwrap();
    let paid = spell.paid.as_ref().unwrap();
    assert_eq!(paid.generic, generic.into());
    assert_eq!(paid.colored, colored);
    assert_eq!(game.stack_mana_value(spell).unwrap(), mv.into());
}

fn produce(game: &mut Game, card: u32) {
    let object = game.obj(card);
    let d = game.req();
    let source = d
        .index(&Candidate::Action {
            action: Action::ActivateMana { object },
        })
        .unwrap();
    game.reply(
        &d,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    );
}

fn assert_paid_modes_decline_advice(game: &mut Game) {
    let d = game.req();
    assert!(matches!(d.reason, Reason::Mana { source: None }));
    let view = game.observe_seat(0);
    assert!(mtg_core::mana_advice::payment_advice(&game.prepared.catalog, &view).is_none());
    assert_recoverable((&*game).into());
}

#[test]
fn escalate_taps_distinct_creatures_and_preserves_mana_continuations() {
    let board = fixture(&[EFFORT])
        .hand(0, "Collective Effort")
        .hand(0, "Colossal Dreadmaw")
        .battlefield(0, "Llanowar Elves")
        .battlefield(1, "Glorious Anthem");
    let board = board
        .battlefield_n(0, "Plains", 3)
        .battlefield_n(0, "Forest", 6);
    let mut start = Game::new(board.libraries("Forest", 4).prepare());
    start
        .play_spell(1)
        .pay(&[7, 8, 9, 10, 11, 12])
        .to_priority();
    start.settle_and_recover();
    assert!(!start.current(start.obj(1)).unwrap().attack_ready);

    for (mask, count) in [(1, 0), (3, 1), (7, 2)] {
        let mut game = start.fork();
        Driver::cast(&mut game, CardId(0));
        choose_modes(&mut game, mask, &[1, 2, 3, 4, 5, 6, 7]);
        if mask == 7 {
            let d = game.req();
            let targets = vec![
                TargetEntity::Object {
                    object: game.obj(1),
                },
                TargetEntity::Object {
                    object: game.obj(3),
                },
                TargetEntity::Player {
                    player: PlayerId(0),
                },
            ];
            game.reply(&d, d.entity_targets(targets));
            let d = game.req();
            let object = game.obj(2);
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
            abandoned.expect_decision(0, Reason::Priority);
            assert_eq!(zone(&abandoned, 0), Some(Zone::Hand { owner: PlayerId(0) }));
            assert!(!abandoned.current(abandoned.obj(4)).unwrap().tapped);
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
            let d = game.expect_decision(
                0,
                Reason::ChosenObjectCost {
                    action: CostChoiceAction::Tap,
                },
            );
            assert_recoverable((&game).into());
            if card == 2 {
                let previous = game.obj(1);
                assert!(d.index(&Candidate::Object { object: previous }).is_none());
            }
            let object = game.obj(card);
            Driver::pick_object(&mut game, object);
        }
        game.expect_decision(0, Reason::Priority);
        for card in [1, 2] {
            assert_eq!(game.current(game.obj(card)).unwrap().tapped, card <= count);
        }
        assert_recoverable((&game).into());
        game.settle_and_recover();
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

#[test]
fn entwine_selects_all_modes_and_adds_its_colored_cost_once() {
    for (mask, mana, tokens) in [(1, 6, 1), (3, 9, 6)] {
        let board = fixture(&[DOZEN_EYES]).hand(0, "One Dozen Eyes");
        let mut game = Game::new(
            board
                .battlefield_n(0, "Forest", mana)
                .libraries("Forest", 4)
                .prepare(),
        );
        Driver::cast(&mut game, CardId(0));
        choose_modes(&mut game, mask, &[1, 2, 3]);
        Driver::pay(&mut game, &(1..=mana as u32).collect::<Vec<_>>());
        check_paid(&game, 5, &vec![Color::G; mana - 5], 6);
        game.settle_and_recover();
        assert_eq!(game.state.rules.tokens.len(), tokens);
    }
}

#[test]
fn copied_entwined_spell_keeps_its_modes_and_per_mode_targets() {
    // CR 700.2, 702.42, 707.10: choose targets for both copied modes. The
    // original controller paid for both modes, while the copy pays nothing.
    let board = fixture(&[RAIN, TWINCAST])
        .hand(0, "Rain of Rust")
        .hand(0, "Twincast")
        .battlefield(1, "Sol Ring")
        .battlefield(1, "Forest")
        .battlefield(1, "Sol Ring")
        .battlefield(1, "Forest");
    let board = board
        .battlefield_n(0, "Mountain", 9)
        .battlefield_n(0, "Island", 2);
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
        let target = game.obj(card);
        answer_candidate(&mut game, &decision, Candidate::Object { object: target });
    }
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    let copy = game.state.rules.stack.last().unwrap();
    assert_ne!(copy.id, original);
    assert_eq!(copy.mode_mask, Some(3));
    assert!(copy.paid.is_none());
    assert_recoverable((&game).into());
    game.settle_and_recover();
    for card in 2..=5 {
        assert_eq!(zone(&game, card), Some(yard(1)));
    }
}

#[test]
fn escalate_charges_for_each_mode_beyond_the_first() {
    for (mask, cards, extra) in [(1, &[1][..], 0), (7, &[1, 2, 3][..], 2)] {
        let board = fixture(&[RESISTANCE])
            .hand(0, "Collective Resistance")
            .battlefield(1, "Sol Ring")
            .battlefield(1, "Glorious Anthem")
            .battlefield(0, "Grizzly Bears");
        let mut game = Game::new(
            board
                .battlefield_n(0, "Forest", 4)
                .libraries("Forest", 4)
                .prepare(),
        );
        Driver::cast(&mut game, CardId(0));
        choose_modes(&mut game, mask, &[1, 2, 3, 4, 5, 6, 7]);
        target_objects(&mut game, cards);
        Driver::pay(&mut game, &(4..(6 + extra as u32)).collect::<Vec<_>>());
        check_paid(&game, 1, &vec![Color::G; 1 + extra], 2);
        game.settle_and_recover();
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

fn choose_overload(game: &mut Game, pay: bool, required: bool) {
    let d = game.expect_decision(0, Reason::AdditionalCosts);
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
    game.reply(
        &d,
        Answer::Pick {
            picks: vec![if pay { vec![0] } else { vec![] }],
        },
    );
}

#[test]
fn overloaded_rift_uses_current_control_to_return_cards_to_their_owners() {
    let board = fixture(&[RIFT])
        .hand(0, "Cyclonic Rift")
        .card("Sol Ring", 0, 1, Zone::Battlefield)
        .card("Grizzly Bears", 1, 0, Zone::Battlefield)
        .battlefield(1, "Forest");
    let mut game = Game::new(
        board
            .battlefield_n(0, "Island", 7)
            .libraries("Forest", 4)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    choose_overload(&mut game, true, false);
    Driver::pay(&mut game, &(4..=10).collect::<Vec<_>>());
    check_paid(&game, 6, &[Color::U], 2);
    game.settle_and_recover();
    assert_eq!(zone(&game, 1), Some(Zone::Hand { owner: PlayerId(0) }));
    assert_eq!(zone(&game, 2), Some(Zone::Battlefield));
    assert_eq!(zone(&game, 3), Some(Zone::Battlefield));
}

#[test]
fn devoid_preserves_identity_and_qualifies_for_colorless_spell_reduction() {
    let herald = frozen(HERALD);
    assert!(herald.characteristics.colors.is_empty());
    assert_eq!(herald.characteristics.color_identity, [Color::R, Color::U]);
    let board = fixture(&[HERALD, HEMORRHAGE])
        .hand(0, "Reality Hemorrhage")
        .battlefield(0, "Herald of Kozilek");
    let mut game = Game::new(
        board
            .battlefield_n(0, "Mountain", 1)
            .life(PlayerId(1), 40.into())
            .libraries("Forest", 4)
            .prepare(),
    );
    let card = pending_cast_handle(&mut game);
    let quote = game.quote_cast_cost(PlayerId(0), &card, None).unwrap();
    assert_eq!(quote.generic, 0.into());
    assert_eq!(quote.colored, [Color::R]);
    Driver::cast(&mut game, CardId(0));
    let d = game.req();
    let target = d.entity_targets(vec![TargetEntity::Player {
        player: PlayerId(1),
    }]);
    game.reply(&d, target);
    Driver::pay(&mut game, &[2]);
    check_paid(&game, 0, &[Color::R], 2);
    game.settle_and_recover();
    assert_eq!(game.state.rules.players[1].life, 38.into());
}

#[test]
fn compound_escape_exiles_only_other_cards_from_the_casters_graveyard() {
    for (record, name, land, mana) in [
        (SENTINELS_EYES, "Sentinel's Eyes", "Plains", &[5][..]),
        (VELOCITY, "Escape Velocity", "Mountain", &[5, 6][..]),
    ] {
        let board = fixture(&[record])
            .card(name, 0, 0, yard(0))
            .battlefield(0, "Grizzly Bears")
            .card("Forest", 0, 0, yard(0))
            .card("Island", 0, 0, yard(0))
            .card("Forest", 1, 1, yard(1));
        let mut game = Game::new(
            board
                .battlefield_n(0, land, 2)
                .libraries("Forest", 4)
                .prepare(),
        );
        Driver::cast(&mut game, CardId(0));
        target_objects(&mut game, &[1]);
        Driver::pay(&mut game, mana);
        for card in [2, 3] {
            let d = game.expect_decision(
                0,
                Reason::ChosenObjectCost {
                    action: CostChoiceAction::Exile {
                        from: mtg_contracts::CostCardZone::Graveyard,
                    },
                },
            );
            assert_eq!(d.candidates.len(), 1);
            assert!(
                d.index(&Candidate::Object {
                    object: game.obj(4)
                })
                .is_none()
            );
            let object = game.obj(card);
            Driver::pick_object(&mut game, object);
        }
        game.settle_and_recover();
        assert_eq!(zone(&game, 0), Some(Zone::Battlefield));
        assert_eq!(
            (zone(&game, 2), zone(&game, 3)),
            (Some(Zone::Exile), Some(Zone::Exile))
        );
        assert_eq!(zone(&game, 4), Some(yard(1)));
    }
}
