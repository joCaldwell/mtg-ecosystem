//! Last-known information reads after object moves (CR 400.2, 601.2h, 608.2h, 707.10).
use mtg_witness::{check, exec, record, run_cases, setup};

const FLING: &str = record!("24227761-b50e-4b9e-93a2-e82d053b3e3d");
const AETHER_MUTATION: &str = record!("6697fe5b-90ac-4321-aa2f-cdc6ec283cb4");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");

/// CR 601.2h, 608.2h, 707.10: Fling reads sacrificed creature's last-known power (under Anthem),
/// Twincast inherits the sacrificed LKI fact onto its copy, and Aether Mutation reads a bounced
/// creature's last-known mana value.
#[test]
fn moved_object_lki_reads_and_copied_sacrifice_fact() {
    run_cases(&[
        (
            "Fling deals sacrificed Bears' boosted 3 power",
            &[FLING],
            "any; seed=11; 0H Fling; 0B Grizzly Bears; 0B Glorious Anthem; 0B Mountain*2; libs Island*10",
            "cast 0; t p1; pay 3,4; pickc 1; settle",
            "zone 1=G0; life 1=37",
        ),
        (
            "Aether Mutation creates 6 Saprolings from bounced Dreadmaw's MV",
            &[AETHER_MUTATION],
            "any; seed=11; 0H Aether Mutation; 1B Colossal Dreadmaw; 0B Island; 0B Forest*4; libs Island*10",
            "play 0 t=1 pay=2,3,4,5,6 check",
            "zone 1=H1; tok 0=6",
        ),
    ]);

    // Twincast copies Fling: copy inherits the original's sacrificed LKI (power 3) with paid=None.
    let mut g = setup(
        &[FLING, TWINCAST],
        "any; seed=11; empty; 0H Fling; 0H Twincast; 0B Grizzly Bears; 0B Glorious Anthem; 0B Mountain*2; 0B Island*2",
    );
    exec(&mut g, "cast 0; t p1; pay 4,5; pickc 2; req; recover");
    let orig = g.state.rules.stack.last().unwrap();
    let (orig_id, orig_fact) = (orig.id, orig.sacrificed.clone().unwrap());
    assert_eq!(orig_fact.characteristics.power, Some(3.into()));
    exec(&mut g, "cast 1; t s0; pay 6,7; choice; pickp 0; req");
    let copy = g.state.rules.stack.last().unwrap();
    assert_ne!(copy.id, orig_id);
    assert!(copy.paid.is_none());
    assert_eq!(copy.sacrificed.as_ref(), Some(&orig_fact));
    exec(&mut g, "recover; settle");
    check(&g, "life 0=37; life 1=37");
}
