//! CR 116.2b, 201.2, 406.3, 601.2f, 702.37, 702.143, 708, 734.1, 903.10a: morph, megamorph, foretell,
//! face-down privacy & quotes.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, reject_forged, setup};

const HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const AINOK: &str = record!("7a5dae5f-29ab-4996-b236-c754de8769bc");
const CAVERN: &str = record!("3763de30-28e1-4689-a71c-07d2fea3a466");
const AKROMA: &str = record!("2b80faaf-92fd-4fa0-a3f6-8bb263e7ff1d");
const SPHERE: &str = record!("09c96077-3804-4f12-a613-5bebc5e0413f");
const DEMON_BOLT: &str = record!("6e786f0b-e2cb-40ee-96bc-81945a0b35a3");

fn seen(view: &Observation, zone: Zone) -> VisibleObject {
    let rows: Vec<_> = view
        .view
        .objects
        .iter()
        .filter(|o| {
            o.zone == zone
                && (zone == Zone::Stack
                    || o.face_down
                    || o.characteristics
                        .as_ref()
                        .is_some_and(|c| c.subtypes == ["Elf", "Shaman"]))
        })
        .collect();
    assert_eq!(rows.len(), 1, "{zone:?}");
    rows[0].clone()
}

fn assert_face_down_2_2(c: &Characteristics) {
    assert_eq!(
        (
            c.kind,
            c.legendary,
            c.printed_mana_value(),
            c.power.clone(),
            c.toughness.clone()
        ),
        (
            CardKind::Creature,
            false,
            0.into(),
            Some(2.into()),
            Some(2.into())
        )
    );
    assert!(c.additional_types.is_empty() && c.subtypes.is_empty() && c.colors.is_empty());
}

