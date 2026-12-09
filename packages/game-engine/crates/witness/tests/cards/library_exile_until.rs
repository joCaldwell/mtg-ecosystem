//! Cascade and discover (CR 202.3e, 401.4, 608.2g, 701.57a, 702.85, 716.3–4).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_witness::{check, exec, run, setup};

use mtg_core::testkit::*;
use mtg_witness::record as r7;
use std::collections::BTreeSet;

const BLOODBRAID_ELF: &str = r7!("3f0c9466-5ab9-4205-a84f-b4b27b5a678e");
const BITUMINOUS_BLAST: &str = r7!("d291d8f7-bb67-470c-8794-cd553c91e5cc");
const DARING_DISCOVERY: &str = r7!("a9564593-b5a6-4a83-be1e-2af8caf647d7");
const BRAZEN_BORROWER: &str = r7!("c7b044c3-3cfa-407e-bf20-2875e8e04b7b");

const P0: PlayerId = PlayerId(0);
const ELF_BOARD: &str = "seed=17; 0H Bloodbraid Elf; 0B Mountain*2; 0B Forest*2";

fn library(g: &Game, player: PlayerId) -> Vec<u32> {
    g.state.rules.libraries[&player]
        .iter()
        .map(|card| card.0)
        .collect()
}

/// Verify the exact front-face options and return the index of a requested cast.
fn offer(g: &mut Game, fronts: &[u32], cast: Option<(u32, bool)>) -> u32 {
    exec(g, "choice; restore");
    let d = g.expect_decision(0, Reason::OptionalEffect);
    let decline = Candidate::Flag {
        flag: Flag::Decline,
    };
    assert!(d.index(&decline).is_some());
    let offered = d
        .candidates
        .iter()
        .filter_map(|candidate| match candidate {
            Candidate::Action {
                action: Action::Cast { card },
            } => Some(*card),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        offered,
        fronts.iter().map(|&id| g.obj(id)).collect::<Vec<_>>()
    );
    let candidate = match cast {
        Some((id, true)) => Candidate::Action {
            action: Action::CastBackFace { card: g.obj(id) },
        },
        Some((id, false)) => Candidate::Action {
            action: Action::Cast { card: g.obj(id) },
        },
        None => decline,
    };
    d.index(&candidate).unwrap()
}

/// CR 601.2g-h: the payment step still opens, for a total cost of zero.
fn free(g: &mut Game) {
    let d = Driver::request(g, 1);
    assert_eq!(d.reason, Reason::Mana { source: None }, "{d:?}");
    let Shape::Pay { cost, .. } = &d.shape else {
        panic!("{d:?}");
    };
    assert!(
        cost.generic == Quantity::zero() && cost.colored.is_empty(),
        "{cost:?}"
    );
    exec(g, "pay -");
}

#[test]
fn cascade_stops_only_at_a_lower_value_nonland() {
    let mut g = setup(
        &[BLOODBRAID_ELF],
        &format!(
            "{ELF_BOARD}; 0L Island; \
        0L Colossal Dreadmaw; 0L Bloodbraid Elf; 0L Grizzly Bears; 0L Lightning Bolt; libs Island*2"
        ),
    );
    exec(&mut g, "play 0 pay=1,2,3,4 prio");
    let cast = offer(&mut g, &[8], Some((8, false)));
    check(&g, "zone 5=E; zone 6=E; zone 7=E; zone 8=E");
    assert_eq!(library(&g, P0), [9, 10, 11]);
    exec(&mut g, &format!("pick {cast}"));
    free(&mut g);
    exec(&mut g, "settle");
    check(&g, "zone 0=B; zone 8=B");
    let ordered = library(&g, P0);
    assert_eq!(ordered[..3], [9, 10, 11]);
    assert_eq!(
        ordered[3..].iter().copied().collect::<BTreeSet<_>>(),
        BTreeSet::from([5, 6, 7])
    );

    let g = run(
        &[BLOODBRAID_ELF],
        &format!("{ELF_BOARD}; 0L Colossal Dreadmaw; libs Island*2"),
        "play 0 pay=1,2,3,4 check",
        "zone 0=B",
    );
    assert_eq!(
        library(&g, P0).into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([5, 6, 7])
    );
}

#[test]
fn cascade_can_cast_an_adventure_or_another_cascade_spell() {
    let mut g = setup(
        &[BLOODBRAID_ELF, BRAZEN_BORROWER],
        &format!("any; {ELF_BOARD}; 1B Grizzly Bears; 0L Brazen Borrower; libs Island*2"),
    );
    exec(&mut g, "play 0 pay=1,2,3,4 prio");
    let adventure = offer(&mut g, &[6], Some((6, true)));
    exec(&mut g, &format!("pick {adventure}; t 5"));
    free(&mut g);
    exec(&mut g, "settle");
    check(&g, "zone 0=B; zone 5=H1; zone 6=E");

    let mut g = setup(
        &[BLOODBRAID_ELF, BITUMINOUS_BLAST],
        "seed=17; 0H Bituminous Blast; 0B Swamp; 0B Mountain*4; 1B Grizzly Bears; \
         0L Bloodbraid Elf; 0L Island; 0L Lightning Bolt; libs Island*2",
    );
    exec(&mut g, "play 0 t=6 pay=1,2,3,4,5 prio");
    let elf = offer(&mut g, &[7], Some((7, false)));
    exec(&mut g, &format!("pick {elf}"));
    free(&mut g);
    assert_eq!(library(&g, P0), [8, 9, 10, 11]);
    let bolt = offer(&mut g, &[9], Some((9, false)));
    check(&g, "zone 8=E");
    exec(&mut g, &format!("pick {bolt}; choice"));
    assert!(matches!(g.req().reason, Reason::Targets { .. }));
    exec(&mut g, "t p1");
    free(&mut g);
    exec(&mut g, "settle");
    check(&g, "life 1=37; zone 6=G1; zone 7=B; zone 9=G0");
    assert_eq!(library(&g, P0), [10, 11, 8]);
}

#[test]
fn discover_puts_an_uncast_card_into_hand_and_bottoms_the_rest() {
    let mut g = setup(
        &[DARING_DISCOVERY],
        "seed=17; 0H Daring Discovery; 0B Mountain; 0B Swamp*4; 1B Grizzly Bears; \
         0L Colossal Dreadmaw; 0L Island; 0L Grizzly Bears; 0L Lightning Bolt; libs Island*2",
    );
    exec(&mut g, "play 0 t=6 pay=1,2,3,4,5 prio");
    offer(&mut g, &[9], None);
    exec(&mut g, "opt n; settle");
    check(&g, "zone 9=H0; zone 0=G0");
    let ordered = library(&g, P0);
    assert_eq!(ordered[..3], [10, 11, 12]);
    assert_eq!(
        ordered[3..].iter().copied().collect::<BTreeSet<_>>(),
        BTreeSet::from([7, 8])
    );
}
