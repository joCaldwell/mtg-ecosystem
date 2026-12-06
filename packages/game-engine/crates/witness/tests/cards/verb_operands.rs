//! current-cut witnesses. CR 107.1b, 111.2, 120.2, 121.2, 608.2b/h,
//! 611.2c, 613.1f, 613.7b, 701.26, 800.4a.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

mod batch_two;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

fn board(cards: &[&str]) -> Board {
    board_with(cards, None)
}

fn board_with(cards: &[&str], support: Option<&Definition>) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.extend(support.cloned());
    for &raw in cards {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("frozen verb witness failed: {result:?}");
        };
        assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "r4-verb-operands").step(TurnStep::PrecombatMain)
}

fn resolve(game: &mut Game) {
    resolve_at(game, 1);
}

/// Pass priority at `quantum` until the stack is empty, recovering there.
fn resolve_at(game: &mut Game, quantum: u64) {
    for _ in 0..24 {
        let request = Driver::request(game, quantum);
        assert_eq!(request.reason, Reason::Priority);
        if game.state.rules.stack.is_empty() {
            game.validate_state().unwrap();
            assert_recoverable((&*game).into());
            return;
        }
        let answer = request
            .pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap();
        game.respond(request.player, request.id, answer).unwrap();
    }
    panic!("no empty-stack priority");
}

fn advance_until(game: &mut Game, stop: impl Fn(&Frame) -> bool) {
    for _ in 0..100 {
        if stop(&game.state.rules.frame) {
            return;
        }
        match game.advance(Budget::new(1)) {
            Advance::Suspended { .. } => {}
            Advance::AwaitingDecision(request) if request.reason == Reason::Priority => {
                let answer = mtg_witness::temporary::pass(&request);
                game.respond(request.player, request.id, answer).unwrap();
            }
            other => panic!("unexpected resolution boundary {other:?}"),
        }
    }
    panic!("resolution checkpoint not reached");
}