#[test]
fn face_down_characteristics_privacy_reveal_and_reversal() {
    let (hermit_def, ainok_def) = (mtg_witness::lower(HERMIT), mtg_witness::lower(AINOK));
    let mut g = setup(
        &[HERMIT, AINOK],
        "any; profile=face-down; unstarted; empty; 0H Thelonite Hermit; 0H Ainok Survivalist; 0B Forest*8",
    );
    exec(
        &mut g,
        "req; chk can_cast 0=y; chk can_cast_down 0=y; chk can_cast_down 1=y; chk can_cast_down 2=n",
    );
    let h = g.handle_for(PlayerId(0), g.obj(0)).unwrap();
    assert_eq!(
        g.quote_face_down_cast_cost(PlayerId(0), &h).unwrap(),
        ManaCost {
            generic: 3.into(),
            colored: vec![]
        }
    );
    exec(&mut g, "cast_down 0; req; chk cost=3; pay 2..=4");
    let spell = g.state.rules.stack[0].source.unwrap();
    assert!(g.current(spell).unwrap().face_down.is_some());
    assert_face_down_2_2(&g.characteristics(spell).unwrap());
    let opp = g.observe_seat(1);
    let (row, own) = (
        seen(&opp, Zone::Stack),
        seen(&g.observe_seat(0), Zone::Stack),
    );
    assert!(
        row.face_down
            && row.oracle_id.is_empty()
            && row.faces.is_none()
            && opp.view.stack[0].mana_value.is_none()
    );
    assert_face_down_2_2(row.characteristics.as_ref().unwrap());
    assert!(
        own.face_down
            && own.oracle_id == hermit_def.oracle_id
            && row.names == Some(vec![])
            && own.names == Some(vec![])
    );
    exec(
        &mut g,
        "recover; settle_stack; chk zone 0=B; chk face_down 0=y; chk kw 0=-; chk stack=0",
    );
    let perm = g.obj(0);
    assert_face_down_2_2(&g.characteristics(perm).unwrap());
    let row = seen(&g.observe_seat(1), Zone::Battlefield);
    assert!(
        row.face_down
            && row.oracle_id.is_empty()
            && row.names == Some(vec![])
            && seen(&g.observe_seat(0), Zone::Battlefield).names == Some(vec![])
    );
    let facts = g.object_facts(g.current(perm).unwrap());
    assert_eq!(
        query::matches_atom(
            &facts,
            PlayerId(0).into(),
            &kir::Atom::Named {
                name: "Thelonite Hermit".into()
            }
        ),
        query::Tri::No
    );
    assert_eq!(
        query::matches_atom(
            &facts,
            PlayerId(0).into(),
            &kir::Atom::Named {
                name: String::new()
            }
        ),
        query::Tri::No
    );
    assert_eq!(
        query::matches_atom(
            &facts,
            PlayerId(0).into(),
            &kir::Atom::NotNamed {
                name: "Thelonite Hermit".into()
            }
        ),
        query::Tri::Yes
    );
    exec(&mut g, "recover");

    // Two different face-down cards produce identical opponent views on stack and battlefield, distinct controller views.
    let views = [
        ["Thelonite Hermit", "Ainok Survivalist"],
        ["Ainok Survivalist", "Thelonite Hermit"],
    ]
    .map(|[a, b]| {
        let mut g = setup(
            &[HERMIT, AINOK],
            &format!("any; profile=face-down; unstarted; empty; 0H {a}; 0H {b}; 0B Forest*8"),
        );
        exec(&mut g, "cast_down 0; pay 2..=4");
        let stack = [g.observe_seat(1), g.observe_seat(0)];
        exec(&mut g, "settle_stack");
        [stack, [g.observe_seat(1), g.observe_seat(0)]]
    });
    for (a, b) in views[0].iter().zip(&views[1]) {
        assert!(a[0] == b[0] && a[1] != b[1]);
    }

    // Leaving battlefield reveals to hand (known_searched_hand) and graveyard; reversed cast stays unrevealed.
    let mut g = setup(
        &[HERMIT, AINOK, GRIPTIDE],
        "any; profile=face-down; unstarted; empty; 0H Thelonite Hermit; 0H Ainok Survivalist; 0B Forest*6; 0H Unsummon; 0B Island; 0H Lightning Bolt; 0B Mountain; 0H Griptide; 0B Island*4",
    );
    exec(&mut g, "cast_down 0; pay 2..=4; settle_stack");
    // CR 708.9: every seat learns the card as it moves.
    let moves = g.capture_moves(|g| exec(g, "play 8 t=0 pay=9"));
    exec(&mut g, "chk zone 0=H0; chk face_down 0=n; recover");
    let (owner, named) = (PlayerId(0), Some(hermit_def.oracle_id.clone()));
    let hand = Zone::Hand { owner };
    assert_eq!(moves[1], [(Zone::Battlefield, hand, true, false, named)]);
    assert!(
        g.observe_seat(1)
            .view
            .known_searched_hand
            .contains(&(PlayerId(0), hermit_def.oracle_id))
    );
    exec(
        &mut g,
        "cast_down 1; pay 5..=7; settle_stack; chk face_down 1=y",
    );
    // CR 708.9: into a library too.
    let mut top = g.fork();
    let moves = top.capture_moves(|g| exec(g, "play 12 t=1 pay=13..=16"));
    let library = Zone::Library { owner };
    let named = Some(ainok_def.oracle_id.clone());
    assert_eq!(moves[1], [(Zone::Battlefield, library, true, false, named)]);
    exec(&mut g, "play 10 t=1 pay=11; chk zone 1=G0");
    let gy = g
        .observe_seat(1)
        .view
        .objects
        .into_iter()
        .find(|o| {
            o.zone == Zone::Graveyard { owner: PlayerId(0) } && o.oracle_id == ainok_def.oracle_id
        })
        .unwrap();
    assert!(!gy.face_down && gy.names == Some(vec!["Ainok Survivalist".into()]));

    let mut g = setup(
        &[HERMIT],
        "any; profile=face-down; unstarted; empty; 0H Thelonite Hermit; 0B Forest*2",
    );
    let before = g.observe_seat(1);
    exec(
        &mut g,
        "cast_down 0; pay 1,2; chk stack=0; chk zone 0=H0; chk face_down 0=n; recover",
    );
    let after = g.observe_seat(1);
    assert!(after.view.known_searched_hand.is_empty() && after.view.objects == before.view.objects);
}

