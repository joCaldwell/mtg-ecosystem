//! CR 601.2b–c/g, 700.2g, 702.16, and 903.3: mode choice reads the
//! battlefield at announcement and carries the chosen modes to resolution.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

const DROWN: &str =
    include_str!("../../../../../tests/fixtures/cards/d3cec4b5-bc93-44a2-a29d-3478f0a5dac6.json");
const WILL: &str =
    include_str!("../../../../../tests/fixtures/cards/fd949f82-fc10-4e37-8aa9-6c7569fe3c55.json");
const KLAUTH: &str =
    include_str!("../../../../../tests/fixtures/cards/639926c1-c4b4-4a49-b125-0e1b584c5bb8.json");
const ISAMARU: &str =
    include_str!("../../../../../tests/fixtures/cards/cfb756dd-6fe1-430a-8f04-8b10cac62a86.json");
const TWINCAST: &str =
    include_str!("../../../../../tests/fixtures/cards/8f878efc-850f-43d2-a6fe-5ea8d1dd5afb.json");

fn spell_board(card: &str, name: &str, extra: &[&str]) -> Board {
    let catalog = add_records(
        FixtureCatalog::Witness.get().clone(),
        [card, ISAMARU].into_iter().chain(extra.iter().copied()),
    );
    board_with_catalog(&[], catalog).permanent_or_hand(name, 0, 0, true)
}

fn add_records<'a>(mut catalog: Catalog, records: impl IntoIterator<Item = &'a str>) -> Catalog {
    for record in records {
        let mtg_compiler::CompileResult::Lowered { definition } =
            mtg_witness::compile_pinned(record)
        else {
            panic!("modal witness fixture must lower: {record}");
        };
        if !catalog
            .definitions
            .iter()
            .any(|existing| existing.oracle_id == definition.oracle_id)
        {
            catalog.definitions.push(*definition);
        }
    }
    catalog
}

fn lands(board: Board, name: &str, seat: u8, count: usize) -> Board {
    (0..count).fold(board, |board, _| {
        board.permanent_or_hand(name, seat, seat, false)
    })
}

fn mode_offer(game: &mut Game) -> Decision<Rules> {
    let decision = Driver::request(game, 1);
    assert_eq!(decision.reason, Reason::ChooseModes);
    checked(game);
    decision
}

fn choose(game: &mut Game, mask: u8, commander: bool) {
    let decision = mode_offer(game);
    choose_from(game, &decision, mask, commander);
}

fn choose_from(game: &mut Game, decision: &Decision<Rules>, mask: u8, commander: bool) {
    let offered: Vec<_> = decision
        .candidates
        .iter()
        .map(|candidate| match candidate {
            Candidate::Modes { mask, .. } => *mask,
            other => panic!("expected modes, got {other:?}"),
        })
        .collect();
    assert_eq!(offered, if commander { &[1, 2, 3][..] } else { &[1, 2] });
    let candidate = decision
        .candidates
        .iter()
        .find(|candidate| matches!(candidate, Candidate::Modes { mask: offered, .. } if *offered == mask))
        .unwrap();
    answer_candidate(game, decision, candidate.clone());
}

fn drown_targets(game: &mut Game, players: &[u8]) {
    let announce = Driver::request(game, 1);
    assert_eq!(announce.reason, Reason::AnnounceX);
    game.respond(
        announce.player,
        announce.id,
        Answer::Number { value: 2.into() },
    )
    .unwrap();
    let decision = Driver::request(game, 1);
    assert!(
        matches!(decision.reason, Reason::Targets { .. }),
        "{decision:?}"
    );
    checked(game);
    let picks = players
        .iter()
        .map(|&player| {
            vec![
                decision
                    .index(&Candidate::Player {
                        player: PlayerId(player),
                    })
                    .unwrap(),
            ]
        })
        .collect();
    game.respond(decision.player, decision.id, Answer::Pick { picks })
        .unwrap();
    Driver::request(game, 1);
    checked(game);
}

fn graveyard_size(game: &Game, seat: u8) -> usize {
    game.state
        .rules
        .objects
        .values()
        .filter(|object| {
            object.zone
                == Zone::Graveyard {
                    owner: PlayerId(seat),
                }
        })
        .count()
}

