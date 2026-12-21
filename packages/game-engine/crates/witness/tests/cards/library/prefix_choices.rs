//! CR 401.4, 608.2c-d, 701.20a/e: prefix look/reveal choices and private top/bottom order.
use super::*;

const COLLECTED_COMPANY: &str = record!("0bbcb563-09b3-499d-a9cc-3a6d7501dd81");
const FORBIDDEN_ALCHEMY: &str = record!("66d65cda-e3d1-4a00-8ff3-c6d5ef0ab0c1");
const DIABOLIC_VISION: &str = record!("6b7b1a71-812d-4ff5-b38b-94d1cf634143");
const COURT_HUSSAR: &str = record!("74fedfc4-3eb7-4845-9d3e-9d5243a0062a");

#[test]
fn prefix_choice_table_scenarios() {
    run_cases(&[
        (
            "collected company filters mv<=3 and orders rest on bottom",
            &[COLLECTED_COMPANY],
            "profile=r4-library-witness; empty; 0H Collected Company; 0B Forest*4; 0L Grizzly Bears; 0L Colossal Dreadmaw; 0L Llanowar Elves; 0L Forest; 0L Storm Crow; 0L Lightning Bolt; 0L Island",
            "play 0 pay=1..=4 prio; choice; chk reason=0:ChooseInspected; chk offer_objs=5,7,9; chk offer_to=battlefield; chk offer_slot 0=0..2; chk private 0=6; recover; pickc 5,9; choice; chk reason=0:OrderLibraryBottom; chk private 0=4; recover; orderc 10,8,6,7; settle",
            "zone 5=B; zone 9=B; lib_order 0=11,10,8,6,7",
        ),
        (
            "court hussar trigger order then bottom order",
            &[COURT_HUSSAR],
            "profile=r4-library-witness; empty; 0H Court Hussar; 0B Island*3; 0L Forest; 0L Grizzly Bears; 0L Lightning Bolt; 0L Island",
            "play 0 pay=1..=3 prio; choice; chk reason=0:OrderTriggers; chk offer_count=2; order 0,1; choice; chk reason=0:ChooseInspected; chk offer_count=3; chk offer_slot 0=1..1; chk private 0=3; pickc 5; choice; chk reason=0:OrderLibraryBottom; orderc 4,6; settle",
            "zone 5=H0; lib_order 0=7,4,6",
        ),
    ]);
}

#[test]
fn forbidden_alchemy_and_diabolic_vision_hide_private_choices() {
    let mut g = setup(
        &[FORBIDDEN_ALCHEMY],
        "profile=r4-library-witness; empty; 0H Forbidden Alchemy; 0B Island*3; 0L Forest; 0L Grizzly Bears; 0L Storm Crow; 0L Lightning Bolt; 0L Island",
    );
    exec(
        &mut g,
        "play 0 pay=1..=3 prio; choice; chk reason=0:ChooseInspected; chk offer_count=4; chk offer_to=hand; chk private 0=4; recover",
    );
    assert!((1..4).all(|s| g.observe_seat(s).view.known_searched_hand.is_empty()));
    exec(
        &mut g,
        "pickc 5; settle; chk zone 5=H0; chk zone 4=G0; chk zone 6=G0; chk zone 7=G0; chk lib_order 0=8",
    );

    let mut vis = Vec::new();
    for order in ["3,5,6,7", "7,6,5,3"] {
        let mut g = setup(
            &[DIABOLIC_VISION],
            "profile=r4-library-witness; empty; 0H Diabolic Vision; 0B Island; 0B Swamp; 0L Forest; 0L Grizzly Bears; 0L Storm Crow; 0L Lightning Bolt; 0L Plains; 0L Island",
        );
        exec(
            &mut g,
            &format!(
                "play 0 pay=1,2 prio; choice; pickc 4; choice; chk reason=0:OrderLibraryTop; chk private 0=4; orderc {order}; settle"
            ),
        );
        check(&g, &format!("lib_order 0={order},8"));
        vis.push((1..4).map(|s| g.observe_seat(s)).collect::<Vec<_>>());
    }
    assert_eq!(vis[0], vis[1], "Diabolic Vision leaked top order");
}
