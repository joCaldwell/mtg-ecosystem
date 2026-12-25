//! CR 201.2b, 205.3i, 608.2c, 701.23a-b, h: grouped quality-slot library searches.
use super::*;

const KROSAN_VERGE: &str = record!("d9a10971-f32b-4978-952d-fed0a5bc9e36");
const LOTUSLIGHT_DANCERS: &str = record!("83c8f1ca-194e-4cb6-9d5f-029133c1edbc");
const MYRIAD_LANDSCAPE: &str = record!("2549bc57-9ffb-4053-9f10-f2a5f792b845");

fn answer_search(g: &mut Game, want: &[u32], pick: Option<u32>) {
    let d = g.next_choice();
    check(
        g,
        &format!(
            "reason=0:SearchLibrary; offer_slot 0=0..{}; private 0={}",
            u32::from(!want.is_empty()),
            library(g, 0).len()
        ),
    );
    let got: std::collections::BTreeSet<_> = d.objects_offered().into_iter().collect();
    assert_eq!(got, objects(g, want).into_iter().collect());
    assert_recoverable_pending(g);
    exec(
        g,
        &pick.map_or_else(|| "pickc -".to_owned(), |id| format!("pickc {id}")),
    );
    assert_recoverable_pending(g);
}

#[test]
fn grouped_search_fills_each_quality_slot_with_a_distinct_card() {
    let mut g = setup(
        &[KROSAN_VERGE],
        "profile=grouped-search; empty; 0B Krosan Verge; 0B Forest*2; 0L Forest*2; 0L Plains; 0L Mountain; 1L Forest",
    );
    exec(&mut g, "act 0; pay 1,2");
    answer_search(&mut g, &[3, 4, 5], Some(3));
    reject_forged_search_found(&g, &[3, 4]);
    answer_search(&mut g, &[5], Some(5));
    exec(&mut g, "settle");
    check(
        &g,
        "zone 3=B; tap 3=y; zone 5=B; tap 5=y; lib 0=2; shuffles 0=1; shuffles 1=0",
    );
    assert!(library(&g, 0).contains(&CardId(4)));

    let mut g = setup(
        &[LOTUSLIGHT_DANCERS],
        "profile=grouped-search; empty; 0H Lotuslight Dancers; 0B Swamp; 0B Forest; 0B Island; 0B Forest*2; 0L Yargle and Multani; 0L Grizzly Bears; 0L Typhoid Rats; 0L Storm Crow; 0L Mountain; 1L Forest",
    );
    exec(&mut g, "cast 0; pay 1..=5");
    answer_search(&mut g, &[6, 7, 8, 9], Some(6));
    answer_search(&mut g, &[7, 8, 9], Some(7));
    answer_search(&mut g, &[9], Some(9));
    exec(&mut g, "settle");
    check(
        &g,
        "zone 6=G0; zone 7=G0; zone 9=G0; shuffles 0=1; shuffles 1=0",
    );
    let mut rest = library(&g, 0);
    rest.sort();
    assert_eq!(rest, [CardId(8), CardId(10)]);
}

#[test]
fn myriad_landscape_finds_basic_lands_that_share_a_land_type() {
    for first in [3, 4] {
        let mut g = setup(
            &[MYRIAD_LANDSCAPE],
            "profile=grouped-search; empty; 0B Myriad Landscape; 0B Plains*2; 0L Forest; 0L Island; 0L Forest; 0L Grizzly Bears; 1L Forest",
        );
        exec(&mut g, "act 0; pay 1,2; chk zone 0=G0");
        answer_search(&mut g, &[3, 4, 5], Some(first));
        let expected = if first == 3 {
            reject_forged_search_found(&g, &[3, 4]);
            answer_search(&mut g, &[5], Some(5));
            "zone 3=B; tap 3=y; ctrl 3=0; zone 5=B; tap 5=y; ctrl 5=0; lib 0=2; shuffles 0=1; shuffles 1=0"
        } else {
            answer_search(&mut g, &[], None);
            "zone 4=B; tap 4=y; ctrl 4=0; lib 0=3; shuffles 0=1; shuffles 1=0"
        };
        exec(&mut g, "settle");
        check(&g, expected);
    }
}