#[test]
fn morph_megamorph_land_legend_and_cast_quotes() {
    // Morph special action: no stack, mid-payment recovery, same ObjectId, trigger creates 4 2/2 Saprolings.
    let printed = mtg_witness::lower(HERMIT);
    let mut g = setup(
        &[HERMIT],
        "any; profile=face-down; unstarted; empty; 0H Thelonite Hermit; 1B Grizzly Bears; 0B Forest*8",
    );
    exec(
        &mut g,
        "cast_down 0; pay 2..=4; settle_stack; req; chk can_face_up 0=y; chk can_face_up 1=n",
    );
    let hermit = g.obj(0);
    exec(&mut g, "face_up 0; chk stack=0");
    let pay = g.req();
    let Shape::Pay { cost, .. } = &pay.shape else {
        panic!("morph pay")
    };
    assert_eq!(*cost, printed.face_down.as_ref().unwrap().cost);
    exec(&mut g, "mana 5; recover; pay 6..=9");
    assert!(
        g.obj(0) == hermit
            && g.state.rules.stack[0].source == Some(hermit)
            && g.state.rules.priority == PlayerId(0)
    );
    check(
        &g,
        "face_down 0=n; zone 0=B; subtypes 0=Elf,Shaman; pt 0=1/1; stack=1",
    );
    assert!(
        !seen(&g.observe_seat(1), Zone::Battlefield)
            .oracle_id
            .is_empty()
    );
    exec(
        &mut g,
        "settle_stack; chk can_face_up 0=n; chk tok 0=4; chk pt T0=2/2; chk pt T3=2/2; recover",
    );

    // Megamorph adds +1/+1 counter with "megamorph" route and triggers target destruction.
    let mut g = setup(
        &[AINOK],
        "any; profile=face-down; unstarted; empty; 0H Ainok Survivalist; 1B Glorious Anthem; 0B Forest*6",
    );
    exec(&mut g, "cast_down 0; pay 2..=4; settle_stack");
    let ainok = g.obj(0);
    exec(&mut g, "face_up 0; req");
    assert!(
        seen(&g.observe_seat(1), Zone::Battlefield)
            .oracle_id
            .is_empty()
    );
    exec(
        &mut g,
        "pay 5,6; chk face_down 0=n; chk ctr 0:+1=1; chk pt 0=3/2",
    );
    assert!(g.state.rules.history.records.iter().any(|r| matches!(
        &r.fact, mtg_core::HistoryFact::CountersPlaced { change, route, .. }
        if change.placed_by == [PlayerId(0)] && change.delta() == 1.into()
            && serde_json::to_value(route).unwrap() == "megamorph"
            && matches!(change.holder, CounterHolder::Object { object, .. } if object == ainok)
    )));
    assert!(crate::placed_on_creature(&g, 0) && !crate::placed_on_creature(&g, 1));
    exec(&mut g, "t 1; settle_stack; chk zone 1=G1; recover");

    // Zoetic Cavern: land with morph (no mana face-down, turning face up isn't a land play, regains mana).
    let mut g = setup(
        &[CAVERN],
        "any; profile=face-down; unstarted; empty; 0H Zoetic Cavern; 1B Grizzly Bears; 0B Forest*5",
    );
    exec(
        &mut g,
        "req; chk can_land 0=y; chk can_cast 0=n; cast_down 0; pay 2..=4; settle_stack; chk can_mana 0=n",
    );
    let played = g.state.rules.turn.lands_played;
    exec(
        &mut g,
        "face_up 0; pay 5,6; chk kind 0=Land; chk can_mana 0=y; recover",
    );
    assert_eq!(g.state.rules.turn.lands_played, played);

    // Akroma: face-down legend has no legendary/keywords/abilities until face up.
    let mut g = setup(
        &[AKROMA],
        "any; profile=face-down; unstarted; empty; 0H Akroma, Angel of Fury; 0B Mountain*9",
    );
    exec(
        &mut g,
        "cast_down 0; pay 2..=4; settle_stack; chk kw 0=-; chk can_act 0=n; chk can_face_up 0=y; face_up 0; pay 1,5..=9; chk has_kw 0=flying; recover",
    );
    assert!(g.characteristics(g.obj(0)).unwrap().legendary);

    // Simulator quote with/without Sphere of Resistance + commander face-down from Command vs Hand.
    use mtg_sim::policy::{Policy, Strategy};
    for taxed in [false, true] {
        let g = setup(
            &[HERMIT, SPHERE],
            &format!(
                "any; profile=face-down; empty; 0H Thelonite Hermit; 0B Forest*3{}",
                if taxed {
                    "; 1B Sphere of Resistance"
                } else {
                    ""
                }
            ),
        );
        let o = g.observe_seat(0);
        let d = o.decision.as_ref().unwrap();
        let card = g.handle_for(PlayerId(0), g.obj(0)).unwrap();
        assert_eq!(
            g.quote_face_down_cast_cost(PlayerId(0), &card)
                .unwrap()
                .generic,
            (3 + i64::from(taxed)).into()
        );
        let want = if taxed {
            Action::Pass
        } else {
            Action::CastFaceDown { card }
        };
        assert_eq!(
            Strategy::new(&g.prepared.catalog, Policy::Develop, [0; 4])
                .choose_with_game(&o, &g)
                .unwrap(),
            d.pick_one(&Candidate::Action { action: want }).unwrap()
        );
    }
    for (zone, ok) in [("H", false), ("C", true)] {
        let g = setup(
            &[AKROMA],
            &format!(
                "any; profile=face-down; empty; 0{zone}! Akroma, Angel of Fury; 0B Mountain*3"
            ),
        );
        check(
            &g,
            &format!("can_cast_down 0={}", if ok { "y" } else { "n" }),
        );
        let q =
            g.quote_face_down_cast_cost(PlayerId(0), &g.handle_for(PlayerId(0), g.obj(0)).unwrap());
        if ok {
            assert_eq!(q.unwrap().generic, 3.into());
        } else {
            assert!(q.is_err());
        }
    }
}

