//! Transforming DFCs (activation, trigger, CR 701.27g, zone reset, delayed face, timestamp refresh)
//! and Adventurers (cast/exile/recast, commander). CR 113.7a, 202.3b, 400.7, 613.7a/g, 701.27, 712, 716, 903.9a.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const CAPTIVE: &str = record!("0272ca81-e727-4f4b-b06e-072d70bb5558");
const FARMER: &str = record!("60d591f6-6d84-45d2-9d78-a2ef07a3e403");
const BORROWER: &str = record!("c7b044c3-3cfa-407e-bf20-2875e8e04b7b");
const SMAUG: &str = record!("fc75cfec-e1f6-4cb5-8a3c-2f7b2c39c03f");
const PIGEONS: &str = record!("2d30a634-43c6-4e78-ba10-7ef7ee17ac40");
const ODDITY: &str = record!("90379825-1894-4b79-bf72-445175e97ffb");
const SUBDUAL: &str = record!("fdd423d5-f19b-4bb2-98ca-75cc3c058d32");

fn seen(g: &Game, seat: u8, oid: &str) -> Option<VisibleObject> {
    g.observe_seat(seat)
        .view
        .objects
        .into_iter()
        .find(|o| o.oracle_id == oid)
}

#[test]
fn transforming_dfcs_activation_trigger_delayed_face_and_timestamp() {
    let p = mtg_witness::lower(CAPTIVE);

    let mut g = setup(
        &[CAPTIVE],
        "empty; 0B Ulvenwald Captive; 0B Forest*14; 0H Unsummon; 0B Island",
    );
    let cap = g.obj(0);
    check(&g, "has_kw 0=defender");
    exec(
        &mut g,
        "use 0 pay=1,2,3,4,5,6,7 prio; use 0 pay=8,9,10,11,12,13,14 prio",
    );
    check(&g, "stack=2");
    g.pass_until(|g, _| g.state.rules.stack.len() < 2);
    check(&g, "stack=1; transforms 0=1");
    // The waiting activation keeps the front face's line after its source transformed.
    let ability = g.observe_seat(1).view.stack.remove(0).ability.unwrap();
    assert_eq!(ability.text.unwrap(), "{5}{G}{G}: Transform this creature.");
    g.checked_recoverable();
    assert_eq!(
        restore_snapshot(&g, &g.snapshot().unwrap()).state_digest(),
        g.state_digest()
    );
    exec(&mut g, "settle_stack");
    assert!(g.obj(0) == cap && g.characteristics(cap).unwrap().printed_mana_value() == 2.into());
    check(
        &g,
        "stack=0; transforms 0=1; pt 0=4/6; col 0=-; no_kw 0=defender",
    );
    for s in [0, 1] {
        let f = seen(&g, s, &p.oracle_id).unwrap().faces.unwrap();
        assert!(
            f.layout == ViewFaceLayout::Transforming
                && f.front_name == "Ulvenwald Captive"
                && f.back_name == "Ulvenwald Abomination"
                && f.active_face == Some(ViewCardFace::Back)
        );
    }
    exec(&mut g, "recover; atk 0->1; blk -; to Main2");
    check(&g, "life 1=36");
    exec(&mut g, "play 15 t=0 pay=16; restore");
    let ret = g.obj(0);
    assert!(ret != cap && g.copiable_definition(ret).unwrap().name == "Ulvenwald Captive");
    check(&g, "zone 0=H0; transforms 0=0");
    assert_eq!(
        seen(&g, 0, &p.oracle_id)
            .unwrap()
            .faces
            .unwrap()
            .active_face,
        Some(ViewCardFace::Front)
    );
    assert!(seen(&g, 1, &p.oracle_id).is_none());

    let foid = mtg_witness::lower(FARMER).oracle_id;
    let mut g = setup(
        &[FARMER],
        "any; empty; 0B Desperate Farmer; 0B Grizzly Bears; 0H Lightning Bolt; 0B Mountain",
    );
    exec(&mut g, "play 2 t=1 pay=3; settle_stack");
    assert!(
        g.copiable_definition(g.obj(0)).unwrap().name == "Depraved Harvester"
            && g.characteristics(g.obj(0)).unwrap().printed_mana_value() == 3.into()
    );
    check(&g, "transforms 0=1; pt 0=4/3");
    assert_eq!(
        seen(&g, 1, &foid).unwrap().faces.unwrap().active_face,
        Some(ViewCardFace::Back)
    );
    exec(&mut g, "atk 0->1; blk -; to Main2; recover");
    check(&g, "life 0=44");

    let paired = crate::pair_faces(
        FaceLayout::Transforming,
        mtg_witness::lower(PIGEONS),
        *mtg_witness::lower(CAPTIVE).back_face.unwrap(),
    );
    let mut g = Board::from_catalog(mtg_witness::catalog_defs([paired]), "delayed-transform")
        .hand(0, "Carrier Pigeons")
        .battlefield_n(0, "Plains", 4)
        .libraries("Plains", 2)
        .start();
    exec(&mut g, "play 0 pay=1,2,3,4; settle_stack");
    assert_eq!(g.state.rules.resolution_triggers.len(), 1);
    g.state
        .rules
        .objects
        .get_mut(&CardId(0))
        .unwrap()
        .transforms = 1;
    assert_eq!(
        g.copiable_definition(g.obj(0)).unwrap().name,
        "Ulvenwald Abomination"
    );
    g.validate_state().unwrap();
    let h0 = g.hand_cards(0).len();
    g.pass_until(|g, _| g.turn().number == 2 && g.turn().step == TurnStep::Draw);
    assert_eq!(g.hand_cards(0).len(), h0 + 1);
    g.validate_state().unwrap();

    let mut g = setup(
        &[ODDITY, SUBDUAL],
        "any; 0B Ulvenwald Oddity; 0B Grizzly Bears; 0H Mystic Subdual; 0B Island*2; 0B Forest*7; libs Island*2",
    );
    let ts = |g: &Game, c| g.object_before(g.obj(c)).unwrap().keyword_timestamp;
    exec(&mut g, "play 2 t=1 pay=3,4");
    assert!(ts(&g, 0) < ts(&g, 2));
    check(&g, "kw 1=-");
    exec(&mut g, "use 0 pay=5,6,7,8,9,10,11; recover");
    assert!(g.current(g.obj(0)).unwrap().face() == CardFace::Back && ts(&g, 0) > ts(&g, 2));
    check(&g, "has_kw 1=haste; has_kw 1=trample");
    exec(&mut g, "atk 1->1; to PostcombatMain");
    check(&g, "life 1=39");
}

