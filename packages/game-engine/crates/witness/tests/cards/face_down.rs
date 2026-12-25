//! CR 116.2b, 201.2, 406.3, 601.2f, 701.40, 701.62, 702.37, 702.75, 702.143, 708:
//! morph, megamorph, foretell, manifest, manifest dread, and hideaway.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, reject_forged, run_cases, setup};

const ANGEL: &str = record!("2f6e9ab8-6951-4c5f-bcde-0e96e0fe87f2");
const IMPULSE: &str = record!("584cf0fd-112a-4ca6-9c0e-1f3228a7d325");
const KARADOR: &str = record!("304c194f-fa0b-42e5-93ca-8c587181d33c");
const GARDENER: &str = record!("15dca6a7-8367-4b86-a86c-e44f10fb3c53");
const ENGINEER: &str = record!(witness_only "2f920bf2-6a49-47c2-be3c-9787c377673b");
const NOTE: &str = record!("49c0aac5-d650-4ada-a194-3bf77f104bc1");
const WHISPERWOOD: &str = record!("8ec7c7ce-23a5-4ba7-8cfd-4caf8601a9c8");
const HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const AINOK: &str = record!("7a5dae5f-29ab-4996-b236-c754de8769bc");
const DEMON_BOLT: &str = record!("6e786f0b-e2cb-40ee-96bc-81945a0b35a3");
const ETHEREAL_AMBUSH: &str = record!("c0604afb-eae2-41c8-b390-dbc0f7e025ed");
const RELMS_SKETCHING: &str = record!("dd6601c6-810d-4883-89d2-5d31419fb1cc");
const UNWANTED_REMAKE: &str = record!("90aa9113-5148-486b-a1c6-b4230e6d3e41");
const FIGHT_RIGGING: &str = record!("117d89b2-b4c0-4421-a631-37810c0e0969");
const TRAIL: &str = record!("0e09aaba-5c32-4a45-8a07-b69e873510ef");
const AMBUSHERS: &str = record!("2373e035-25f7-473a-9386-2093f77d3f94");
const IDENTITY: &str = record!("901d3027-4394-481e-9a0e-dec4513d9f88");
const SCROLL: &str = record!("c15c13d2-8db9-4801-a1f0-f087f2551c92");
const AMALGAM: &str = record!("f60cd1d8-eeb6-41a3-af32-3e2a54937ca2");
const WEAPON: &str = record!("104565b1-2db8-4c01-ae3d-14087768be45");
const PIPES: &str = record!("1b8870fd-2d8a-42af-8173-b747d8d4c04f");
const GONTI: &str = record!("d5be0ff6-39d9-4f9f-a028-e62dc38463f2");
const EXTRACT: &str = record!("5c30a92b-2e88-4e66-b0a5-fa05304136e7");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const BACKSLIDE: &str = record!(witness_only "6d9746bc-0b72-4ac4-b48a-742b63b1c41b");
const CYBER_CONVERSION: &str = record!(witness_only "33761c1a-9848-45bf-b934-123cebab566b");
const HYDRA: &str = record!(witness_only "637ddd65-112d-40f7-9bab-a61724d9165c");
const WARDEN: &str = record!(witness_only "439e59ab-0350-4729-9352-60e697eaa78d");
const IXIDOR: &str = record!(witness_only "90b98aa7-c8d0-4853-887c-164f8160c3f3");
const CLONE: &str = record!("42226b87-0746-4ebf-9fd0-108d508462af");
const HERON: &str = record!("1cadb1e1-19b6-4ce5-8eb5-7851cec7dfa3");
const BIOMASS: &str = record!("2dbe8aaa-2e34-4552-8da7-cf8ecbbaa7b6");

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

