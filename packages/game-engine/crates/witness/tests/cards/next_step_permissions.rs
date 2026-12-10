//! Next-step play permissions ("until your next end step / upkeep") and departed controllers.
//! CR 500.4, 611.2a, 800.4j, 800.4m.
use mtg_contracts::{BeginningStep, kir::Until};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const ELKIN_BOTTLE: &str = record!("1e381361-7404-4654-bfb4-5ea65f6e4dce");
const QUESTING_DRUID: &str = record!("555df32f-f8e9-49af-bc4a-1194ea325a97");
const WICCAN: &str = record!("a317d5f4-a998-4f72-b080-5345bc7cc668");

fn at(g: &mut Game, holder: u8, owner: u8, step: TurnStep) {
    g.pass_until(|game, d| {
        d.reason == Reason::Priority
            && d.player == PlayerId(holder)
            && game.state.rules.turn_owner == PlayerId(owner)
            && game.state.rules.turn.step == step
            && game.state.rules.stack.is_empty()
    });
    g.checked_recoverable();
}

fn perms(g: &Game) -> Vec<(EffectId, Until)> {
    g.state
        .rules
        .effects
        .iter()
        .filter(|e| matches!(e.kind, ResolvedEffectKind::PlayPermission { .. }))
        .map(|e| (e.id, e.duration.until.clone()))
        .collect()
}

fn seen_durations(g: &Game, seat: u8) -> Vec<VisibleDuration> {
    g.observe_seat(seat)
        .view
        .effects
        .iter()
        .map(|e| {
            serde_json::from_value(serde_json::to_value(e).unwrap()["duration"].clone()).unwrap()
        })
        .collect()
}

fn expirations(g: &Game, from: usize) -> Vec<(PlayerId, TurnStep, Vec<EffectId>)> {
    g.trace()
        .records
        .iter()
        .skip(from)
        .filter_map(|r| match &r.record {
            EvidenceRecord::Batch { batch } => Some(batch.occurrences.iter().filter_map(|occ| {
                let t = occ.actual.turn.as_ref()?;
                let ended = &occ.actual.expired_effects;
                (!ended.is_empty()).then(|| (t.owner, t.current.step, ended.clone()))
            })),
            _ => None,
        })
        .flatten()
        .collect()
}

/// CR 500.4, 611.2a: Seek the Beast ends at controller's own end step; Elkin Bottle activated in
/// upkeep or draw lasts past other seats' upkeeps and ends at controller's next upkeep (even after restore).
#[test]
fn next_step_permissions_end_on_controllers_matching_step() {
    let mut g = setup(
        &[QUESTING_DRUID],
        "0H Questing Druid; 0B Mountain*2; 0L Forest; 0L Grizzly Bears; libs Island*10",
    );
    exec(&mut g, "cast_back 0; pay 1,2; settle");
    check(&g, "zone 3=E; zone 4=E");
    let [(id, until)] = perms(&g).try_into().unwrap();
    assert_eq!(
        until,
        Until::ControllerNextStep {
            step: BeginningStep::End
        }
    );
    let bound = VisibleDuration::UntilStepOf {
        player: PlayerId(0),
        step: BeginningStep::End,
    };
    for seat in 0..4 {
        assert_eq!(seen_durations(&g, seat), vec![bound.clone()]);
    }
    let can_play = |g: &mut Game| {
        g.req()
            .index(&Candidate::Action {
                action: Action::PlayLand { object: g.obj(3) },
            })
            .is_some()
    };
    assert!(can_play(&mut g));
    let from = g.trace().records.len();
    at(&mut g, 0, 0, TurnStep::PostcombatMain);
    assert_eq!(perms(&g).len(), 1);
    at(&mut g, 0, 0, TurnStep::End);
    assert!(perms(&g).is_empty() && seen_durations(&g, 1).is_empty());
    assert_eq!(
        expirations(&g, from),
        vec![(PlayerId(0), TurnStep::End, vec![id])]
    );
    check(&g, "zone 3=E; zone 4=E");
    assert!(!can_play(&mut g));

    for step in [TurnStep::Upkeep, TurnStep::Draw] {
        let mut g = setup(
            &[ELKIN_BOTTLE],
            "0B Elkin Bottle; 0B Plains*3; 0L Forest; libs Island*10",
        );
        at(&mut g, 1, 1, TurnStep::Upkeep);
        at(&mut g, 0, 0, step);
        exec(&mut g, "use 0 pay=1,2,3 check");
        let made_in = g.state.rules.turn.number;
        let [(id, until)] = perms(&g).try_into().unwrap();
        assert_eq!(
            until,
            Until::ControllerNextStep {
                step: BeginningStep::Upkeep
            }
        );
        assert_eq!(
            seen_durations(&g, 2),
            vec![VisibleDuration::UntilStepOf {
                player: PlayerId(0),
                step: BeginningStep::Upkeep,
            }]
        );
        at(&mut g, 0, 0, TurnStep::End);
        for owner in [1, 2, 3] {
            at(&mut g, 0, owner, TurnStep::Upkeep);
            assert_eq!(perms(&g).len(), 1);
        }
        let restored = restore_snapshot(&g, &g.snapshot().unwrap());
        for mut g in [g, restored] {
            let from = g.trace().records.len();
            at(&mut g, 0, 0, TurnStep::Upkeep);
            assert!(g.state.rules.turn.number > made_in && perms(&g).is_empty());
            assert_eq!(
                expirations(&g, from),
                vec![(PlayerId(0), TurnStep::Upkeep, vec![id])]
            );
        }
    }
}

/// CR 800.4m: a departed controller's next-step permission lasts through remaining seats' turns
/// and ends where the departed player's turn would have begun.
#[test]
fn departed_controllers_permission_ends_where_turn_would_have_begun() {
    let mut g = setup(
        &[WICCAN],
        "0B Wiccan, Young Avenger; 0H Giant Growth; 0B Forest; 0L Forest; libs Island*10",
    );
    at(&mut g, 0, 1, TurnStep::PrecombatMain);
    exec(&mut g, "play 1 t=0 pay=2 check");
    check(&g, "zone 3=E");
    assert_eq!(
        perms(&g)[0].1,
        Until::ControllerNextStep {
            step: BeginningStep::End
        }
    );
    exec(&mut g, "concede 0");
    let _ = Driver::settle(&mut g, u64::MAX);
    check(&g, "live 0=n");
    exec(&mut g, "recover");
    let restored = restore_snapshot(&g, &g.snapshot().unwrap());
    for mut g in [g, restored] {
        at(&mut g, 1, 1, TurnStep::End);
        assert_eq!(perms(&g).len(), 1);
        for owner in [2, 3] {
            at(&mut g, 1, owner, TurnStep::Upkeep);
            assert_eq!(perms(&g).len(), 1, "upkeep {owner}");
            at(&mut g, 1, owner, TurnStep::End);
            assert_eq!(perms(&g).len(), 1, "end {owner}");
        }
        at(&mut g, 1, 1, TurnStep::Upkeep);
        assert!(perms(&g).is_empty() && seen_durations(&g, 1).is_empty());
    }
}