#[test]
fn drown_resolves_one_or_both_modes_with_independent_player_targets() {
    for (mask, players, draws, mill) in [
        (1, &[0][..], 2, [1, 0]),
        (2, &[1][..], 0, [1, 4]),
        (3, &[0, 0][..], 2, [5, 0]),
        (3, &[0, 1][..], 2, [1, 4]),
    ] {
        let board = spell_board(DROWN, "Drown in Dreams", &[])
            .permanent_or_hand("Isamaru, Hound of Konda", 0, 0, false)
            .commander(CardId(1));
        let mut game = Game::new(
            lands(board, "Island", 0, 5)
                .libraries("Island", 12)
                .prepare(),
        );
        Driver::cast(&mut game, CardId(0));
        choose(&mut game, mask, true);
        drown_targets(&mut game, players);
        Driver::pay(&mut game, &[2, 3, 4, 5, 6]);
        settle(&mut game);
        assert_eq!(hand_size(&game, 0), draws);
        assert_eq!([graveyard_size(&game, 0), graveyard_size(&game, 1)], mill);
    }
}

#[test]
fn klauths_will_uses_announced_x_for_both_modes() {
    let ornithopter = include_str!(
        "../../../../../tests/fixtures/cards/a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba.json"
    );
    let propaganda = include_str!(
        "../../../../../tests/fixtures/cards/ea9709b6-4c37-4d5a-b04d-cd4c42e4f9dd.json"
    );
    let board = spell_board(KLAUTH, "Klauth's Will", &[ornithopter, propaganda])
        .permanent_or_hand("Isamaru, Hound of Konda", 0, 0, false)
        .commander(CardId(1))
        .permanent_or_hand("Glorious Anthem", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Ornithopter", 1, 1, false)
        .permanent_or_hand("Sol Ring", 1, 1, false)
        .permanent_or_hand("Propaganda", 1, 1, false);
    let mut game = Game::new(
        lands(lands(board, "Mountain", 0, 4), "Forest", 0, 1)
            .libraries("Forest", 6)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    choose(&mut game, 3, true);
    let announce = Driver::request(&mut game, 1);
    assert_eq!(announce.reason, Reason::AnnounceX);
    game.respond(
        announce.player,
        announce.id,
        Answer::Number { value: 2.into() },
    )
    .unwrap();

    let targets = Driver::request(&mut game, 1);
    assert!(
        matches!(targets.reason, Reason::Targets { .. }),
        "{targets:?}"
    );
    assert!(
        matches!(&targets.shape, Shape::Pick { slots, .. } if slots.len() == 1 && slots[0].min == 0 && slots[0].max == 2),
        "{targets:?}"
    );
    let candidate = |card| Candidate::Object {
        object: Driver::object(&game, card),
    };
    assert!(targets.index(&candidate(4)).is_some());
    assert!(targets.index(&candidate(3)).is_none());
    let picks = [5, 6]
        .into_iter()
        .map(|card| targets.index(&candidate(card)).unwrap())
        .collect();
    checked(&game);
    assert_recoverable((&game).into());
    game.respond(
        targets.player,
        targets.id,
        Answer::Pick { picks: vec![picks] },
    )
    .unwrap();
    Driver::pay(&mut game, &[7, 8, 9, 10, 11]);
    settle(&mut game);

    assert_eq!(
        game.current(Driver::object(&game, 1))
            .unwrap()
            .marked_damage,
        2.into()
    );
    assert_eq!(
        game.current(Driver::object(&game, 4))
            .unwrap()
            .marked_damage,
        0.into()
    );
    assert_eq!(zone(&game, 4), Some(Zone::Battlefield));
    for card in [3, 5, 6] {
        assert_eq!(
            zone(&game, card),
            Some(Zone::Graveyard { owner: PlayerId(1) })
        );
    }
}

#[test]
fn drown_mode_offer_reads_present_commanders_by_current_controller() {
    let erebos = include_str!(
        "../../../../../tests/fixtures/cards/1cfc7b12-a595-492d-81ee-bd100ba7de6a.json"
    );
    for (name, commander, owner, controller, phased, expected) in [
        ("Isamaru, Hound of Konda", false, 0, 0, false, false),
        ("Isamaru, Hound of Konda", true, 0, 1, false, false),
        ("Isamaru, Hound of Konda", true, 1, 0, false, true),
        ("Isamaru, Hound of Konda", true, 0, 0, true, false),
        ("Erebos, God of the Dead", true, 0, 0, false, true),
    ] {
        let extra = if name == "Erebos, God of the Dead" {
            &[erebos][..]
        } else {
            &[]
        };
        let mut board = spell_board(DROWN, "Drown in Dreams", extra)
            .permanent_or_hand(name, owner, controller, false);
        if commander {
            board = board.commander(CardId(1));
        }
        let mut game = Game::new(
            lands(board, "Island", 0, 5)
                .libraries("Island", 8)
                .prepare(),
        );
        if name == "Erebos, God of the Dead" {
            let characteristics = game.characteristics(Driver::object(&game, 1)).unwrap();
            assert!(characteristics.has_type(CardKind::Enchantment));
            assert!(!characteristics.has_type(CardKind::Creature));
        }
        if phased {
            let object = Driver::object(&game, 1);
            game.phase_out_permanents(&[object]).unwrap();
        }
        Driver::cast(&mut game, CardId(0));
        if phased {
            // This private fixture action has no replay input.
            let decision = Driver::request(&mut game, 1);
            assert_eq!(decision.reason, Reason::ChooseModes);
            game.validate_state().unwrap();
            choose_from(&mut game, &decision, 1, false);
        } else {
            choose(&mut game, 1, expected);
        }
    }
}

fn pass_top(game: &mut Game) {
    for _ in 0..game.live_players().len() {
        Driver::pass(game);
    }
}

#[test]
fn copies_keep_the_cast_mask_without_the_casters_condition() {
    for caster_has_commander in [false, true] {
        let commander_seat = u8::from(!caster_has_commander);
        let board = spell_board(DROWN, "Drown in Dreams", &[TWINCAST])
            .permanent_or_hand("Twincast", 1, 1, true)
            .permanent_or_hand(
                "Isamaru, Hound of Konda",
                commander_seat,
                commander_seat,
                false,
            )
            .commander(CardId(2));
        let board = lands(lands(board, "Island", 0, 5), "Island", 1, 2);
        let mut game = Game::new(board.libraries("Island", 20).prepare());
        let (mask, players) = if caster_has_commander {
            (3, &[0, 1][..])
        } else {
            (1, &[0][..])
        };
        Driver::cast(&mut game, CardId(0));
        choose(&mut game, mask, caster_has_commander);
        drown_targets(&mut game, players);
        Driver::pay(&mut game, &[3, 4, 5, 6, 7]);
        let original = game.state.rules.stack.last().unwrap().id;
        Driver::pass(&mut game);
        Driver::cast(&mut game, CardId(1));
        let target = Driver::request(&mut game, 1);
        answer_candidate(&mut game, &target, Candidate::Stack { stack: original });
        Driver::pay(&mut game, &[8, 9]);
        pass_top(&mut game);
        for _ in players {
            let decision = Driver::request(&mut game, 1);
            assert_eq!(decision.reason, Reason::ResolveEntityChoice);
            game.respond(
                decision.player,
                decision.id,
                Answer::Pick {
                    picks: vec![vec![]],
                },
            )
            .unwrap();
        }
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
        checked(&game);
        let [cast, copy] = game.state.rules.stack.as_slice() else {
            panic!("expected the original and copy");
        };
        assert_eq!((cast.mode_mask, copy.mode_mask), (Some(mask), Some(mask)));
        let saved: serde_json::Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
        assert!(saved["state"]["stack"][0]["mode_condition"].is_object());
        assert!(saved["state"]["stack"][1].get("mode_condition").is_none());
        let forged = forged_receipt(
            &game,
            1,
            Some(saved["state"]["stack"][0]["mode_condition"].clone()),
        );
        assert!(
            Game::restore(game.prepared.as_ref().clone(), &forged)
                .err()
                .is_some_and(|error| error.contains("mode condition receipt presence"))
        );
        settle(&mut game);
        assert_eq!(hand_size(&game, 0), 4);
        assert_eq!(
            graveyard_size(&game, 1),
            if caster_has_commander { 9 } else { 1 }
        );
    }
}

fn forged_receipt(game: &Game, index: usize, receipt: Option<serde_json::Value>) -> String {
    let mut snapshot: serde_json::Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let entry = snapshot["state"]["stack"][index].as_object_mut().unwrap();
    if let Some(receipt) = receipt {
        entry.insert("mode_condition".into(), receipt);
    } else {
        entry.remove("mode_condition");
    }
    let mut typed: Snapshot = serde_json::from_value(snapshot).unwrap();
    typed.state_sha256 = mtg_contracts::digest(&typed.state).unwrap();
    mtg_contracts::canonical(&typed).unwrap()
}

#[test]
fn akromas_protection_changes_targets_damage_and_attachments_for_the_locked_set() {
    use mtg_contracts::KeywordAbility as K;
    let aura = include_str!(
        "../../../../../tests/fixtures/cards/8603bf74-faab-4910-8e45-0f2e3b318efb.json"
    );
    let fury = include_str!(
        "../../../../../tests/fixtures/cards/eeb6f5eb-0e16-468e-9dfe-6ec8d8172f86.json"
    );
    let ferry = include_str!(
        "../../../../../tests/fixtures/cards/09726c3d-f700-4bf4-a9e7-326fe41b0a4a.json"
    );
    let board = spell_board(WILL, "Akroma's Will", &[aura, fury, ferry])
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Firebreathing", 0, 0, true)
        .permanent_or_hand("Lightning Bolt", 0, 0, true)
        .permanent_or_hand("Storm's Wrath", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .permanent_or_hand("Skybox Ferry", 0, 0, false);
    let board = lands(
        lands(lands(board, "Plains", 0, 4), "Mountain", 0, 5),
        "Forest",
        0,
        2,
    );
    let mut game = Game::new(board.libraries("Island", 6).prepare());
    let ours = Driver::object(&game, 1);
    let theirs = Driver::object(&game, 2);
    Driver::cast(&mut game, CardId(3));
    Driver::pick_object(&mut game, ours);
    Driver::pay(&mut game, &[12]);
    settle(&mut game);
    let aura = Driver::object(&game, 3);
    assert_eq!(game.current(aura).unwrap().zone, Zone::Battlefield);

    Driver::cast(&mut game, CardId(0));
    choose(&mut game, 2, false);
    Driver::pay(&mut game, &[8, 9, 10, 11]);
    settle(&mut game);
    assert!(game.current(aura).is_err());
    assert_eq!(zone(&game, 3), Some(Zone::Graveyard { owner: PlayerId(0) }));

    let mut target_probe = restore_snapshot(&game, &game.snapshot().unwrap());
    Driver::cast(&mut target_probe, CardId(4));
    let target = Driver::request(&mut target_probe, 1);
    assert!(
        target
            .index(&Candidate::Object { object: theirs })
            .is_some()
    );
    assert!(target.index(&Candidate::Object { object: ours }).is_none());

    Driver::cast(&mut game, CardId(5));
    Driver::pay(&mut game, &[13, 14, 15, 16]);
    settle(&mut game);
    assert!(game.current(theirs).is_err());
    assert_eq!(game.current(ours).unwrap().marked_damage, 0.into());

    Driver::cast(&mut game, CardId(6));
    Driver::pay(&mut game, &[17, 18]);
    settle(&mut game);
    let late = Driver::object(&game, 6);
    assert!(!game.current_keywords(late).contains(&K::ProtectionFromRed));
    let vehicle = Driver::object(&game, 7);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: vehicle,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pick_object(&mut game, late);
    let choice = Driver::request(&mut game, 1);
    game.respond(
        choice.player,
        choice.id,
        Answer::Pick {
            picks: vec![vec![]],
        },
    )
    .unwrap();
    settle(&mut game);
    assert!(
        game.characteristics(vehicle)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    assert!(
        !game
            .current_keywords(vehicle)
            .contains(&K::ProtectionFromRed)
    );
}
