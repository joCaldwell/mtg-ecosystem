//! CR 202.3e, 401.4, 608.2g, 701.57a, 702.85, 716.3–4: cascade (hit/miss/adventure/chain) and discover.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record as r7, run, setup};
use std::collections::BTreeSet;

const BLOODBRAID_ELF: &str = r7!("3f0c9466-5ab9-4205-a84f-b4b27b5a678e");
const BITUMINOUS_BLAST: &str = r7!("d291d8f7-bb67-470c-8794-cd553c91e5cc");
const DARING_DISCOVERY: &str = r7!("a9564593-b5a6-4a83-be1e-2af8caf647d7");
const BRAZEN_BORROWER: &str = r7!("c7b044c3-3cfa-407e-bf20-2875e8e04b7b");
const ELF_BOARD: &str = "seed=17; 0H Bloodbraid Elf; 0B Mountain*2; 0B Forest*2";

fn lib(g: &Game) -> Vec<u32> {
    g.state.rules.libraries[&PlayerId(0)]
        .iter()
        .map(|c| c.0)
        .collect()
}

fn offer(g: &mut Game, fronts: &[u32], cast: Option<(u32, bool)>) -> u32 {
    exec(g, "choice; restore");
    let d = g.expect_decision(0, Reason::OptionalEffect);
    assert!(
        d.index(&Candidate::Flag {
            flag: Flag::Decline
        })
        .is_some()
    );
    let offered: Vec<_> = d
        .candidates
        .iter()
        .filter_map(|c| match c {
            Candidate::Action {
                action: Action::Cast { card },
            } => Some(*card),
            _ => None,
        })
        .collect();
    assert_eq!(
        offered,
        fronts.iter().map(|&i| g.obj(i)).collect::<Vec<_>>()
    );
    let cand = match cast {
        Some((i, true)) => Candidate::Action {
            action: Action::CastBackFace { card: g.obj(i) },
        },
        Some((i, false)) => Candidate::Action {
            action: Action::Cast { card: g.obj(i) },
        },
        None => Candidate::Flag {
            flag: Flag::Decline,
        },
    };
    d.index(&cand).unwrap()
}

#[test]
fn cascade_hit_miss_adventure_chain_and_discover_hand_bottoming() {
    // Cascade stops at lower-MV nonland (Bears), opens free payment, bottoms exiled cards randomly.
    let mut g = setup(
        &[BLOODBRAID_ELF],
        &format!(
            "{ELF_BOARD}; 0L Island; 0L Colossal Dreadmaw; 0L Bloodbraid Elf; 0L Grizzly Bears; 0L Lightning Bolt; libs Island*2"
        ),
    );
    exec(&mut g, "play 0 pay=1..=4 prio");
    let pick = offer(&mut g, &[8], Some((8, false)));
    check(&g, "zone 5=E; zone 6=E; zone 7=E; zone 8=E");
    assert_eq!(lib(&g), [9, 10, 11]);
    exec(&mut g, &format!("pick {pick}"));
    let (_, events) = g.advance_with_table_events(Budget::unlimited());
    for seat in events {
        let bottomed: Vec<_> = seat
            .iter()
            .filter_map(|event| match event {
                VisibleTableEvent::Moved {
                    from: Zone::Exile,
                    to: Zone::Library { .. },
                    previous,
                    successor: None,
                    ..
                } => previous.as_ref(),
                _ => None,
            })
            .collect();
        assert!(bottomed.len() == 3 && bottomed.is_sorted(), "{seat:?}");
    }
    exec(&mut g, "settle; chk zone 0=B; chk zone 8=B");
    let l = lib(&g);
    assert!(
        l[..3] == [9, 10, 11]
            && l[3..].iter().copied().collect::<BTreeSet<_>>() == BTreeSet::from([5, 6, 7])
    );

    // Cascade miss returns all exiled cards to library in random order.
    let g = run(
        &[BLOODBRAID_ELF],
        &format!("{ELF_BOARD}; 0L Colossal Dreadmaw; libs Island*2"),
        "play 0 pay=1..=4 check",
        "zone 0=B",
    );
    assert_eq!(
        lib(&g).into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([5, 6, 7])
    );

    // Cascade casts Adventure back face (Brazen Borrower -> Petty Theft).
    let mut g = setup(
        &[BLOODBRAID_ELF, BRAZEN_BORROWER],
        &format!("any; {ELF_BOARD}; 1B Grizzly Bears; 0L Brazen Borrower; libs Island*2"),
    );
    exec(&mut g, "play 0 pay=1..=4 prio");
    let adv = offer(&mut g, &[6], Some((6, true)));
    exec(&mut g, &format!("pick {adv}; t 5"));
    exec(&mut g, "settle; chk zone 0=B; chk zone 5=H1; chk zone 6=E");

    // Chained cascade: Bituminous Blast -> Bloodbraid Elf -> Lightning Bolt.
    let mut g = setup(
        &[BLOODBRAID_ELF, BITUMINOUS_BLAST],
        "seed=17; 0H Bituminous Blast; 0B Swamp; 0B Mountain*4; 1B Grizzly Bears; 0L Bloodbraid Elf; 0L Island; 0L Lightning Bolt; libs Island*2",
    );
    exec(&mut g, "play 0 t=6 pay=1..=5 prio");
    let elf = offer(&mut g, &[7], Some((7, false)));
    exec(&mut g, &format!("pick {elf}"));
    assert_eq!(lib(&g), [8, 9, 10, 11]);
    let bolt = offer(&mut g, &[9], Some((9, false)));
    exec(
        &mut g,
        &format!("chk zone 8=E; pick {bolt}; choice; req; chk reason=Targets; t p1"),
    );
    exec(
        &mut g,
        "settle; chk life 1=37; chk zone 6=G1; chk zone 7=B; chk zone 9=G0",
    );
    assert_eq!(lib(&g), [10, 11, 8]);

    // Discover: declining cast puts hit card in hand and bottoms the rest.
    let mut g = setup(
        &[DARING_DISCOVERY],
        "seed=17; 0H Daring Discovery; 0B Mountain; 0B Swamp*4; 1B Grizzly Bears; 0L Colossal Dreadmaw; 0L Island; 0L Grizzly Bears; 0L Lightning Bolt; libs Island*2",
    );
    exec(&mut g, "play 0 t=6 pay=1..=5 prio");
    offer(&mut g, &[9], None);
    exec(&mut g, "opt n; settle; chk zone 9=H0; chk zone 0=G0");
    let l = lib(&g);
    assert!(
        l[..3] == [10, 11, 12]
            && l[3..].iter().copied().collect::<BTreeSet<_>>() == BTreeSet::from([7, 8])
    );
}
