//! CR 500.7, 603.7b, 614.10, 800.4a: extra turns, skipped turns and steps, and what waits for them.
use mtg_contracts::kir::{PhaseKind, SkipDuring, SkipTimes, TurnPart};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const CARDS: [&str; 15] = [
    record!("6e422d5e-d9f5-492d-b82a-31f7274d4153"), // Teferi's Curse
    record!("e11926bf-ca14-4e1e-aca5-9ffedb91868c"), // Sandbar Crocodile
    record!("72e56963-a9dd-44dc-a4d3-992b4d89dd28"), // Time Stretch
    record!("8d0adc5c-3fdd-4e22-b783-5651f8e57b65"), // Final Fortune
    record!("01591d42-4ef8-471d-beda-d31186bba6a6"), // Gerrard's Hourglass Pendant
    record!("fe2afa18-54d0-4595-af27-256398793a42"), // Ugin's Nexus
    record!("84d32e68-72b9-432d-a023-7bc6a26b8ad0"), // Shatter
    record!("17a34f8d-a80f-4331-8be5-06cbb9d10d7b"), // Terramorph
    record!("f79f84c9-2023-4348-863b-a3b4bc382904"), // Meditate
    record!("9b084cd4-cc21-4f3a-9ac5-1e1160a31aa6"), // Disrupt Decorum
    record!("3a2bb47d-228d-499e-a34b-9e10d99e9b2c"), // Fog Bank
    record!("7962db58-dbd9-4b94-8a21-a1625da4c384"), // False Peace
    record!("dc1c0e8c-d0c1-445c-968f-7dec91e5d5fc"), // Relentless Assault
    record!("a8cf1379-0195-4e11-b994-481ef1284245"), // Stasis
    record!("504d5c29-7c37-4c31-8549-2a49eeef74c8"), // Reality Ripple
];

/// The seats of the turns shown to come, "+" after an extra one.
fn coming(g: &Game) -> String {
    let turn = g.observe_seat(3).view.turn;
    let seat = |t: &ComingTurn| format!("{}{}", t.player.0, if t.extra { "+" } else { "" });
    turn.coming.iter().map(seat).collect::<Vec<_>>().join(" ")
}

/// Play `count` whole turns: whose each is, "+" after an extra one, with a
/// save restored in each.
fn turns(g: &mut Game, count: usize) -> String {
    let next = |_| {
        exec(g, "next_turn; restore");
        let turn = g.observe_seat(0).view.turn;
        let extra = if turn.extra { "+" } else { "" };
        format!("{}{extra}", g.state.rules.active.unwrap().0)
    };
    (0..count).map(next).collect::<Vec<_>>().join(" ")
}

/// What every seat is told during `run` of the events `part` reads.
fn told<T: PartialEq>(
    g: &mut Game,
    run: impl FnOnce(&mut Game),
    part: impl Fn(VisibleTableEvent) -> Option<T>,
) -> Vec<T> {
    let seats = g.capture_table_events(run);
    let mut rest: Vec<_> = seats
        .into_iter()
        .map(|seat| seat.into_iter().filter_map(&part).collect::<Vec<_>>())
        .collect();
    let first = rest.remove(0);
    assert!(rest.iter().all(|seat| *seat == first));
    first
}

/// What is skipped during `run`, and the card that did it.
fn skipped(g: &mut Game, run: impl FnOnce(&mut Game)) -> Vec<(u8, TurnPart, Option<String>)> {
    told(g, run, |e| match e {
        VisibleTableEvent::Skipped {
            player,
            what,
            source,
            oracle_id,
        } => Some((player.0, what, source.and(oracle_id))),
        _ => None,
    })
}

/// The turns, phases and skips `script` gives, by player.
fn given(g: &mut Game, script: &str) -> Vec<(u8, VisibleScheduleChange)> {
    told(
        g,
        |g| exec(g, script),
        |e| match e {
            VisibleTableEvent::ScheduleChanged { player, change } => Some((player.0, change)),
            _ => None,
        },
    )
}

#[test]
fn extra_turns_come_first_and_the_order_goes_on_from_the_turn_they_followed() {
    let cast = || {
        let mut g = setup(&CARDS, "0H Time Stretch; 0B Island*10; libs Island*9");
        exec(&mut g, "play 0 t=p2 check");
        assert_eq!(coming(&g), "2+ 2+ 1 2 3 0");
        g
    };
    let mut g = cast();
    assert_eq!(turns(&mut g, 7), "2+ 2+ 1 2 3 0 1");
    assert_eq!(coming(&g), "");
    // CR 800.4a: the turns of a player who left don't begin.
    let mut g = cast();
    exec(&mut g, "concede 2");
    assert_eq!(turns(&mut g, 4), "1 3 0 1");
    // CR 800.4j: the player leaves in the first of them, which goes on.
    let mut g = cast();
    exec(&mut g, "next_turn; concede 2; restore");
    assert_eq!(turns(&mut g, 3), "1 3 0");
}

