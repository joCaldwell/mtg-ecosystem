//! current-cut witnesses for CR 608.2b, 701.6, 701.19, 702.34a and 704.5f–h.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [
        record!("0baabe39-72ae-47bd-a095-cbf7eb8a6361"), // Ancient Ziggurat
        record!("36937483-30cb-449a-8028-75017a124922"), // Boseiju
        record!("f9d3b046-0b95-4103-a630-4b3fb88bb60b"), // Delighted Halfling
        record!("215fd0b4-5817-4335-a0ed-1694e44bde41"), // Omen Hawker
        record!("cc187110-1148-4090-bbb8-e205694a39f5"), // Counterspell
        record!("3407fe41-fdd3-4119-8f70-4bc4590a379f"), // Negate
        record!("46665089-aa3d-44c3-964d-6638dfbb5782"), // Essence Scatter
        record!("b3b00911-ece7-4484-bc36-f211ce72b6cc"), // Stifle
        record!("2b9557df-7158-4ada-be77-5c346851a568"), // Bind
        record!("b8fe20ee-d52d-4494-acf4-202808a2a22d"), // Squelch
        record!("9242cd3e-1a71-4700-8182-9c1005616033"), // Impact Tremors
        record!("5b2364d7-a811-4595-a1b4-224c70555ffa"), // Raise the Alarm
        record!("fcc38b0b-d54a-4ecf-96f7-e09709227735"), // Sister of Silence
        record!("d91b3c6f-f8a1-4859-90ca-22cd79517552"), // Minor Misstep
        record!("c61fe162-2202-4e56-9ba0-393547f9875f"), // Mana Leak
        record!("d64b0848-0193-4025-ba62-63ecd8fb9f50"), // Spell Pierce
        record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4"), // Think Twice
        record!("e3172ac0-213c-4da4-8b7a-8f84bc237cde"), // Mending Touch
        record!("c180ed02-07f4-4538-9bea-8c249234a8e2"), // Drudge Skeletons
        record!("1149e5ac-554a-41b1-84ae-bac42579c1aa"), // Thrun, the Last Troll
        record!("e4a6c421-bef1-4360-a2dc-ae9c61d86b2f"), // Welding Jar
        record!("b81f041d-98db-4408-9472-c483e4a502bc"), // Terror
    ] {
        match mtg_witness::compile_pinned(raw) {
            mtg_compiler::CompileResult::Lowered { definition } => {
                if catalog
                    .definition_by_oracle_id(&definition.oracle_id)
                    .is_none()
                {
                    catalog.definitions.push(*definition);
                }
            }
            other => {
                let record: serde_json::Value = serde_json::from_str(raw).unwrap();
                panic!(
                    "frozen counter or regeneration witness {}: {other:?}",
                    record["source"]["name"]
                );
            }
        }
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

fn board() -> Board {
    Board::new(catalog(), "r4-counter-regeneration").step(TurnStep::PrecombatMain)
}

const Q: u64 = u64::MAX;
const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn add(board: Board, name: &str, controller: PlayerId, hand: bool) -> Board {
    board.permanent_or_hand(name, controller.0, controller.0, hand)
}

fn select(game: &mut Game, candidate: Candidate<Rules>) {
    let request = Driver::request(game, Q);
    let answer = request.pick_one(&candidate).unwrap();
    game.respond(request.player, request.id, answer).unwrap();
}

fn cast_on(game: &mut Game, card: u32, land: &[u32], target: ObjectId) {
    Driver::cast(game, CardId(card));
    select(game, Candidate::Object { object: target });
    Driver::pay(game, land);
}

fn counter(game: &mut Game, card: u32, land: &[u32]) -> StackId {
    let target = game.state.rules.stack[0].id;
    Driver::pass(game);
    Driver::cast(game, CardId(card));
    let request = Driver::request(game, Q);
    assert_eq!(request.candidates, [Candidate::Stack { stack: target }]);
    let permitted = game.next_test_viewer_decision();
    assert!(matches!(
        permitted.candidates.as_slice(),
        [Candidate::Stack { .. }]
    ));
    select(game, Candidate::Stack { stack: target });
    Driver::pay(game, land);
    target
}

fn pass_round(game: &mut Game) {
    for _ in game.live_players() {
        Driver::pass(game);
    }
}

fn resolve(game: &mut Game) {
    pass_round(game);
    assert_eq!(Driver::request(game, Q).reason, Reason::Priority);
}

fn zone(game: &Game, card: u32) -> Zone {
    game.current(Driver::object(game, card)).unwrap().zone
}

#[test]
fn counter_regeneration_spell_moves_to_graveyard_and_flashback_to_exile() {
    for flashback in [false, true] {
        let board = board().card(
            "Think Twice",
            0,
            0,
            if flashback {
                Zone::Graveyard { owner: P0 }
            } else {
                Zone::Hand { owner: P0 }
            },
        );
        let mut game = Game::new(
            add(
                add(
                    add(
                        add(
                            add(add(board, "Counterspell", P1, true), "Island", P0, false),
                            "Island",
                            P0,
                            false,
                        ),
                        "Island",
                        P0,
                        false,
                    ),
                    "Island",
                    P1,
                    false,
                ),
                "Island",
                P1,
                false,
            )
            .libraries("Forest", 4)
            .prepare(),
        );
        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, if flashback { &[2, 3, 4] } else { &[2, 3] });
        counter(&mut game, 1, &[5, 6]);
        resolve(&mut game);
        assert!(game.state.rules.stack.is_empty());
        assert_eq!(
            zone(&game, 0),
            if flashback {
                Zone::Exile
            } else {
                Zone::Graveyard { owner: P0 }
            }
        );
        assert_eq!(zone(&game, 1), Zone::Graveyard { owner: P1 });
        assert_eq!(game.state.rules.libraries[&P0].len(), 4);
    }
}