/// CR 719.3–4, 721.3, 707.10: selected values survive copies, but a
/// new incarnation uses the card's normal characteristics.
#[test]
fn inset_characteristics_and_completion() {
    const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
    const DRAGON: &str = record!("23cda76b-6e47-4922-a38d-93f7aae1eb00");
    const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
    mtg_witness::run_cases(&[
        (
            "a Clone keeps the red prototype after the original blinks",
            &[
                record!("19f344ee-031d-4346-9553-c5d32b02df43"),
                super::permanent_copies::CLONE,
                CLOUDSHIFT,
            ],
            "any; 0H Blitz Automaton; 0H Clone; 0H Cloudshift; 0B Mountain*3; 0B Island*4; 0B Plains",
            "cast_back 0; pay 3..=5; recover; settle; chk pt 0=3/2; chk col 0=R; play 1 pay=6..=9 prio; choice; pickc 0; settle; play 2 t=0 pay=10; recover",
            "pt 0=6/4; col 0=-; pt 1=3/2; col 1=R; has_kw 1=haste",
        ),
        (
            "copy exceptions modify the prototype the token enters as",
            &[
                record!("19f344ee-031d-4346-9553-c5d32b02df43"),
                record!("a3faf698-1dac-45ef-9c43-c8cead489ffc"),
            ],
            "any; 0H Blitz Automaton; 0H Irenicus's Vile Duplication; 0B Mountain*3; 0B Island*4",
            "cast_back 0; pay 2..=4; settle; play 1 t=0 pay=5..=8; settle; recover",
            "pt T0=3/2; col T0=R; has_kw T0=flying; has_kw T0=haste",
        ),
        (
            "a copy and an untargeted Omen both draw, only the original remains",
            &[DRAGON, TWINCAST],
            "any; 0H Dirgur Island Dragon; 0H Twincast; 0B Island*4; libs Forest*6",
            "cast_back 0; t -; pay 2,3; cast 1; t s0; pay 4,5; recover; settle_stack",
            "zone 0=L0; hand 0=2; lib 0=5; gy 0=1",
        ),
        (
            "an Omen whose only target left neither draws nor shuffles itself in",
            &[DRAGON, CLOUDSHIFT],
            "any; 0H Dirgur Island Dragon; 0H Cloudshift; 0B Grizzly Bears; 0B Island*2; 0B Plains; libs Forest*6",
            "cast_back 0; t 2; pay 3,4; play 1 t=2 pay=5 prio; settle_stack",
            "zone 0=G0; hand 0=0; lib 0=6",
        ),
    ]);

    // CR 716.3c–d, 704.5e: the copy exiles itself. Its original loses its only target.
    let mut g = setup(
        &[BORROWER, TWINCAST],
        "any; 0H Brazen Borrower; 0H Twincast; 0B Island*4; 1B Grizzly Bears",
    );
    exec(
        &mut g,
        "cast_back 0; t 6; pay 2,3; cast 1; t s0; pay 4,5; recover",
    );
    let events = g.capture_table_events(|g| exec(g, "settle_stack"));
    assert!(events[0].iter().any(|e| matches!(
        e,
        VisibleTableEvent::Departed {
            destination: Some(Zone::Exile),
            ..
        }
    )));
    check(&g, "zone 6=H1; zone 0=G0; exile=0");
}

