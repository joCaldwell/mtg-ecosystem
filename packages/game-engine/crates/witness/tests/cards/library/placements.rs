//! CR 401.4, 400.7, 608.2c-d, 701.20e: the general library primitives over
//! hand-built kernel programs, which the checker does not need to admit.
//! Cards already in their owner's library change position without changing
//! zones, each owner ordering its own cards; every seat keeps only the
//! known positions it can still derive. A choice among cards only the chooser saw is one question.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::Instruction;
use mtg_contracts::kir::{
    Amount, Atom, ChoiceDomain, Context, Destination, InspectSource, InspectVisibility, Node,
    PlayerExpr, Pred, SetExpr, Verb,
};

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

/// The carrier: a sorcery with one target player, {3}{B}{B}. Its printed
/// program is replaced by the kernel program under test.
const EXTORTION: &str = record!("8841fdb9-0565-4ef5-814c-293c14242741");

fn lands() -> Pred {
    Pred(vec![Atom::Type {
        kind: mtg_contracts::CardKind::Land,
    }])
}

/// "Reveal (or look at) the top `count` cards of target player's library,
/// then put the land cards among them on `to`", which no printed card
/// says: the lands need not be adjacent.
fn target_lands(count: u32, visibility: InspectVisibility, to: Destination) -> Node {
    Node::Inspect {
        var: 0,
        viewer: PlayerExpr::you(Context::Spell),
        source: InspectSource::LibraryTop {
            player: PlayerExpr::target(0),
            count,
            until: None,
        },
        visibility,
        body: Box::new(Node::Do(Verb::Move {
            what: SetExpr::Revealed {
                var: 0,
                filter: lands(),
                except: None,
            },
            to,
        })),
    }
}

/// `viewer` looks at `hand`'s hand, chooses `minimum..=maximum` creature
/// cards from it, and puts them into their owner's graveyard.
fn private_choice(viewer: PlayerExpr, hand: PlayerExpr, minimum: i64, maximum: i64) -> Node {
    Node::Inspect {
        var: 0,
        viewer: viewer.clone(),
        source: InspectSource::Hand { player: hand },
        visibility: InspectVisibility::Private,
        body: Box::new(Node::Choose {
            var: 1,
            chooser: mtg_contracts::kir::ChoiceBy::decision(viewer),
            domain: ChoiceDomain::Objects {
                set: SetExpr::Revealed {
                    var: 0,
                    filter: Pred::creatures(),
                    except: None,
                },
                minimum: Amount::fixed(minimum),
                maximum: Amount::fixed(maximum),
            },
            body: Box::new(Node::Do(Verb::Move {
                what: SetExpr::Revealed {
                    var: 1,
                    filter: Pred::default(),
                    except: None,
                },
                to: Destination::OwnerGraveyard,
            })),
        }),
    }
}

/// Four seats; seat 0 holds the carrier (card 0) and five Swamps (1-5).
/// `cards` follow from card 6 on, each `(name, owner, zone)`.
fn game(node: Node, cards: &[(&str, u8, Zone)]) -> Game {
    let mut board = Board::new(catalog(&[EXTORTION]), "cap10-4c-placements")
        .step(TurnStep::PrecombatMain)
        .seed(SEED)
        .permanent_or_hand("Extortion", 0, 0, true);
    for _ in 0..5 {
        board = board.permanent_or_hand("Swamp", 0, 0, false);
    }
    for &(name, owner, zone) in cards {
        board = board.card(name, owner, owner, zone);
    }
    // The admitted catalog validates each printed program, so the program
    // under test replaces the carrier's after admission.
    let mut prepared = board.empty_libraries().prepare();
    let catalog = std::sync::Arc::make_mut(&mut prepared.catalog);
    let carrier = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Extortion")
        .unwrap();
    carrier.spell.as_mut().unwrap().instructions = vec![Instruction::Kernel {
        node,
        source_block: 0,
    }];
    prepared.catalog_digest = mtg_contracts::digest(catalog).unwrap();
    Game::with_trace(prepared, TraceMode::Detailed)
}

