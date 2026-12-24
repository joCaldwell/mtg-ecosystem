//! "Reveal until" library filters: battlefield-tapped vs hand, random bottom placement without
//! zone changes, full-library miss, every revealed card moving, and the found card compared with a
//! dead creature. CR 400.7, 401.4, 608.2c, 701.20a.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const CLIFFTOP_LOOKOUT: &str = record!("446db5a4-21b0-44c1-b12b-d365313dd67a");
const EVOLUTIONARY_LEAP: &str = record!("44cf5ef4-2b0f-4d9d-bf87-8835424721d0");

/// CR 400.7, 401.4, 701.20a: Clifftop Lookout puts first land onto battlefield tapped and places
/// skipped cards on bottom randomly in place; Evolutionary Leap puts first creature into hand or
/// leaves all cards in library on miss.
#[test]
fn reveal_until_battlefield_tapped_hand_and_full_library_miss() {
    let mut g = setup(
        &[CLIFFTOP_LOOKOUT],
        "seed=13; 0H Clifftop Lookout; 0B Forest*3; 0L Grizzly Bears*2; 0L Forest; 0L Grizzly Bears; libs Island*4",
    );
    let rest = [g.obj(4), g.obj(5)];
    exec(&mut g, "play 0 pay=1,2,3 check");
    check(&g, "zone 6=B; tap 6=y; lib 0=7");
    let lib = &g.state.rules.libraries[&PlayerId(0)];
    assert_eq!(lib[0], CardId(7));
    let mut bot = lib[lib.len() - 2..].to_vec();
    bot.sort();
    assert_eq!(bot, [CardId(4), CardId(5)]);
    assert_eq!([g.obj(4), g.obj(5)], rest);
    let mut placed = vec![];
    for ev in g.trace().occurrences() {
        match &ev.proposed {
            ProposedEvent::PlaceInLibrary {
                owner,
                cards,
                end,
                order,
            } => {
                placed.push((*owner, cards.clone(), *end, *order));
            }
            ProposedEvent::Move { object, .. } => assert!(!rest.contains(object)),
            _ => {}
        }
    }
    let [(PlayerId(0), cards, LibraryEnd::Bottom, LibraryOrdering::Random)] = placed.as_slice()
    else {
        panic!("expected one random bottom placement: {placed:?}");
    };
    let mut cards = cards.clone();
    cards.sort();
    assert_eq!(cards, rest);

    for found in [true, false] {
        let mut g = setup(
            &[EVOLUTIONARY_LEAP],
            if found {
                "seed=13; 0B Evolutionary Leap; 0B Forest; 0B Grizzly Bears; 0L Island; 0L Grizzly Bears; libs Island*3"
            } else {
                "seed=13; 0B Evolutionary Leap; 0B Forest; 0B Grizzly Bears; 0L Island; libs Island*3"
            },
        );
        let size = g.state.rules.libraries[&PlayerId(0)].len();
        exec(&mut g, "act 0; pay 1; pickc 2; settle");
        check(&g, "zone 2=G0");
        let lib = &g.state.rules.libraries[&PlayerId(0)];
        if found {
            check(&g, "zone 4=H0");
            assert_eq!(
                (lib.len(), lib.last(), lib[0]),
                (size - 1, Some(&CardId(3)), CardId(5))
            );
        } else {
            check(&g, "hand 0=0");
            let mut all = lib.clone();
            all.sort();
            assert_eq!(all, (3..3 + size as u32).map(CardId).collect::<Vec<_>>());
        }
    }
}

/// CR 205.3m, 608.2h, 701.20a: Heirloom Blade compares with the types the dead creature had, gained
/// ones included, and passes over an Elf; declining reveals nothing.
#[test]
fn reveal_until_shares_a_gained_type_with_the_dead_creature() {
    let cards = [
        record!(witness_only "7c3a8766-e440-48c5-a561-197490efdba5"),
        record!("d185c829-ef12-403a-a071-7520a0293d4a"),
        record!("938b4e2c-88d9-4637-bc00-e228920c9a78"),
        record!("4163aa30-7e3d-424f-b003-f4a300f0071e"),
        record!("2572add6-c0b1-44bd-8713-1e94e3fe69d6"),
    ];
    for (answer, shown, expected) in [
        ("y", 3, "zone 13=H0; lib 0=3; known 1=1/"),
        ("n", 0, "lib_order 0=11,12,13,14; known 1=0/"),
    ] {
        let mut g = setup(
            &cards,
            "any; 0B Heirloom Blade; 0B Grizzly Bears; 0H Demonic Embrace; 0H Murder; 0B Swamp*7; \
             0L Forest; 0L Elvish Vanguard; 0L Pestilence Demon; 0L Island",
        );
        exec(
            &mut g,
            "play 2 t=1 pay=4..=6; use 0 t=1 pay=7; play 3 t=1 pay=8..=10 prio; choice; recover",
        );
        exec(&mut g, &format!("opt {answer}"));
        let seats = g.advance_reveals();
        let counts = seats.map(|seat| seat.iter().map(|reveal| reveal.2.len()).sum::<usize>());
        assert_eq!(counts, [shown; 4]);
        check(&g, expected);
    }
}