fn reject(game: &Game, tamper: impl FnOnce(&mut serde_json::Value), expected: &str) {
    let mut forged: serde_json::Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    tamper(&mut forged["state"]);
    forged["state_sha256"] = mtg_contracts::digest(&forged["state"]).unwrap().into();
    let error = Game::restore(game.prepared.as_ref().clone(), &forged.to_string())
        .err()
        .expect("forged state restored");
    assert!(error.contains(expected), "{error}");
}

#[test]
fn counter_regeneration_uncounterable_spell_is_legal_but_cannot_be_removed() {
    let mut board = add(
        add(board(), "Thrun, the Last Troll", P0, true),
        "Counterspell",
        P1,
        true,
    );
    for _ in 0..4 {
        board = add(board, "Forest", P0, false);
    }
    for _ in 0..2 {
        board = add(board, "Island", P1, false);
    }
    let mut game = Game::new(board.libraries("Forest", 4).prepare());
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[2, 3, 4, 5]);
    let target = counter(&mut game, 1, &[6, 7]);
    pass_round(&mut game);
    for _ in 0..50 {
        if matches!(&game.state.rules.frame, Frame::Resolve { frame } if frame.cursor == 1) {
            break;
        }
        game.advance(Budget::new(1));
    }
    let Frame::Resolve { frame } = &game.state.rules.frame else {
        panic!("counter outcome missing")
    };
    assert!(
        matches!(frame.outcomes.as_slice(), [InstructionOutcome::CounterPrevented { target: id }] if *id == target)
    );
    assert_eq!(zone(&game, 0), Zone::Stack);
    reject(
        &game,
        |rules| {
            let outcome = &mut rules["frame"]["frame"]["outcomes"][0];
            outcome["outcome"] = "countered".into();
            outcome["movement"] = serde_json::Value::Null;
        },
        "snapshot counter outcome invariant",
    );
    Driver::request(&mut game, Q);
    resolve(&mut game);
    assert_eq!(zone(&game, 0), Zone::Battlefield);
}

#[test]
fn counter_regeneration_mana_leak_offers_the_spell_controller_live_payment() {
    for pay in [false, true] {
        let mut board = add(add(board(), "Think Twice", P0, true), "Mana Leak", P1, true);
        for _ in 0..5 {
            board = add(board, "Island", P0, false);
        }
        for _ in 0..2 {
            board = add(board, "Island", P1, false);
        }
        let mut game = Game::new(board.libraries("Forest", 4).prepare());
        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, &[2, 3]);
        counter(&mut game, 1, &[7, 8]);
        pass_round(&mut game);
        let offer = Driver::request(&mut game, Q);
        assert_eq!((offer.player, offer.reason), (P0, Reason::OptionalEffect));
        assert_recoverable((&game).into());
        select(
            &mut game,
            Candidate::Flag {
                flag: if pay { Flag::Accept } else { Flag::Decline },
            },
        );
        if pay {
            Driver::pay(&mut game, &[4, 5, 6]);
        }
        assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
        if pay {
            assert_eq!(zone(&game, 0), Zone::Stack);
            resolve(&mut game);
        }
        assert_eq!(zone(&game, 0), Zone::Graveyard { owner: P0 });
        assert_eq!(
            game.state.rules.libraries[&P0].len(),
            if pay { 3 } else { 4 }
        );
        assert_recoverable((&game).into());
    }
}

