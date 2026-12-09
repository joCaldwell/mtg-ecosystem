//! current-cut witnesses for CR 121.2, 509.3g, 601.2c, 603.4 and 608.2h.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

const WARSTORM_SURGE: &str = record!("42fb1a1c-ab3d-4cdc-a6ff-a591f7481583");
const SHEOLDRED: &str = record!("34f34409-326d-4994-a0ea-1a69aa278f03");
const THORN_LIEUTENANT: &str = record!("2b761ce6-4fb1-4f22-b51c-d9f25f62b39a");
const STORMCHASER_DRAKE: &str = record!("a9530416-d5fb-4ddd-ae6f-0eefb9f276c5");
const WORTHY_KNIGHT: &str = record!("37733e29-3ade-4bfd-89c9-efd13b548a53");
const STAFF: &str = record!("fc71710a-8294-4370-89da-7ab1c2b38d19");

fn aim_at_player(g: &mut Game, player: PlayerId) {
    let d = Driver::request(g, u64::MAX);
    let answer = d.pick_one(&Candidate::Player { player }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

fn clone_latest_trigger(forged: &mut Snapshot) {
    let mut duplicate = forged.state.rules.stack.last().unwrap().clone();
    let StackKind::Triggered { trigger_id, .. } = &mut duplicate.kind else {
        panic!("expected a triggered ability");
    };
    trigger_id.0 = forged.state.rules.next_trigger_id;
    duplicate.id.0 = forged.state.rules.next_stack_id;
    forged.state.rules.next_trigger_id += 1;
    forged.state.rules.next_stack_id += 1;
    forged.state.rules.stack.push(duplicate);
}

#[test]
fn observed_events_warstorm_uses_the_entrants_departure_power() {
    let mut g = Game::with_trace(
        prepare(
            board(&[WARSTORM_SURGE], TurnStep::PrecombatMain)
                .permanent_or_hand("Warstorm Surge", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, true)
                .permanent_or_hand("Giant Growth", 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Regress", 1, 1, true)
                .permanent_or_hand("Island", 1, 1, false)
                .permanent_or_hand("Island", 1, 1, false)
                .permanent_or_hand("Island", 1, 1, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[3, 4]);
    drive(&mut g, &[], |g| {
        matches!(g.state.rules.frame, Frame::TriggerTargets { .. })
    });
    aim_at_player(&mut g, PlayerId(1));
    let _ = Driver::request(&mut g, u64::MAX);
    let entrant = Driver::object(&g, 1);
    assert!(triggered(&g));

    let mut duplicated: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
    clone_latest_trigger(&mut duplicated);
    assert_forgery_rejected(&g, duplicated, "duplicate trigger occurrence");

    let mut wrong_controller: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
    wrong_controller
        .state
        .rules
        .stack
        .last_mut()
        .unwrap()
        .controller = PlayerId(1);
    assert_forgery_rejected(
        &g,
        wrong_controller,
        "snapshot trigger event witness invariant",
    );

    let mut wrong_subject: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
    let StackKind::Triggered { binding, .. } =
        &mut wrong_subject.state.rules.stack.last_mut().unwrap().kind
    else {
        unreachable!();
    };
    let mut wire = serde_json::to_value(&*binding).unwrap();
    // Another copy has the same printed characteristics but did not enter.
    wire["objects"]["entered"]["facts"]["object"] =
        serde_json::to_value(Driver::object(&g, 10)).unwrap();
    *binding = serde_json::from_value(wire).unwrap();
    assert_forgery_rejected(&g, wrong_subject, "invalid triggered event object facts");

    Driver::cast(&mut g, CardId(2));
    Driver::pick_object(&mut g, entrant);
    Driver::pay(&mut g, &[5]);
    drive(&mut g, &[], |g| {
        g.state.rules.stack.len() == 1 && triggered(g)
    });
    assert_eq!(g.current(entrant).unwrap().zone, Zone::Battlefield);
    Driver::pass(&mut g);
    Driver::cast(&mut g, CardId(6));
    Driver::pick_object(&mut g, entrant);
    Driver::pay(&mut g, &[7, 8, 9]);
    drive(&mut g, &[], |g| {
        g.state.rules.stack.len() == 1 && triggered(g)
    });
    assert_ne!(Driver::object(&g, 1), entrant);
    checked(&g);
    let before = life(&g, 1);
    settle(&mut g);
    assert_eq!(life(&g, 1), plus(&before, -5));
    assert_recoverable((&g).into());
}

#[test]
fn observed_events_each_successful_draw_fires_for_its_drawing_player() {
    for target in [PlayerId(0), PlayerId(1)] {
        let mut g = Game::with_trace(
            prepare(
                board(&[SHEOLDRED], TurnStep::PrecombatMain)
                    .permanent_or_hand("Sheoldred, the Apocalypse", 0, 0, false)
                    .permanent_or_hand("Sign in Blood", 0, 0, true)
                    .permanent_or_hand("Swamp", 0, 0, false)
                    .permanent_or_hand("Swamp", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        let before = life(&g, target.0 as usize);
        Driver::cast(&mut g, CardId(1));
        aim_at_player(&mut g, target);
        Driver::pay(&mut g, &[2, 3]);
        drive(&mut g, &[], |g| {
            g.state.rules.stack.len() == 2 && triggered(g)
        });
        checked(&g);
        settle(&mut g);
        let delta = if target == PlayerId(0) { 2 } else { -6 };
        assert_eq!(life(&g, target.0 as usize), plus(&before, delta));
        assert_eq!(hand(&g, target.0), 2);
        assert_recoverable((&g).into());
    }
}

#[test]
fn observed_events_becoming_target_survives_payment_only_for_completed_casts() {
    for complete in [false, true] {
        let mut g = Game::with_trace(
            prepare(
                board(
                    &[THORN_LIEUTENANT, STORMCHASER_DRAKE],
                    TurnStep::PrecombatMain,
                )
                .permanent_or_hand("Thorn Lieutenant", 1, 1, false)
                .permanent_or_hand("Stormchaser Drake", 0, 0, false)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Giant Growth", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        Driver::cast(&mut g, CardId(2));
        let thorn = Driver::object(&g, 0);
        Driver::pick_object(&mut g, thorn);
        let _ = Driver::request(&mut g, u64::MAX);
        checked(&g);
        for (field, value, error) in [
            (
                "source/controller",
                serde_json::json!(0),
                "target announcement witness invariant",
            ),
            (
                "witness/target_controller_live",
                serde_json::json!(false),
                "trigger event witness invariant",
            ),
        ] {
            let mut forged: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
            let stack = forged.state.rules.stack.last_mut().unwrap();
            let mut wire = serde_json::to_value(&*stack).unwrap();
            let path = format!("/target_triggers/0/{field}");
            *wire.pointer_mut(&path).unwrap() = value;
            *stack = serde_json::from_value(wire).unwrap();
            assert_forgery_rejected(&g, forged, error);
        }
        Driver::pay(&mut g, if complete { &[4] } else { &[] });
        settle(&mut g);
        assert_eq!(g.state.rules.tokens.len(), usize::from(complete));

        let cards_before = hand(&g, 0);
        Driver::cast(&mut g, CardId(3));
        let drake = Driver::object(&g, 1);
        Driver::pick_object(&mut g, drake);
        Driver::pay(&mut g, &[5]);
        settle(&mut g);
        assert_eq!(hand(&g, 0), cards_before);
        assert_recoverable((&g).into());
    }
}

#[test]
fn observed_events_spell_cast_subtype_and_mixed_entry_branch_resolve() {
    let mut g = Game::with_trace(
        prepare(
            board(&[STAFF, WORTHY_KNIGHT], TurnStep::PrecombatMain)
                .permanent_or_hand("Staff of the Flame Magus", 0, 0, false)
                .permanent_or_hand("Worthy Knight", 0, 0, false)
                .permanent_or_hand("Worthy Knight", 0, 0, true)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, true),
        ),
        TraceMode::Detailed,
    );
    let before = life(&g, 0);
    Driver::cast(&mut g, CardId(2));
    Driver::pay(&mut g, &[4, 5]);
    settle(&mut g);
    assert_eq!(g.state.rules.tokens.len(), 1);
    assert_eq!(life(&g, 0), before);

    Driver::cast(&mut g, CardId(3));
    aim_at_player(&mut g, PlayerId(1));
    Driver::pay(&mut g, &[6]);
    settle(&mut g);
    assert_eq!(life(&g, 0), plus(&before, 1));
    let land = Driver::object(&g, 7);
    Driver::action(&mut g, Action::PlayLand { object: land });
    settle(&mut g);
    assert_eq!(life(&g, 0), plus(&before, 2));
    assert_recoverable((&g).into());
}

#[test]
fn observed_events_warhound_compares_each_opponents_lands_separately() {
    const LOYAL_WARHOUND: &str = record!("cc6a83c7-e645-4a53-9550-be79b42cd851");
    for ahead in [false, true] {
        let mut setup = board(&[LOYAL_WARHOUND], TurnStep::PrecombatMain)
            .seed([8; 32])
            .permanent_or_hand("Loyal Warhound", 0, 0, true)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 2, 2, false)
            .permanent_or_hand("Island", 2, 2, false)
            .library_card("Plains", 0);
        if ahead {
            setup = setup.permanent_or_hand("Island", 1, 1, false);
        }
        let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2]);
        drive(&mut g, &[], |g| {
            triggered(g) || g.state.rules.stack.is_empty()
        });
        let source = Driver::object(&g, 0);
        let plains = Driver::object(&g, 7);
        assert_eq!(triggered(&g), ahead);
        if ahead {
            checked(&g);
            let mut forged: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
            let StackKind::Triggered {
                match_condition, ..
            } = &mut forged.state.rules.stack[0].kind
            else {
                unreachable!();
            };
            // Every board count read as zero: no opponent controls more.
            for observed in &mut match_condition.as_mut().unwrap().observed {
                if let Observed::Value(count) = observed {
                    *count = 0.into();
                }
            }
            assert_forgery_rejected(&g, forged, "invalid trigger match condition proof");

            // CR 800.4a, 603.4: the opponent ahead leaves while the trigger
            // waits. The players its match read stay valid evidence, and the
            // resolution check reads only the opponents still in the game.
            let mut left = g.fork();
            left.concede(PlayerId(1)).unwrap();
            checked(&left);
            settle(&mut left);
            assert_eq!(
                left.current(plains).unwrap().zone,
                Zone::Library { owner: PlayerId(0) }
            );
            assert_eq!(intervening(&left, source), [(true, true), (false, false)]);

            drive(&mut g, &[], |g| {
                g.decision_for(PlayerId(0)).is_ok_and(|decision| {
                    decision.is_some_and(|d| d.reason == Reason::SearchLibrary)
                })
            });
            Driver::pick_object(&mut g, plains);
            settle(&mut g);
            let fetched = g.current(Driver::object(&g, 7)).unwrap();
            assert_eq!(fetched.zone, Zone::Battlefield);
            assert!(fetched.tapped);
            assert_eq!(intervening(&g, source), [(true, true), (false, true)]);
        } else {
            assert_eq!(
                g.current(plains).unwrap().zone,
                Zone::Library { owner: PlayerId(0) }
            );
            assert_eq!(intervening(&g, source), [(true, false)]);
        }
        assert_recoverable((&g).into());
    }
}

#[test]
fn observed_events_surrak_rechecks_total_creature_power() {
    const SURRAK: &str = record!("fa56a5fa-ef96-404c-8fb6-d1f5fcebb52e");
    for enough_power in [false, true] {
        let mut setup = board_with(compiled(&[SURRAK], false), TurnStep::PrecombatMain)
            .permanent_or_hand("Surrak, the Hunt Caller", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false);
        if enough_power {
            setup = setup.permanent_or_hand("Grizzly Bears", 0, 0, false);
        }
        let mut game = Game::with_trace(prepare(setup), TraceMode::Detailed);
        let surrak = Driver::object(&game, 0);
        let target = Driver::object(&game, 1);
        drive(&mut game, &[], |g| {
            g.state.rules.turn.step == TurnStep::BeginningCombat
        });
        if enough_power {
            Driver::pick_object(&mut game, target);
            drive(&mut game, &[], triggered);
            checked(&game);
            let other = Driver::object(&game, 5);
            Driver::cast(&mut game, CardId(2));
            Driver::pick_object(&mut game, other);
            Driver::pay(&mut game, &[3]);
            settle(&mut game);
        }
        assert_eq!(
            intervening(&game, surrak),
            if enough_power {
                vec![(true, true), (false, false)]
            } else {
                vec![(true, false)]
            }
        );
        checked(&game);
        assert_recoverable((&game).into());
    }
}