fn capture_moves(g: &mut Game, script: impl FnOnce(&mut Game)) -> Seats<Vec<Move>> {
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
    // CR 406.3, 734.1: a cancelled cast hides the card from the same seats again.
    let exiled = |g: &Game| {
        [0, 1, 2, 3].map(|seat| {
            let row = seen(&g.observe_seat(seat), Zone::Exile);
            (row.oracle_id, row.names, row.exile_permission)
        })
    };
    let before = exiled(&g);
    exec(&mut g, "cast 0; t 4; recover");
    reject_forged(
        &g,
        |s| drop(s["frame"]["cast"].as_object_mut().unwrap().remove("before")),
        "casting frame",
    );
    exec(&mut g, "cancel; recover");
    assert!(exiled(&g) == before);
    check(&g, "can_cast 0=y");
    let moves = capture_moves(&mut g, |g| exec(g, "cast 0; t 4; req; chk cost=0+R; pay 1"));
    assert_eq!(
        g.observe_seat(0).view.stack.last().unwrap().base_cost,
        Some(ManaCost::new(Quantity::zero(), vec![Color::R]))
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
        &[NOTE, ENGINEER],
        "any; empty; 0B Ransom Note; 0L Skystreak Engineer; 0B Island*4; 1H Unsummon; 1B Island*3",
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
        assert!(row.limited_abilities.is_empty());
        assert!(row.names.as_ref().is_none_or(Vec::is_empty));
        let ward = view.view.stack.last().unwrap().triggered.as_ref().unwrap();
        assert!(ward.oracle_id.is_none() && ward.source_name.is_none());
        assert_eq!(ward.source.as_ref().unwrap().announced, row.handle);
    }
    let mut paid = g.fork();
    exec(&mut paid, "choice; opt y; pay 8,9; settle; chk zone 1=H0");
    exec(
        &mut g,
        "choice; chk reason=1:OptionalEffect; opt n; settle; chk zone 6=G1; chk zone 1=B; face_up_cost 1; pay 4,5; chk face_down 1=n; chk limited 1=ready",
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
        "settle_stack; req; chk can_face_up 6=y; chk can_face_up_cost 6=y; chk can_face_up_cost 7=n; chk can_face_up 7=n",
    );
    let turned_up = |e: &VisibleTableEvent| {
        let change = VisibleFaceChange::TurnedFaceUp;
        matches!(e, VisibleTableEvent::FaceChanged { change: c, .. } if *c == change)
    };
    let events = g.capture_table_events(|g| exec(g, "face_up_cost 6; pay 8,9"));
    assert_eq!(
        events.map(|e| e.iter().filter(|e| turned_up(e)).count()),
        [1; 4]
    );
    exec(
        &mut g,
        "chk face_down 6=n; chk ctr 6:+1=0; chk pt 6=2/1; recover",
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
         to_choice; t 4; pass 4; req; chk offer_count=2",
    );
    let seen = g.observe_seat(0);
    let hidden = seen.view.objects.iter().find(|o| o.zone == Zone::Exile);
    let among = seen.decision_context.unwrap().among;
    assert_eq!(among, [hidden.unwrap().handle.clone()]);
    exec(
        &mut g,
        "land 5; req; chk zone 5=B; chk ctr 4:+1=1; \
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

#[test]
fn any_permanent_turned_face_up() {
    // CR 603.2c, 708.8: your permanent's front face is what turned up; an
    // opponent's is not yours.
    let mut g = setup(
        &[TRAIL, SCROLL],
        "any; empty; 0B Trail of Mystery; 0B Scroll of Fate; 0H Grizzly Bears; 0B Forest*2; 1B Scroll of Fate; 1H Grizzly Bears; 1B Forest*2; 0L Forest",
    );
    exec(
        &mut g,
        "act 1; to_choice; opt n; settle; face_up_cost 2; pay 3,4; chk stack=1; chk pt 2=2/2; restore; settle; chk pt 2=4/4; \
         pass; act 5; settle; pass; face_up_cost 6; pay 7,8; chk face_down 6=n; chk stack=0; chk pt 6=2/2",
    );

    // "Another" leaves out its own turn; "this or another" counts it.
    let mut g = setup(
        &[AMBUSHERS, IDENTITY],
        "any; empty; 0H Salt Road Ambushers; 0H True Identity; 0B Forest*11; 0B Plains; 0L Island*2",
    );
    exec(
        &mut g,
        "cast_down 0; pay 2..=4; settle; cast_down 1; pay 5..=7; settle; face_up 0; pay 8..=12; chk stack=0; chk ctr 0:+1=1; \
         face_up 1; pay 13; chk stack=1; to_choice; restore; pick -; settle; chk hand 0=1; chk ctr 0:+1=1",
    );

    // CR 701.3a: the turned permanent itself moves onto its target.
    let mut g = setup(
        &[WEAPON],
        "any; empty; 0H Concealed Weapon; 0B Grizzly Bears; 0B Mountain*6",
    );
    exec(
        &mut g,
        "cast_down 0; pay 2..=4; settle; face_up 0; pay 5..=7; to_choice; t 1; settle; chk attach 0=1; chk pt 1=5/2",
    );
}

/// The same script over two hidden cards: what every other seat sees and is
/// told must match, and only the controller may tell them apart (CR 708.5).
fn hidden_from_the_table(cards: &[&str], board: &str, pair: [&str; 2], script: &str) -> Game {
    let worlds = [pair, [pair[1], pair[0]]].map(|[a, b]| {
        let board = board.replace("{a}", a).replace("{b}", b);
        let mut g = setup(cards, &board);
        let events = g.capture_table_events(|g| exec(g, script));
        (events, [0, 1, 2, 3].map(|seat| g.observe_seat(seat)), g)
    });
    let [(events, views, g), (other_events, other_views, _)] = worlds;
    assert!(views[0] != other_views[0]);
    assert!(events[1..] == other_events[1..] && views[1..] == other_views[1..]);
    g
}

#[test]
fn manifest_from_a_hand_or_another_library() {
    // CR 701.40a, g: a chosen instant enters face down and stays so.
    let mut g = hidden_from_the_table(
        &[SCROLL],
        "any; empty; 0B Scroll of Fate; 0H {a}; 0H {b}; 0B Mountain*4",
        ["Lightning Bolt", "Unsummon"],
        "act 0; choice; restore; pickc 1; settle; chk face_down 1=y; chk pt 1=2/2; chk zone 2=H0; recover",
    );
    exec(&mut g, "req; chk can_face_up_cost 1=n; chk can_face_up 1=n");

    // The controller may look, the owner may not; it dies to its owner.
    let mut g = hidden_from_the_table(
        &[AMALGAM],
        "any; empty; 0B Thieving Amalgam; 1L {a}; 1L {b}; 0B Grizzly Bears; 0H Lightning Bolt*2; 0B Mountain*2",
        ["Unsummon", "Forest"],
        "to_turn 1; settle; chk zone 1=B; chk ctrl 1=0; chk face_down 1=y; chk zone 2=L1; recover",
    );
    exec(
        &mut g,
        "pass; pass; pass; play 4 t=1 pay=6; settle; chk zone 1=G1; chk life 1=38; chk life 0=42; \
         pass; pass; pass; play 5 t=3 pay=7; settle; chk zone 3=G0; chk life 0=42",
    );

    // CR 701.62a: two whole actions, each entry drawing a card.
    let mut g = setup(
        &[PIPES],
        "any; empty; 0H They Came from the Pipes; 0B Island*5; 0L Grizzly Bears; 0L Forest; 0L Unsummon; 0L Plains; 0L Island*2",
    );
    exec(
        &mut g,
        "play 0 pay=1..=5 prio; choice; pickc 6; choice; restore; pickc 8; settle; \
         chk face_down 6=y; chk face_down 8=y; chk zone 7=G0; chk zone 9=G0; chk hand 0=2; chk lib 0=0",
    );
}

#[test]
fn cards_looked_at_and_exiled_face_down_are_played_by_the_looker() {
    // CR 406.3, 609.4b: the looker keeps looking after the source leaves, the
    // owner never may, and {G}{G} is paid with other colors.
    let mut g = hidden_from_the_table(
        &[GONTI],
        "any; 0H Gonti, Lord of Luxury; 0B Swamp*6; 0B Mountain; 0H Lightning Bolt; 1L {a}; 1L {b}; 1L Island*3",
        ["Grizzly Bears", "Forest"],
        "play 0 pay=1..=4 prio; to_choice; t p1; choice; chk private 0=4; restore; pickc 9; settle; \
         play 8 t=0 pay=7; chk zone 0=G0; chk zone 9=E; chk zone 10=L1; recover",
    );
    exec(&mut g, "restore");
    let looked = [0, 1].map(|seat| seen(&g.observe_seat(seat), Zone::Exile).oracle_id);
    assert!(!looked[0].is_empty() && looked[1].is_empty());
    exec(
        &mut g,
        "to_main 1; chk can_cast 9=n; to_main 0; cast 9; pay 5,6; settle; chk zone 9=B; chk ctrl 9=0; recover",
    );

    // CR 107.3b, 118.9: a free cast asks for neither X nor hybrid colors.
    let mut g = hidden_from_the_table(
        &[EXTRACT, BIOMASS, TWINCAST],
        "any; empty; 0H Extract Power; 0B Island*6; 0B Grizzly Bears; 0L Forest; 1L Biomass Mutation; 2L {a}; 3L {b}; 0H Twincast; 0B Island*2",
        ["Lightning Bolt", "Unsummon"],
        "play 0 pay=1..=6; chk exile=4; recover",
    );
    exec(
        &mut g,
        "land 8; req; chk zone 8=B; cast 9; req; chk stack=1; recover",
    );
    reject_forged(
        &g,
        |s| s["stack"][0]["declaration"]["x"] = "3".into(),
        "announces no X",
    );
    // CR 707.10: a copy has the same X, and no hybrid choice to repeat.
    exec(
        &mut g,
        "cast 12; t s0; pay 13,14; pass 4; req; chk stack=2; recover; settle; chk zone 7=G0; chk zone 9=G1; chk exile=2",
    );
}

#[test]
fn morph_casts_from_every_zone_a_permission_opens() {
    run_cases(&[
        (
            "CR 702.37c: from exile, for {3}",
            &[IMPULSE, ANGEL],
            "any; 0H Reckless Impulse; 0B Mountain*2; 0L Exalted Angel; 0L Island; 0B Plains*3; libs Island*6",
            "play 0 pay=1,2; chk zone 3=E; req; chk can_cast_down 3=y; cast_down 3; req; chk cost=3; pay 5..=7; recover; settle",
            "zone 3=B; face_down 3=y; pt 3=2/2",
        ),
        (
            "Karador's one creature spell each turn: the face-down cast uses it up",
            &[KARADOR, ANGEL, HERMIT],
            "any; 0B Karador, Ghost Chieftain; 0G Exalted Angel; 0G Thelonite Hermit; 0B Plains*6",
            "req; chk can_cast_down 1=y; chk can_cast_down 2=y; cast_down 1; cancel; req; chk can_cast_down 2=y; cast_down 1; pay 3..=5; recover; settle; req; chk can_cast_down 2=n",
            "zone 1=B; face_down 1=y; zone 2=G0",
        ),
    ]);

    // CR 108.3, 406.3, 708.5: another player's card, which only the caster has seen.
    let g = hidden_from_the_table(
        &[GONTI, HERMIT, AINOK],
        "any; 0H Gonti, Lord of Luxury; 0B Swamp*7; 1L {a}; 1L {b}; 1L Island*3",
        ["Thelonite Hermit", "Ainok Survivalist"],
        "play 0 pay=1..=4 prio; to_choice; t p1; choice; pickc 8; settle; cast_down 8; req; chk cost=3; pay 5..=7; recover; settle; recover",
    );
    check(&g, "zone 8=B; ctrl 8=0; face_down 8=y");
}

/// CR 708.2a-b, 708.8, 708.10-11: permanents an effect turns face down or up.
#[test]
fn effects_turn_permanents_face_down_and_up() {
    run_cases(&[
        (
            "as it turns up it gets its counters, and keeps them once turned down",
            &[HYDRA, BACKSLIDE],
            "any; 0H Hooded Hydra; 0B Forest*11; 0H Backslide; 0B Island*2; libs Forest*4",
            "cast_down 0; pay 1..=3; settle; face_up 0; pay 4..=8; chk ctr 0:+1=5; chk pt 0=5/5; recover; \
             play 12 t=0 pay=13,14; chk face_down 0=y; chk pt 0=7/7; recover; req; chk can_face_up 0=y; chk can_face_up_cost 0=n",
            "ctr 0:+1=5; subtypes 0=",
        ),
        (
            "megamorph is a kind of morph",
            &[AINOK, BACKSLIDE],
            "any; 0B Ainok Survivalist; 0H Backslide; 0B Island*2; libs Forest*4",
            "play 1 t=0 pay=2,3; recover",
            "face_down 0=y; pt 0=2/2",
        ),
        (
            "as it enters or turns up, one counter for each other creature",
            &[WARDEN],
            "any; 0H Crowd-Control Warden; 0B Grizzly Bears*2; 0B Forest*8; libs Forest*4",
            "cast_down 0; pay 3..=5; settle; chk pt 0=2/2; face_up 0; hyb G,G; pay 6..=10; recover",
            "face_down 0=n; ctr 0:+1=2",
        ),
        (
            "a copy of a creature with morph turns up for the copied cost",
            &[CLONE, ANGEL, BACKSLIDE],
            "any; 0H Clone; 1B Exalted Angel; 0H Backslide; 0B Island*6; 0B Plains*4; libs Island*4",
            "cast 0; pay 3..=6; to_choice; pickc 1; settle; chk pt 0=4/5; play 2 t=0 pay=7,8; chk pt 0=2/2; face_up 0; pay 9..=12; recover",
            "face_down 0=n; pt 0=4/5",
        ),
        (
            "a turned instant is shown and stays face down",
            &[NOTE, IXIDOR],
            "any; 0B Ransom Note; 0L Lightning Bolt; 0B Ixidor, Reality Sculptor; 0B Island*5; libs Island*4",
            "act 0; mode 0; pay 3,4; settle; chk face_down 1=y; use 2 t=1 pay=5..=7; recover",
            "face_down 1=y; zone 1=B",
        ),
    ]);
}

/// CR 712.13, 731.2f: a merged permanent turns down and up with every card.
#[test]
fn a_merged_permanent_turns_over_whole() {
    let mut g = setup(
        &[HERON, CYBER_CONVERSION, IXIDOR],
        "any; 0H Dreamtail Heron; 0B Grizzly Bears; 0H Cyber Conversion; 0B Ixidor, Reality Sculptor; 0B Island*11; 0H Cyber Conversion; libs Island*4",
    );
    exec(
        &mut g,
        "cast 0; add_cost mutate; t 1; pay 4..=7; choice; inst 0; settle_order; chk pt 1=3/4; play 2 t=1 pay=8,9; chk pt 1=3/3; chk subtypes 1=Cyberman; recover",
    );
    for seat in [0, 1] {
        let view = g.observe_seat(seat);
        let row = view.view.objects.iter().find(|o| o.face_down).unwrap();
        assert_eq!(row.merged.len(), 2);
        assert!(
            row.merged
                .iter()
                .all(|part| part.face_down && part.name.is_some() == (seat == 0))
        );
    }
    exec(&mut g, "use 3 t=1 pay=10..=12; recover");
    check(&g, "face_down 1=n; pt 1=3/4; kw 1=Flying,Mutate");
    // CR 708.9: both cards are shown as their owner leaves.
    exec(
        &mut g,
        "play 15 t=1 pay=13,14; settle; concede 0; req; recover",
    );
    let shown = g.observe_seat(1).view.revealed_face_down;
    assert_eq!(shown.len(), 2);
    assert_ne!(shown[0].oracle_id, shown[1].oracle_id);
}

/// CR 708.5: only its controller may know what a face-down token is.
#[test]
fn a_face_down_token_keeps_its_name_from_opponents() {
    let mut g = setup(
        &[RELMS_SKETCHING, CYBER_CONVERSION],
        "any; 0H Relm's Sketching; 0B Grizzly Bears; 0H Cyber Conversion; 0B Island*6; libs Island*4",
    );
    exec(
        &mut g,
        "play 0 t=1 pay=3..=6; settle; play 2 t=T0 pay=7,8; recover",
    );
    let [own, other] = [0, 1].map(|seat| {
        let objects = g.observe_seat(seat).view.objects;
        let row = objects.into_iter().find(|o| o.face_down).unwrap();
        row.token.unwrap().name
    });
    assert!(own.contains("Grizzly Bears") && other.is_empty());
}
