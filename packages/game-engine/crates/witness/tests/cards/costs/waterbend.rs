//! CR 701.67: artifacts and creatures tap for the generic mana of a waterbend cost, and for no other.
use super::*;
use mtg_core::mana_advice::{PaymentAdvice, payment_advice};

const WHIP: &str = record!("2015f455-988e-444c-93df-23fab179ef87");
const FLEXIBLE: &str = record!("8cf88fa8-2f47-4125-a59d-9c2b2d4765a7");
const RESTORATION: &str = record!("285046f6-b3c4-4eb7-8712-9dffebabc762");
const YUE: &str = record!("961f1883-2f97-4249-90f9-416279d7a9dd");
const CONTROL: &str = record!("cd0d7141-46d2-4aa3-bc77-6b3b4513803e");
const SCHEME: &str = record!("c4660b3c-a234-4a3e-83e7-e2fa9d556685");
const DARKEST_HOUR: &str = record!("5667376e-e59c-4b17-b096-5d92cdfe3db1");
const SPHERE: &str = record!("09c96077-3804-4f12-a613-5bebc5e0413f");

#[test]
fn taps_pay_a_waterbend_cost() {
    run_cases(&[
        (
            "an ability, tapping its own source and an artifact",
            &[FLEXIBLE],
            "any; 0B Flexible Waterbender; 0B Darksteel Relic; 0B Grizzly Bears",
            "act 0; reserve 0,1,2; finish; chk receipt 0=waterbend:Flexible Waterbender|waterbend:Darksteel Relic|waterbend:Grizzly Bears; settle; recover",
            "pt 0=5/2; tap 0=y; tap 1=y; tap 2=y",
        ),
        (
            "an announced X counts",
            &[RESTORATION],
            "any; 0H Waterbender's Restoration; 0B Grizzly Bears*2; 0B Island*2",
            "cast 0; x 2; t 1,2; reserve 1,2; pay 3,4; settle",
            "zone 1=E; zone 2=E",
        ),
        (
            "a borrowed creature leaves with its owner, and the taps are asked again",
            &[FLEXIBLE, CONTROL],
            "any; 0B Flexible Waterbender; 0H Control Magic; 0B Island*4; 1B Grizzly Bears; 0B Grizzly Bears; 0B Darksteel Relic",
            "cast 1; t 6; pay 2..=5; settle; act 0; reserve 6,7,8; req; concede 1; req; recover; reserve 0,7,8; finish; settle",
            "pt 0=5/2; tap 0=y; tap 7=y; tap 8=y",
        ),
        (
            "and once a mana ability has asked its color, if it was asking when the owner left",
            &[FLEXIBLE, CONTROL],
            "any; 0B Flexible Waterbender; 0H Control Magic; 0B Island*4; 1B Grizzly Bears; 0B Grizzly Bears; 0B Darksteel Relic; 0B Gilded Lotus",
            "cast 1; t 6; pay 2..=5; settle; act 0; reserve 6,7,8; mana 9; req; concede 1; recover; col U; recover; reserve 0,7,8; finish; settle",
            "pt 0=5/2; tap 0=y; tap 7=y; tap 8=y; mana 0=U:3",
        ),
        (
            "creatures stop being black with a player who left, and the taps are asked again",
            &[SCHEME, DARKEST_HOUR],
            "any; 0H Lethal Scheme; 0B Grizzly Bears*4; 1B Darkest Hour; 2B Grizzly Bears; 0B Swamp*2",
            "cast 0; t 6; reserve 1,2,3,4; req; concede 1; req; recover; reserve 1,2; pay 7,8; req; recover",
            "tap 1=y; tap 2=y; tap 3=n; tap 8=y",
        ),
    ]);

    // CR 118.3: the source tapped for {T} can't also tap for the mana.
    let mut g = setup(&[YUE], "any; 0B Yue, the Moon Spirit; 0B Grizzly Bears*5");
    exec(&mut g, "act 0");
    assert_eq!(waterbend(&g.req()), (5, 5));
}

/// How many more taps the waterbend cost takes, and how many permanents are offered.
fn waterbend(d: &Decision<Rules>) -> (u32, usize) {
    let Shape::Pay {
        step:
            PayStep::Produce {
                waterbend,
                tap_payers,
                ..
            },
        ..
    } = &d.shape
    else {
        panic!("{d:?}")
    };
    (waterbend.unwrap(), tap_payers.len())
}

#[test]
fn other_generic_mana_takes_no_waterbend_tap() {
    // The {1} of Sphere of Resistance joins the {5} of Water Whip, and must be paid with mana.
    let board = "any; 0H Water Whip; 0B Grizzly Bears*6; 0B Island*2; 1B Sphere of Resistance";
    let mut g = setup(&[WHIP, SPHERE], board);
    exec(&mut g, "cast 0; t 1,2; req; chk cost=6+U,U");
    let view = g.observe_seat(0);
    assert_eq!(payment_advice(&g.prepared.catalog, &view), None);
    let d = g.req();
    let picks = (d.candidates.iter().enumerate())
        .filter(|(_, c)| matches!(c, Candidate::Object { .. }))
        .map(|(i, _)| TapPick {
            candidate: i as u32,
            pay: None,
        })
        .collect::<Vec<_>>();
    assert_eq!(picks.len(), 6);
    assert!(d.shape.assign_taps(&picks).is_err());
    exec(&mut g, "reserve 1,2,3,4,5; req; recover");
    assert_eq!(waterbend(&g.req()), (0, 5));

    let mut g = setup(&[WHIP, SPHERE], &format!("{board}; 0B Island"));
    exec(&mut g, "cast 0; t 1,2; req");
    let view = g.observe_seat(0);
    let Some(PaymentAdvice::Plan {
        activations, taps, ..
    }) = payment_advice(&g.prepared.catalog, &view)
    else {
        panic!("no plan")
    };
    assert_eq!((activations.len(), taps.len()), (3, 5));
}
