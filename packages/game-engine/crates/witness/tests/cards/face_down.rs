//! CR 116.2b, 201.2, 406.3, 601.2f, 701.40, 701.62, 702.37, 702.75, 702.143, 708:
//! morph, megamorph, foretell, manifest, manifest dread, and hideaway.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, reject_forged, setup};

const GARDENER: &str = record!("15dca6a7-8367-4b86-a86c-e44f10fb3c53");
const NOTE: &str = record!("49c0aac5-d650-4ada-a194-3bf77f104bc1");
const WHISPERWOOD: &str = record!("8ec7c7ce-23a5-4ba7-8cfd-4caf8601a9c8");
const HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const AINOK: &str = record!("7a5dae5f-29ab-4996-b236-c754de8769bc");
const DEMON_BOLT: &str = record!("6e786f0b-e2cb-40ee-96bc-81945a0b35a3");
const ETHEREAL_AMBUSH: &str = record!("c0604afb-eae2-41c8-b390-dbc0f7e025ed");
const RELMS_SKETCHING: &str = record!("dd6601c6-810d-4883-89d2-5d31419fb1cc");
const UNWANTED_REMAKE: &str = record!("90aa9113-5148-486b-a1c6-b4230e6d3e41");
const FIGHT_RIGGING: &str = record!("117d89b2-b4c0-4421-a631-37810c0e0969");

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
fn morph_megamorph_privacy_reveal_and_reversal() {
    let hermit_def = mtg_witness::lower(HERMIT);
    // Two different face-down cards produce identical opponent views and distinct controller views.
    let views = [
        ["Thelonite Hermit", "Ainok Survivalist"],
        ["Ainok Survivalist", "Thelonite Hermit"],
    ]
    .map(|[a, b]| {
        let mut g = setup(
            &[HERMIT, AINOK],
            &format!("any; profile=face-down; unstarted; empty; 0H {a}; 0H {b}; 0B Forest*8"),
        );
        exec(&mut g, "cast_down 0; pay 2..=4; settle_stack");
        [g.observe_seat(1), g.observe_seat(0)]
    });
    assert!(views[0][0] == views[1][0] && views[0][1] != views[1][1]);

    // Morph special action: no stack, mid-payment recovery, same ObjectId, trigger creates 4 2/2 Saprolings.
    let mut g = setup(
        &[HERMIT],
        "any; profile=face-down; unstarted; empty; 0H Thelonite Hermit; 1B Grizzly Bears; 0B Forest*8",
    );
    exec(
        &mut g,
        "cast_down 0; req; chk cost=3; pay 2..=4; settle_stack; req; chk can_face_up 0=y; chk can_face_up 1=n",
    );
    let hermit = g.obj(0);
    assert_face_down_2_2(&g.characteristics(hermit).unwrap());
    exec(&mut g, "face_up 0; chk stack=0; mana 5; recover; pay 6..=9");
    assert!(g.obj(0) == hermit && g.state.rules.stack[0].source == Some(hermit));
    check(
        &g,
        "face_down 0=n; zone 0=B; subtypes 0=Elf,Shaman; pt 0=1/1; stack=1",
    );
    exec(
        &mut g,
        "settle_stack; chk can_face_up 0=n; chk tok 0=4; chk pt T0=2/2; recover",
    );

    // Megamorph adds +1/+1 counter and triggers target destruction.
    let mut g = setup(
        &[AINOK],
        "any; profile=face-down; unstarted; empty; 0H Ainok Survivalist; 1B Glorious Anthem; 0B Forest*6",
    );
    exec(
        &mut g,
        "cast_down 0; pay 2..=4; settle_stack; face_up 0; pay 5,6; chk face_down 0=n; chk ctr 0:+1=1; chk pt 0=3/2; t 1; settle_stack; chk zone 1=G1; recover",
    );

    // Leaving battlefield reveals face-down card to every seat; reversed cast stays unrevealed.
    let mut g = setup(
        &[HERMIT],
        "any; profile=face-down; unstarted; empty; 0H Thelonite Hermit; 0B Forest*3; 0H Unsummon; 0B Island",
    );
    exec(&mut g, "cast_down 0; pay 1..=3; settle_stack");
    let moves = capture_moves(&mut g, |g| exec(g, "play 4 t=0 pay=5"));
    exec(&mut g, "chk zone 0=H0; chk face_down 0=n; recover");
    assert_eq!(
        moves[1],
        [(
            Zone::Battlefield,
            Zone::Hand { owner: PlayerId(0) },
            true,
            false,
            Some(hermit_def.oracle_id.clone())
        )]
    );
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

type Move = (Zone, Zone, bool, bool, Option<String>);

fn capture_moves(g: &mut Game, script: impl FnOnce(&mut Game)) -> [Vec<Move>; 4] {
    g.capture_table_events(script).map(|seat| {
        seat.into_iter()
            .filter_map(|event| match event {
                VisibleTableEvent::Moved {
                    from,
                    to,
                    previous,
                    successor,
                    oracle_id,
                    ..
                } => Some((from, to, previous.is_some(), successor.is_some(), oracle_id)),
                _ => None,
            })
            .collect()
    })
}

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
    let (own, opp) = (
        seen(&g.observe_seat(0), Zone::Exile),
        seen(&g.observe_seat(1), Zone::Exile),
    );
    assert!(!own.oracle_id.is_empty() && opp.oracle_id.is_empty() && opp.names == Some(vec![]));
    let search = SearchWorldWitness::new(&g);
    assert!(search.capture(PlayerId(1), Budget::unlimited()).is_err());
    exec(&mut g, "to_turn 0; chk can_cast 0=y");
    let moves = capture_moves(&mut g, |g| exec(g, "cast 0; t 4; req; chk cost=0+R; pay 1"));
    assert_eq!(
        g.observe_seat(0).view.stack.last().unwrap().base_cost,
        Some(ManaCost {
            generic: Quantity::zero(),
            colored: vec![Color::R],
        })
    );
    assert!(
        moves[..2]
            .iter()
            .all(|m| m == &[(Zone::Exile, Zone::Stack, true, true, None)])
    );
    exec(&mut g, "settle_stack; chk zone 4=G1; chk zone 0=G0");
}