#[test]
fn adventure_and_commander_adventure_lifecycle() {
    let p = mtg_witness::lower(BORROWER);
    let adv = p.back_face.as_ref().unwrap();
    assert!(
        p.layout == FaceLayout::Inset(mtg_contracts::Inset::Adventure)
            && p.capabilities.contains(&Capability::SelectableInset)
            && adv.name == "Petty Theft"
            && adv.characteristics.kind == CardKind::Instant
            && adv.characteristics.subtypes == ["Adventure"]
            && adv.characteristics.colors == [Color::U]
    );

    let mut g = setup(
        &[BORROWER],
        "empty; 0H Brazen Borrower; 0B Island*5; 1B Grizzly Bears",
    );
    let c0 = g.obj(0);
    let d = g.req();
    let has = |a| d.index(&Candidate::Action { action: a }).is_some();
    assert!(
        has(Action::Cast { card: c0 })
            && has(Action::CastBackFace { card: c0 })
            && !has(Action::PlayLand {
                object: c0,
                under: None
            })
    );
    assert!(
        seen(&g, 1, &p.oracle_id).is_none()
            && seen(&g, 0, &p.oracle_id)
                .unwrap()
                .faces
                .unwrap()
                .active_face
                == Some(ViewCardFace::Front)
    );

    exec(&mut g, "cast_back 0");
    assert!(matches!(g.req().reason, Reason::Targets { .. }));
    let before = [g.observe_seat(0), g.observe_seat(1)];
    g = restore_snapshot(&g, &g.snapshot().unwrap());
    let (own, opp) = (g.observe_seat(0), g.observe_seat(1));
    assert!(
        own == before[0]
            && opp == before[1]
            && opp.decision.is_none()
            && opp.decision_context.is_none()
    );
    assert_eq!(
        own.decision_context.unwrap().source.unwrap().text,
        "Return target nonland permanent an opponent controls to its owner's hand."
    );
    for s in [0, 1] {
        let sp = seen(&g, s, &p.oracle_id).unwrap();
        let (ch, f) = (sp.characteristics.unwrap(), sp.faces.unwrap());
        assert!(
            sp.zone == Zone::Stack
                && f.active_face == Some(ViewCardFace::Back)
                && f.back_name == "Petty Theft"
                && ch.has_type(CardKind::Instant)
                && ch.printed_mana_value() == 2.into()
                && sp.names == Some(vec!["Petty Theft".into()])
        );
    }
    exec(&mut g, "t 6; pay 1,2");
    assert_eq!(g.observe_seat(1).view.stack[0].mana_value, Some(2.into()));
    exec(&mut g, "settle_stack");
    check(&g, "zone 6=H1; zone 0=E");

    let ex = g.obj(0);
    assert!(
        ex.face == CardFace::Front
            && g.current(ex).unwrap().exile_permission.map(|e| e.player) == Some(PlayerId(0))
    );
    for s in [0, 1] {
        let o = seen(&g, s, &p.oracle_id).unwrap();
        let f = o.faces.unwrap();
        assert!(
            o.exile_permission.map(|e| e.designation) == Some(VisibleExileDesignation::Adventure)
                && f.active_face == Some(ViewCardFace::Front)
                && o.names == Some(vec!["Brazen Borrower".into()])
        );
    }
    exec(&mut g, "recover");
    let d = g.req();
    assert!(
        d.index(&Candidate::Action {
            action: Action::Cast { card: ex }
        })
        .is_some()
            && d.index(&Candidate::Action {
                action: Action::CastBackFace { card: ex }
            })
            .is_none()
    );
    // CR 716.3d, 734.1: a cancelled cast leaves it on an Adventure, to cast again.
    exec(
        &mut g,
        "cast 0; cancel; recover; play 0 pay=3,4,5; settle_stack; recover",
    );
    assert_eq!(g.current(g.obj(0)).unwrap().exile_permission, None);
    check(&g, "zone 0=B; kind 0=Creature; pt 0=3/1; has_kw 0=flying");

    let mut g = setup(
        &[SMAUG],
        "any; empty; 0C! Smaug, the Great Calamity; 0B Mountain*5; 1B Grizzly Bears",
    );
    assert!(
        g.req()
            .index(&Candidate::Action {
                action: Action::CastBackFace { card: g.obj(0) }
            })
            .is_some()
    );
    exec(
        &mut g,
        "cast_back 0; t 6; pay 1,2,3,4,5; choice; flag dest; settle",
    );
    check(&g, "zone 6=G1; zone 0=E; can_cast 0=y");
}