#[test]
fn verb_operands_beast_within_creates_for_the_last_controller() {
    let prepared = board(&[record!("7735eeba-693b-47e2-bd51-414379cf1016")])
        .permanent_or_hand("Beast Within", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 1, 2, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    let target = Driver::object(&game, 1);
    Driver::cast(&mut game, CardId(0));
    Driver::pick_object(&mut game, target);
    Driver::pay(&mut game, &[2, 3, 4]);
    advance_until(
        &mut game,
        |stage| matches!(stage, Frame::Resolve { frame } if frame.cursor == 1),
    );
    // CR 800.4a: the original beneficiary has left after the removal.
    let mut departure = game.fork();
    departure.concede(PlayerId(2)).unwrap();
    resolve(&mut departure);
    assert!(!departure.is_live(PlayerId(2)));
    assert!(departure.state.rules.tokens.is_empty());
    assert_eq!(
        departure.state.rules.objects[&target.card].zone,
        Zone::Graveyard { owner: PlayerId(1) }
    );

    resolve(&mut game);
    assert_eq!(
        game.state.rules.objects[&target.card].zone,
        Zone::Graveyard { owner: PlayerId(1) }
    );
    let mut tokens = game.state.rules.tokens.keys();
    let token = *tokens.next().expect("one created token");
    assert!(tokens.next().is_none());
    assert_eq!(game.state.rules.cards[&token].owner, PlayerId(2));
    assert_eq!(game.state.rules.objects[&token].controller, PlayerId(2));
    let token = game
        .characteristics(Driver::object(&game, token.0))
        .unwrap();
    assert_eq!(token.subtypes, ["Beast"]);
    assert_eq!(
        (token.power, token.toughness),
        (Some(3.into()), Some(3.into()))
    );
}

#[test]
fn verb_operands_swords_gains_life_from_the_exiled_incarnation() {
    let prepared = board(&[record!("b1544f21-7e98-461b-aed5-e748b0168c52")])
        .permanent_or_hand("Swords to Plowshares", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 1, 2, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    let target = Driver::object(&game, 1);
    let prior = game.state.rules.players[2].life.clone();
    Driver::cast(&mut game, CardId(0));
    Driver::pick_object(&mut game, target);
    Driver::pay(&mut game, &[2]);
    resolve(&mut game);
    assert_eq!(game.state.rules.objects[&target.card].zone, Zone::Exile);
    let mut expected = prior;
    expected.add(&2.into());
    assert_eq!(game.state.rules.players[2].life, expected);
}

#[test]
fn verb_operands_heroic_intervention_captures_permanents_and_expires() {
    let prepared = board(&[record!("24882fa2-3fe9-4c1b-aa3d-0e6488b9db27")])
        .permanent_or_hand("Heroic Intervention", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[3, 4]);
    resolve(&mut game);
    for keyword in [KeywordAbility::Hexproof, KeywordAbility::Indestructible] {
        assert!(
            game.current_keywords(Driver::object(&game, 1))
                .contains(&keyword)
        );
        assert!(
            game.current_keywords(Driver::object(&game, 3))
                .contains(&keyword)
        );
        assert!(
            !game
                .current_keywords(Driver::object(&game, 2))
                .contains(&keyword)
        );
    }
    for _ in 0..48 {
        let request = Driver::request(&mut game, 1);
        if game.state.rules.effects.is_empty() {
            assert!(
                !game
                    .current_keywords(Driver::object(&game, 1))
                    .contains(&KeywordAbility::Indestructible)
            );
            game.validate_state().unwrap();
            return;
        }
        let answer = mtg_witness::temporary::pass(&request);
        game.respond(request.player, request.id, answer).unwrap();
    }
    panic!("grant did not expire at cleanup");
}

#[test]
fn verb_operands_dramatic_reversal_untaps_only_controlled_nonlands() {
    let prepared = board(&[record!("da46904c-8fb8-44c2-b2ab-775a1cc12ec3")])
        .permanent_or_hand("Dramatic Reversal", 0, 0, true)
        .permanent_or_hand("Sol Ring", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1, 2]);
    assert!(game.state.rules.objects[&CardId(1)].tapped);
    assert!(game.state.rules.objects[&CardId(2)].tapped);
    resolve(&mut game);
    assert!(!game.state.rules.objects[&CardId(1)].tapped);
    assert!(game.state.rules.objects[&CardId(2)].tapped);
}

#[test]
fn verb_operands_guttersnipe_damages_every_opponent_and_concentrate_draws_three() {
    let prepared = board(&[
        record!("c6bdaf76-6a03-4695-9c4b-f040e73435af"),
        record!("a3d287ec-1a39-4f91-acf1-7c1d2c00ed89"),
    ])
    .permanent_or_hand("Concentrate", 0, 0, true)
    .permanent_or_hand("Guttersnipe", 0, 0, false)
    .permanent_or_hand("Island", 0, 0, false)
    .permanent_or_hand("Island", 0, 0, false)
    .permanent_or_hand("Island", 0, 0, false)
    .permanent_or_hand("Island", 0, 0, false)
    .libraries("Forest", 4)
    .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    let life = game
        .state
        .rules
        .players
        .iter()
        .map(|player| player.life.clone())
        .collect::<Vec<_>>();
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[2, 3, 4, 5]);
    advance_until(
        &mut game,
        |stage| matches!(stage, Frame::SettleBatch { batch } if batch.damage().is_some()),
    );
    assert_recoverable((&game).into());

    let mut wrong_scope = game.fork();
    let Frame::SettleBatch { batch } = &mut wrong_scope.state.rules.frame else {
        panic!("prepared set damage");
    };
    let BatchCompletion::Evaluated { resume } = *batch.completion() else {
        panic!("kernel damage continuation");
    };
    // Keep the forged damage ledger consistent so the declared scope rejects it.
    let entry = &mut batch.damage_mut().unwrap().entries[0];
    entry.original_recipient = DamageRecipient::Player {
        player: PlayerId(0),
    };
    entry.recipient = entry.original_recipient;
    let Frame::Kernel { task } = &mut wrong_scope.state.rules.frames[resume.0] else {
        panic!("saved damage task");
    };
    let mut facts = serde_json::to_value(&**task).unwrap();
    facts["stage"]["recipients"][0]["recipient"] = serde_json::to_value(TargetEntity::Player {
        player: PlayerId(0),
    })
    .unwrap();
    **task = serde_json::from_value(facts).unwrap();
    assert!(
        wrong_scope
            .validate_state()
            .unwrap_err()
            .contains("kernel damage recipient differs from its step")
    );

    // A previously captured opponent may leave before damage is committed.
    let mut departure = game.fork();
    departure.concede(PlayerId(1)).unwrap();
    resolve(&mut departure);
    assert!(!departure.is_live(PlayerId(1)));
    let mut expected = game.state.rules.players[2].life.clone();
    expected.subtract(&2.into());
    assert_eq!(departure.state.rules.players[2].life, expected);

    resolve(&mut game);
    assert_eq!(game.state.rules.players[0].life, life[0]);
    for (n, prior) in life.into_iter().enumerate().skip(1) {
        let mut expected = prior;
        expected.subtract(&2.into());
        assert_eq!(game.state.rules.players[n].life, expected);
    }
    assert_eq!(game.state.rules.libraries[&PlayerId(0)].len(), 1);
}

#[test]
fn verb_operands_counts_the_current_hand_and_only_the_controllers_graveyard() {
    let prepared = board(&[
        record!("4492c329-174a-44aa-be4d-9f018173b9a7"),
        record!("fbd99a88-8926-455e-8e23-58fed6d14719"),
    ])
    .permanent_or_hand("Union of the Third Path", 0, 0, true)
    .permanent_or_hand("Blossoming Wreath", 0, 0, true)
    .permanent_or_hand("Plains", 0, 0, false)
    .permanent_or_hand("Plains", 0, 0, false)
    .permanent_or_hand("Plains", 0, 0, false)
    .permanent_or_hand("Forest", 0, 0, false)
    .card(
        "Grizzly Bears",
        0,
        0,
        Zone::Graveyard { owner: PlayerId(0) },
    )
    .card(
        "Grizzly Bears",
        1,
        1,
        Zone::Graveyard { owner: PlayerId(1) },
    )
    .libraries("Forest", 4)
    .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    let mut life = game.state.rules.players[0].life.clone();
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[2, 3, 4]);
    resolve(&mut game);
    life.add(&2.into());
    assert_eq!(game.state.rules.players[0].life, life);
    Driver::cast(&mut game, CardId(1));
    Driver::pay(&mut game, &[5]);
    resolve(&mut game);
    life.add(&1.into());
    assert_eq!(game.state.rules.players[0].life, life);
}

