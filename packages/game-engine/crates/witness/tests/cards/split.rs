//! Split spells: half-specific payment/targets/stack identity, combined nonstack characteristics,
//! privacy, and departed-object queries. CR 201.2, 400.2, 709.3-5.
use mtg_core::testkit::*;
use mtg_sim::policy::{Policy, Strategy};
use mtg_witness::{check, exec, record, setup};

const ASSAULT: &str = record!("fcdeb83f-531c-4087-9254-7f19eb065f00");
const WARRANT: &str = record!("19053c47-97ce-4a25-a92c-1f4061e85bf3");

/// CR 702.127a, 709.3a: only a graveyard cast can choose Dawn. Its
/// departure replacement applies even to a different permission and destination.
#[test]
fn aftermath() {
    const DUSK: &str = record!("7bc3f92f-68a2-4934-afc4-89f6d0e8cf98");
    const IMPULSE: &str = record!("584cf0fd-112a-4ca6-9c0e-1f3228a7d325");
    const EXPERTISE: &str = record!("97407cd0-2bd2-4074-94d3-4ec3d243fa78");
    const ARCHAIC: &str = record!("a3e10b9b-9349-4b44-a46c-c825293dbd05");
    const REPRIEVE: &str = record!("f0449cbd-855c-4c20-a1f5-f76a395d8d39");
    mtg_witness::run_cases(&[
        (
            "only Dusk from hand, impulse exile and the free hand cast",
            &[DUSK, IMPULSE, EXPERTISE],
            "0H Dusk; 0H Reckless Impulse; 0H Rishkar's Expertise; 0B Mountain*2; 0B Forest*6; 0L Dusk; 0L Island; libs Island*4",
            "chk can_cast 0=y; chk can_cast_back 0=n; play 1 pay=3,4 prio; settle; chk zone 11=E; chk can_cast 11=y; chk can_cast_back 11=n; play 2 pay=5,6,7,8,9,10 prio; choice",
            "reason=OptionalEffect; can_cast 0=y; can_cast_back 0=n",
        ),
        (
            "Dawn pays its mana cost and returns only small creatures",
            &[DUSK, record!("bf276236-18a6-4a48-b47d-5227832d26e6")],
            "0G Dusk; 0G Grizzly Bears; 0G Colossal Dreadmaw; 0B Plains*5",
            "chk can_cast 0=n; chk can_cast_back 0=y; cast_back 0; req; chk cost=3+W,W; pay 3..=7; req; restore; settle",
            "zone 0=E; zone 1=H0; zone 2=G0",
        ),
        (
            "aftermath overrides the Archaic's graveyard rider when Reprieve returns the spell",
            &[DUSK, ARCHAIC, REPRIEVE],
            "step=BeginCombat; 0B The Dawning Archaic; 0G Dusk; 1H Reprieve; 1B Plains*2; libs Island*4",
            "atk 0->1; choice; t 1; choice; cast_back 1; req; restore; pass; cast 2; t s0; pay 3,4; settle",
            "zone 1=E; zone 2=G1",
        ),
    ]);
}