#[test]
fn counter_regeneration_ability_counter_removes_only_the_invocation() {
    let mut game = Game::new(
        add(
            add(
                add(
                    add(board(), "Drudge Skeletons", P0, false),
                    "Stifle",
                    P1,
                    true,
                ),
                "Swamp",
                P0,
                false,
            ),
            "Island",
            P1,
            false,
        )
        .libraries("Forest", 4)
        .prepare(),
    );
    let source = Driver::object(&game, 0);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: source,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut game, &[2]);
    counter(&mut game, 1, &[3]);
    resolve(&mut game);
    assert!(game.state.rules.stack.is_empty());
    assert!(game.state.rules.effects.is_empty());
    assert!(game.current(Driver::object(&game, 2)).unwrap().tapped);
    assert_eq!(zone(&game, 0), Zone::Battlefield);
}

#[test]
fn counter_regeneration_shield_clears_damage_and_taps_only_its_recipient() {
    let mut board = add(board(), "Colossal Dreadmaw", P1, false);
    for (name, hand) in [
        ("Lightning Bolt", true),
        ("Mending Touch", true),
        ("Murder", true),
        ("Mountain", false),
        ("Forest", false),
        ("Swamp", false),
        ("Swamp", false),
        ("Swamp", false),
        ("Grizzly Bears", false),
        ("Mending Touch", true),
        ("Forest", false),
    ] {
        board = add(board, name, P0, hand);
    }
    let mut game = Game::new(board.libraries("Forest", 4).prepare());
    let target = Driver::object(&game, 0);
    cast_on(&mut game, 1, &[4], target);
    resolve(&mut game);
    assert_eq!(game.current(target).unwrap().marked_damage, 3.into());
    cast_on(&mut game, 2, &[5], target);
    resolve(&mut game);
    let restored = restore_snapshot(&game, &game.snapshot().unwrap());
    assert_eq!(
        restored.state_digest().unwrap(),
        game.state_digest().unwrap()
    );
    reject(
        &game,
        |rules| rules["effects"][0]["kind"]["target"]["incarnation"] = 999.into(),
        "effect definition/provenance invariant",
    );
    reject(
        &game,
        |rules| rules["effects"][0]["duration"]["turn"] = 0.into(),
        "effect state identity invariant",
    );
    // After the invocation leaves, only replay can prove the original
    // selection against a forged recipient and its matching public handles.
    assert!(game.state.rules.stack.is_empty());
    let other = Driver::object(&game, 9);
    let handles: Vec<_> = (0..4)
        .map(|viewer| game.handle_for(PlayerId(viewer), other).unwrap())
        .collect();
    reject(
        &game,
        |rules| {
            rules["effects"][0]["kind"]["target"] = serde_json::to_value(other).unwrap();
            rules["effects"][0]["target_handles"] = serde_json::to_value(handles).unwrap();
        },
        "snapshot is not reachable from this scenario's accepted inputs",
    );
    let shield = game.state.rules.effects[0].id;
    cast_on(&mut game, 10, &[11], target);
    resolve(&mut game);
    assert_eq!(game.state.rules.effects.len(), 2);
    let next_shield = game.state.rules.effects[1].id;
    game.actual_journal = Some(Box::default());
    cast_on(&mut game, 3, &[6, 7, 8], target);
    pass_round(&mut game);
    for _ in 0..32 {
        if matches!(game.state.rules.frame, Frame::SettleBatch { .. }) {
            break;
        }
        game.advance(Budget::new(1));
    }
    assert!(matches!(game.state.rules.frame, Frame::SettleBatch { .. }));
    assert_recoverable((&game).into());
    reject(
        &game,
        |state| {
            state["frame"]["batch"]["occurrences"][0]["object"] =
                serde_json::to_value(other).unwrap();
        },
        "event batch producer mismatch",
    );
    let mut departed = restore_snapshot(&game, &game.snapshot().unwrap());
    departed.concede(P1).unwrap();
    assert_recoverable((&departed).into());
    assert_eq!(Driver::request(&mut departed, Q).reason, Reason::Priority);
    assert!(!departed.is_live(P1));
    assert_eq!(departed.zone(target), None);
    assert!(departed.state.rules.effects.is_empty());
    assert_recoverable((&departed).into());

    assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
    let creature = game.current(target).unwrap();
    assert_eq!(creature.zone, Zone::Battlefield);
    assert!(creature.tapped);
    assert_eq!(creature.marked_damage, Quantity::zero());
    assert!(matches!(&game.state.rules.effects[..], [effect] if effect.id == next_shield));
    let journal = game.actual_journal.take().unwrap();
    let regeneration_tap = journal
        .actuals
        .iter()
        .find(|member| {
            matches!(member.facet(FacetKind::TapStatus),
            Some(Facet::TapStatus { object, tapped: true, .. }) if *object == target)
        })
        .expect("regeneration tapped the creature");
    assert_eq!(
        regeneration_tap.lineage.as_ref().unwrap().resolved_effect,
        Some(shield)
    );
    assert!(regeneration_tap.produced_by_effect());
    assert_recoverable((&game).into());
}