/// CR 101.4, 608.2e: on seat 2's turn each opponent reveals to their own land, in turn order, and
/// only then do all the cards move. Seat 3 has no land and mills out without losing yet.
#[test]
fn each_opponent_reveals_until_a_land_before_any_card_moves() {
    let mut g = setup(
        &[record!(witness_only "9b55fb72-237d-4935-b645-8ebc6eb4140e")],
        "0B Consuming Aberration; 0H Lightning Bolt; 0B Mountain; 1L Forest; 1L Grizzly Bears; \
         1L Forest; 1L Grizzly Bears; 2L Forest; 2L Grizzly Bears; 3L Grizzly Bears*2; 1G Forest",
    );
    exec(&mut g, "to_turn 2; pass 2; cast 1; t p2; pay 2");
    for seat in g.capture_table_events(|g| exec(g, "settle_stack")) {
        let order: Vec<_> = seat
            .iter()
            .filter_map(|event| match event {
                VisibleTableEvent::Revealed { player, cards, .. } => Some((player.0, cards.len())),
                VisibleTableEvent::Moved {
                    from: Zone::Library { .. },
                    ..
                } => Some((9, 1)),
                _ => None,
            })
            .collect();
        assert_eq!(order[..3], [(2, 1), (3, 2), (1, 2)]);
        assert_eq!(order[3..], [(9, 1); 5]);
    }
    check(
        &g,
        "zone 5=G1; zone 7=G2; gy 3=2; lib 1=1; lib 2=1; known 0=0/; live 3=y; pt 0=6/6",
    );
}

/// CR 303.4g, 608.2c-d: Songbirds' Blessing asks about the found Aura only; a declined one, or one
/// with nothing to enchant, goes to hand. Treasure Hunt takes every card it revealed.
#[test]
fn found_aura_enters_or_goes_to_hand_and_every_revealed_card_goes_to_hand() {
    let blessing = record!(witness_only "2598294c-a9a7-4bef-a562-23f297a80536");
    let pacifism = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
    let ensoul = record!("02628058-c9d8-4265-afd1-3fb697ec89f7");
    let board = "any; 0B Grizzly Bears; 0H Songbirds' Blessing; 0B Plains*4; 0L Forest; 0L Pacifism; 0L Island";
    run_cases(&[
        (
            "enters",
            &[blessing, pacifism],
            board,
            "play 1 t=0 pay=2..=5; atk 0->1; choice; recover; opt y; pickc 0; settle",
            "zone 7=B; attach 7=0; hand 0=0; lib_order 0=8,6",
        ),
        (
            "declined",
            &[blessing, pacifism],
            board,
            "play 1 t=0 pay=2..=5; atk 0->1; choice; opt n; settle",
            "zone 7=H0; known 1=1/; lib_order 0=8,6",
        ),
        (
            "nothing to enchant",
            &[blessing, ensoul],
            &board.replace("Pacifism", "Ensoul Artifact"),
            "play 1 t=0 pay=2..=5; atk 0->1; settle",
            "zone 7=H0; lib_order 0=8,6",
        ),
        (
            "every card",
            &[record!(witness_only "05079479-86a6-4041-a395-83d325b6ddb7")],
            "0H Treasure Hunt; 0B Island*2; 0L Forest*2; 0L Grizzly Bears; 0L Forest",
            "play 0 pay=1,2",
            "hand 0=3; known 1=3/; lib_order 0=6",
        ),
    ]);

    // CR 201.2a, 709.4a: revealing until a card named Warden stops at Warrant // Warden.
    let mut hunt = mtg_witness::lower(record!(witness_only "05079479-86a6-4041-a395-83d325b6ddb7"));
    let [
        Instruction::Kernel {
            node:
                mtg_contracts::kir::Node::Inspect {
                    source:
                        mtg_contracts::kir::InspectSource::LibraryTop {
                            until: Some(until), ..
                        },
                    ..
                },
            ..
        },
    ] = hunt.spell.as_mut().unwrap().instructions.as_mut_slice()
    else {
        panic!("unexpected Treasure Hunt program");
    };
    until.filter = mtg_contracts::kir::Pred(vec![mtg_contracts::kir::Atom::Named {
        name: "Warden".into(),
    }]);
    hunt.source_labels = None;
    hunt.capabilities = hunt.requirements();
    hunt.validate().unwrap();
    let mut g = mtg_witness::board_defs([
        hunt,
        mtg_witness::lower(record!("19053c47-97ce-4a25-a92c-1f4061e85bf3")),
    ])
    .hand(0, "Treasure Hunt")
    .battlefield_n(0, "Island", 2)
    .card("Forest", 0, 0, Zone::Library { owner: PlayerId(0) })
    .card("Warrant", 0, 0, Zone::Library { owner: PlayerId(0) })
    .card("Island", 0, 0, Zone::Library { owner: PlayerId(0) })
    .libraries("Plains", 4)
    .start();
    exec(&mut g, "play 0 pay=1,2");
    check(&g, "hand 0=2; zone 3=H0; zone 4=H0; zone 5=L0; known 1=2/");
}
