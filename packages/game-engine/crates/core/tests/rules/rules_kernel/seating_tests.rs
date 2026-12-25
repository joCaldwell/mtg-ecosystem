//! The seats of one game and a value for each of them.
use mtg_core::{PlayerId, Seating, Seats};

#[test]
fn a_seating_goes_round_the_table_from_any_seat() {
    for count in [2_u8, 5, 6] {
        let seating = Seating::of(usize::from(count)).unwrap();
        let last = PlayerId(count - 1);
        let expected: Vec<_> = std::iter::once(count - 1).chain(0..count - 1).collect();
        let order: Vec<_> = seating.from(last).map(|p| p.0).collect();
        assert_eq!(order, expected);
        assert_eq!(
            seating.after(last).map(|p| p.0).collect::<Vec<_>>(),
            expected[1..]
        );
        assert_eq!(seating.next(last), PlayerId(0));
        for (places, player) in seating.from(last).enumerate() {
            assert_eq!(seating.distance(last, player), places);
        }
        assert!(seating.has(last) && !seating.has(PlayerId(count)));
    }
    assert!(Seating::of(1).is_err() && Seating::of(7).is_err());
}

#[test]
fn four_seats_have_the_bytes_of_an_array() {
    let array = [Some(3_u64), None, Some(0), Some(7)];
    let text = serde_json::to_string(&array).unwrap();
    assert_eq!(serde_json::to_string(&Seats::from(array)).unwrap(), text);
    assert_eq!(
        serde_json::from_str::<Seats<Option<u64>>>(&text).unwrap(),
        array
    );
    assert!(serde_json::from_str::<Seats<u64>>("[1]").is_err());
}
