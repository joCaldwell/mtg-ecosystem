//! current-cut witnesses. CR 107.1b, 111.2, 120.2, 121.2, 608.2b/h,
//! 611.2c, 613.1f, 613.7b, 701.26, 800.4a.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

mod batch_two;

use mtg_witness::record;

fn board(cards: &[&str]) -> Board {
    board_with(cards, None)
}

fn board_with(cards: &[&str], support: Option<&Definition>) -> Board {
    let definitions = cards
        .iter()
        .map(|raw| mtg_witness::lower_tiers(raw, Tiers::EXECUTES));
    let catalog = mtg_witness::catalog_defs(support.cloned().into_iter().chain(definitions));
    Board::from_catalog(catalog, "r4-verb-operands")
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
        game.reply(&request, answer);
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
                let answer = default_answer(&request);
                game.reply(&request, answer);
            }
            other => panic!("unexpected resolution boundary {other:?}"),
        }
    }
    panic!("resolution checkpoint not reached");
}

#[test]
fn verb_operands_beast_within_creates_for_the_last_controller() {
    let prepared = board(&[record!("7735eeba-693b-47e2-bd51-414379cf1016")])
        .hand(0, "Beast Within")
        .permanent_or_hand("Grizzly Bears", 1, 2, false)
        .battlefield_n(0, "Forest", 3)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    let target = game.obj(1);
    game.play_spell(0)
        .target_obj(target)
        .pay(&[2, 3, 4])
        .to_priority();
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
    let token = game.characteristics(game.obj(token.0)).unwrap();
    assert_eq!(token.subtypes, ["Beast"]);
    assert_eq!(
        (token.power, token.toughness),
        (Some(3.into()), Some(3.into()))
    );
}

#[test]
fn verb_operands_swords_gains_life_from_the_exiled_incarnation() {
    let prepared = board(&[record!("b1544f21-7e98-461b-aed5-e748b0168c52")])
        .hand(0, "Swords to Plowshares")
        .permanent_or_hand("Grizzly Bears", 1, 2, false)
        .battlefield(0, "Plains")
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    let target = game.obj(1);
    let prior = game.state.rules.players[2].life.clone();
    game.play_spell(0)
        .target_obj(target)
        .pay(&[2])
        .to_priority();
    resolve(&mut game);
    assert_eq!(game.state.rules.objects[&target.card].zone, Zone::Exile);
    let mut expected = prior;
    expected.add(&2.into());
    assert_eq!(game.state.rules.players[2].life, expected);
}

#[test]
fn verb_operands_heroic_intervention_captures_permanents_and_expires() {
    let prepared = board(&[record!("24882fa2-3fe9-4c1b-aa3d-0e6488b9db27")])
        .hand(0, "Heroic Intervention")
        .battlefield(0, "Grizzly Bears")
        .battlefield(1, "Grizzly Bears")
        .battlefield_n(0, "Forest", 2)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    game.play_spell(0).pay(&[3, 4]).to_priority();
    resolve(&mut game);
    for keyword in [KeywordAbility::Hexproof, KeywordAbility::Indestructible] {
        assert!(game.current_keywords(game.obj(1)).contains(&keyword));
        assert!(game.current_keywords(game.obj(3)).contains(&keyword));
        assert!(!game.current_keywords(game.obj(2)).contains(&keyword));
    }
    for _ in 0..48 {
        let request = Driver::request(&mut game, 1);
        if game.state.rules.effects.is_empty() {
            assert!(
                !game
                    .current_keywords(game.obj(1))
                    .contains(&KeywordAbility::Indestructible)
            );
            game.validate_state().unwrap();
            return;
        }
        let answer = default_answer(&request);
        game.reply(&request, answer);
    }
    panic!("grant did not expire at cleanup");
}

#[test]
fn verb_operands_each_player_draws_in_apnap_order() {
    let prepared = board(&[record!("6d42dff5-97ec-4768-b112-84a3584d0b87")])
        .hand(0, "Vision Skeins")
        .battlefield_n(0, "Island", 2)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    game.play_spell(0).pay(&[1, 2]).to_priority();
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
        .hand(0, "Vision Skeins")
        .battlefield_n(0, "Island", 2)
        .library_card("Forest", 0)
        .library_card("Forest", 0)
        .library_card("Forest", 1)
        .library_card("Forest", 1)
        .empty_libraries()
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    game.play_spell(0).pay(&[1, 2]).to_priority();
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
fn verb_operands_damage_rechecks_hexproof_at_resolution() {
    let prepared = board(&[record!("24882fa2-3fe9-4c1b-aa3d-0e6488b9db27")])
        .hand(0, "Lightning Bolt")
        .hand(1, "Heroic Intervention")
        .battlefield(1, "Grizzly Bears")
        .battlefield(0, "Mountain")
        .battlefield_n(1, "Forest", 2)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    let target = game.obj(2);
    game.play_spell(0)
        .target_obj(target)
        .pay(&[3])
        .to_priority();
    Driver::pass(&mut game);
    game.play_spell(1).pay(&[4, 5]).to_priority();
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
fn lane1_greatest_stat_feeds_draw_and_damage() {
    let mut setup = board(&[
        record!("757eadac-dd29-4a7f-8683-5bc823168326"),
        record!("00181784-9213-492a-ba8c-2028969b049e"),
    ])
    .hand(0, "One with the Machine")
    .hand(0, "Torrent of Fire")
    .battlefield_n(0, "Sol Ring", 2)
    .battlefield(0, "Grizzly Bears")
    .battlefield(1, "Sol Ring")
    .battlefield_n(0, "Island", 4);
    setup = setup.battlefield_n(0, "Mountain", 5);
    let mut game = setup.libraries("Forest", 4).game(TraceMode::Detailed);
    game.play_spell(0).pay(&[6, 7, 8, 9]).to_priority();
    resolve(&mut game);
    assert_eq!(game.hand_cards(0).len(), 2); // One draw plus Torrent of Fire.
    let mut expected = game.state.rules.players[1].life.clone();
    expected.subtract(&2.into());
    Driver::cast(&mut game, CardId(1));
    let decision = Driver::request(&mut game, 1);
    let answer = decision.entity_targets(vec![TargetEntity::Player {
        player: PlayerId(1),
    }]);
    game.reply(&decision, answer);
    Driver::pay(&mut game, &[10, 11, 12, 13, 14]);
    resolve(&mut game);
    assert_eq!(game.state.rules.players[1].life, expected);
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
            .hand(0, name)
            .battlefield(0, "Sol Ring")
            .battlefield(1, "Grizzly Bears")
            .battlefield(0, colored[0])
            .battlefield(0, colored[1])
            .battlefield_n(0, "Forest", 2)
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
            .hand(0, name)
            .battlefield(0, "Mountain")
            .battlefield(1, "Jace Beleren")
            .permanent_or_hand("Grizzly Bears", 0, 2, false)
            .permanent_or_hand("Grizzly Bears", 3, 0, false)
            .libraries("Forest", 4)
            .prepare();
        let mut game = Game::new(prepared);
        game.play_spell(0).pay(&[1]).to_priority();
        resolve(&mut game);
        for (player, life) in game.state.rules.players.iter().zip([40, 39, 39, 39]) {
            assert_eq!(player.life, life.into());
        }
        assert_eq!(
            game.current(game.obj(2)).unwrap().loyalty_counters,
            loyalty.into()
        );
        for (id, damage) in [(3, 1), (4, 0)] {
            assert_eq!(
                game.current(game.obj(id)).unwrap().marked_damage,
                damage.into()
            );
        }
    }
}