fn library_of(owner: u8) -> Zone {
    Zone::Library {
        owner: PlayerId(owner),
    }
}

fn hand_of(owner: u8) -> Zone {
    Zone::Hand {
        owner: PlayerId(owner),
    }
}

/// Cast the carrier at `target` and pay.
fn cast(g: &mut Game, target: u8) {
    Driver::cast(g, CardId(0));
    let d = Driver::request(g, 1);
    let answer = d
        .pick_one(&Candidate::Player {
            player: PlayerId(target),
        })
        .unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    Driver::pay(g, &[1, 2, 3, 4, 5]);
}

/// The `(owner, position, name)` rows of every known library position.
fn known(g: &Game, seat: u8) -> Vec<(u8, u32, String)> {
    observation(g, seat)
        .view
        .known_library_positions
        .into_iter()
        .map(|p| (p.library_owner.0, p.position, p.oracle_id))
        .collect()
}

fn row(owner: u8, position: u32, name: &str) -> (u8, u32, String) {
    (owner, position, identity(name))
}

/// The owner's order question: its cards in library order, asked of the
/// owner alone, with no other seat seeing it; answered top first.
fn order_as(g: &mut Game, owner: u8, reason: Reason<Rules>, cards: &[u32], answer: Vec<u32>) {
    let d = next_choice(g);
    assert_eq!((d.player, &d.reason), (PlayerId(owner), &reason), "{d:?}");
    assert_eq!(offered(&d), objects(g, cards));
    checked(g);
    assert_recoverable((&*g).into());
    for seat in (0..4).filter(|seat| *seat != owner) {
        if g.is_live(PlayerId(seat)) {
            assert!(observation(g, seat).decision.is_none(), "seat {seat}");
        }
    }
    g.respond(d.player, d.id, Answer::Order { order: answer })
        .unwrap();
}

/// The placements the resolution committed, in order.
fn placements(g: &Game) -> Vec<(PlayerId, Vec<ObjectId>, LibraryEnd, bool)> {
    g.trace()
        .occurrences()
        .filter_map(|event| match &event.proposed {
            ProposedEvent::PlaceInLibrary {
                owner,
                cards,
                end,
                random,
            } => Some((*owner, cards.clone(), *end, *random)),
            _ => None,
        })
        .collect()
}

/// CR 401.4, 400.7: the owner orders its placed cards. The lands lift out
/// from between the Bears (a non-contiguous subset) and stay the same
/// objects (no zone change). Each seat that saw the prefix keeps only the
/// positions it can still derive: the top Bears had every placed card below
/// it (+2), the bottom Bears had them all above it (unchanged), and the
/// middle Bears and the placed lands are forgotten. After a reveal that is
/// every seat, the owner among them (CR 701.20b); after a look, only the
/// looker (CR 701.20e).
#[test]
fn the_owner_orders_a_non_contiguous_placement_on_top() {
    for visibility in [InspectVisibility::Public, InspectVisibility::Private] {
        let cards: Vec<_> = [
            "Grizzly Bears",
            "Island",
            "Grizzly Bears",
            "Swamp",
            "Grizzly Bears",
        ]
        .map(|name| (name, 1, library_of(1)))
        .into();
        let mut g = game(
            target_lands(5, visibility, Destination::OwnerLibraryTop),
            &cards,
        );
        assert_eq!(library(&g, 1), (6..11).map(CardId).collect::<Vec<_>>());
        let before = objects(&g, &[6, 7, 8, 9, 10]);
        cast(&mut g, 1);
        order_as(&mut g, 1, Reason::OrderLibraryTop, &[7, 9], vec![1, 0]);
        settle(&mut g);
        assert_eq!(
            objects(&g, &[6, 7, 8, 9, 10]),
            before,
            "a placement is not a zone change (CR 400.7)"
        );
        assert_eq!(library(&g, 1), [9, 7, 6, 8, 10].map(CardId));
        assert_eq!(
            placements(&g),
            [(PlayerId(1), objects(&g, &[9, 7]), LibraryEnd::Top, false)]
        );
        for seat in 0..4 {
            let saw = visibility == InspectVisibility::Public || seat == 0;
            let expected = if saw {
                vec![row(1, 3, "Grizzly Bears"), row(1, 5, "Grizzly Bears")]
            } else {
                vec![]
            };
            assert_eq!(known(&g, seat), expected, "{visibility:?} seat {seat}");
        }
    }
}