#[test]
fn an_effect_waits_for_the_end_step_of_the_extra_turn_it_names() {
    let mut g = setup(&CARDS, "0H Final Fortune; 0B Mountain*2; libs Mountain*9");
    exec(&mut g, "play 0 check; to End; chk stack=0; restore");
    assert_eq!(turns(&mut g, 1), "0+");
    exec(&mut g, "to End; chk stack=1; chk live 0=y; settle; restore");
    check(&g, "live 0=n; live 1=y");
    let card = |seat| (g.observe_seat(seat).view.players.swap_remove(0)).lost_to_oracle_id;
    let fortune = Some("8d0adc5c-3fdd-4e22-b783-5651f8e57b65".to_owned());
    assert!((0..4).all(|seat| card(seat) == fortune));
    assert_eq!(turns(&mut g, 2), "1 2");
}

#[test]
fn a_skipped_extra_turn_takes_what_waited_for_it() {
    let mut g = setup(
        &CARDS,
        "0H Final Fortune; 0B Mountain*2; 1B Gerrard's Hourglass Pendant; libs Mountain*9",
    );
    let turn = VisibleScheduleChange::ExtraTurns { count: 1 };
    assert_eq!(given(&mut g, "play 0 check"), [(0, turn)]);
    assert_eq!(coming(&g), "");
    let mut order = String::new();
    let parts = skipped(&mut g, |g| order = turns(g, 5));
    assert_eq!(order, "1 2 3 0 1");
    let pendant = Some("01591d42-4ef8-471d-beda-d31186bba6a6".into());
    assert_eq!(parts, [(0, TurnPart::ExtraTurn, pendant)]);
    check(&g, "live 0=y");
}

/// CR 614.6: Ugin's Nexus replaces its own move, and has left by the time the turn it gives begins.
#[test]
fn a_permanent_that_skips_extra_turns_gives_one_as_it_leaves() {
    let mut g = setup(
        &CARDS,
        "0H Shatter; 0B Mountain*2; 1B Ugin's Nexus; libs Mountain*9",
    );
    exec(&mut g, "play 0 t=3 check; chk zone 3=E");
    assert_eq!(turns(&mut g, 3), "1+ 1 2");
}

/// CR 603.7b, 702.88a: rebound waits for its controller's own next upkeep, whoever leaves before it.
#[test]
fn a_watch_for_a_players_next_step_outlasts_a_seat_that_empties() {
    let mut g = setup(&CARDS, "0H Terramorph; 0B Forest*4; libs Forest*9");
    exec(
        &mut g,
        "play 0 prio; choice; pickc 9; settle; next_turn; restore; concede 1; restore",
    );
    assert_eq!(turns(&mut g, 2), "2 3");
    check(&g, "stack=0; zone 0=E");
    assert_eq!(turns(&mut g, 1), "0");
    check(&g, "step=Upkeep; stack=1");
}

/// CR 614.10a, 701.15a: a turn that is skipped uses the skip up, though an
/// effect added it, and ends nothing that lasts until its player's next turn.
#[test]
fn a_skipped_next_turn_may_be_an_extra_one_and_ends_no_goad() {
    let mut g = setup(
        &CARDS,
        "0H Meditate; 0H Final Fortune; 0H Disrupt Decorum; 0B Island*3; 0B Mountain*6; \
         1B Fog Bank; libs Island*9",
    );
    let goaded = |g: &Game| g.current(g.obj(12)).unwrap().marks.has(MarkName::Goaded);
    let skip = VisibleScheduleChange::Skip {
        what: TurnPart::Turn,
        times: SkipTimes::Next { count: 1 },
        during: SkipDuring::Any,
    };
    assert_eq!(given(&mut g, "play 2 check; play 0 check"), [(0, skip)]);
    assert_eq!(coming(&g), "1 2 3");
    let next = Skip {
        player: PlayerId(0),
        what: TurnPart::Turn,
        times: SkipTimes::Next { count: 1 },
        during: SkipDuring::Any,
    };
    assert_eq!(g.observe_seat(1).view.turn.skips, [next]);
    exec(&mut g, "play 1 check");
    assert_eq!(coming(&g), "");
    let mut order = String::new();
    let parts = skipped(&mut g, |g| order = turns(g, 3));
    assert_eq!((order.as_str(), goaded(&g)), ("1 2 3", true));
    assert_eq!(g.observe_seat(1).view.turn.skips, []);
    assert_eq!(parts, [(0, TurnPart::ExtraTurn, None)]);
    assert_eq!((turns(&mut g, 1).as_str(), goaded(&g)), ("0", false));
    check(&g, "live 0=y");
}

