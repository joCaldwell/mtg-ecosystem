//! What two, five and six players change: who may be attacked, whose turn it is to choose, and which
//! seats see which cards. CR 101.4, 508.1d, 701.15b, 701.38a, 903.10a.
use mtg_core::testkit::*;
use mtg_witness::{exec, record, setup};

const DISRUPT_DECORUM: &str = record!("9b084cd4-cc21-4f3a-9ac5-1e1160a31aa6");
const TYRANTS_CHOICE: &str = record!("ee7d2c2f-e32f-4be6-82ac-ff1e32055376");
const LOST_HOURS: &str = record!("4a3f1110-919c-4fd0-8154-9c9441a7d770");
const TIME_EBB: &str = record!("30cc8f7b-3c28-40f5-8f8f-157e8212280b");
const GLORIOUS_CHARGE: &str = record!("754d5009-7887-4293-b554-b3decddb33f7");

/// The seats of which `at` holds.
fn seats(g: &Game, at: impl Fn(u8) -> bool) -> Vec<u8> {
    (g.seating().all().map(|seat| seat.0))
        .filter(|seat| at(*seat))
        .collect()
}

/// CR 508.1d, 701.15b: with nobody else to attack, a goaded creature attacks the goader.
#[test]
fn a_creature_goaded_by_the_only_opponent_attacks_them() {
    let board = "players=2; 0H Disrupt Decorum; 0B Mountain*4; 1B Grizzly Bears; libs Forest*8";
    let mut g = setup(&[DISRUPT_DECORUM], board);
    exec(
        &mut g,
        "play 0 pay=1..=4; to_main 1; to Attackers; \
         chk must 1=Grizzly Bears must attack a player other than Seat 1 if able",
    );
    let d = g.req();
    assert!(d.shape.check(&d.attack(vec![])).is_err());
    exec(&mut g, "atk 5->0; to_main 0; chk life 0=38; recover");
}

/// CR 101.4, 701.38a: on the last seat's turn both the vote and "each opponent" go on past it.
#[test]
fn choices_of_five_start_at_the_last_seat_on_its_turn() {
    let bears: String = (0..4).map(|s| format!("{s}B Grizzly Bears*2; ")).collect();
    let board = format!("players=5; 4H Tyrant's Choice; 4B Swamp*2; {bears}libs Forest*9");
    let mut g = setup(&[TYRANTS_CHOICE], &board);
    exec(&mut g, "to_main 4; play 0 pay=1,2 prio");
    let mut asked = vec![];
    loop {
        let d = g.req();
        if d.reason != Reason::Priority {
            asked.push(d.player.0);
            let first = d.pick_one(&d.candidates[0]).unwrap();
            g.reply(&d, first);
        } else if g.state.rules.stack.is_empty() {
            break;
        } else {
            Driver::pass(&mut g);
        }
    }
    assert_eq!(asked, [4, 0, 1, 2, 3, 0, 1, 2, 3]);
    g.checked_recoverable();
}

/// CR 400.2, 701.20a: the last seats have their own hidden hands, and "every player" counts them.
#[test]
fn six_seats_see_their_own_hands_and_what_everyone_saw() {
    let board = "any; players=6; 5H Lost Hours; 5B Swamp*2; 4H Grizzly Bears; 5H Storm Crow; \
                 5H Time Ebb; 5B Island*3; 4B Grizzly Bears; libs Forest*9";
    let mut g = setup(&[LOST_HOURS, TIME_EBB], board);
    let see = |g: &Game, card: u32| {
        seats(g, |seat| {
            let handle = g.handle_for(PlayerId(seat), g.obj(card));
            let rows = g.observe_seat(seat).view.objects;
            handle.is_ok_and(|handle| rows.iter().any(|row| row.handle == handle))
        })
    };
    let all = [0, 1, 2, 3, 4, 5];
    exec(&mut g, "to_main 5; recover");
    assert_eq!(
        (see(&g, 3).as_slice(), see(&g, 4).as_slice()),
        (&[4][..], &[5][..])
    );
    exec(&mut g, "play 0 t=p4 pay=1,2 prio; to_choice; recover");
    assert_eq!(
        (see(&g, 3).as_slice(), see(&g, 4).as_slice()),
        (&all[..], &[5][..])
    );
    exec(
        &mut g,
        "pickc 3; settle; play 5 t=9 pay=6..=8; recover; chk zone 9=L4",
    );
    let know = seats(&g, |seat| {
        let known = g.observe_seat(seat).view.known_library_positions;
        known.iter().any(|card| card.position == 1)
    });
    assert_eq!(
        (know.as_slice(), see(&g, 4).as_slice()),
        (&all[..], &[5][..])
    );
}

/// CR 903.10a: damage from one commander counts apart for each player it hit. Each victim reads the
/// two creatures of one effect by their own handles.
#[test]
fn six_seats_count_and_name_apart() {
    let board = "players=6; 3B! Grizzly Bears; 3B Grizzly Bears; 3H Glorious Charge; 3B Plains*2; \
                 libs Forest*20";
    let mut g = setup(&[GLORIOUS_CHARGE], board);
    exec(
        &mut g,
        "to_main 3; to Attackers; atk 0->4; to_main 4; to_main 3; play 2 pay=3,4; \
         to Attackers; atk 0->5,1->4; recover",
    );
    for seat in [4, 5] {
        let own = [0, 1].map(|card| g.handle_for(PlayerId(seat), g.obj(card)).unwrap());
        let [effect] = g.observe_seat(seat).view.effects.try_into().unwrap();
        assert_eq!(effect.cards, own, "seat {seat}");
    }
    exec(&mut g, "to_main 4; recover");
    let [commander] = g.observe_seat(5).view.commanders.try_into().unwrap();
    let hit = [(PlayerId(4), 2.into()), (PlayerId(5), 3.into())];
    assert_eq!(commander.history.combat_damage, hit.into());
}