/// CR 116.2h, 406.3, 702.143a: foretell exiles the card face down for {2}
/// during its owner's turn. Only the owner identifies it (no other seat, no
/// search projection), and it is cast for its foretell cost on a later turn.
#[test]
fn foretell_hides_the_card_until_a_later_turn_cast() {
    let mut g = setup(
        &[DEMON_BOLT],
        "any; empty; 0H Demon Bolt; 0B Mountain*3; 1B Grizzly Bears; libs Mountain*5",
    );
    exec(
        &mut g,
        "req; chk can_exile_hand 0=y; exile_hand 0; pay 1,2; chk zone 0=E; req; chk can_cast 0=n",
    );
    let exiled = |seat: u8| seen(&g.observe_seat(seat), Zone::Exile);
    let (own, opp) = (exiled(0), exiled(1));
    assert!(!own.oracle_id.is_empty());
    assert!(opp.names == Some(vec![]) && opp.oracle_id.is_empty() && opp.faces.is_none());
    assert_eq!(
        opp.exile_permission.map(|p| p.designation),
        Some(mtg_contracts::ExileDesignation::Foretold)
    );
    let search = SearchWorldWitness::new(&g);
    assert!(search.capture(PlayerId(1), Budget::unlimited()).is_err());
    exec(&mut g, "to_turn 0; chk can_cast 0=y");
    // CR 400.2, 702.143a: the cast makes the foretold card public; every seat links it.
    let moves = g.capture_moves(|g| exec(g, "cast 0; t 4; req; chk cost=0+R; pay 1"));
    let want = [(Zone::Exile, Zone::Stack, true, true, None)];
    assert!(moves[..2].iter().all(|m| m == &want), "{moves:?}");
    exec(&mut g, "settle_stack; chk zone 4=G1; chk zone 0=G0");
}