/// CR 709.5d-h: a cast door unlocks as the Room enters and fires its own
/// unlock trigger; the other door's text applies only after its unlock.
#[test]
fn rooms() {
    let cards = [
        record!("4122720b-cad9-4ebb-b458-be71411c21e3"),
        record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8"),
        record!("59489b46-9d02-4f3c-bcd0-884e7605e9a5"),
        record!("46bfdcec-7cdc-413e-aa77-ed98b64f147b"),
        record!("a9b08567-398a-46ba-b0e8-ade65fec83c6"),
        record!("87bc0b1f-49ef-4c06-9049-2c148b467882"),
        record!("42226b87-0746-4ebf-9fd0-108d508462af"),
        record!("9e2adca5-f39c-4a09-bcce-8238ebac2c4a"),
    ];
    let mut g = setup(
        &cards,
        "any; 0H Glassworks; 1B Yoked Ox; 0B Mountain*5; life 1=20; life 2=20; life 3=20",
    );
    exec(&mut g, "cast 0; pay 2,3,4; to_choice; t 1; settle");
    check(&g, "zone 0=B; zone 1=G1");
    exec(&mut g, "to End; settle; chk life 1=20; to_main 0");
    let seats = g.capture_table_events(|g| exec(g, "unlock_right 0; pay 2..=6"));
    for (seat, events) in seats.iter().enumerate() {
        let room = g.handle_for(PlayerId(seat as u8), g.obj(0)).unwrap();
        assert!(
            events
                .iter()
                .any(|e| matches!(e, VisibleTableEvent::Marked {
            player: PlayerId(0), holder: PlayerTargetEntity::Object { object }, mark, lost: false
        } if *object == room && *mark == Mark::unlocked(SplitHalf::Right)))
        );
    }
    exec(&mut g, "chk stack=0; recover; to End; settle");
    check(&g, "life 1=19; life 2=19; life 3=19; zone 0=B");
    g.checked_recoverable();

    mtg_witness::run_cases(&[
        (
            "Shattered Yard unlocks on entry; Glassworks can be unlocked from the right door",
            &cards,
            "any; 0H Glassworks; 1B Yoked Ox; 0B Mountain*5; life 1=20; life 2=20; life 3=20",
            "cast_back 0; pay 2..=6; settle; to End; settle; chk life 1=19; to_main 0; unlock_left 0; pay 2,3,4; to_choice; t 1; settle; chk zone 1=G1",
            "life 1=19; life 2=19; life 3=19; zone 0=B",
        ),
        (
            "Copy Enchantment enters as a Room with both doors locked",
            &cards,
            "any; 0B Glassworks; 0H Copy Enchantment; 1B Yoked Ox; 0B Island*3; 0B Mountain*3; life 1=20",
            "play 1 pay=3,4,5 prio; choice; pickc 0; settle; chk zone 2=B; unlock_left 1; pay 6,7,8; to_choice; t 2; settle; chk zone 2=G1; to End; settle",
            "life 1=20; zone 1=B",
        ),
        (
            "a Room merged under a creature unlocks its door for the door's own cost",
            &cards,
            "any; 0B Opalescence; 0B Glorious Anthem; 0B Glassworks; 0H Insatiable Hemophage; 0H Clone; 1B Yoked Ox; 0B Swamp*3; 0B Island*4; 0B Mountain*3",
            "cast 3; add_cost mutate; t 2; pay 6..=8; choice; inst 0; settle_order; unlock_left 2; pay 13..=15; to_choice; t 5; settle",
            "zone 5=G1",
        ),
        (
            "a copy of a merged Room unlocks a door that was locked",
            &cards,
            "any; 0B Opalescence; 0B Glorious Anthem; 0B Glassworks; 0H Insatiable Hemophage; 0H Clone; 1B Yoked Ox; 0B Swamp*3; 0B Island*4; 0B Mountain*3",
            "cast 3; add_cost mutate; t 2; pay 6..=8; choice; inst 1; settle_order; play 4 pay=9..=12 prio; choice; pickc 2; settle_order; unlock_left 4; pay 13..=15; restore; to_choice; t 5; settle",
            "zone 5=G1",
        ),
    ]);

    // CR 707.2, 709.5, 731.2a: copied or merged over, a Room loses its doors' names.
    let mut g = setup(
        &cards,
        "any; 0B Opalescence; 0B Glorious Anthem; 0B Glassworks; 0H! Glassworks; 0H Insatiable Hemophage*3; 0B Shameless Charlatan; 0B Grizzly Bears; 0B Swamp*9; 0B Island*6; 0B Mountain*8; 0H Copy Enchantment; 0H Insatiable Hemophage; 0B Island*3; 0B Swamp*3; 0B Mountain*5; 0H Murder; 0B Swamp*3; 0H Clone; 0H Cackling Counterpart; 0B Island*7; 0H Murder*2; 0B Swamp*6",
    );
    let merge = |c, t, pay, i| {
        format!("cast {c}; add_cost mutate; t {t}; pay {pay}; choice; inst {i}; settle_order")
    };
    let copy = "play 45 t=32 pay=46..=48 prio; choice; order 0,1; settle; act_grant 3; t 8; pay 18..=20; settle".into();
    let open = "cast_back 3; pay 24..=28; settle; unlock_left 3; pay 29..=31; settle";
    exec(&mut g, open);
    let copied = "play 32 pay=34..=36 prio; choice; pickc 2; settle; unlock_right 32; pay 40..=44";
    exec(&mut g, copied);
    // CR 709.5b-d: a copy of a merged Room has its halves, both locked.
    let clone = "play 49 pay=51..=54 prio; choice; pickc 3; settle_order; restore".into();
    let token = "play 50 t=3 pay=55..=57; settle; restore".into();
    for (script, room, names) in [
        (merge(4, 2, "9..=11", 1), 2, ""),
        (merge(33, 32, "37..=39", 1), 32, "Shattered Yard"),
        (merge(5, 3, "12..=14", 1), 3, "Glassworks, Shattered Yard"),
        (clone, 49, ""),
        (token, 1 << 31, ""),
        (copy, 3, "Grizzly Bears"),
        (merge(6, 3, "15..=17", 0), 3, "Insatiable Hemophage"),
    ] {
        exec(&mut g, &script);
        let handle = g.handle_for(PlayerId(0), g.obj(room)).unwrap();
        let objects = g.observe_seat(0).view.objects;
        let room = objects.iter().find(|o| o.handle == handle).unwrap();
        assert_eq!(room.names.as_ref().unwrap().join(", "), names);
    }
    let kill = "play 58 t=49 pay=60..=62; settle; play 59 t=T0 pay=63..=65; settle; chk zone 49=G0; chk tok 0=0";
    exec(&mut g, kill);
    exec(&mut g, "act_grant 3; req");
    let labels = g.observe_seat(0).decision_context.unwrap().candidates;
    assert!((labels.iter()).any(|c| c.text == "Glassworks // Shattered Yard"));
}