#[test]
fn verb_operands_each_player_draws_in_apnap_order() {
    let prepared = board(&[record!("6d42dff5-97ec-4768-b112-84a3584d0b87")])
        .permanent_or_hand("Vision Skeins", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1, 2]);
    resolve(&mut game);
    let drawn = game
        .trace()
        .occurrences()
        .filter_map(|event| match event {
            OccurrenceResult {
                actual:
                    EventFacts {
                        movement: Some(movement),
                        ..
                    },
                ..
            } => match (movement.from, movement.destination) {
                (Zone::Library { .. }, Zone::Hand { owner }) => Some(owner.0),
                _ => None,
            },
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(drawn, [0, 0, 1, 1, 2, 2, 3, 3]);
}

/// Vision Skeins empties two libraries and overruns two already empty ones.
/// The two failed draws produce one simultaneous state-based loss wave
/// after the spell has resolved (CR 704.3, 704.4, 704.5b).
#[test]
fn vision_skeins_commits_simultaneous_failed_draw_losses() {
    let prepared = board(&[record!("6d42dff5-97ec-4768-b112-84a3584d0b87")])
        .permanent_or_hand("Vision Skeins", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .library_card("Forest", 0)
        .library_card("Forest", 0)
        .library_card("Forest", 1)
        .library_card("Forest", 1)
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1, 2]);
    resolve(&mut game);

    let mut waves = game
        .trace()
        .batches()
        .filter(|batch| batch.player_losses().next().is_some());
    let batch = waves.next().unwrap();
    assert!(waves.next().is_none());
    assert_eq!(batch.cause, BatchCause::StateBased);
    assert!(batch.player_losses().eq([
        (PlayerId(2), PlayerLossReason::FailedDraw),
        (PlayerId(3), PlayerLossReason::FailedDraw),
    ]));
    assert_eq!(game.live_players(), [PlayerId(0), PlayerId(1)]);
}

#[test]
fn verb_operands_swords_treats_negative_power_as_zero() {
    let ox = FixtureCatalog::Match
        .get()
        .definitions
        .iter()
        .find(|definition| definition.name == "Yoked Ox")
        .unwrap();
    let prepared = board_with(&[record!("b1544f21-7e98-461b-aed5-e748b0168c52")], Some(ox))
        .permanent_or_hand("Disfigure", 0, 0, true)
        .permanent_or_hand("Swords to Plowshares", 0, 0, true)
        .permanent_or_hand("Yoked Ox", 1, 2, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    let target = Driver::object(&game, 2);
    Driver::cast(&mut game, CardId(0));
    Driver::pick_object(&mut game, target);
    Driver::pay(&mut game, &[3]);
    resolve(&mut game);
    assert_eq!(
        game.characteristics(target).unwrap().power,
        Some((-2).into())
    );

    let life = game.state.rules.players[2].life.clone();
    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, target);
    Driver::pay(&mut game, &[4]);
    resolve(&mut game);
    assert_eq!(game.state.rules.objects[&target.card].zone, Zone::Exile);
    assert_eq!(game.state.rules.players[2].life, life);
    assert!(!game.trace().occurrences().any(|event| matches!(
        event,
        OccurrenceResult {
            proposed: ProposedEvent::GainLife { .. },
            ..
        }
    )));
}

#[test]
fn verb_operands_keyword_grant_does_not_follow_a_bounced_target() {
    let prepared = board(&[record!("6e460d39-0f18-4a2d-9c8d-3eaba301d285")])
        .permanent_or_hand("Rush of Vitality", 0, 0, true)
        .permanent_or_hand("Unsummon", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    let target = Driver::object(&game, 2);
    Driver::cast(&mut game, CardId(0));
    Driver::pick_object(&mut game, target);
    Driver::pay(&mut game, &[3, 4]);
    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, target);
    Driver::pay(&mut game, &[5]);
    resolve(&mut game);
    let returned = &game.state.rules.objects[&target.card];
    assert_ne!(returned.id, target);
    assert_eq!(returned.zone, Zone::Hand { owner: PlayerId(1) });
    assert!(game.state.rules.effects.is_empty());
}