const GRIPTIDE: &str = record!("5a6bbc45-6cb8-40ff-9f7c-7b2c5713dd78");
const REALITY_SHIFT: &str = record!("70dc830e-d05b-4fc7-88dd-879e140b3fbf");
const ETHEREAL_AMBUSH: &str = record!("c0604afb-eae2-41c8-b390-dbc0f7e025ed");
const HUMILITY: &str = record!("ed7bdb3e-5c51-4547-9266-76a791e0b2b0");
const RELMS_SKETCHING: &str = record!("dd6601c6-810d-4883-89d2-5d31419fb1cc");
const VAULT_SKIRGE: &str = record!("64cf5d59-7bcd-4b0b-a160-c8468d4c0f60");
const UNWANTED_REMAKE: &str = record!("90aa9113-5148-486b-a1c6-b4230e6d3e41");
const MANIFEST_DREAD: &str = record!("df5a66d1-61f6-44d9-b464-3ee739e78dce");

#[test]
fn manifest_puts_library_cards_onto_the_battlefield_face_down() {
    // CR 701.40a, e: one at a time, an instant included, as private 2/2s.
    let mut g = setup(
        &[ETHEREAL_AMBUSH, AINOK, RELMS_SKETCHING],
        "any; profile=face-down; unstarted; empty; 0H Ethereal Ambush; 0B Forest*3; 0B Island*2; 0L Ainok Survivalist; 0L Lightning Bolt; 0B Forest*2; 0H Relm's Sketching; 0B Island*4",
    );
    exec(
        &mut g,
        "play 0 pay=1..=5 prio; settle; chk zone 6=B; chk zone 7=B; chk face_down 6=y; chk face_down 7=y; chk pt 7=2/2; chk kind 7=Creature; recover",
    );
    // CR 708.5: only their controller may look at them.
    let rows = |g: &Game, seat| -> Vec<_> {
        let view = g.observe_seat(seat).view;
        view.objects.into_iter().filter(|o| o.face_down).collect()
    };
    let (own, opp) = (rows(&g, 0), rows(&g, 1));
    assert!(own.len() == 2 && own.iter().all(|o| !o.oracle_id.is_empty()));
    assert!(
        opp.len() == 2
            && opp
                .iter()
                .all(|o| o.oracle_id.is_empty() && o.faces.is_none())
    );
    // CR 701.40b-c, 702.37b: a creature card turns up for its mana cost or
    // its megamorph cost; only the paid megamorph puts a counter. An
    // instant has no creature route.
    exec(
        &mut g,
        "settle_stack; req; chk can_face_up 6=y; chk can_face_up_cost 6=y; chk can_face_up_cost 7=n; chk can_face_up 7=n; face_up_cost 6; req",
    );
    // CR 701.40b: every player sees the card while its cost is paid.
    assert_eq!(
        rows(&g, 1)
            .iter()
            .filter(|o| !o.oracle_id.is_empty())
            .count(),
        1
    );
    exec(
        &mut g,
        "pay 8,9; chk face_down 6=n; chk ctr 6:+1=0; chk pt 6=2/1; recover",
    );
    // CR 707.2, 708.2: a token copy of a manifested instant is a face-up,
    // nameless 2/2.
    exec(&mut g, "play 10 t=7 pay=11..=14 prio; settle; recover");
    assert!(
        rows(&g, 0).len() == 1
            && g.observe_seat(1)
                .view
                .objects
                .iter()
                .any(|o| o.token.is_some() && !o.face_down && o.oracle_id.is_empty())
    );
    // CR 613.1f, 702.37e: a face-up Ainok would lose megamorph under
    // Humility, leaving only its mana-cost route.
    let mut g = setup(
        &[ETHEREAL_AMBUSH, AINOK, HUMILITY],
        "any; profile=face-down; unstarted; empty; 0H Ethereal Ambush; 0B Forest*3; 0B Island*2; 0L Ainok Survivalist; 0L Lightning Bolt; 0B Humility",
    );
    exec(
        &mut g,
        "play 0 pay=1..=5 prio; settle; req; chk can_face_up 6=n; chk can_face_up_cost 6=y",
    );
    // CR 107.4f, 119.4, 701.40b: a manifested Phyrexian creature card turns
    // up after announcing how its symbol is paid, here with 2 life.
    let mut g = setup(
        &[ETHEREAL_AMBUSH, VAULT_SKIRGE],
        "any; profile=face-down; unstarted; empty; life 0=20; 0H Ethereal Ambush; 0B Forest*3; 0B Island*2; 0L Vault Skirge; 0L Forest; 0B Swamp",
    );
    exec(
        &mut g,
        "play 0 pay=1..=5 prio; settle; settle_stack; req; face_up_cost 6; req; recover",
    );
    reject_forged(
        &g,
        |s| s["frame"]["payment"]["hybrid"] = serde_json::json!(["pay_two_life"]),
        "special action payment invariant",
    );
    exec(&mut g, "hyb life; req; recover");
    reject_forged(
        &g,
        |s| {
            s["frame"]["payment"]
                .as_object_mut()
                .unwrap()
                .remove("hybrid");
        },
        "special action payment invariant",
    );
    exec(&mut g, "pay 8; chk face_down 6=n; chk life 0=18; recover");
    // CR 701.40a: the controller of the exiled creature manifests from their own library.
    let mut g = setup(
        &[REALITY_SHIFT],
        "any; profile=face-down; unstarted; empty; 0H Reality Shift; 0B Island*2; 1B Grizzly Bears; 1L Forest",
    );
    exec(
        &mut g,
        "play 0 t=3 pay=1,2 prio; settle; chk zone 3=E; chk zone 4=B; chk ctrl 4=1; chk face_down 4=y; recover",
    );
    // CR 708.9: a conceding owner's manifested card is revealed as it leaves.
    exec(&mut g, "concede 1; req; recover");
    assert!(g.observe_seat(0).view.revealed_face_down.len() == 1);
}

