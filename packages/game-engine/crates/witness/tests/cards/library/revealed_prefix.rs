//! CR 608.2c-d, 701.20a-b: public library prefix reveals.
use super::*;
use mtg_contracts::{
    Instruction,
    kir::{InspectSource, InspectVisibility, Node},
};

const GRISLY_SALVAGE: &str = record!("a89ebf63-63c9-42cd-98b4-ec852cd9b0a8");
const COILING_ORACLE: &str = record!("69fd4ddf-9ed8-4c56-bef3-9944daf05e4f");

fn revealed_count(raw: &str) -> u32 {
    let def = mtg_witness::lower(raw);
    let counts: Vec<_> = def
        .spell_programs()
        .chain(def.triggered.iter().map(|t| &t.program))
        .flat_map(|p| &p.instructions)
        .filter_map(|Instruction::Kernel { node, .. }| match node {
            Node::Inspect {
                source: InspectSource::LibraryTop { count, .. },
                visibility: InspectVisibility::Public,
                ..
            } => Some(*count),
            _ => None,
        })
        .collect();
    assert_eq!(counts.len(), 1);
    counts[0]
}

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
    assert_eq!(revealed_count(GRISLY_SALVAGE), 5);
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
    assert_eq!(revealed_count(COILING_ORACLE), 1);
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