#[test]
fn verb_operands_deluge_recovers_with_opponents_creatures_tapped() {
    let prepared = board(&[record!("cd271e61-0135-484f-ae02-5aaca57c1124")])
        .permanent_or_hand("Deluge", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Storm Crow", 2, 2, false)
        .permanent_or_hand("Grizzly Bears", 3, 3, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[4, 5, 6]);
    advance_until(
        &mut game,
        |stage| matches!(stage, Frame::Resolve { frame } if frame.cursor == 1),
    );
    assert_recoverable((&game).into());
    let mut restored = restore_snapshot(&game, &game.snapshot().unwrap());
    resolve(&mut restored);
    assert!(restored.state.rules.objects[&CardId(1)].tapped);
    assert!(!restored.state.rules.objects[&CardId(2)].tapped);
    assert!(restored.state.rules.objects[&CardId(3)].tapped);
}

/// CR 603.10a, 608.2h: the dying creature's last battlefield appearance
/// supplies its toughness even when the card has a successor in graveyard.
#[test]
fn verb_operands_proper_burial_reads_the_dying_creature() {
    let prepared = board(&[record!("e5bf77c2-a9b2-4366-8412-e263160403c1")])
        .permanent_or_hand("Proper Burial", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Murder", 0, 0, true)
        .permanent_or_hand("Glorious Anthem", 0, 0, false)
        .libraries("Forest", 4)
        .prepare();

    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    let creature = Driver::object(&game, 1);
    let initial_life = game.state.rules.players[0].life.clone();
    Driver::cast(&mut game, CardId(5));
    Driver::pick_object(&mut game, creature);
    Driver::pay(&mut game, &[2, 3, 4]);
    resolve(&mut game);
    assert_eq!(
        game.state.rules.objects[&creature.card].zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
    let mut expected = initial_life;
    expected.add(&3.into());
    assert_eq!(game.state.rules.players[0].life, expected);
    assert_recoverable((&game).into());
}

#[test]
fn verb_operands_damage_and_counters_share_the_death_event_power() {
    let prepared = board(&[
        record!("5f4ff27f-ebc1-4a86-8b0b-eeea470a25fb"),
        record!("6343cf6f-b1e3-49ce-8933-8fe6c9dc83f3"),
        record!("993e41e6-0643-4a1f-8ada-b7a4aae486d9"),
    ])
    .seats(4)
    .permanent_or_hand("Stalking Vengeance", 0, 0, false)
    .permanent_or_hand("Kresh the Bloodbraided", 1, 1, false)
    .permanent_or_hand("Jackal Pup", 0, 0, false)
    .permanent_or_hand("Giant Growth", 0, 0, true)
    .permanent_or_hand("Lightning Bolt", 0, 0, true)
    .permanent_or_hand("Murder", 0, 0, true)
    .permanent_or_hand("Forest", 0, 0, false)
    .permanent_or_hand("Mountain", 0, 0, false)
    .permanent_or_hand("Swamp", 0, 0, false)
    .permanent_or_hand("Swamp", 0, 0, false)
    .permanent_or_hand("Swamp", 0, 0, false)
    .libraries("Forest", 4)
    .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    let creature = Driver::object(&game, 2);
    let before = game
        .state
        .rules
        .players
        .iter()
        .map(|row| row.life.clone())
        .collect::<Vec<_>>();
    Driver::cast(&mut game, CardId(3));
    Driver::pick_object(&mut game, creature);
    Driver::pay(&mut game, &[6]);
    resolve(&mut game);

    Driver::cast(&mut game, CardId(4));
    Driver::pick_object(&mut game, creature);
    Driver::pay(&mut game, &[7]);
    resolve(&mut game);
    let mut damaged = before[0].clone();
    damaged.subtract(&3.into());
    assert_eq!(game.state.rules.players[0].life, damaged);
    assert_eq!(
        game.characteristics(creature).unwrap().power,
        Some(5.into())
    );

    Driver::cast(&mut game, CardId(5));
    Driver::pick_object(&mut game, creature);
    Driver::pay(&mut game, &[8, 9, 10]);
    loop {
        let request = Driver::request(&mut game, 1);
        let answer = match &request.reason {
            Reason::Priority => mtg_witness::temporary::pass(&request),
            Reason::Targets { .. } => request.entity_targets(vec![TargetEntity::Player {
                player: PlayerId(2),
            }]),
            Reason::OptionalEffect => {
                assert_eq!(request.player, PlayerId(1));
                assert_recoverable((&game).into());
                let answer = request
                    .pick_one(&Candidate::Flag { flag: Flag::Accept })
                    .unwrap();
                game.respond(request.player, request.id, answer).unwrap();
                break;
            }
            reason => panic!("unexpected decision {reason:?}"),
        };
        game.respond(request.player, request.id, answer).unwrap();
    }
    resolve(&mut game);
    assert!(game.current(creature).is_err());
    assert_eq!(
        game.current(Driver::object(&game, 1))
            .unwrap()
            .plus_one_counters,
        5.into()
    );
    let mut hit = before[2].clone();
    hit.subtract(&5.into());
    assert_eq!(game.state.rules.players[2].life, hit);
    assert_eq!(game.state.rules.players[3].life, before[3]);
}

#[test]
fn verb_operands_damage_rechecks_hexproof_at_resolution() {
    let prepared = board(&[record!("24882fa2-3fe9-4c1b-aa3d-0e6488b9db27")])
        .seats(4)
        .permanent_or_hand("Lightning Bolt", 0, 0, true)
        .permanent_or_hand("Heroic Intervention", 1, 1, true)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Forest", 1, 1, false)
        .permanent_or_hand("Forest", 1, 1, false)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    let target = Driver::object(&game, 2);
    Driver::cast(&mut game, CardId(0));
    Driver::pick_object(&mut game, target);
    Driver::pay(&mut game, &[3]);
    Driver::pass(&mut game);
    Driver::cast(&mut game, CardId(1));
    Driver::pay(&mut game, &[4, 5]);
    resolve(&mut game);
    let remaining = game.current(target).unwrap();
    assert_eq!(remaining.zone, Zone::Battlefield);
    assert_eq!(remaining.marked_damage, Quantity::zero());
    assert!(
        game.current_keywords(target)
            .contains(&KeywordAbility::Hexproof)
    );
    assert!(game.trace().diagnostics().any(|event| matches!(
        event,
        Event::SpellCompleted {
            resolved: false,
            ..
        }
    )));
}

#[test]
fn verb_operands_damage_and_life_share_the_paid_sacrifice_object() {
    let prepared = board(&[
        record!("84d47913-53ac-4d4d-bac3-bc0306d43e12"),
        record!("2d92a035-dd7a-4426-a8c0-f04e0b836dad"),
    ])
    .seats(4)
    .permanent_or_hand("Bloodshot Cyclops", 0, 0, false)
    .permanent_or_hand("Disciple of Griselbrand", 0, 0, false)
    .permanent_or_hand("Grizzly Bears", 0, 0, false)
    .permanent_or_hand("Grizzly Bears", 0, 0, false)
    .permanent_or_hand("Giant Growth", 0, 0, true)
    .permanent_or_hand("Forest", 0, 0, false)
    .permanent_or_hand("Forest", 0, 0, false)
    .libraries("Forest", 4)
    .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    let [pumped, other] = [2, 3].map(|card| Driver::object(&game, card));
    let initial = [0, 2].map(|seat| game.state.rules.players[seat].life.clone());
    Driver::cast(&mut game, CardId(4));
    Driver::pick_object(&mut game, pumped);
    Driver::pay(&mut game, &[5]);
    resolve(&mut game);

    let cyclops = Driver::object(&game, 0);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: cyclops,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let targets = Driver::request(&mut game, 1);
    let answer = targets.entity_targets(vec![TargetEntity::Player {
        player: PlayerId(2),
    }]);
    game.respond(targets.player, targets.id, answer).unwrap();
    Driver::pick_object(&mut game, pumped);
    assert_recoverable((&game).into());
    resolve(&mut game);

    let disciple = Driver::object(&game, 1);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: disciple,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut game, &[6]);
    Driver::pick_object(&mut game, other);
    assert_recoverable((&game).into());
    resolve(&mut game);

    let [mut life, mut hit] = initial;
    life.add(&2.into());
    hit.subtract(&5.into());
    assert_eq!(game.state.rules.players[0].life, life);
    assert_eq!(game.state.rules.players[2].life, hit);
    assert!(game.current(pumped).is_err());
    assert!(game.current(other).is_err());
}

fn hand_size(game: &Game, player: u8) -> usize {
    game.state
        .rules
        .objects
        .values()
        .filter(|object| {
            object.zone
                == (Zone::Hand {
                    owner: PlayerId(player),
                })
        })
        .count()
}

#[test]
fn lane1_counter_filter_counts_and_selects_the_same_current_creatures() {
    let mut setup = board(&[
        record!("d7f49243-a96e-499f-b2d7-8e9842432420"),
        record!("6052d2d5-6310-42fb-bdec-7b114d74697d"),
        record!("06ef46c6-00ba-40e6-b866-d0095ab83749"),
    ])
    .permanent_or_hand("Lifecrafter's Gift", 0, 0, true)
    .permanent_or_hand("Armorcraft Judge", 0, 0, true)
    .permanent_or_hand("Wave Goodbye", 0, 0, true)
    .permanent_or_hand("Grizzly Bears", 0, 0, false)
    .permanent_or_hand("Grizzly Bears", 1, 1, false);
    for _ in 0..8 {
        setup = setup.permanent_or_hand("Forest", 0, 0, false);
    }
    for _ in 0..4 {
        setup = setup.permanent_or_hand("Island", 0, 0, false);
    }
    let mut game = Game::with_trace(setup.libraries("Forest", 4).prepare(), TraceMode::Detailed);
    let ours = Driver::object(&game, 3);
    Driver::cast(&mut game, CardId(0));
    Driver::pick_object(&mut game, ours);
    Driver::pay(&mut game, &[5, 6, 7, 8]);
    resolve(&mut game);
    // The second step sees the counter the first step just put on the bear.
    assert_eq!(
        game.state.rules.objects[&CardId(3)].plus_one_counters,
        2.into()
    );
    Driver::cast(&mut game, CardId(1));
    Driver::pay(&mut game, &[9, 10, 11, 12]);
    resolve(&mut game);
    assert_eq!(hand_size(&game, 0), 2); // Wave Goodbye and exactly one draw.
    Driver::cast(&mut game, CardId(2));
    Driver::pay(&mut game, &[13, 14, 15, 16]);
    resolve(&mut game);
    assert_eq!(game.state.rules.objects[&CardId(3)].zone, Zone::Battlefield);
    assert_eq!(
        game.state.rules.objects[&CardId(4)].zone,
        Zone::Hand { owner: PlayerId(1) }
    );
}

#[test]
fn lane1_greatest_stat_feeds_draw_and_damage() {
    let mut setup = board(&[
        record!("757eadac-dd29-4a7f-8683-5bc823168326"),
        record!("00181784-9213-492a-ba8c-2028969b049e"),
    ])
    .permanent_or_hand("One with the Machine", 0, 0, true)
    .permanent_or_hand("Torrent of Fire", 0, 0, true)
    .permanent_or_hand("Sol Ring", 0, 0, false)
    .permanent_or_hand("Sol Ring", 0, 0, false)
    .permanent_or_hand("Grizzly Bears", 0, 0, false)
    .permanent_or_hand("Sol Ring", 1, 1, false);
    for _ in 0..4 {
        setup = setup.permanent_or_hand("Island", 0, 0, false);
    }
    for _ in 0..5 {
        setup = setup.permanent_or_hand("Mountain", 0, 0, false);
    }
    let mut game = Game::with_trace(setup.libraries("Forest", 4).prepare(), TraceMode::Detailed);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[6, 7, 8, 9]);
    resolve(&mut game);
    assert_eq!(hand_size(&game, 0), 2); // One draw plus Torrent of Fire.
    let mut expected = game.state.rules.players[1].life.clone();
    expected.subtract(&2.into());
    Driver::cast(&mut game, CardId(1));
    let decision = Driver::request(&mut game, 1);
    let answer = decision.entity_targets(vec![TargetEntity::Player {
        player: PlayerId(1),
    }]);
    game.respond(decision.player, decision.id, answer).unwrap();
    Driver::pay(&mut game, &[10, 11, 12, 13, 14]);
    resolve(&mut game);
    assert_eq!(game.state.rules.players[1].life, expected);
}

#[test]
fn lane1_target_graveyard_owner_feeds_draw_and_life() {
    let mut setup = board(&[record!("281ea9b6-055a-4274-90b3-c74311a6f863")])
        .permanent_or_hand("Eldritch Pact", 0, 0, true)
        .card(
            "Grizzly Bears",
            2,
            2,
            Zone::Graveyard { owner: PlayerId(2) },
        )
        .card("Forest", 2, 2, Zone::Graveyard { owner: PlayerId(2) })
        .card("Forest", 1, 1, Zone::Graveyard { owner: PlayerId(1) });
    for _ in 0..7 {
        setup = setup.permanent_or_hand("Swamp", 0, 0, false);
    }
    let mut game = Game::with_trace(setup.libraries("Forest", 4).prepare(), TraceMode::Detailed);
    let mut expected = game.state.rules.players[2].life.clone();
    expected.subtract(&2.into());
    let untouched = game.state.rules.players[1].life.clone();
    Driver::cast(&mut game, CardId(0));
    let decision = Driver::request(&mut game, 1);
    let answer = decision
        .pick_one(&Candidate::Player {
            player: PlayerId(2),
        })
        .unwrap();
    game.respond(decision.player, decision.id, answer).unwrap();
    Driver::pay(&mut game, &[4, 5, 6, 7, 8, 9, 10]);
    resolve(&mut game);
    assert_eq!(hand_size(&game, 0), 0);
    assert_eq!(hand_size(&game, 1), 0);
    assert_eq!(hand_size(&game, 2), 2);
    assert_eq!(game.state.rules.players[2].life, expected);
    assert_eq!(game.state.rules.players[1].life, untouched);
}

#[test]
fn lane1_announced_mana_value_bound_drives_destroy_and_bounce() {
    for (raw, name, colored, lands, moved_zone) in [
        (
            record!("103d9ad0-d655-4bd5-a899-e9f8869e333d"),
            "Gaze of Granite",
            ["Swamp", "Swamp"],
            vec![3, 4, 5, 6],
            Zone::Graveyard { owner: PlayerId(0) },
        ),
        (
            record!("2b3fc609-7b19-441a-ab7e-58ccd70d955b"),
            "Displacement Wave",
            ["Island", "Island"],
            vec![3, 4, 5],
            Zone::Hand { owner: PlayerId(0) },
        ),
    ] {
        let setup = board(&[raw])
            .permanent_or_hand(name, 0, 0, true)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand(colored[0], 0, 0, false)
            .permanent_or_hand(colored[1], 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .libraries("Forest", 4)
            .prepare();
        let mut game = Game::with_trace(setup, TraceMode::Detailed);
        Driver::cast(&mut game, CardId(0));
        let decision = Driver::request(&mut game, 1);
        assert_eq!(decision.reason, Reason::AnnounceX);
        game.respond(
            decision.player,
            decision.id,
            Answer::Number { value: 1.into() },
        )
        .unwrap();
        Driver::pay(&mut game, &lands);
        resolve(&mut game);
        assert_eq!(game.state.rules.objects[&CardId(1)].zone, moved_zone);
        assert_eq!(game.state.rules.objects[&CardId(2)].zone, Zone::Battlefield);
        assert_eq!(game.state.rules.objects[&CardId(3)].zone, Zone::Battlefield);
    }
}

#[test]
fn lane1_counter_target_rechecks_after_annihilation() {
    let setup = board(&[
        record!("6052d2d5-6310-42fb-bdec-7b114d74697d"),
        record!("38a2ded4-77c5-4d2b-b411-7dca8108aa02"),
        record!("6556a15b-be4b-45ea-867d-3a8e26202b42"),
    ])
    .permanent_or_hand("Lifecrafter's Gift", 0, 0, true)
    .permanent_or_hand("Razorfin Abolisher", 0, 0, false)
    .permanent_or_hand("Fume Spitter", 1, 1, false)
    .permanent_or_hand("Grizzly Bears", 1, 1, false)
    .permanent_or_hand("Grizzly Bears", 1, 1, false)
    .permanent_or_hand("Forest", 0, 0, false)
    .permanent_or_hand("Forest", 0, 0, false)
    .permanent_or_hand("Forest", 0, 0, false)
    .permanent_or_hand("Forest", 0, 0, false)
    .permanent_or_hand("Island", 0, 0, false)
    .permanent_or_hand("Island", 0, 0, false)
    .libraries("Forest", 4)
    .prepare();
    let mut game = Game::with_trace(setup, TraceMode::Detailed);
    let bear = Driver::object(&game, 3);
    Driver::cast(&mut game, CardId(0));
    Driver::pick_object(&mut game, bear);
    Driver::pay(&mut game, &[5, 6, 7, 8]);
    resolve(&mut game);
    assert_eq!(
        game.state.rules.objects[&CardId(3)].plus_one_counters,
        1.into()
    );
    let abolition = Action::ActivateAbility {
        object: Driver::object(&game, 1),
        ability: ActivatedAbilityIdentity::Printed { index: 0 },
    };
    Driver::action(&mut game, abolition);
    let targets = Driver::request(&mut game, 1);
    assert_eq!(targets.objects_offered(), vec![bear]);
    Driver::answer(&mut game, 1, targets.pick_object(bear));
    Driver::pay(&mut game, &[9, 10]);
    Driver::pass(&mut game);
    let spit = Action::ActivateAbility {
        object: Driver::object(&game, 2),
        ability: ActivatedAbilityIdentity::Printed { index: 0 },
    };
    Driver::action(&mut game, spit);
    Driver::pick_object(&mut game, bear);
    resolve(&mut game);
    // CR 704.5q and 608.2b. The original incarnation survives and has lost
    // both counters, so the bounce now has no legal target.
    assert_eq!(game.object_id(CardId(3)), Some(bear));
    assert_eq!(game.state.rules.objects[&CardId(3)].zone, Zone::Battlefield);
    assert_eq!(
        game.state.rules.objects[&CardId(3)].plus_one_counters,
        0.into()
    );
}

/// CR 120.3c, 608.2c: both spells damage opponents and their creatures.
/// Only End the Festivities includes the planeswalker in the same event.
#[test]
fn member_relative_damage_uses_the_printed_recipient_types() {
    let mtg_compiler::CompileResult::Lowered { definition: jace } =
        mtg_witness::compile_pinned(super::planeswalker::JACE)
    else {
        panic!("Jace Beleren must lower");
    };
    for (name, raw, loyalty) in [
        (
            "Tectonic Hazard",
            record!("9097243a-39fa-4e18-8316-c0e57699c783"),
            3,
        ),
        (
            "End the Festivities",
            record!("09618da4-6e2d-4047-96d7-0576c0754e7d"),
            2,
        ),
    ] {
        let prepared = board_with(&[raw], Some(&jace))
            .seats(4)
            .permanent_or_hand(name, 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Jace Beleren", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 0, 2, false)
            .permanent_or_hand("Grizzly Bears", 3, 0, false)
            .libraries("Forest", 4)
            .prepare();
        let mut game = Game::new(prepared);
        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, &[1]);
        resolve(&mut game);
        for (player, life) in game.state.rules.players.iter().zip([40, 39, 39, 39]) {
            assert_eq!(player.life, life.into());
        }
        assert_eq!(
            game.current(Driver::object(&game, 2))
                .unwrap()
                .loyalty_counters,
            loyalty.into()
        );
        for (id, damage) in [(3, 1), (4, 0)] {
            assert_eq!(
                game.current(Driver::object(&game, id))
                    .unwrap()
                    .marked_damage,
                damage.into()
            );
        }
    }
}

#[test]
fn vandalblast_keeps_the_opponent_artifact_target_on_its_normal_cast() {
    let result = mtg_witness::compile_pinned(record!("3567c3c8-b3c7-45b7-935b-b1fdbc973720"));
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen Vandalblast witness failed: {result:?}");
    };
    let normal = definition.spell.as_ref().unwrap();
    assert_eq!(normal.targets.len(), 1);
    let filter = normal.targets[0].filter.as_ref().unwrap();
    assert_eq!(filter.types, [CardKind::Artifact]);
    assert!(filter.opponent);
    let alternative = definition.alternative_spell.as_ref().unwrap();
    assert!(alternative.targets.is_empty());
}

#[test]
fn lane1_defender_set_drives_life_loss_and_damage() {
    let setup = board(&[
        record!("1c0fc9b4-177e-4529-827f-a1e17ff7a752"),
        record!("38013607-dd80-4eb9-b0b6-f07e6023c0d0"),
    ])
    .permanent_or_hand("Blight Pile", 0, 0, false)
    .permanent_or_hand("Vent Sentinel", 0, 0, false)
    .permanent_or_hand("Blight Pile", 1, 1, false)
    .permanent_or_hand("Grizzly Bears", 0, 0, false)
    .permanent_or_hand("Swamp", 0, 0, false)
    .permanent_or_hand("Swamp", 0, 0, false)
    .permanent_or_hand("Swamp", 0, 0, false)
    .permanent_or_hand("Mountain", 0, 0, false)
    .permanent_or_hand("Mountain", 0, 0, false)
    .libraries("Forest", 4)
    .prepare();
    let mut game = Game::with_trace(setup, TraceMode::Detailed);
    let start: Vec<_> = game
        .state
        .rules
        .players
        .iter()
        .map(|p| p.life.clone())
        .collect();
    let pile = Driver::object(&game, 0);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: pile,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut game, &[4, 5, 6]);
    resolve(&mut game);
    let sentinel = Driver::object(&game, 1);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: sentinel,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let decision = Driver::request(&mut game, 1);
    let answer = decision.entity_targets(vec![TargetEntity::Player {
        player: PlayerId(1),
    }]);
    game.respond(decision.player, decision.id, answer).unwrap();
    Driver::pay(&mut game, &[7, 8]);
    resolve(&mut game);
    for (seat, mut life) in start.into_iter().enumerate() {
        life.subtract(
            &match seat {
                0 => 0,
                1 => 4,
                _ => 2,
            }
            .into(),
        );
        assert_eq!(game.state.rules.players[seat].life, life);
    }
}