#[test]
fn manifest_dread_chooses_one_of_two_privately() {
    // CR 701.62a: the destroyed creature's controller looks at their top two,
    // manifests one and puts the other into their graveyard.
    let mut g = setup(
        &[UNWANTED_REMAKE, AINOK],
        "any; profile=face-down; unstarted; empty; 0H Unwanted Remake; 0B Plains; 1B Grizzly Bears; 1L Ainok Survivalist; 1L Forest; 1L Island",
    );
    exec(
        &mut g,
        "play 0 t=2 pay=1 prio; choice; chk reason=1:ChooseInspected; chk offer_slot 0=1..1; chk private 1=2; recover",
    );
    // The saved actor is the measured controller, never the caster.
    reject_forged(
        &g,
        |s| {
            let mut frames = s["frames"].as_array_mut().unwrap().iter_mut();
            let action = frames.find(|f| f["task"]["stage"]["stage"] == "finish_player_action");
            action.unwrap()["task"]["stage"]["player"] = 0.into();
        },
        "player action",
    );
    exec(
        &mut g,
        "pickc 4; settle; chk zone 2=G1; chk zone 4=B; chk ctrl 4=1; chk face_down 4=y; chk zone 3=G1; chk zone 5=L1; recover",
    );
    // CR 701.62b: with an empty library the action still completes.
    let mut g = setup(
        &[MANIFEST_DREAD],
        "any; profile=face-down; unstarted; empty; 0H Manifest Dread; 0B Forest*2",
    );
    exec(
        &mut g,
        "play 0 pay=1,2 prio; settle; chk zone 0=G0; recover",
    );
}

const FIGHT_RIGGING: &str = record!("117d89b2-b4c0-4421-a631-37810c0e0969");
const MOSSWORT_BRIDGE: &str = record!("7cb9e29f-835f-4155-a2a5-4b778866c773");

