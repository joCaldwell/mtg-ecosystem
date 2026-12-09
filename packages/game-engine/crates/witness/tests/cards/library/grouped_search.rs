//! CR 201.2b, 608.2c, 701.23a–b, h: one private search, a legal group,
//! and one simultaneous move and shuffle.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

use mtg_witness::record as records;

const KROSAN_VERGE: &str = records!("d9a10971-f32b-4978-952d-fed0a5bc9e36");
const LOTUSLIGHT_DANCERS: &str = records!("83c8f1ca-194e-4cb6-9d5f-029133c1edbc");

fn search(game: &mut Game, candidates: &[u32], selected: Option<u32>) {
    let request = game.next_choice();
    assert_eq!(
        (request.player, &request.reason),
        (PlayerId(0), &Reason::SearchLibrary)
    );
    assert_eq!(
        request
            .candidates
            .iter()
            .map(|candidate| {
                let Candidate::Object { object } = candidate else {
                    panic!("unexpected search candidate {candidate:?}");
                };
                *object
            })
            .collect::<std::collections::BTreeSet<_>>(),
        objects(game, candidates).into_iter().collect()
    );
    let Shape::Pick { slots, .. } = &request.shape else {
        panic!("{request:?}")
    };
    assert_eq!(
        (slots[0].min, slots[0].max),
        (0, u32::from(!candidates.is_empty()))
    );
    assert_recoverable_pending(game);
    private_to(game, 0, library(game, 0).len());
    let pick = selected.map_or_else(|| "pickc -".to_owned(), |id| format!("pickc {id}"));
    exec(game, &pick);
    assert_recoverable_pending(game);
}

fn finish(game: &mut Game) {
    exec(game, "settle");
    assert_eq!(shuffles(game, 0), 1);
    assert_eq!(shuffles(game, 1), 0);
}

/// The kernel offers only cards that still fit an open slot (CR 701.23b).
/// A first Forest leaves only the Plains slot open for Krosan Verge's "a
/// Forest card and a Plains card", so the second Forest is not offered;
/// Yargle and Multani (black, red, green) fills one of Lotuslight Dancers'
/// "a black card, a green card, and a blue card", so after Grizzly Bears
/// takes green, Typhoid Rats (black) is not offered and Storm Crow is.
#[test]
fn grouped_search_fills_each_quality_slot_with_a_distinct_card() {
    let mut game = setup(
        &[KROSAN_VERGE],
        "profile=grouped-search; empty; 0B Krosan Verge; 0B Forest*2; 0L Forest*2; 0L Plains; 0L Mountain; 1L Forest",
    );
    let verge = game.obj(0);
    let request = game.req();
    let abilities: Vec<_> = request
        .candidates
        .iter()
        .filter_map(|candidate| match candidate {
            Candidate::Action {
                action: action @ Action::ActivateAbility { object, .. },
            } if *object == verge => Some(action.clone()),
            _ => None,
        })
        .collect();
    let [activate] = abilities.as_slice() else {
        panic!("{abilities:?}")
    };
    Driver::action(&mut game, activate.clone());
    exec(&mut game, "pay 1,2");
    search(&mut game, &[3, 4, 5], Some(3));
    // Two Forests never fill both slots.
    reject_forged_search_found(&game, &[3, 4]);
    search(&mut game, &[5], Some(5));
    finish(&mut game);
    check(&game, "zone 3=B; tap 3=y; zone 5=B; tap 5=y; lib 0=2");
    assert!(library(&game, 0).contains(&CardId(4)));

    let mut game = setup(
        &[LOTUSLIGHT_DANCERS],
        "profile=grouped-search; empty; 0H Lotuslight Dancers; 0B Swamp; 0B Forest; 0B Island; 0B Forest*2; 0L Yargle and Multani; 0L Grizzly Bears; 0L Typhoid Rats; 0L Storm Crow; 0L Mountain; 1L Forest",
    );
    exec(&mut game, "cast 0; pay 1,2,3,4,5");
    search(&mut game, &[6, 7, 8, 9], Some(6));
    search(&mut game, &[7, 8, 9], Some(7));
    search(&mut game, &[9], Some(9));
    finish(&mut game);
    check(&game, "zone 6=G0; zone 7=G0; zone 9=G0");
    let mut rest = library(&game, 0);
    rest.sort();
    assert_eq!(rest, [CardId(8), CardId(10)]);
}

const MYRIAD_LANDSCAPE: &str = mtg_witness::record!("2549bc57-9ffb-4053-9f10-f2a5f792b845");
/// Myriad Landscape: "{2}, {T}, Sacrifice this land: Search your library for
/// up to two basic land cards that share a land type, put them onto the
/// battlefield tapped, then shuffle." After a first Forest only another
/// Forest extends the group (CR 205.3i, 701.23b); a forged Forest and Island
/// pair does not restore. An Island first leaves no second land to offer.
#[test]
fn myriad_landscape_finds_basic_lands_that_share_a_land_type() {
    for first in [3, 4] {
        let mut game = setup(
            &[MYRIAD_LANDSCAPE],
            "profile=grouped-search; empty; 0B Myriad Landscape; 0B Plains*2; 0L Forest; 0L Island; 0L Forest; 0L Grizzly Bears; 1L Forest",
        );
        exec(&mut game, "act 0; pay 1,2");
        check(&game, "zone 0=G0");
        search(&mut game, &[3, 4, 5], Some(first));
        let found: &[u32] = if first == 3 {
            reject_forged_search_found(&game, &[3, 4]);
            search(&mut game, &[5], Some(5));
            &[3, 5]
        } else {
            search(&mut game, &[], None);
            &[4]
        };
        finish(&mut game);
        for id in found {
            let land = game.current(game.obj(*id)).unwrap();
            assert_eq!(
                (land.zone, land.tapped, land.controller),
                (Zone::Battlefield, true, PlayerId(0))
            );
        }
        assert_eq!(library(&game, 0).len(), 4 - found.len());
    }
}