#[test]
fn lane1_target_hand_size_survives_departure_after_discard() {
    let prepared = board(&[record!("0d6507b0-c986-49d1-aea3-77b2cf2a7433")])
        .seats(3)
        .permanent_or_hand("Borrowed Knowledge", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, true)
        .permanent_or_hand("Forest", 1, 1, true)
        .permanent_or_hand("Swamp", 1, 1, true)
        .permanent_or_hand("Island", 1, 1, true)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .libraries("Forest", 4)
        .prepare();

    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut game, CardId(0));
    let modes = Driver::request(&mut game, 1);
    assert_eq!(modes.reason, Reason::ChooseModes);
    let first = modes
        .candidates
        .iter()
        .find(|candidate| matches!(candidate, Candidate::Modes { mask: 1, .. }))
        .unwrap();
    game.respond(modes.player, modes.id, modes.pick_one(first).unwrap())
        .unwrap();
    let target = PlayerId(1);
    let targets = Driver::request(&mut game, 1);
    let answer = targets
        .pick_one(&Candidate::Player { player: target })
        .unwrap();
    game.respond(targets.player, targets.id, answer).unwrap();
    Driver::pay(&mut game, &[5, 6, 7, 8]);
    let discarded = Zone::Graveyard { owner: PlayerId(0) };
    for _ in 0..100 {
        if game.state.rules.objects[&CardId(1)].zone == discarded {
            break;
        }
        match game.advance(Budget::new(1)) {
            Advance::Suspended { .. } => {}
            Advance::AwaitingDecision(request) if request.reason == Reason::Priority => {
                let answer = mtg_witness::temporary::pass(&request);
                game.respond(request.player, request.id, answer).unwrap();
            }
            other => panic!("unexpected discard boundary {other:?}"),
        }
    }
    assert_eq!(game.state.rules.objects[&CardId(1)].zone, discarded);
    assert_eq!(hand_size(&game, 0), 0);
    assert_eq!(hand_size(&game, 1), 3);
    assert_recoverable((&game).into());

    let mut departed = game.fork();
    departed.concede(target).unwrap();
    assert!(matches!(
        departed.advance(Budget::new(1)),
        Advance::Suspended { .. }
    ));
    assert_eq!(departed.state.rules.players[1].status, PlayerStatus::Left);
    assert_eq!(hand_size(&departed, 1), 0);
    assert_eq!(hand_size(&departed, 0), 0);
    assert_recoverable((&departed).into());

    for mut branch in [game, departed] {
        resolve(&mut branch);
        assert_eq!(hand_size(&branch, 0), 3);
    }
}

