//! CR 101.4, 102.2, 400.2/7, 601.2c, 608.2b-f/n, 701.9/20/23/24b: discard, mill, self-exile, ponder.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const BURGLAR_RAT: &str = record!("2f807301-37df-4724-871a-08e3512b07b3");
const CALAMITYS_WAKE: &str = record!("a6436330-f35a-4d31-9230-03e0c62f9e7e");
const CAREFUL_STUDY: &str = record!("32e9aa23-fc0a-4b82-82f9-1659c304428c");
const ETERNAL_WITNESS: &str = record!("30b24e8e-3b0e-4d8e-90f3-f66eb7c1858c");
const FLOOD_OF_RECOLLECTION: &str = record!("02393093-e970-40a0-848b-9cd758450cbb");
const GORGING_VULTURE: &str = record!("67330f45-d08c-4fe2-8ae3-8d18939c512a");
const HYMN: &str = record!("992d9a72-d34d-47d7-96fb-37f0efb515ef");
const SMALLPOX: &str = record!("7bd22c98-0782-447f-a5fa-4281585a3eab");
const TALON_GATES: &str = record!("8c45bf9d-a017-43bf-9e32-67810a8a217b");
const TREASURED_FIND: &str = record!("e99d6c5c-b029-4cd1-bd7a-6f8ea91eb4a7");
const PONDER: &str = record!("02090581-61aa-4348-ad57-451be8ee91c2");

fn assert_hidden(g: &Game, viewer: u8, zone: Zone) {
    let o = g.observe_seat(viewer);
    assert!(o.decision.is_none() && !o.view.objects.iter().any(|r| r.zone == zone));
}

#[test]
fn card_movement_eternal_witness_self_exile_and_ponder_scenarios() {
    let exile_cards = &[TREASURED_FIND, CALAMITYS_WAKE, FLOOD_OF_RECOLLECTION];
    let exile_board = "any; profile=r4-card-movement; seed=29; empty; 0H Treasured Find; 0B Swamp; 0B Forest; 0H Calamity's Wake; 0B Plains*2; 0H Flood of Recollection; 0B Island*2; 0G Lightning Bolt; 1G Grizzly Bears";
    run_cases(&[
        (
            "eternal witness accept moves target with new incarnation",
            &[ETERNAL_WITNESS],
            "any; profile=r4-card-movement; seed=29; 0H Eternal Witness; 0B Forest*3; 0G Grizzly Bears; 1G Island; empty",
            "cast 0; pay 1..=3; choice; chk reason=Targets; chk offer_objs=4; t 4; choice; chk reason=0:OptionalEffect; opt y; settle",
            "zone 4=H0; inc 4=1",
        ),
        (
            "eternal witness decline leaves target untouched",
            &[ETERNAL_WITNESS],
            "any; profile=r4-card-movement; seed=29; 0H Eternal Witness; 0B Forest*3; 0G Grizzly Bears; 1G Island; empty",
            "cast 0; pay 1..=3; choice; chk offer_objs=4; t 4; choice; chk reason=0:OptionalEffect; opt n; settle",
            "zone 4=G0; inc 4=0",
        ),
        (
            "treasured find self-exiles",
            exile_cards,
            exile_board,
            "play 0 t=9 pay=1,2 check",
            "zone 0=E; zone 9=H0",
        ),
        (
            // CR 113.6m: a hand ability puts its own card onto the battlefield.
            "talon gates puts itself from hand onto the battlefield",
            &[TALON_GATES],
            "any; profile=r4-card-movement; seed=29; 0H Talon Gates of Madara; 0B Plains*4; empty",
            "use 0.0 pay=1..=4 prio; choice; chk reason=Targets",
            "zone 0=B",
        ),
        (
            "calamitys wake exiles graveyards and self",
            exile_cards,
            exile_board,
            "play 3 pay=4,5 check",
            "zone 3=E; zone 9=E; zone 10=E",
        ),
        (
            "exiled target causes spell to fizzle to graveyard",
            exile_cards,
            exile_board,
            "play 0 t=9 pay=1,2 prio; play 3 pay=4,5 check",
            "zone 3=E; zone 9=E; zone 0=G0",
        ),
    ]);

    // Careful Study draws before private discard; Ponder orders top 3 unseen before optional shuffle.
    let mut g = setup(
        &[CAREFUL_STUDY],
        "any; profile=r4-card-movement; seed=29; 0H Careful Study; 0B Island; 0L Forest; 0L Swamp; empty",
    );
    exec(
        &mut g,
        "cast 0; pay 1; choice; chk reason=0:ResolveDiscard; chk offer_objs=2,3; recover",
    );
    assert_hidden(&g, 1, Zone::Hand { owner: PlayerId(0) });
    let mut g = restore_snapshot(&g, &g.snapshot().unwrap());
    exec(&mut g, "pick 0,1; settle; chk zone 2=G0; chk zone 3=G0");

    let mut g = setup(
        &[PONDER],
        "any; profile=r4-card-movement; seed=29; unstarted; 0H Ponder; 0B Island; 0L Plains; 0L Forest; 0L Swamp; 0L Island; 1L Forest; empty",
    );
    exec(
        &mut g,
        "cast 0; pay 1; choice; chk reason=OrderLibraryTop; recover",
    );
    assert_hidden(&g, 1, Zone::Library { owner: PlayerId(0) });
    exec(
        &mut g,
        "order 2,0,1; choice; chk reason=OptionalEffect; opt n; settle; chk zone 4=H0",
    );
}