/// CR 401.4: one placed card needs no order; it is the public top card,
/// and the card above it moves down one.
#[test]
fn a_single_placed_card_is_not_ordered_and_stays_known() {
    let mut g = game(
        target_lands(2, InspectVisibility::Public, Destination::OwnerLibraryTop),
        &[
            ("Grizzly Bears", 1, library_of(1)),
            ("Forest", 1, library_of(1)),
        ],
    );
    cast(&mut g, 1);
    settle(&mut g);
    assert_eq!(library(&g, 1), [7, 6].map(CardId));
    assert_eq!(
        placements(&g),
        [(PlayerId(1), objects(&g, &[7]), LibraryEnd::Top, false)]
    );
    for seat in 0..4 {
        assert_eq!(
            known(&g, seat),
            [row(1, 1, "Forest"), row(1, 2, "Grizzly Bears")],
            "seat {seat}"
        );
    }
}

/// CR 800.4a: an owner who leaves the game while ordering takes the cards
/// along; nothing is placed and the resolution goes on.
#[test]
fn an_owner_who_leaves_while_ordering_places_nothing() {
    let mut g = game(
        target_lands(2, InspectVisibility::Public, Destination::OwnerLibraryTop),
        &[("Island", 1, library_of(1)), ("Swamp", 1, library_of(1))],
    );
    cast(&mut g, 1);
    let d = next_choice(&mut g);
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(1), &Reason::OrderLibraryTop)
    );
    g.concede(PlayerId(1)).unwrap();
    settle(&mut g);
    assert!(placements(&g).is_empty());
}

/// CR 401.4: on the bottom, a card with every placed card below it keeps
/// its position and one with every placed card above it moves up by their
/// number.
#[test]
fn bottom_positions_shift_up_by_the_placed_count() {
    let cards = [
        ("Grizzly Bears", 1, library_of(1)),
        ("Island", 1, library_of(1)),
        ("Swamp", 1, library_of(1)),
        ("Grizzly Bears", 1, library_of(1)),
    ];
    let mut g = game(
        target_lands(
            4,
            InspectVisibility::Public,
            Destination::OwnerLibraryBottom,
        ),
        &cards,
    );
    cast(&mut g, 1);
    order_as(&mut g, 1, Reason::OrderLibraryBottom, &[7, 8], vec![1, 0]);
    settle(&mut g);
    assert_eq!(library(&g, 1), [6, 9, 8, 7].map(CardId));
    assert_eq!(
        placements(&g),
        [(PlayerId(1), objects(&g, &[8, 7]), LibraryEnd::Bottom, false)]
    );
    for seat in 0..4 {
        assert_eq!(
            known(&g, seat),
            [row(1, 1, "Grizzly Bears"), row(1, 2, "Grizzly Bears")],
            "seat {seat}"
        );
    }
}

/// CR 401.4: a random order asks nobody; the placement draws it once.
#[test]
fn a_random_bottom_placement_asks_no_order() {
    let cards = [
        ("Island", 1, library_of(1)),
        ("Grizzly Bears", 1, library_of(1)),
        ("Swamp", 1, library_of(1)),
    ];
    let mut g = game(
        target_lands(
            3,
            InspectVisibility::Public,
            Destination::OwnerLibraryBottomRandom,
        ),
        &cards,
    );
    cast(&mut g, 1);
    settle(&mut g);
    let committed = placements(&g);
    let [(owner, placed, LibraryEnd::Bottom, true)] = committed.as_slice() else {
        panic!("expected one random bottom placement: {committed:?}");
    };
    assert_eq!(*owner, PlayerId(1));
    let mut sorted = placed.clone();
    sorted.sort();
    assert_eq!(sorted, objects(&g, &[6, 8]));
    let library = library(&g, 1);
    assert_eq!(library[0], CardId(7));
    assert_eq!(
        library[1..],
        placed.iter().map(|o| o.card).collect::<Vec<_>>()
    );
    // The Bears had a placed card on each side, so it is forgotten.
    for seat in 0..4 {
        assert!(known(&g, seat).is_empty(), "seat {seat}");
    }
}

