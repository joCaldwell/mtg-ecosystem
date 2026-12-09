//! CR 116.2a, 305.4 and 603.2: playing a land is its own event; a land an
//! effect puts onto the battlefield isn't played.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const HORN_OF_GREED: &str = record!("b8181d53-1954-4f46-8670-8696440208e8");
const DIRTCOWL_WURM: &str = record!("608293f1-34aa-4e55-8389-73f975858de6");
const BURGEONING: &str = record!("88cf4c1a-5863-45fc-b76d-7ad33b175b2b");
const CITY_OF_TRAITORS: &str = record!("f161111d-9747-47b3-bb10-3c8bded32e21");

/// Seat 0 plays City of Traitors. Seat 1's Horn of Greed has seat 0 draw,
/// seat 1's Dirtcowl Wurm grows, seat 0's own Wurm doesn't, seat 0's other
/// City is sacrificed while the played City ignores its own play, and seat
/// 1's Burgeoning puts seat 1's Forest onto the battlefield, which neither
/// Horn nor seat 0's Wurm sees as played.
#[test]
fn a_land_play_triggers_but_a_land_put_onto_the_battlefield_does_not() {
    let mut g = Game::new(prepare(
        board(
            &[HORN_OF_GREED, DIRTCOWL_WURM, BURGEONING, CITY_OF_TRAITORS],
            TurnStep::PrecombatMain,
        )
        .permanent_or_hand("Horn of Greed", 1, 1, false)
        .permanent_or_hand("Dirtcowl Wurm", 1, 1, false)
        .permanent_or_hand("Dirtcowl Wurm", 0, 0, false)
        .permanent_or_hand("Burgeoning", 1, 1, false)
        .permanent_or_hand("City of Traitors", 0, 0, true)
        .permanent_or_hand("Forest", 1, 1, true)
        .permanent_or_hand("City of Traitors", 0, 0, false),
    ));
    let (theirs, ours) = (Driver::object(&g, 1), Driver::object(&g, 2));
    let (played, put, city) = (
        Driver::object(&g, 4),
        Driver::object(&g, 5),
        Driver::object(&g, 6),
    );
    Driver::action(&mut g, Action::PlayLand { object: played });
    for _ in 0..64 {
        let d = Driver::request(&mut g, u64::MAX);
        if g.state.rules.stack.is_empty()
            && g.state.rules.pending_triggers.is_empty()
            && matches!(g.state.rules.frame, Frame::Priority)
        {
            break;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::OptionalEffect => d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
            Reason::OrderTriggers => {
                checked(&g);
                Answer::Order {
                    order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
                }
            }
            _ => d.pick_one(&Candidate::Object { object: put }).unwrap(),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    checked(&g);
    let on_battlefield = |g: &Game, card| {
        g.state
            .rules
            .objects
            .values()
            .any(|o| o.id.card == card && o.zone == Zone::Battlefield)
    };
    assert!(on_battlefield(&g, played.card) && on_battlefield(&g, put.card));
    assert!(!on_battlefield(&g, city.card));
    assert_eq!((hand(&g, 0), hand(&g, 1)), (1, 0));
    assert_eq!(g.current(theirs).unwrap().plus_one_counters, 1.into());
    assert_eq!(g.current(ours).unwrap().plus_one_counters, 0.into());
}
