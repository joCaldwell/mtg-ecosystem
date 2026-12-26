//! CR 101.4, 102.2, 400.2/7, 601.2c, 608.2b-f/n, 701.9/20/23/24b: discard, mill, self-exile, ponder.
use super::move_replacements::RIP;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const BURGLAR_RAT: &str = record!("2f807301-37df-4724-871a-08e3512b07b3");
const CALAMITYS_WAKE: &str = record!("a6436330-f35a-4d31-9230-03e0c62f9e7e");
const CAREFUL_STUDY: &str = record!("32e9aa23-fc0a-4b82-82f9-1659c304428c");
const ETERNAL_WITNESS: &str = record!("30b24e8e-3b0e-4d8e-90f3-f66eb7c1858c");
const FLOOD_OF_RECOLLECTION: &str = record!("02393093-e970-40a0-848b-9cd758450cbb");
const FRACTURED_SANITY: &str = record!("cf32524e-0df9-4af8-9371-84feeb0a86c6");
const GORGING_VULTURE: &str = record!("67330f45-d08c-4fe2-8ae3-8d18939c512a");
const HYMN: &str = record!("992d9a72-d34d-47d7-96fb-37f0efb515ef");
const SMALLPOX: &str = record!("7bd22c98-0782-447f-a5fa-4281585a3eab");
const TALON_GATES: &str = record!("8c45bf9d-a017-43bf-9e32-67810a8a217b");
const THRILLING_DISCOVERY: &str = record!("c5f5a234-c751-4976-a3e1-fbd52b3255c9");
const TREASURED_FIND: &str = record!("e99d6c5c-b029-4cd1-bd7a-6f8ea91eb4a7");
const PONDER: &str = record!("02090581-61aa-4348-ad57-451be8ee91c2");
const DREAMTAIL_HERON: &str = record!("1cadb1e1-19b6-4ce5-8eb5-7851cec7dfa3");
const INSATIABLE_HEMOPHAGE: &str = record!("46bfdcec-7cdc-413e-aa77-ed98b64f147b");
const TIME_EBB: &str = record!("30cc8f7b-3c28-40f5-8f8f-157e8212280b");
const LOST_TO_LEGEND: &str = record!("a92edf30-6c7f-481c-855e-2a7dc4963ea7");
const FRODO: &str = record!("58ee8c10-7be8-4889-944d-13cae0a4166d");
const SAM: &str = record!("2837be10-23ad-49d2-943e-b1e00edbbbd9");
const HAUNTED_DEAD: &str = record!("03259490-a789-4f96-8c5b-b410425bdd02");
const COMMAND_BEACON: &str = record!("7e8c2a18-e404-40ff-a9e0-ec3eeb6d576e");
const LEADERSHIP_VACUUM: &str = record!("5f9dd005-1648-451e-b888-69ef81331c95");
const FORCED_LANDING: &str = record!("a787b18d-d33f-41ea-a0f8-f05e272d06eb");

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
            "CR 611.2e: the returned creature has flying at the entry event",
            &[
                record!(witness_only "27400927-9aba-4fb3-90c4-490d01969e60"),
                record!(witness_only "64e0c580-0e55-4f42-8594-11ccb584d633"),
            ],
            "any; 0B Valkyrie's Call; 0B Waterkin Shaman; 0B Grizzly Bears; 0H Murder; 0B Swamp*3; libs Forest*12",
            "play 3 t=2 pay=4..=6",
            "pt 2=3/3; kw 2=flying; pt 1=3/2",
        ),
        (
            "CR 701.48a: the first draw is available to discard after recovery",
            &[record!("dda9ac6c-1ab2-4f77-b499-f03d587163d8")],
            "any; empty; 0H Pop Quiz; 0B Island*3; 0L Forest; 0L Mountain",
            "cast 0; pay 1..=3; choice; chk hand 0=1; recover; pickc 4; settle",
            "zone 4=G0; zone 5=H0; hand 0=1",
        ),
        (
            "CR 608.2n: the unavailable outside choice leaves self-exile intact",
            &[record!("13a884b5-8970-4d71-9082-a8b6c8db9a01")],
            "any; empty; 0H Burning Wish; 0B Mountain*2",
            "play 0 pay=1,2",
            "zone 0=E; hand 0=0",
        ),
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
            "an exiled creature comes back with the counter its return gives",
            &[record!("094c4486-6cae-4268-850e-ff0082e5ad10")],
            "any; 0H Daydream; 0B Grizzly Bears; 0B Plains",
            "play 0 t=1 pay=2",
            "zone 1=B; inc 1=2; ctr 1:+1/+1=1; pt 1=3/3",
        ),
        (
            "CR 611.2e: a card said to be 4/4 enters as one, so its power counts as it enters",
            &[
                record!("4df179b4-7c6b-4e63-9d7d-62f4df377989"),
                record!("d9a7e5a6-3e41-4fc6-987a-18fe1b9d67dd"),
                record!("280148c5-3a2f-48f7-a147-4578f2068073"),
            ],
            "any; 0B Admiral Brass, Unsinkable; 0B Elemental Bond; 0G Kukemssa Pirates; libs Island*4",
            "choice; t 2; choice; chk priced 0=n; opt y; settle_stack",
            "zone 2=B; pt 2=4/4; has_kw 2=haste; hand 0=1",
        ),
        (
            "thrilling discovery discards two chosen cards, then draws three",
            &[THRILLING_DISCOVERY],
            "0H Thrilling Discovery; 0B Mountain; 0B Plains; 0H Grizzly Bears*3",
            "cast 0; pay 1,2; choice; chk priced 0=y; opt y; choice; chk reason=0:ResolveDiscard; pickc 3,4; settle",
            "zone 3=G0; zone 4=G0; zone 5=H0; hand 0=4; life 0=42",
        ),
        (
            "declined at two cards; CR 608.2d: not offered at one",
            &[THRILLING_DISCOVERY],
            "0H Thrilling Discovery*2; 0B Mountain*2; 0B Plains*2; 0H Grizzly Bears",
            "cast 0; pay 2,4; choice; opt n; settle; chk hand 0=2; cast 1; pay 3,5; settle",
            "hand 0=1; gy 0=2; life 0=44",
        ),
        (
            "nath makes the target opponent discard at random only if accepted",
            &[record!("87a44a87-a2a5-4193-a163-e4846e5b8387")],
            "0B Nath of the Gilt-Leaf; 1H Grizzly Bears*2; libs Island*4",
            "to_choice; t p1; choice; opt n; settle; chk gy 1=0; to_choice; t p1; choice; opt y; choice; opt n; settle",
            "gy 1=1",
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
        (
            "an artifact goes fourth from the top of its owner's library (CR 401.7)",
            &[LOST_TO_LEGEND],
            "0H Lost to Legend; 1B Sol Ring; 0B Plains*2; libs Island*5",
            "play 0 t=1 pay=2,3 check",
            "lib_order 1=9,10,11,1,12,13",
        ),
        (
            "or on the bottom of a library with fewer than three cards (CR 401.7)",
            &[LOST_TO_LEGEND],
            "0H Lost to Legend; 1B Isamaru, Hound of Konda; 0B Plains*2; libs Island*2",
            "play 0 t=1 pay=2,3 check",
            "lib_order 1=6,7,1",
        ),
        (
            "a merged commander goes to the command zone, its other cards on top in order (CR 731.3a, 903.9c)",
            &[DREAMTAIL_HERON, INSATIABLE_HEMOPHAGE, TIME_EBB],
            "any; 0H Dreamtail Heron; 0H Insatiable Hemophage; 0H Time Ebb; 0B! Isamaru, Hound of Konda; 0B Island*7; 0B Swamp*3; libs Island*5",
            "cast 0; add_cost mutate; t 3; pay 4..=7; choice; inst 0; settle_order; cast 1; add_cost mutate; t 3; pay 11..=13; choice; inst 1; settle_order; cast 2; t 3; pay 8..=10; choice; flag cmd; order 1,0; settle",
            "zone 3=C0; lib_order 0=1,0,16,17,18",
        ),
        (
            "a merged permanent goes on the bottom in its owner's order (CR 731.3a)",
            &[DREAMTAIL_HERON, FORCED_LANDING],
            "any; 0H Dreamtail Heron; 0H Forced Landing; 0B Grizzly Bears; 0B Island*4; 0B Forest*2; libs Island*3",
            "cast 0; add_cost mutate; t 2; pay 3..=6; choice; inst 0; settle_order; cast 1; t 2; pay 7,8; choice; order 1,0; settle",
            "lib_order 0=10,11,2,0",
        ),
        (
            "a card returns itself from the graveyard, its cost taking cards from the hand",
            &[HAUNTED_DEAD],
            "0G Haunted Dead; 0H Island*3; 0B Swamp*2",
            "act 0; pay 4,5; pickc 1,2; pick 0; chk gy 0=3; settle",
            "zone 0=B; tap 0=y; gy 0=2; hand 0=1; tok 0:Spirit Token=1",
        ),
        (
            "with two commanders in the command zone, their owner chooses one (CR 702.124e, 903.9b)",
            &[COMMAND_BEACON, FRODO, SAM],
            "any; 0B Command Beacon; 0C! Frodo, Adventurous Hobbit; 0C! Sam, Loyal Attendant",
            "act 0; choice; chk offer_objs=1,2; recover; pickc 2; choice; flag dest; settle",
            "zone 0=G0; zone 1=C0; zone 2=H0",
        ),
        (
            "a card a player puts in on their own upkeep is theirs (CR 110.2a)",
            &[record!("359b8f2c-831e-47d0-9267-dae79cecb63a")],
            "any; 0B Braids, Conjurer Adept; 1H Grizzly Bears; 1H Lightning Bolt; libs Island*3",
            "next_turn; to_choice; chk offer_objs=1; recover; pickc 1; settle",
            "zone 1=B; ctrl 1=1",
        ),
        (
            "each commander a player controls goes to its own owner's command zone",
            &[LEADERSHIP_VACUUM],
            "any; 0H Leadership Vacuum; 1B! Isamaru, Hound of Konda; 0>1B! Llanowar Elves; 1B Grizzly Bears; 0B Island*3",
            "play 0 t=p1 pay=4..=6",
            "zone 1=C1; zone 2=C0; zone 3=B; hand 0=1",
        ),
    ]);

    // Careful Study draws before private discard; Ponder orders top 3 unseen before optional shuffle.
    let mut g = setup(
        &[CAREFUL_STUDY],
        "any; profile=r4-card-movement; seed=29; 0H Careful Study; 0B Island; 0L Forest; 0L Swamp; 0H Plains; empty",
    );
    exec(
        &mut g,
        "cast 0; pay 1; choice; chk reason=0:ResolveDiscard; chk offer_objs=4,2,3; recover",
    );
    assert_hidden(&g, 1, Zone::Hand { owner: PlayerId(0) });
    let mut g = restore_snapshot(&g, &g.snapshot().unwrap());
    exec(&mut g, "pick 1,2; settle; chk zone 2=G0; chk zone 3=G0");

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
        "any; profile=r4-card-movement; seed=29; 0H Burglar Rat; 0B Swamp*2; 1H Forest; 1H Plains; 2H Island; 2H Swamp; empty",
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
    // CR 608.2d: each one-card discard and one-creature sacrifice is taken unasked; P0 alone
    // chooses a land, after both earlier acts committed.
    let d = g.next_choice();
    assert_eq!(d.reason, Reason::ForcedSacrifice);
    assert_eq!(d.player, PlayerId(0));
    check(&g, "choosing 1=0,0,0");
    for cs in 0..4u32 {
        let (disc, creat, land) = (3 + cs * 3, 4 + cs * 3, 5 + cs * 3);
        check(
            &g,
            &format!("zone {disc}=G{cs}; zone {creat}=G{cs}; zone {land}=B"),
        );
    }
    assert_recoverable_pending(&g);
    exec(
        &mut g,
        "pickc 5; settle; chk zone 5=G0; chk zone 8=G1; chk zone 11=G2; chk zone 14=G3",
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

    // CR 701.17a-c: after every move, each seat reads the number each player milled
    // and both cards, in its own handle order, in the public zone they reached.
    for (board, script, expected, mills) in [
        (
            "any; seed=29; unstarted; 0H Gorging Vulture; 0B Swamp*3; 0L Forest; 0L Grizzly Bears; empty",
            "play 0 pay=1..=3 prio; settle; recover",
            "zone 4=G0; zone 5=G0; life 0=41",
            &[(0, [4, 5])][..],
        ),
        (
            "any; seed=29; 0H Fractured Sanity; 0B Island*3; 1B Rest in Peace; 1L Forest; 1L Grizzly Bears; 2L Forest*2; empty",
            "play 0 pay=1..=3 check",
            "zone 5=E; zone 6=E; zone 7=E; zone 8=E",
            &[(1, [5, 6]), (2, [7, 8])],
        ),
    ] {
        let mut g = setup(&[GORGING_VULTURE, FRACTURED_SANITY, RIP], board);
        let seats = g.capture_table_events(|g| exec(g, script));
        check(&g, expected);
        for (seat, mut events) in seats.into_iter().enumerate() {
            events.retain(|e| {
                matches!(e, VisibleTableEvent::Did { .. })
                    || matches!(
                        e,
                        VisibleTableEvent::Moved {
                            from: Zone::Library { .. },
                            ..
                        }
                    )
            });
            let told = mills.iter().map(|&(player, cards)| {
                let mut objects =
                    cards.map(|c| g.object_handle_id(PlayerId(seat as u8), g.obj(c)).unwrap());
                objects.sort();
                VisibleTableEvent::Did {
                    player: PlayerId(player),
                    act: mtg_contracts::kir::EventAct::Mills,
                    words: " milled".into(),
                    count: Some(2),
                    objects: objects.map(ObjectHandle::from).to_vec(),
                }
            });
            assert_eq!(events.split_off(2 * mills.len()), told.collect::<Vec<_>>());
        }
    }
}
