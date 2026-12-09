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
    let d = g.req();
    let answer = d.pick_one(&Candidate::Player { player }).unwrap();
    g.reply(&d, answer);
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
    let mut g = mtg_witness::board_executes(&[WARSTORM_SURGE])
        .battlefield(0, "Warstorm Surge")
        .hand(0, "Grizzly Bears")
        .hand(0, "Giant Growth")
        .battlefield_n(0, "Forest", 3)
        .hand(1, "Regress")
        .battlefield_n(1, "Island", 3)
        .battlefield(0, "Grizzly Bears")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    g.play_spell(1).pay(&[3, 4]).to_priority();
    drive(&mut g, &[], |g| {
        matches!(g.state.rules.frame, Frame::TriggerTargets { .. })
    });
    aim_at_player(&mut g, PlayerId(1));
    let _ = g.req();
    let entrant = g.obj(1);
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
    wire["objects"]["entered"]["facts"]["object"] = serde_json::to_value(g.obj(10)).unwrap();
    *binding = serde_json::from_value(wire).unwrap();
    assert_forgery_rejected(&g, wrong_subject, "invalid triggered event object facts");

    g.play_spell(2).target_obj(entrant).pay(&[5]).to_priority();
    drive(&mut g, &[], |g| {
        g.state.rules.stack.len() == 1 && triggered(g)
    });
    assert_eq!(g.current(entrant).unwrap().zone, Zone::Battlefield);
    Driver::pass(&mut g);
    g.play_spell(6)
        .target_obj(entrant)
        .pay(&[7, 8, 9])
        .to_priority();
    drive(&mut g, &[], |g| {
        g.state.rules.stack.len() == 1 && triggered(g)
    });
    assert_ne!(g.obj(1), entrant);
    assert_restorable(&g);
    let before = g.life(1);
    settle(&mut g);
    assert_eq!(g.life(1), plus(&before, -5));
    assert_recoverable((&g).into());
}

#[test]
fn observed_events_each_successful_draw_fires_for_its_drawing_player() {
    for target in [PlayerId(0), PlayerId(1)] {
        let mut g = mtg_witness::board_executes(&[SHEOLDRED])
            .battlefield(0, "Sheoldred, the Apocalypse")
            .hand(0, "Sign in Blood")
            .battlefield(0, "Swamp")
            .battlefield(0, "Swamp")
            .libraries("Island", 6)
            .game(TraceMode::Detailed);
        let before = g.life(target.0 as usize as u8);
        Driver::cast(&mut g, CardId(1));
        aim_at_player(&mut g, target);
        Driver::pay(&mut g, &[2, 3]);
        drive(&mut g, &[], |g| {
            g.state.rules.stack.len() == 2 && triggered(g)
        });
        assert_restorable(&g);
        settle(&mut g);
        let delta = if target == PlayerId(0) { 2 } else { -6 };
        assert_eq!(g.life(target.0 as usize as u8), plus(&before, delta));
        assert_eq!(g.hand_cards(target.0).len(), 2);
        assert_recoverable((&g).into());
    }
}

#[test]
fn observed_events_becoming_target_survives_payment_only_for_completed_casts() {
    for complete in [false, true] {
        let mut g = mtg_witness::board_executes(&[THORN_LIEUTENANT, STORMCHASER_DRAKE])
            .battlefield(1, "Thorn Lieutenant")
            .battlefield(0, "Stormchaser Drake")
            .hand(0, "Lightning Bolt")
            .hand(0, "Giant Growth")
            .battlefield(0, "Mountain")
            .battlefield(0, "Forest")
            .libraries("Island", 6)
            .game(TraceMode::Detailed);
        Driver::cast(&mut g, CardId(2));
        let thorn = g.obj(0);
        Driver::pick_object(&mut g, thorn);
        let _ = g.req();
        assert_restorable(&g);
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

        let cards_before = g.hand_cards(0).len();
        Driver::cast(&mut g, CardId(3));
        let drake = g.obj(1);
        Driver::pick_object(&mut g, drake);
        Driver::pay(&mut g, &[5]);
        settle(&mut g);
        assert_eq!(g.hand_cards(0).len(), cards_before);
        assert_recoverable((&g).into());
    }
}

#[test]
fn observed_events_spell_cast_subtype_and_mixed_entry_branch_resolve() {
    let mut g = mtg_witness::board_executes(&[STAFF, WORTHY_KNIGHT])
        .battlefield(0, "Staff of the Flame Magus")
        .battlefield(0, "Worthy Knight")
        .hand(0, "Worthy Knight")
        .hand(0, "Lightning Bolt")
        .battlefield_n(0, "Plains", 2)
        .battlefield(0, "Mountain")
        .hand(0, "Mountain")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    let before = g.life(0);
    g.play_spell(2).pay(&[4, 5]).to_priority();
    settle(&mut g);
    assert_eq!(g.state.rules.tokens.len(), 1);
    assert_eq!(g.life(0), before);

    Driver::cast(&mut g, CardId(3));
    aim_at_player(&mut g, PlayerId(1));
    Driver::pay(&mut g, &[6]);
    settle(&mut g);
    assert_eq!(g.life(0), plus(&before, 1));
    let land = g.obj(7);
    Driver::action(&mut g, Action::PlayLand { object: land });
    settle(&mut g);
    assert_eq!(g.life(0), plus(&before, 2));
    assert_recoverable((&g).into());
}

#[test]
fn observed_events_warhound_compares_each_opponents_lands_separately() {
    const LOYAL_WARHOUND: &str = record!("cc6a83c7-e645-4a53-9550-be79b42cd851");
    for ahead in [false, true] {
        let mut setup = mtg_witness::board_executes(&[LOYAL_WARHOUND])
            .seed([8; 32])
            .hand(0, "Loyal Warhound")
            .battlefield_n(0, "Plains", 2)
            .battlefield_n(1, "Island", 2)
            .battlefield_n(2, "Island", 2)
            .library_card("Plains", 0);
        if ahead {
            setup = setup.battlefield(1, "Island");
        }
        let mut g = setup.libraries("Island", 6).game(TraceMode::Detailed);
        g.play_spell(0).pay(&[1, 2]).to_priority();
        drive(&mut g, &[], |g| {
            triggered(g) || g.state.rules.stack.is_empty()
        });
        let source = g.obj(0);
        let plains = g.obj(7);
        assert_eq!(triggered(&g), ahead);
        if ahead {
            assert_restorable(&g);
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
            assert_restorable(&left);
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
            let fetched = g.current(g.obj(7)).unwrap();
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
        let mut setup = mtg_witness::board_defs(compiled(&[SURRAK], false))
            .step(TurnStep::PrecombatMain)
            .battlefield(0, "Surrak, the Hunt Caller")
            .battlefield(0, "Grizzly Bears")
            .hand(0, "Unsummon")
            .battlefield(0, "Island")
            .battlefield(1, "Grizzly Bears");
        if enough_power {
            setup = setup.battlefield(0, "Grizzly Bears");
        }
        let mut game = setup.libraries("Island", 6).game(TraceMode::Detailed);
        let surrak = game.obj(0);
        let target = game.obj(1);
        drive(&mut game, &[], |g| {
            g.state.rules.turn.step == TurnStep::BeginningCombat
        });
        if enough_power {
            Driver::pick_object(&mut game, target);
            drive(&mut game, &[], triggered);
            assert_restorable(&game);
            let other = game.obj(5);
            game.play_spell(2).target_obj(other).pay(&[3]).to_priority();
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
        game.checked_recoverable();
    }
}