/// CR 614.10, 500.8: every combat phase of that one turn, an added one too.
#[test]
fn all_combat_phases_of_a_turn_are_skipped_and_an_added_main_phase_is_not() {
    let mut g = setup(
        &CARDS,
        "0H False Peace; 0H Relentless Assault; 0B Plains; 0B Mountain*4; libs Island*9",
    );
    let to_come = |g: &Game| {
        let phases = g.observe_seat(2).view.turn.schedule.to_come;
        phases.iter().map(|entry| entry.phase).collect::<Vec<_>>()
    };
    let skip = VisibleScheduleChange::Skip {
        what: TurnPart::Combat,
        times: SkipTimes::All,
        during: SkipDuring::NextTurn,
    };
    assert_eq!(given(&mut g, "play 0 t=p0 check"), [(0, skip)]);
    assert!(to_come(&g).contains(&Phase::Combat));
    let turn = g.observe_seat(2).view.turn;
    let next_turn = Skip {
        player: PlayerId(0),
        what: TurnPart::Combat,
        times: SkipTimes::All,
        during: SkipDuring::NextTurn,
    };
    assert_eq!((turn.skips, turn.without), (vec![next_turn], vec![]));
    assert_eq!(turns(&mut g, 4), "1 2 3 0");
    let phases = vec![PhaseKind::Combat, PhaseKind::Main];
    let added = VisibleScheduleChange::ExtraPhases { phases };
    let run = "to PrecombatMain; play 1 check; restore";
    assert_eq!(given(&mut g, run), [(0, added)]);
    let main = Phase::PostcombatMain;
    assert_eq!(to_come(&g), [main, main, Phase::Ending]);
    let no_combat = |g: &Game| {
        let turn = g.observe_seat(2).view.turn;
        assert_eq!((turn.skips, turn.without), (vec![], vec![TurnPart::Combat]));
    };
    no_combat(&g);
    let parts = skipped(&mut g, |g| {
        exec(g, "to PostcombatMain; restore");
        no_combat(g);
        exec(g, "to End; restore")
    });
    assert_eq!(parts, vec![(0, TurnPart::Combat, None); 2]);
    exec(&mut g, "to_turn 1; to DeclareAttackers");
}

/// CR 502.1, 614.10: what phased out returns only in an untap step that
/// begins.
#[test]
fn a_permanent_stays_phased_out_while_its_controllers_untap_step_is_skipped() {
    let mut g = setup(
        &CARDS,
        "0H Reality Ripple; 0B Stasis; 0B Island*2; 1B Sandbar Crocodile; 1B Fog Bank; 0H Teferi's Curse; 0B Island*2; libs Island*9",
    );
    exec(
        &mut g,
        "play 6 t=5 pay=7,8; play 0 t=4 pay=2,3 check; chk phased 4=y; chk phased 5=n",
    );
    let without = |g: &Game| g.observe_seat(2).view.turn.without;
    // The untap step before Stasis came did happen.
    assert_eq!(without(&g), []);
    let parts = skipped(&mut g, |g| {
        for seat in ["1", "2", "3", "0"] {
            assert_eq!(turns(g, 1), seat);
            assert_eq!(without(g), [TurnPart::Untap]);
        }
    });
    let stasis = Some("a8cf1379-0195-4e11-b994-481ef1284245".to_string());
    let untap = |seat| (seat, TurnPart::Untap, stasis.clone());
    assert_eq!(parts, [1, 2, 3, 0].map(untap));
    exec(
        &mut g,
        "chk step=Upkeep; chk phased 4=y; chk phased 5=n; settle; chk zone 1=G0; restore",
    );
    assert_eq!(without(&g), [TurnPart::Untap]);
    exec(
        &mut g,
        "to_turn 1; restore; chk phased 4=n; chk phased 5=y; chk phased 6=y; to_turn 0; chk phased 6=y; to_turn 1; recover; chk phased 4=y; chk phased 5=n; chk attach 6=5; chk inc 5=0",
    );
}
