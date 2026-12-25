//! Modal double-faced cards: land play, spell cast, face visibility, and zone-change reset.
//! CR 202.3, 400.7, 712.4-6, 712.8-11, 903.4d.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const PATHWAY: &str = record!("1c633e02-95ef-445e-b4e0-fbfbc5ed9cc9");

fn can(d: &Decision<Rules>, action: Action<Rules>) -> bool {
    d.index(&Candidate::Action { action }).is_some()
}

fn names_in(g: &Game, seat: u8, zone: Zone) -> Vec<Vec<String>> {
    g.observe_seat(seat)
        .view
        .objects
        .into_iter()
        .filter(|o| o.zone == zone)
        .map(|o| o.names.unwrap())
        .collect()
}

fn dual_board(back_name: &str) -> Board {
    let def = |n| {
        FixtureCatalog::Witness
            .get()
            .definitions
            .iter()
            .find(|d| d.name == n)
            .unwrap()
            .clone()
    };
    let dual = crate::pair_faces(FaceLayout::ModalDoubleFaced, def("Infest"), def(back_name));
    Board::from_catalog(mtg_witness::catalog_defs([dual]), "modal-double-faced").empty_libraries()
}

/// CR 202.3, 400.7, 712.4-11, 903.4d: MDFC land (faces, privacy, public receipt, bounce reset),
/// MDFC spell (upkeep back-face cast, cost/MV, reversal, GY reset), and MDFC permanent cast.
#[test]
fn modal_double_faced_land_spell_and_permanent_choices() {
    let printed = mtg_witness::lower(PATHWAY);
    assert!(
        printed.characteristics.color_identity == [Color::B, Color::W]
            && printed
                .back_face
                .as_ref()
                .unwrap()
                .characteristics
                .color_identity
                == [Color::B, Color::W]
    );
    let mut g = setup(
        &[PATHWAY],
        "empty; 0H Brightclimb Pathway; 0H Regress; 0B Island*3",
    );
    let hand = g.obj(0);
    let d = g.req();
    assert!(
        can(
            &d,
            Action::PlayLand {
                object: hand,
                under: None
            }
        ) && can(
            &d,
            Action::PlayLandBackFace {
                object: hand,
                under: None
            }
        ) && !can(&d, Action::CastBackFace { card: hand })
    );
    let mine = g.observe_seat(0);
    let row = mine
        .view
        .objects
        .iter()
        .find(|o| o.oracle_id == printed.oracle_id)
        .unwrap();
    let f = row.faces.as_ref().unwrap();
    assert!(
        (&f.front_name, &f.back_name, f.active_face)
            == (
                &"Brightclimb Pathway".into(),
                &"Grimclimb Pathway".into(),
                Some(ViewCardFace::Front)
            )
    );
    let pub1 = g.observe_seat(1);
    assert!(
        pub1.decision.is_none()
            && pub1
                .view
                .objects
                .iter()
                .all(|o| o.oracle_id != printed.oracle_id)
    );

    let allowed = mine.decision.as_ref().unwrap();
    let ans = allowed
        .pick_one(&Candidate::Action {
            action: Action::PlayLandBackFace {
                object: row.handle.clone(),
                under: None,
            },
        })
        .unwrap();
    let QueryResult::Complete(QueryValue::Validated(rcpt)) =
        g.check_player_response(PlayerId(0), allowed.id.clone(), ans, Budget::unlimited())
    else {
        panic!()
    };
    g.submit(rcpt).unwrap();
    g.req();
    let land = g.obj(0);
    assert!(
        land != hand
            && land.face == CardFace::Back
            && g.copiable_definition(land).unwrap().name == "Grimclimb Pathway"
            && g.turn().lands_played == 1
    );
    check(&g, "mana_abils 0=B");
    let opp = g
        .observe_seat(1)
        .view
        .objects
        .into_iter()
        .find(|o| o.oracle_id == printed.oracle_id)
        .unwrap();
    assert!(
        opp.faces.unwrap().active_face == Some(ViewCardFace::Back)
            && opp.characteristics.unwrap().printed_mana_value() == 0.into()
    );
    exec(&mut g, "restore; play 1 t=0 pay=2,3,4 check");
    let ret = g.obj(0);
    assert!(
        ret.face == CardFace::Front
            && !can(
                &g.req(),
                Action::PlayLand {
                    object: ret,
                    under: None
                }
            )
            && !can(
                &g.req(),
                Action::PlayLandBackFace {
                    object: ret,
                    under: None
                }
            )
    );
    assert!(
        g.observe_seat(1)
            .view
            .objects
            .iter()
            .all(|o| o.oracle_id != printed.oracle_id)
    );
    check(&g, "zone 0=H0");

    // Sorcery front (Infest, MV 3) // Instant back (Disperse, {1}{U}, MV 2) in Upkeep + reversal.
    let mut g = dual_board("Disperse")
        .step(TurnStep::Upkeep)
        .hand(0, "Infest")
        .battlefield(1, "Sol Ring")
        .battlefield_n(0, "Island", 2)
        .start();
    let hand = g.obj(0);
    assert!(
        g.copiable_definition(hand)
            .unwrap()
            .characteristics
            .printed_mana_value()
            == 3.into()
            && !can(&g.req(), Action::Cast { card: hand })
            && can(&g.req(), Action::CastBackFace { card: hand })
    );
    exec(&mut g, "cast_back 0; t 1");
    let Shape::Pay { cost, .. } = g.req().shape else {
        panic!()
    };
    assert!(
        cost.generic == 1.into()
            && cost.colored == [Color::U]
            && g.state.rules.stack[0].source.unwrap().face == CardFace::Back
    );
    assert_eq!(g.observe_seat(1).view.stack[0].mana_value, Some(2.into()));
    exec(&mut g, "restore");
    let mut rev = g.fork();
    exec(&mut rev, "finish_undo; req");
    assert!(rev.obj(0) == hand && rev.observe_seat(1).view.stack.is_empty());
    exec(&mut g, "pay 2,3; settle_stack");
    let card = g.obj(0);
    assert!(
        card.face == CardFace::Front
            && g.characteristics(card).unwrap().printed_mana_value() == 3.into()
    );
    check(&g, "zone 0=G0; zone 1=H1");

    // Sorcery front (Infest) // Creature back (Grizzly Bears): hand/stack/battlefield names & stats.
    let mut g = dual_board("Grizzly Bears")
        .hand(0, "Infest")
        .battlefield_n(0, "Forest", 2)
        .start();
    let card = g.obj(0);
    assert!(can(&g.req(), Action::Cast { card }) && can(&g.req(), Action::CastBackFace { card }));
    assert!(
        names_in(&g, 0, Zone::Hand { owner: PlayerId(0) }) == [vec!["Infest"]]
            && names_in(&g, 1, Zone::Hand { owner: PlayerId(0) }).is_empty()
    );
    exec(&mut g, "cast_back 0; pay 1,2");
    assert!((0..2).all(|s| names_in(&g, s, Zone::Stack) == [vec!["Grizzly Bears"]]));
    exec(&mut g, "settle_stack; recover");
    let perm = g.obj(0);
    assert!(
        perm.face == CardFace::Back && g.copiable_definition(perm).unwrap().name == "Grizzly Bears"
    );
    assert!(
        names_in(&g, 1, Zone::Battlefield)
            .iter()
            .any(|n| n == &["Grizzly Bears"])
    );
    let facts = g.object_facts(g.current(perm).unwrap());
    assert_eq!(
        query::matches_atom(
            &facts,
            PlayerId(0).into(),
            &kir::Atom::Named {
                name: "Infest".into()
            }
        ),
        query::Tri::No
    );
    check(&g, "zone 0=B; kind 0=Creature; pt 0=2/2");
}
