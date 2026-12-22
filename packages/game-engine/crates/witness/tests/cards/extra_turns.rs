//! CR 500.7, 603.7b, 614.10, 800.4a: extra turns, the order after them, and what waits for one of them.
use mtg_contracts::kir::TurnPart;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const CARDS: [&str; 6] = [
    record!("72e56963-a9dd-44dc-a4d3-992b4d89dd28"), // Time Stretch
    record!("8d0adc5c-3fdd-4e22-b783-5651f8e57b65"), // Final Fortune
    record!("01591d42-4ef8-471d-beda-d31186bba6a6"), // Gerrard's Hourglass Pendant
    record!("fe2afa18-54d0-4595-af27-256398793a42"), // Ugin's Nexus
    record!("84d32e68-72b9-432d-a023-7bc6a26b8ad0"), // Shatter
    record!("17a34f8d-a80f-4331-8be5-06cbb9d10d7b"), // Terramorph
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
    exec(&mut g, "to End; chk stack=1; chk live 0=y; settle");
    check(&g, "live 0=n; live 1=y");
    assert_eq!(turns(&mut g, 2), "1 2");
}

#[test]
fn a_skipped_extra_turn_takes_what_waited_for_it() {
    let mut g = setup(
        &CARDS,
        "0H Final Fortune; 0B Mountain*2; 1B Gerrard's Hourglass Pendant; libs Mountain*9",
    );
    exec(&mut g, "play 0 check");
    assert_eq!(coming(&g), "");
    let mut order = String::new();
    let seats = g.capture_table_events(|g| order = turns(g, 5));
    assert_eq!(order, "1 2 3 0 1");
    check(&g, "live 0=y");
    for seat in seats {
        let skipped: Vec<_> = (seat.iter())
            .filter_map(|e| match e {
                VisibleTableEvent::Skipped { player, what } => Some((player.0, *what)),
                _ => None,
            })
            .collect();
        assert_eq!(skipped, [(0, TurnPart::ExtraTurn)]);
    }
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