#[test]
fn lane1_filtered_graveyard_count_survives_departure_of_resolving_caster() {
    let mut setup = board(&[record!("1888b473-e26a-4882-ae18-5a0a6caee410")])
        .seats(3)
        .permanent_or_hand("Immolating Gyre", 0, 0, true)
        .card("Unsummon", 0, 0, Zone::Graveyard { owner: PlayerId(0) })
        .card("Forest", 0, 0, Zone::Graveyard { owner: PlayerId(0) })
        .card("Unsummon", 1, 1, Zone::Graveyard { owner: PlayerId(1) })
        .permanent_or_hand("Grizzly Bears", 1, 1, false);
    for _ in 0..6 {
        setup = setup.permanent_or_hand("Mountain", 0, 0, false);
    }
    let mut game = Game::with_trace(setup.libraries("Forest", 4).prepare(), TraceMode::Detailed);
    let bear = Driver::object(&game, 4);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[5, 6, 7, 8, 9, 10]);

    // CR 608.2m: once it started resolving, the spell finishes even if it
    // leaves the stack. CR 800.4i: use the caster's graveyard before departure.
    advance_until(&mut game, |stage| matches!(stage, Frame::Resolve { .. }));
    game.concede(PlayerId(0)).unwrap();
    assert!(matches!(
        game.advance(Budget::new(1)),
        Advance::Suspended { .. }
    ));
    assert_eq!(game.state.rules.players[0].status, PlayerStatus::Left);
    assert_eq!(game.current(bear).unwrap().marked_damage, 0.into());
    assert_recoverable((&game).into());
    resolve(&mut game);
    assert_eq!(game.current(bear).unwrap().marked_damage, 1.into());
}