#[test]
fn group_discard_smallpox_random_hymn_and_short_library_mill() {
    // Burglar Rat: APNAP discard choices stay private until simultaneous commit; empty hand skipped.
    let mut a = setup(
        &[BURGLAR_RAT],
        "any; profile=r4-card-movement; seed=29; 0H Burglar Rat; 0B Swamp*2; 1H Forest; 1H Plains; 2H Island; empty",
    );
    exec(
        &mut a,
        "cast 0; pay 1,2; choice; chk reason=1:ResolveDiscard",
    );
    let mut b = a.fork();
    exec(
        &mut a,
        "pickc 3; choice; chk reason=2:ResolveDiscard; chk zone 3=H1",
    );
    exec(
        &mut b,
        "pickc 4; choice; chk reason=2:ResolveDiscard; chk zone 4=H1",
    );
    assert!(
        [0, 2, 3]
            .into_iter()
            .all(|s| a.observe_seat(s) == b.observe_seat(s))
    );
    assert_hidden(&a, 3, Zone::Hand { owner: PlayerId(1) });
    exec(
        &mut a,
        "recover; pickc 5; settle; chk zone 5=G2; chk zone 3=G1",
    );
    exec(
        &mut b,
        "recover; pickc 5; settle; chk zone 5=G2; chk zone 4=G1",
    );

    // Smallpox: finishes discard, then creature sac, then land sac across all 4 seats in turn.
    let mut g = setup(
        &[SMALLPOX],
        "any; profile=r4-card-movement; seed=29; empty; 0H Smallpox; 0B Swamp*2; 0H Forest; 0B Grizzly Bears; 0B Island; 1H Forest; 1B Grizzly Bears; 1B Island; 2H Forest; 2B Grizzly Bears; 2B Island; 3H Forest; 3B Grizzly Bears; 3B Island",
    );
    exec(&mut g, "cast 0; pay 1,2");
    for act in 0..3u32 {
        for seat in 0..4u8 {
            let d = g.next_choice();
            assert_eq!(d.player, PlayerId(seat));
            match (act, &d.reason) {
                (0, Reason::ResolveDiscard) => {}
                (1 | 2, Reason::ForcedSacrifice) => {
                    check(&g, &format!("choosing 0={seat},{seat},{seat}"))
                }
                _ => panic!("unexpected {d:?}"),
            }
            for cs in 0..4u32 {
                let (disc, creat) = (3 + cs * 3, 4 + cs * 3);
                check(
                    &g,
                    &format!(
                        "zone {disc}={}{cs}; zone {creat}={}",
                        if act == 0 { 'H' } else { 'G' },
                        if act < 2 {
                            "B".into()
                        } else {
                            format!("G{cs}")
                        }
                    ),
                );
            }
            assert_recoverable_pending(&g);
            exec(&mut g, &format!("pickc {}", 3 + u32::from(seat) * 3 + act));
        }
    }
    exec(
        &mut g,
        "settle; chk zone 5=G0; chk zone 8=G1; chk zone 11=G2; chk zone 14=G3",
    );

    // Hymn to Tourach: deterministic random discard of 2 distinct cards.
    let mut g = setup(
        &[HYMN],
        "any; profile=r4-card-movement; seed=29; 0H Hymn to Tourach; 0B Swamp*2; 1H Forest; 1H Island; 1H Plains; empty",
    );
    exec(&mut g, "cast 0; t p1; pay 1,2");
    let mut dup = g.fork();
    exec(&mut dup, "settle");
    exec(&mut g, "settle");
    let zones: Vec<_> = (3..6).map(|i| g.card_zone(i)).collect();
    assert!(
        zones
            .iter()
            .filter(|z| **z == Some(Zone::Graveyard { owner: PlayerId(1) }))
            .count()
            == 2
            && zones
                .iter()
                .filter(|z| **z == Some(Zone::Hand { owner: PlayerId(1) }))
                .count()
                == 1
            && zones == (3..6).map(|i| dup.card_zone(i)).collect::<Vec<_>>()
    );

    // Gorging Vulture: short library mills 2, gains 1 life for 1 creature, publishes Mill + Life facets.
    let mut g = setup(
        &[GORGING_VULTURE],
        "any; profile=r4-card-movement; seed=29; unstarted; 0H Gorging Vulture; 0B Swamp*3; 0L Forest; 0L Grizzly Bears; empty",
    );
    let before = g.life(0);
    g.actual_journal = Some(Box::default());
    exec(
        &mut g,
        "play 0 pay=1..=3 prio; settle; chk zone 4=G0; chk zone 5=G0; chk life 0=41; recover",
    );
    let j = g.actual_journal.take().unwrap();
    let mill = j
        .actuals
        .iter()
        .find(|m| {
            matches!(
                m.facet(FacetKind::Mill),
                Some(Facet::Mill {
                    player: PlayerId(0),
                    count: 2
                })
            )
        })
        .unwrap();
    assert_eq!(
        j.actuals
            .iter()
            .filter(|o| o.group == mill.group && o.zone_change().is_some())
            .count(),
        2
    );
    assert!(j.actuals.iter().any(|m| matches!(m.facet(FacetKind::Life), Some(Facet::Life(c)) if c.player == PlayerId(0) && c.previous == before && c.current == 41.into())));
}