// CR 702.75a, 406.3: hideaway exiles a card face down that its controller
// may look at; CR 305.2a, 608.2g: the combat trigger plays it as the turn's
// land play, from exile, mid-resolution.
#[test]
fn fight_rigging_plays_its_hidden_land_from_a_combat_trigger() {
    let mut g = setup(
        &[FIGHT_RIGGING],
        "0H Fight Rigging; 0B Forest*3; 0B Yargle and Multani; 0L Forest; 0L Island*4; 0H Forest",
    );
    exec(
        &mut g,
        "play 0 pay=1,2,3 prio; pass 4; pass 4; req; pickc 5; req; chk zone 5=E; chk face_down 5=y; restore; \
         to_choice; t 4; pass 4",
    );
    exec(
        &mut g,
        "req; chk offer_count=2; land 5; req; chk zone 5=B; chk ctr 4:+1=1; \
         to Main2; chk can_land 10=n",
    );
}

// CR 208.3, 608.2h: the creatures' power totals exactly 10. CR 406.3,
// 305.2b: the hidden land is unplayable after the turn's land play, yet the
// play is still prompted (Decline only), so the prompt reveals nothing.
#[test]
fn mosswort_bridge_totals_creature_power_and_always_prompts() {
    let mut g = setup(
        &[MOSSWORT_BRIDGE],
        "0H Mosswort Bridge; 0B Forest*2; 0B Colossal Dreadmaw; 0B Grizzly Bears*2; 0H Forest; \
         0L Forest; 0L Grizzly Bears; 0L Island*2",
    );
    exec(
        &mut g,
        "land 0; pass 4; req; pickc 7; req; chk face_down 7=y; to_main 0; land 6; act 0; pay 1; pass 4; req",
    );
    let other = g.observe_seat(1);
    assert!(other.decision_context.is_none() && other.decision.is_none());
    assert!(
        other
            .view
            .objects
            .iter()
            .filter(|o| o.zone == Zone::Exile)
            .all(|o| o.oracle_id.is_empty() && o.characteristics.is_none())
    );
    exec(
        &mut g,
        "chk offer_count=1; flag decline; req; chk zone 7=E; restore",
    );
}

// CR 508.1, 608.2i: two creatures attacking twice still count as two.
// CR 120.4: the damage threshold must be met by one opponent.
#[test]
fn hideaway_play_reads_this_turns_attackers_and_per_opponent_damage() {
    let cards = [
        record!("3589bcfc-42b0-414a-adce-bc690dc631c8"), // Windbrisk Heights
        record!("690c7f8e-fea2-4920-afa7-02ff120701a1"), // Spinerock Knoll
        record!("dc1c0e8c-d0c1-445c-968f-7dec91e5d5fc"), // Relentless Assault
    ];
    let heights = "0H Windbrisk Heights; 0B Plains; 0B Grizzly Bears*3";
    let knoll = "0H Spinerock Knoll; 0B Mountain; 0B Colossal Dreadmaw; 0B Grizzly Bears*2";
    let stays = "chk reason=Priority; chk zone 5=E";
    let plays = "land 5; req; chk zone 5=B";
    for (board, attacks, outcome) in [
        (
            heights,
            "2->1,3->2; to Main2; play 9 pay=10..=13; recover; atk 2->1,3->2",
            stays,
        ),
        (heights, "2->1,3->1,4->2", plays),
        (knoll, "2->1,3->2", stays),
        (knoll, "2->1,3->1", plays),
    ] {
        let mut g = setup(
            &cards,
            &format!("{board}; 0L Forest; 0L Island*3; 0H Relentless Assault; 0B Mountain*4"),
        );
        exec(
            &mut g,
            &format!(
                "land 0; pass 4; req; pickc 5; req; to_main 0; atk {attacks}; to Main2; act 0; pay 1; pass 4; req"
            ),
        );
        // CR 400.2, 702.75a: the played hidden card is public; every seat links it.
        let moves = g.capture_moves(|g| exec(g, outcome));
        let want =
            &[(Zone::Exile, Zone::Battlefield, true, true, None)][..usize::from(outcome == plays)];
        assert!(moves[..2].iter().all(|m| m == want), "{moves:?}");
    }
}