/// CR 400.7: a remembered position must name the card's current object in
/// a library; any other incarnation is stale state.
#[test]
fn a_stale_library_position_is_rejected() {
    let mut g = game(
        target_lands(1, InspectVisibility::Public, Destination::OwnerLibraryTop),
        &[("Island", 1, library_of(1))],
    );
    let mut stale = Driver::object(&g, 6);
    stale.incarnation += 1;
    for seat in &mut g.state.knowledge.visibility {
        seat.public_tucked_cards.insert(stale);
    }
    let error = g.validate_state().unwrap_err();
    assert!(error.contains("stale library position memory"), "{error}");
}

/// CR 701.20e, 608.2d: a choice among cards only the chooser saw is one
/// question whenever the hand holds a card, even if none is eligible or
/// exactly enough are (no auto-take), and none when the hand is empty. The
/// other seats see neither the question nor its candidates.
#[test]
fn a_private_choice_asks_once_whenever_the_hand_holds_a_card() {
    for (hand, eligible) in [
        (&["Forest", "Island"][..], 0),
        (&["Grizzly Bears", "Forest"][..], 1),
        (&[][..], 0),
    ] {
        let cards: Vec<_> = hand.iter().map(|name| (*name, 1, hand_of(1))).collect();
        let mut g = game(
            private_choice(PlayerExpr::you(Context::Spell), PlayerExpr::target(0), 1, 1),
            &cards,
        );
        cast(&mut g, 1);
        if hand.is_empty() {
            settle(&mut g);
            continue;
        }
        let d = next_choice(&mut g);
        assert_eq!(
            (d.player, &d.reason),
            (PlayerId(0), &Reason::ChooseInspected),
            "{hand:?}"
        );
        let creatures: Vec<_> = (6..6 + eligible).collect();
        assert_eq!(offered(&d), objects(&g, &creatures), "{hand:?}");
        let Shape::Pick { slots, .. } = &d.shape else {
            panic!("expected one pick: {d:?}");
        };
        assert_eq!((slots[0].min, slots[0].max), (eligible, eligible));
        checked(&g);
        assert_recoverable((&g).into());
        for seat in 2..4 {
            let o = observation(&g, seat);
            assert!(o.decision.is_none(), "seat {seat} saw the question");
            assert!(
                !o.view.objects.iter().any(|row| row.zone == hand_of(1)),
                "seat {seat} saw a candidate"
            );
        }
        pick(&mut g, &d, &offered(&d));
        settle(&mut g);
        let graveyard = Zone::Graveyard { owner: PlayerId(1) };
        let discarded = (6..6 + hand.len() as u32)
            .filter(|card| g.zone(Driver::object(&g, *card)) == Some(graveyard))
            .count();
        assert_eq!(discarded, eligible as usize, "{hand:?}");
    }
}

/// CR 800.4a, 608.2d: when the chooser leaves the game during the choice,
/// it is withdrawn, nothing is chosen, and the resolution goes on.
#[test]
fn a_departed_chooser_chooses_nothing() {
    // The target looks at seat 0's hand (card 6) and chooses.
    let mut g = game(
        private_choice(PlayerExpr::target(0), PlayerExpr::you(Context::Spell), 1, 1),
        &[("Grizzly Bears", 0, hand_of(0))],
    );
    cast(&mut g, 1);
    let d = next_choice(&mut g);
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(1), &Reason::ChooseInspected)
    );
    assert_eq!(offered(&d), objects(&g, &[6]));
    g.concede(PlayerId(1)).unwrap();
    settle(&mut g);
    assert_eq!(g.zone(Driver::object(&g, 6)), Some(hand_of(0)));
}
