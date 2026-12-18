//! CR 401.4, 502.3, 508.1f, 605.3a, 701.24a, 701.26a-b: the table log tells every seat which end
//! of a library a card went to, what was placed there, each shuffle and each effect's taps.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

/// One seat's library and tap beats, with handles reduced to counts.
#[derive(Clone, Debug, PartialEq)]
enum Told {
    End(Option<LibraryEnd>),
    Placed(LibraryEnd, u32, Vec<String>),
    /// The shuffling player, and whether a resolution batch carries it.
    Shuffled(u8, bool),
    Tap(usize, bool),
}

/// Cards, board, script, state check and what every seat is told.
type Row = (
    &'static [&'static str],
    String,
    &'static str,
    &'static str,
    Vec<Told>,
);

fn told(events: Vec<VisibleTableEvent>) -> Vec<Told> {
    use VisibleTableEvent as E;
    let mut resolving = false;
    let told = |e| match e {
        E::Batch { cause } => {
            resolving = matches!(cause, VisibleBatchCause::Resolution { .. });
            None
        }
        E::Moved {
            to: Zone::Library { .. },
            position,
            ..
        } => Some(Told::End(position)),
        E::LibraryPlaced {
            end, count, cards, ..
        } => Some(Told::Placed(end, count, cards)),
        E::Shuffled { player } => Some(Told::Shuffled(player.0, resolving)),
        E::TapChanged { objects, tapped } => Some(Told::Tap(objects.len(), tapped)),
        _ => None,
    };
    events.into_iter().filter_map(told).collect()
}

#[test]
fn library_ends_shuffles_and_effect_taps_reach_every_seat() {
    const ETHER_WELL: &str = record!("a2b6faca-3321-45d2-a027-ff3a8ae61f10");
    let well = "0H Ether Well; 0B Island*4; 1L Island; 1B";
    let named = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
    let plains = "bc71ebf6-2056-41f7-be35-b2e5c34afa99";
    let rest = named(&[
        "4163aa30-7e3d-424f-b003-f4a300f0071e",
        "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6",
    ]);
    let rows: [Row; 7] = [
        // Ether Well: a red creature may go to the bottom instead of the top.
        (&[ETHER_WELL], format!("{well} Kamahl, Pit Fighter"), "play 0 t=6 pay=1..=4 prio; to_choice; recover; flag y; settle",
            "lib_order 1=5,6", vec![Told::End(Some(LibraryEnd::Bottom))]),
        (&[ETHER_WELL], format!("{well} Kamahl, Pit Fighter"), "play 0 t=6 pay=1..=4 prio; to_choice; recover; flag n; settle",
            "lib_order 1=6,5", vec![Told::End(Some(LibraryEnd::Top))]),
        (&[ETHER_WELL], format!("{well} Grizzly Bears"), "play 0 t=6 pay=1..=4 prio; settle",
            "lib_order 1=6,5", vec![Told::End(Some(LibraryEnd::Top))]),
        // Chaos Warp shuffles the creature in: no end is told, the shuffle is.
        (&[record!(witness_only "07a0cba9-8768-4fd9-a3d5-b0f83b4bf8e8")],
            "any; 0H Chaos Warp; 0B Mountain*3; 1>2B Grizzly Bears; 1L Lightning Bolt".into(), "play 0 t=4 pay=1..=3 prio; settle_stack",
            "shuffles 1=1", vec![Told::End(None), Told::Shuffled(1, true)]),
        // Lurking Predators: the revealed land goes to the bottom, named to every seat.
        (&[record!(witness_only "15fbb7b1-c62d-4f82-9f35-2c10299779f4")],
            "any; 0H Grizzly Bears; 0B Forest*2; 1B Lurking Predators; 1L Plains; 1L Island".into(),
            "play 0 pay=1,2 prio; to_choice; recover; flag y; settle_stack",
            "lib_order 1=5,4", vec![Told::Placed(LibraryEnd::Bottom, 1, named(&[plains]))]),
        // Heirloom Blade: the rest go to the bottom in a random order; names come sorted.
        (&[record!(witness_only "7c3a8766-e440-48c5-a561-197490efdba5"), record!("d185c829-ef12-403a-a071-7520a0293d4a"),
            record!("938b4e2c-88d9-4637-bc00-e228920c9a78"), record!("4163aa30-7e3d-424f-b003-f4a300f0071e"),
            record!("2572add6-c0b1-44bd-8713-1e94e3fe69d6")],
            "any; 0B Heirloom Blade; 0B Grizzly Bears; 0H Demonic Embrace; 0H Murder; 0B Swamp*7; \
             0L Forest; 0L Elvish Vanguard; 0L Pestilence Demon; 0L Island".into(),
            "play 2 t=1 pay=4..=6; use 0 t=1 pay=7; play 3 t=1 pay=8..=10 prio; choice; recover; opt y; settle",
            "zone 13=H0; lib 0=3", vec![Told::Placed(LibraryEnd::Bottom, 2, rest)]),
        // Oreskos Explorer shuffles even with nothing found; Devoted Druid's mana {T} is silent, its untap is not.
        (&[record!("a3055ae8-990d-495a-9cb5-971407990cfa"), record!("cb814e16-acf7-41d5-a357-1323dcc369f3")],
            "any; empty; 0H Oreskos Explorer; 0B Plains*2; 1B Island*2; 0L Plains*3; 0B Devoted Druid".into(),
            "play 0 pay=1,2 prio; settle; mana 8; req; act 8; req; settle",
            "hand 0=0; lib 0=3; shuffles 0=1; tap 8=n", vec![Told::Shuffled(0, true), Told::Tap(1, false)]),
    ];
    for (cards, board, script, state, want) in rows {
        let mut g = setup(cards, &board);
        let seats = g.capture_table_events(|g| exec(g, script));
        check(&g, state);
        assert_eq!(seats.map(told), [(); 4].map(|()| want.clone()), "{board}");
    }
}