#[test]
fn manifest_manifest_dread_and_hideaway() {
    // CR 701.58, 702.21: cloak, decline ward, then pay the creature's mana cost.
    let mut g = setup(
        &[NOTE],
        "any; empty; 0B Ransom Note; 0L Grizzly Bears; 0B Forest*4; 1H Unsummon; 1B Island*3",
    );
    exec(
        &mut g,
        "act 0; mode 0; pay 2,3; settle; pass; cast 6; t 1; pay 7; req; chk stack=2; recover",
    );
    for seat in 0..4 {
        let view = g.observe_seat(seat);
        let row = seen(&view, Zone::Battlefield);
        assert_eq!(row.face_down_abilities.len(), 1);
        assert_eq!(row.oracle_id.is_empty(), seat != 0);
        assert!(row.names.as_ref().is_none_or(Vec::is_empty));
        let ward = view.view.stack.last().unwrap().triggered.as_ref().unwrap();
        assert!(ward.oracle_id.is_none() && ward.source_name.is_none());
        assert_eq!(ward.source.as_ref().unwrap().announced, row.handle);
    }
    let mut paid = g.fork();
    exec(&mut paid, "choice; opt y; pay 8,9; settle; chk zone 1=H0");
    exec(
        &mut g,
        "choice; chk reason=1:OptionalEffect; opt n; settle; chk zone 6=G1; chk zone 1=B; face_up_cost 1; pay 4,5; chk face_down 1=n",
    );

    // CR 702.168, 707.10: {3} to cast, {G} to turn up, then search.
    // The face-up spell copy keeps its ward when the original turns up.
    let mut g = mtg_witness::board_defs([
        mtg_witness::lower(GARDENER),
        super::entry_x::permanent_spell_copier(),
    ])
    .hand(0, "Nervous Gardener")
    .hand(0, "Synthetic Permanent Spell Copier")
    .battlefield_n(0, "Forest", 4)
    .battlefield_n(0, "Island", 2)
    .libraries("Island", 1)
    .seed([1; 32])
    .start();
    exec(
        &mut g,
        "cast_down 0; req; chk cost=3; pay 2..=4; cast 1; t s0; pay 6,7; settle; face_up 0; pay 5; choice; pickc 8; settle; chk zone 8=H0; chk face_down 0=n",
    );
    assert!(
        g.observe_seat(1)
            .view
            .objects
            .iter()
            .any(|o| o.token.is_some() && !o.face_down && o.face_down_abilities.len() == 1)
    );

    // CR 611.2c: only the face-up nontoken creature gains the dies trigger.
    let mut g = setup(
        &[WHISPERWOOD, HERMIT],
        "any; empty; 0B Whisperwood Elemental; 0B Grizzly Bears; 0H Thelonite Hermit; 0B Forest*3; 0H Lightning Bolt*2; 0B Mountain*2; 0L Island; 0L Plains",
    );
    exec(
        &mut g,
        "cast_down 2; pay 3..=5; settle; act 0; settle; play 6 t=2 pay=8; chk zone 2=G0; chk zone 10=L0; play 7 t=1 pay=9; settle; chk zone 1=G0; chk face_down 10=y; chk zone 11=L0",
    );

    // CR 701.40: manifest puts library cards onto battlefield face down; creature turns up for mana cost, instant cannot; token copy is face-up nameless 2/2.
    let mut g = setup(
        &[ETHEREAL_AMBUSH, AINOK, RELMS_SKETCHING],
        "any; profile=face-down; unstarted; empty; 0H Ethereal Ambush; 0B Forest*3; 0B Island*2; 0L Ainok Survivalist; 0L Lightning Bolt; 0B Forest*2; 0H Relm's Sketching; 0B Island*4",
    );
    exec(
        &mut g,
        "play 0 pay=1..=5 prio; settle; chk zone 6=B; chk zone 7=B; chk face_down 6=y; chk face_down 7=y; chk pt 7=2/2; chk kind 7=Creature; recover",
    );
    exec(
        &mut g,
        "settle_stack; req; chk can_face_up 6=y; chk can_face_up_cost 6=y; chk can_face_up_cost 7=n; chk can_face_up 7=n; face_up_cost 6; pay 8,9; chk face_down 6=n; chk ctr 6:+1=0; chk pt 6=2/1; recover",
    );
    exec(&mut g, "play 10 t=7 pay=11..=14 prio; settle; recover");
    assert!(
        g.observe_seat(1)
            .view
            .objects
            .iter()
            .any(|o| o.token.is_some() && !o.face_down && o.oracle_id.is_empty())
    );

    // CR 701.62: manifest dread looks at top two, manifests one and puts other in graveyard.
    let mut g = setup(
        &[UNWANTED_REMAKE, AINOK],
        "any; profile=face-down; unstarted; empty; 0H Unwanted Remake; 0B Plains; 1B Grizzly Bears; 1L Ainok Survivalist; 1L Forest; 1L Island",
    );
    exec(
        &mut g,
        "play 0 t=2 pay=1 prio; choice; chk reason=1:ChooseInspected; chk offer_slot 0=1..1; chk private 1=2; recover",
    );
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

    // CR 702.75a, 305.2a: hideaway exiles face down and plays the hidden land mid-resolution.
    let mut g = setup(
        &[FIGHT_RIGGING],
        "0H Fight Rigging; 0B Forest*3; 0B Yargle and Multani; 0L Forest; 0L Island*4; 0H Forest",
    );
    exec(
        &mut g,
        "play 0 pay=1,2,3 prio; pass 4; pass 4; req; pickc 5; req; chk zone 5=E; chk face_down 5=y; restore; \
         to_choice; t 4; pass 4; req; chk offer_count=2; land 5; req; chk zone 5=B; chk ctr 4:+1=1; \
         to Main2; chk can_land 10=n",
    );
}

#[test]
fn listed_face_down_entry() {
    let mut g = setup(
        &[record!("1fa20b05-cc06-4fb7-ae76-677a29e2185a"), AINOK],
        "any; 0B Yedora, Grave Gardener; 0B Ainok Survivalist; 0H Lightning Bolt; 0B Mountain",
    );
    exec(&mut g, "play 2 t=1 pay=3 prio; to_choice");
    let moves = capture_moves(&mut g, |g| exec(g, "opt y; settle"));
    let forest = seen(&g.observe_seat(1), Zone::Battlefield);
    assert!(forest.face_down && forest.oracle_id.is_empty() && forest.names == Some(vec![]));
    let c = forest.characteristics.unwrap();
    assert!(
        c.has_type(CardKind::Land) && c.has_subtype("Forest") && !c.has_type(CardKind::Creature)
    );
    assert!(matches!(
        moves[1].as_slice(),
        [(Zone::Graveyard { .. }, Zone::Battlefield, _, _, None)]
    ));
    exec(
        &mut g,
        "chk can_face_up_cost 1=n; chk can_face_up 1=y; mana 1; req; chk tap 1=y; chk mana 0=G:1; recover",
    );
}
