//! Target and selection operands: controller-qualified targets, self-bounce incarnation (CR 400.7),
//! commander return replacement (CR 903.9b), and announced-X distinct targets (CR 115.3).
//! CR 109.5, 115.1d, 115.3, 400.7, 601.2b-c, 603.3d, 608.2b, 903.9b.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

mod graveyard;
mod resolution_selections;
mod target_groups;

const BLOSSOMING_DEFENSE: &str = record!("5a851367-1c4a-4cc9-a9c3-3d2775986b4c");
const EXCLUSION_MAGE: &str = record!("fd28fe55-36cd-4242-8dd4-edb58fbb9895");
const BLINKING_SPIRIT: &str = record!("a26f6958-9bc8-46f8-8ca7-7f55098e1291");
const SELENIA: &str = record!("3db1ac09-e35a-4f50-97c4-f65dbc28daef");
const BY_FORCE: &str = record!("7ce950fb-e065-45d3-aeff-f8c475460754");

#[test]
fn controller_qualified_self_commander_and_x_targets() {
    // Blossoming Defense offers only own creature; grants +2/+2 and hexproof.
    let mut g = setup(
        &[BLOSSOMING_DEFENSE],
        "empty; 0H Blossoming Defense; 0B Forest; 0B Grizzly Bears; 1B Grizzly Bears",
    );
    exec(&mut g, "cast 0");
    let d = g.req();
    assert_eq!(d.objects_offered(), [g.obj(2)]);
    exec(&mut g, "t 2; pay 1; settle");
    check(&g, "pt 2=4/4; has_kw 2=hexproof; no_kw 3=hexproof");

    // Exclusion Mage ETB offers only opponent's creature (not own Bears, not self).
    let mut g = setup(
        &[EXCLUSION_MAGE],
        "empty; 0H Exclusion Mage; 0B Island*3; 0B Grizzly Bears; 1B Grizzly Bears",
    );
    exec(&mut g, "play 0 pay=1,2,3 prio; choice");
    assert_eq!(g.req().objects_offered(), [g.obj(5)]);
    exec(&mut g, "t 5; settle");
    check(&g, "zone 5=H1; zone 4=B");

    // Blinking Spirit: two {0} activations (no mana step); first bounces it, second is a no-op.
    let mut g = setup(&[BLINKING_SPIRIT], "0B Blinking Spirit; libs Plains*2");
    exec(&mut g, "act 0");
    assert_eq!(g.req().reason, Reason::Priority);
    exec(&mut g, "act 0");
    assert_eq!(g.req().reason, Reason::Priority);
    check(&g, "stack=2");
    exec(&mut g, "restore");
    while g.state.rules.stack.len() == 2 {
        Driver::pass(&mut g);
    }
    check(&g, "zone 0=H0; stack=1");
    exec(&mut g, "restore; settle");
    check(&g, "zone 0=H0");

    // Selenia commander self-bounce offers CommandZone vs Hand (CR 903.9b).
    for (flag, expected_zone) in [("cmd", "C0"), ("dest", "H0")] {
        let mut g = setup(&[SELENIA], "empty; 0B! Selenia, Dark Angel");
        exec(&mut g, "act 0; choice");
        assert!(matches!(
            &g.req().reason,
            Reason::CommanderReturn { destination, .. } if *destination == Zone::Hand { owner: PlayerId(0) }
        ));
        exec(&mut g, &format!("recover; flag {flag}; settle"));
        check(&g, &format!("life 0=38; zone 0={expected_zone}"));
    }

    // By Force: X bounded by legal artifact count (2), rejects duplicate targets, destroys both.
    let mut g = setup(
        &[BY_FORCE],
        "empty; 0H By Force; 0B Mountain*3; 1B Sol Ring; 0B Sol Ring",
    );
    exec(&mut g, "cast 0");
    let x = g.expect_decision(0, Reason::AnnounceX);
    assert!(matches!(&x.shape, Shape::Number { max: Some(m), .. } if *m == 2.into()));
    exec(&mut g, "x 2; recover");
    let d = g.req();
    let i0 = d.index(&Candidate::Object { object: g.obj(4) }).unwrap();
    assert!(
        g.respond(
            d.player,
            d.id,
            Answer::Pick {
                picks: vec![vec![i0, i0]]
            }
        )
        .is_err()
    );
    exec(&mut g, "t 4,5; pay 1,2,3; settle");
    check(&g, "zone 4=G1; zone 5=G0");
}
