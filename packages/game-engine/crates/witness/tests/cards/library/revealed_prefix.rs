//! CR 608.2c-d, 701.20a-b: public library prefix reveals.
use super::*;

const GRISLY_SALVAGE: &str = record!("a89ebf63-63c9-42cd-98b4-ec852cd9b0a8");
const COILING_ORACLE: &str = record!("69fd4ddf-9ed8-4c56-bef3-9944daf05e4f");

fn known_prefix(g: &Game, seat: u8) -> Vec<(u32, String)> {
    let mut known: Vec<_> = g
        .observe_seat(seat)
        .view
        .known_library_positions
        .into_iter()
        .map(|p| {
            assert_eq!(p.library_owner, PlayerId(0));
            (p.position, p.oracle_id)
        })
        .collect();
    known.sort();
    known
}

#[test]
fn grisly_salvage_reveals_publicly_and_mills_the_rest() {
    let prefix: Vec<_> = (1..)
        .zip(
            [
                "Grizzly Bears",
                "Island",
                "Lightning Bolt",
                "Forest",
                "Sol Ring",
            ]
            .map(identity),
        )
        .collect();
    let mut waits = vec![];
    for (hidden, take) in [
        ("Lightning Bolt", true),
        ("Plains", true),
        ("Lightning Bolt", false),
    ] {
        let mut g = setup(
            &[GRISLY_SALVAGE],
            &format!(
                "profile=r4-library-witness; empty; 0H Grisly Salvage; 0B Swamp; 0B Forest; 0L Grizzly Bears; 0L Island; 0L Lightning Bolt; 0L Forest; 0L Sol Ring; 0L {hidden}; 1L Forest"
            ),
        );
        let original = library(&g, 0);
        exec(&mut g, "cast 0; pay 1,2");
        let mut offers = 0;
        loop {
            exec(&mut g, "choice; chk reason=0:OptionalEffect; recover");
            for s in 0..2 {
                assert_eq!(known_prefix(&g, s), prefix);
                assert_eq!(g.observe_seat(s).decision.is_some(), s == 0);
            }
            let accept = take && offers == 0;
            offers += 1;
            exec(&mut g, if accept { "opt y" } else { "opt n" });
            if accept || g.req().reason == Reason::Priority {
                break;
            }
        }
        assert_eq!(offers, if take { 1 } else { 3 });
        waits.push((g.observe_seat(0), g.observe_seat(1)));
        exec(&mut g, "settle");
        check(&g, if take { "zone 3=H0" } else { "zone 3=G0" });
        check(
            &g,
            "zone 4=G0; zone 5=G0; zone 6=G0; zone 7=G0; shuffles 0=0",
        );
        assert_eq!(library(&g, 0), original[5..]);
    }
    assert!(waits[0] == waits[1], "card below prefix leaked");
}

#[test]
fn coiling_oracle_reveals_a_land_or_nonland_or_skips_an_empty_library() {
    run_cases(&[
        (
            "land to battlefield",
            &[COILING_ORACLE],
            "profile=top-card-otherwise; empty; 0H Coiling Oracle; 0B Forest; 0B Island; 0L Plains; 1L Forest",
            "cast 0; pay 1,2; settle",
            "zone 3=B; lib 0=0; lib 1=1",
        ),
        (
            "nonland to hand",
            &[COILING_ORACLE],
            "profile=top-card-otherwise; empty; 0H Coiling Oracle; 0B Forest; 0B Island; 0L Grizzly Bears; 1L Forest",
            "cast 0; pay 1,2; settle",
            "zone 3=H0; lib 0=0; lib 1=1",
        ),
        (
            "empty library skipped",
            &[COILING_ORACLE],
            "profile=top-card-otherwise; empty; 0H Coiling Oracle; 0B Forest; 0B Island; 1L Forest",
            "cast 0; pay 1,2; settle",
            "zone 0=B; zone 1=B; zone 2=B; lib 0=0; lib 1=1",
        ),
    ]);
}

const FACT_OR_FICTION: &str = record!("437b2dab-15e0-4b9a-a204-58622d37a3b3");
const STEAM_AUGURY: &str = record!("0aa556a6-66aa-42f1-ba41-0001e10c20a4");

#[test]
fn public_piles_include_the_empty_complement() {
    run_cases(&[(
        "controller separates, opponent chooses the empty pile",
        &[STEAM_AUGURY],
        "empty; 0H Steam Augury; 0B Island*3; 0B Mountain; 0L Grizzly Bears; 0L Island; 0L Lightning Bolt; 0L Forest; 0L Sol Ring; 1L Plains",
        "cast 0; pay 1..=4; choice; chk reason=0:ChooseInspected; pickc 5..=9; choice; pickp 1; choice; chk reason=1:ChooseValue; pick 1; settle",
        "zone 5=G0; zone 6=G0; zone 7=G0; zone 8=G0; zone 9=G0",
    )]);
}

/// CR 701.20a, 701.20e: a card shown as it moves into a hand is named for the
/// seats that saw it.
#[test]
fn a_card_shown_as_it_moves_to_a_hand_is_named_for_the_seats_that_saw_it() {
    for (card, board, script, end, named) in [
        (
            FACT_OR_FICTION,
            "empty; 0H Fact or Fiction; 0B Island*4; 0L Grizzly Bears; 0L Island; 0L Lightning Bolt; 0L Forest; 0L Sol Ring; 1L Plains",
            "cast 0; pay 1..=4; choice; pickp 1; choice; chk reason=1:ChooseInspected; chk known 0=0/0:1,0:2,0:3,0:4,0:5; chk known 1=0/0:1,0:2,0:3,0:4,0:5; chk known 2=0/0:1,0:2,0:3,0:4,0:5; chk known 3=0/0:1,0:2,0:3,0:4,0:5; pickc 5,9; choice; chk reason=0:ChooseValue; recover; pick 1; settle",
            "zone 5=G0; zone 6=H0; zone 7=H0; zone 8=H0; zone 9=G0",
            &["Island", "Lightning Bolt", "Forest"][..],
        ),
        (
            STOCK_UP,
            "empty; 0H Stock Up; 0B Island*3; 0L Forest*5; 1L Plains",
            "cast 0; pay 1..=3; choice; pickc 5,4; choice; orderc 8,7,6; settle",
            "zone 4=H0; zone 5=H0; lib 0=3",
            &[],
        ),
    ] {
        let mut g = setup(&[card], board);
        let [_, mut seen, ..] = g.capture_moves(|g| exec(g, script));
        check(&g, end);
        seen.retain(|m| matches!(m.1, Zone::Hand { .. } | Zone::Library { .. }));
        let owner = PlayerId(0);
        let (from, to) = (Zone::Library { owner }, Zone::Hand { owner });
        let want = named
            .iter()
            .map(|n| (from, to, false, false, Some(identity(n))));
        assert!(seen.iter().cloned().eq(want), "{seen:?}");
    }
}