#[test]
fn counter_regeneration_forbidden_destruction_and_zero_toughness_bypass_shields() {
    for (lethal, lands) in [("Terror", &[4, 5][..]), ("Disfigure", &[4][..])] {
        let mut board = board();
        for (name, hand) in [
            ("Grizzly Bears", false),
            ("Mending Touch", true),
            (lethal, true),
            ("Forest", false),
            ("Swamp", false),
            ("Swamp", false),
        ] {
            board = add(board, name, P0, hand);
        }
        let mut game = Game::new(board.libraries("Forest", 4).prepare());
        let target = Driver::object(&game, 0);
        cast_on(&mut game, 1, &[3], target);
        resolve(&mut game);
        assert_eq!(game.state.rules.effects.len(), 1);
        cast_on(&mut game, 2, lands, target);
        resolve(&mut game);
        assert_eq!(zone(&game, 0), Zone::Graveyard { owner: P0 });
        assert!(!game.state.rules.effects.iter().any(|effect| {
            matches!(effect.kind, ResolvedEffectKind::RegenerationShield { .. })
        }));
    }
}

fn finish_mana(game: &mut Game) {
    Driver::answer(
        game,
        Q,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
}

fn spend_witness(
    game: &mut Game,
    unrestricted: std::collections::BTreeMap<Color, Quantity>,
    restricted: Vec<mtg_contracts::RestrictedMana>,
) {
    Driver::answer(
        game,
        Q,
        Answer::Pay {
            pay: PayAnswer::SpendRestricted {
                unrestricted,
                restricted,
            },
        },
    );
}

fn witness_pool(game: &mut Game) -> ManaPool {
    let decision = Driver::request(game, Q);
    let Shape::Pay { pool, .. } = decision.shape else {
        panic!("expected a payment window")
    };
    pool
}

fn priority_mana(game: &mut Game, card: u32) {
    Driver::action(
        game,
        Action::ActivateMana {
            object: Driver::object(game, card),
        },
    );
}

fn round_trip(game: &Game) -> Game {
    game.validate_state().unwrap();
    let raw = game.snapshot().unwrap();
    let restored = restore_snapshot(game, &raw);
    assert_eq!(restored.snapshot().unwrap(), raw);
    restored
}

#[test]
fn halfling_mana_pays_for_and_protects_only_a_legendary_spell() {
    use std::collections::BTreeMap;
    let board = board()
        .permanent_or_hand("Delighted Halfling", 0, 0, false)
        .permanent_or_hand("Isamaru, Hound of Konda", 0, 0, true)
        .permanent_or_hand("Llanowar Elves", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Counterspell", 1, 1, true)
        .permanent_or_hand("Island", 1, 1, false)
        .permanent_or_hand("Island", 1, 1, false);
    let mut game = Game::new(board.libraries("Forest", 4).prepare());
    priority_mana(&mut game, 0);
    select(
        &mut game,
        Candidate::ManaAbility {
            ability: mtg_core::ManaAbilityIdentity::Printed { index: 1 },
        },
    );
    select(&mut game, Candidate::Color { color: Color::W });
    priority_mana(&mut game, 3);
    let mut game = round_trip(&game);
    let bucket = game.state.rules.players[0].restricted_mana.clone();
    assert_eq!(bucket.len(), 1);

    let mut nonlegendary = round_trip(&game);
    Driver::cast(&mut nonlegendary, CardId(2));
    assert!(witness_pool(&mut nonlegendary).restricted.is_empty());
    finish_mana(&mut nonlegendary);
    Driver::answer(
        &mut nonlegendary,
        Q,
        Answer::Pay {
            pay: PayAnswer::Spend {
                unrestricted: BTreeMap::from([(Color::G, 1.into())]),
            },
        },
    );
    Driver::request(&mut nonlegendary, Q);
    assert!(!nonlegendary.state.rules.stack[0].mana_uncounterable);
    assert_eq!(nonlegendary.state.rules.players[0].restricted_mana, bucket);
    assert_recoverable((&nonlegendary).into());

    Driver::cast(&mut game, CardId(1));
    assert_eq!(witness_pool(&mut game).restricted, bucket);
    finish_mana(&mut game);
    spend_witness(&mut game, BTreeMap::new(), bucket);
    Driver::request(&mut game, Q);
    assert!(game.state.rules.stack[0].mana_uncounterable);
    counter(&mut game, 4, &[5, 6]);
    resolve(&mut game);
    assert_eq!(game.state.rules.stack.len(), 1);
    assert_recoverable((&game).into());
}