/// CR 702.102a-d: fused from hand, one spell pays both costs, keeps its face
/// through recovery and destroys both halves' targets.
#[test]
fn fuse() {
    mtg_witness::run_cases(&[(
        "Wear // Tear fused from hand",
        &[record!("9842734c-1eac-4509-a731-4c22017ae586")],
        "0H Wear; 1B Sol Ring; 1B Glorious Anthem; 0B Mountain*2; 0B Plains",
        "cast_fused 0; t 1,2; req; chk cost=1+R,W; pay 3,4,5; recover; settle",
        "zone 0=G0; zone 1=G1; zone 2=G1",
    )]);
}

#[test]
fn split_halves_characteristics_privacy_and_departed_queries() {
    for (face, color, mv, board, script, exp) in [
        (
            CardFace::Front,
            Color::R,
            1,
            "empty; 0H Assault; 0B Mountain",
            "t p1; pay 1; settle",
            "tok 0=0; life 1=38",
        ),
        (
            CardFace::Back,
            Color::G,
            4,
            "empty; 0H Assault; 0B Forest*4",
            "pay 1,2,3,4; settle",
            "tok 0=1; life 1=40",
        ),
    ] {
        let mut g = setup(&[ASSAULT], board);
        let hand = g.obj(0);
        let leg = g.req();
        let has = |a| leg.index(&Candidate::Action { action: a }).is_some();
        assert!(has(Action::Cast { card: hand }) && has(Action::CastBackFace { card: hand }));

        let own = g.observe_seat(0);
        let row = own.view.objects.iter().find(|o| o.faces.is_some()).unwrap();
        let (f, both) = (
            row.faces.as_ref().unwrap(),
            row.characteristics.as_ref().unwrap(),
        );
        assert!(f.front_name == "Assault" && f.back_name == "Battery" && f.active_face.is_none());
        assert!(
            g.observe_seat(1)
                .view
                .objects
                .iter()
                .all(|o| o.faces.is_none())
        );
        assert!(
            both.printed_mana_value() == 5.into()
                && both.colors == [Color::R, Color::G]
                && g.color_layer(hand).unwrap().as_ref().mana_cost == both.mana_cost
                && g.color_layer(hand).unwrap().as_ref().colors == both.colors
        );

        let h = row.handle.clone();
        let act = if face == CardFace::Front {
            Action::Cast { card: h }
        } else {
            Action::CastBackFace { card: h }
        };
        let dec = own.decision.as_ref().unwrap();
        let ans = Strategy::new(&g.prepared.catalog, Policy::Develop)
            .choose_with_game(&own, &g)
            .unwrap();
        assert_eq!(
            ans,
            dec.pick_one(&Candidate::Action { action: act }).unwrap()
        );
        let QueryResult::Complete(QueryValue::Validated(rcpt)) =
            g.check_player_response(PlayerId(0), dec.id.clone(), ans, Budget::unlimited())
        else {
            panic!()
        };
        g.submit(rcpt).unwrap();
        g.req();

        let sv = g.observe_seat(1);
        let sr = sv
            .view
            .objects
            .iter()
            .find(|o| o.zone == Zone::Stack)
            .unwrap();
        let half = sr.characteristics.as_ref().unwrap();
        assert!(
            sr.faces.as_ref().unwrap().active_face == Some(ViewCardFace::from(face))
                && half.colors == [color]
                && half.printed_mana_value() == mv.into()
                && sv.view.stack[0].mana_value == Some(mv.into())
                && g.color_layer(hand).is_err()
        );
        let old = g.current(g.obj(0)).unwrap().clone();
        g = restore_snapshot(&g, &g.snapshot().unwrap());
        assert_eq!(g.observe_seat(1), sv);

        exec(&mut g, script);
        check(&g, exp);
        let dep = g.object_facts(&old);
        assert!(
            query::ObjectFacts::current(&dep).is_none()
                && query::ObjectFacts::structural(&dep).is_none()
        );
        let gy = g.observe_seat(1);
        let card = gy.view.objects.iter().find(|o| o.faces.is_some()).unwrap();
        assert!(
            card.zone == Zone::Graveyard { owner: PlayerId(0) }
                && card.faces.as_ref().unwrap().active_face.is_none()
                && card.characteristics.as_ref().unwrap() == both
        );
        g.checked_recoverable();
    }

    let me = PlayerId(0);
    let mut g = setup(
        &[WARRANT],
        "empty; 0H Warrant; 0G Warrant; 0L Warrant; 0E Warrant; 0C Warrant",
    );
    let dec = g.req();
    let pred = kir::Pred(vec![
        kir::Atom::Type {
            kind: CardKind::Instant,
        },
        kir::Atom::Type {
            kind: CardKind::Sorcery,
        },
        kir::Atom::Color { color: Color::U },
        kir::Atom::ManaValue {
            cmp: kir::Cmp::Exactly,
            value: Amount::Fixed { value: 7.into() },
        },
    ]);
    fn named(f: &impl query::ObjectFacts, n: &str) -> query::Tri {
        query::matches_atom(f, PlayerId(0).into(), &kir::Atom::Named { name: n.into() })
    }
    fn not_named(f: &impl query::ObjectFacts, n: &str) -> query::Tri {
        query::matches_atom(
            f,
            PlayerId(0).into(),
            &kir::Atom::isnt(kir::Atom::Named { name: n.into() }),
        )
    }
    for i in 0..5u32 {
        let id = g.obj(i);
        let f = g.object_facts(g.current(id).unwrap());
        let ch = g.characteristics(id).unwrap();
        assert!(
            query::matches_pred(&f, me, &pred).is_yes()
                && ["Warrant", "Warden"]
                    .iter()
                    .all(|n| named(&f, n) == query::Tri::Yes && not_named(&f, n) == query::Tri::No)
                && ch.has_type(CardKind::Instant)
                && ch.has_type(CardKind::Sorcery)
                && ch.printed_mana_value() == 7.into()
                && ch.colors == [Color::W, Color::U]
                && dec
                    .index(&Candidate::Action {
                        action: Action::Cast { card: id }
                    })
                    .is_none()
                && dec
                    .index(&Candidate::Action {
                        action: Action::CastBackFace { card: id }
                    })
                    .is_some()
                    == (i == 0)
        );
    }
    exec(&mut g, "cast_back 0; req");
    let (half, f) = (
        g.characteristics(g.obj(0)).unwrap(),
        g.object_facts(g.current(g.obj(0)).unwrap()),
    );
    assert!(
        half.has_type(CardKind::Sorcery)
            && !half.has_type(CardKind::Instant)
            && half.printed_mana_value() == 5.into()
            && named(&f, "Warden") == query::Tri::Yes
            && named(&f, "Warrant") == query::Tri::No
    );
    let names = |s: u8, z: Zone| {
        g.observe_seat(s)
            .view
            .objects
            .into_iter()
            .filter(|o| o.zone == z)
            .map(|o| o.names)
            .collect::<Vec<_>>()
    };
    let both = Some(vec!["Warrant".into(), "Warden".into()]);
    assert!(
        names(0, Zone::Stack) == [Some(vec!["Warden".into()])]
            && names(1, Zone::Stack) == [Some(vec!["Warden".into()])]
            && names(1, Zone::Graveyard { owner: me }) == [both.clone()]
            && names(1, Zone::Exile) == [both]
            && names(0, Zone::Library { owner: me }).is_empty()
            && names(1, Zone::Library { owner: me }).is_empty()
    );
}
