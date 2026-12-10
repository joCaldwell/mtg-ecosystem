//! "Reveal until" library filters: battlefield-tapped vs hand, random bottom placement without
//! zone changes, and full-library miss. CR 400.7, 401.4, 608.2c, 701.20a.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const CLIFFTOP_LOOKOUT: &str = record!("446db5a4-21b0-44c1-b12b-d365313dd67a");
const EVOLUTIONARY_LEAP: &str = record!("44cf5ef4-2b0f-4d9d-bf87-8835424721d0");

/// CR 400.7, 401.4, 701.20a: Clifftop Lookout puts first land onto battlefield tapped and places
/// skipped cards on bottom randomly in place; Evolutionary Leap puts first creature into hand or
/// leaves all cards in library on miss.
#[test]
fn reveal_until_battlefield_tapped_hand_and_full_library_miss() {
    let mut g = setup(
        &[CLIFFTOP_LOOKOUT],
        "seed=13; 0H Clifftop Lookout; 0B Forest*3; 0L Grizzly Bears*2; 0L Forest; 0L Grizzly Bears; libs Island*4",
    );
    let rest = [g.obj(4), g.obj(5)];
    exec(&mut g, "play 0 pay=1,2,3 check");
    check(&g, "zone 6=B; tap 6=y; lib 0=7");
    let lib = &g.state.rules.libraries[&PlayerId(0)];
    assert_eq!(lib[0], CardId(7));
    let mut bot = lib[lib.len() - 2..].to_vec();
    bot.sort();
    assert_eq!(bot, [CardId(4), CardId(5)]);
    assert_eq!([g.obj(4), g.obj(5)], rest);
    let mut placed = vec![];
    for ev in g.trace().occurrences() {
        match &ev.proposed {
            ProposedEvent::PlaceInLibrary {
                owner,
                cards,
                end,
                random,
            } => {
                placed.push((*owner, cards.clone(), *end, *random));
            }
            ProposedEvent::Move { object, .. } => assert!(!rest.contains(object)),
            _ => {}
        }
    }
    let [(PlayerId(0), cards, LibraryEnd::Bottom, true)] = placed.as_slice() else {
        panic!("expected one random bottom placement: {placed:?}");
    };
    let mut cards = cards.clone();
    cards.sort();
    assert_eq!(cards, rest);

    for found in [true, false] {
        let mut g = setup(
            &[EVOLUTIONARY_LEAP],
            if found {
                "seed=13; 0B Evolutionary Leap; 0B Forest; 0B Grizzly Bears; 0L Island; 0L Grizzly Bears; libs Island*3"
            } else {
                "seed=13; 0B Evolutionary Leap; 0B Forest; 0B Grizzly Bears; 0L Island; libs Island*3"
            },
        );
        let size = g.state.rules.libraries[&PlayerId(0)].len();
        exec(&mut g, "act 0; pay 1; pickc 2; settle");
        check(&g, "zone 2=G0");
        let lib = &g.state.rules.libraries[&PlayerId(0)];
        if found {
            check(&g, "zone 4=H0");
            assert_eq!(
                (lib.len(), lib.last(), lib[0]),
                (size - 1, Some(&CardId(3)), CardId(5))
            );
        } else {
            check(&g, "hand 0=0");
            let mut all = lib.clone();
            all.sort();
            assert_eq!(all, (3..3 + size as u32).map(CardId).collect::<Vec<_>>());
        }
    }
}
