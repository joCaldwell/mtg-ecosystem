//! Track 3A waves W4 and W6: library search, shuffle, scry and surveil from
//! exact current-cut source, on seeded private boards. Every choice is checked
//! for state validity, an exact snapshot round trip and per-seat privacy;
//! every finished resolution replays from its journal.
//! Pinned CR 401.2, 608.2d, 608.2h, 701.22a-d, 701.23a-e, 701.24a,
//! 701.25a-d, 800.4a, 903.9b:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_witness::{check, exec, record, setup};
mod grouped_search;
mod hand_choices;
mod prefix_choices;
mod revealed_prefix;

use mtg_contracts::kir::LibraryPartitionDestination;
use mtg_core::testkit::*;
use serde_json::{Value, json};

const TO_BOTTOM: Reason<Rules> = Reason::LibraryPartition {
    destination: LibraryPartitionDestination::Bottom,
};
const TO_GRAVEYARD: Reason<Rules> = Reason::LibraryPartition {
    destination: LibraryPartitionDestination::Graveyard,
};

const RAMPANT_GROWTH: &str = record!("8539f295-5d58-4436-a73a-b9277c4c7795");
const DEMONIC_TUTOR: &str = record!("82004860-e589-4e38-8d61-8c0210e4ea39");
const EVOLVING_WILDS: &str = record!("a75445d3-1303-4bb5-89ad-26ea93fecd48");
const FLOODED_STRAND: &str = record!("f3c7af78-a77d-4134-82a2-a5ce84285a84");
const PATH_TO_EXILE: &str = record!("d683d985-9888-4d21-8b5f-69e69ce4a03b");
const OPT: &str = record!("713332c1-5bd8-400f-bfff-c1ca0697a043");
const PREORDAIN: &str = record!("ac641490-ca14-48d7-8cc4-b69ce984befa");
const CONSIDER: &str = record!("4c9bcba6-87b5-4fb3-97ee-6fe5b739337d");
const CULTIVATE: &str = record!("8b755881-a72d-4e21-a369-d2924eb4585a");
const TROOP_OF_PONIES: &str = record!("bb52b3c3-09f0-4506-b7c0-250ab0b91866");
const BEACON_OF_DESTRUCTION: &str = record!("15feb59b-bbbe-462a-8d38-d20735bbc2f3");
const IMPULSE: &str = record!("f6bd2902-7f8b-419e-bbc7-bcab0c1b7e01");
const FARSEEK: &str = record!("495e52e6-4c2b-4574-9474-eadbdcc8b4ac");
const HALLOWED_FOUNTAIN: &str = record!("f1750962-a87c-49f6-b731-02ae971ac6ea");
const ZUR_THE_ENCHANTER: &str = record!("d7950018-d744-48a8-81aa-0d8384703f48");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");

const SEED: [u8; 32] = [7; 32];

fn board(cards: &[&str]) -> Board {
    Board::from_catalog(mtg_witness::catalog_executes(cards), "r4-library-witness").seed(SEED)
}

fn identity(name: &str) -> String {
    identity_in(FixtureCatalog::Witness.get(), name)
}

fn identity_in(catalog: &Catalog, name: &str) -> String {
    oracle_id(catalog, name).to_owned()
}

/// CR 401.2, 701.23a: at the next decision, the chooser's observation holds
/// exactly the library cards it looks at (a searcher's whole library);
/// every other seat sees no library card and no decision.
fn private_to(g: &mut Game, chooser: u8, cards: usize) {
    let d = g.req();
    assert_eq!(d.player, PlayerId(chooser));
    for seat in g.live_players().into_iter().map(|player| player.0) {
        let o = g.observe_seat(seat);
        let library = o
            .view
            .objects
            .iter()
            .filter(|object| matches!(object.zone, Zone::Library { .. }))
            .count();
        if seat == chooser {
            assert_eq!(library, cards, "chooser sees its choice");
            assert!(o.decision.is_some());
        } else {
            assert_eq!(library, 0, "seat {seat} learns no library card");
            assert!(o.decision.is_none());
        }
    }
}

/// The pending decision is `seat`'s `reason`; answer it with `objects`.
fn answer(g: &mut Game, seat: u8, reason: Reason<Rules>, objects: &[ObjectId]) -> Decision<Rules> {
    let d = g.next_choice();
    assert_eq!((d.player, &d.reason), (PlayerId(seat), &reason), "{d:?}");
    assert_restorable(g);
    let indices = objects
        .iter()
        .map(|object| d.index(&Candidate::Object { object: *object }).unwrap())
        .collect();
    let response = match d.shape {
        Shape::Order { .. } => Answer::Order { order: indices },
        _ => Answer::Pick {
            picks: vec![indices],
        },
    };
    g.reply(&d, response);
    d
}

fn optional(g: &mut Game, seat: u8, accept: bool) {
    let d = g.next_choice();
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(seat), &Reason::OptionalEffect)
    );
    assert_restorable(g);
    g.answer_optional(accept);
}

fn library(g: &Game, seat: u8) -> Vec<CardId> {
    g.state.rules.libraries[&PlayerId(seat)].clone()
}

fn shuffles(g: &Game, seat: u8) -> u64 {
    g.state.rules.match_state.as_ref().unwrap().library_shuffles[usize::from(seat)]
}

fn objects(g: &Game, ids: &[u32]) -> Vec<ObjectId> {
    ids.iter().map(|id| g.obj(*id)).collect()
}

pub(super) fn forge_search(g: &mut Game, edit: impl FnOnce(&mut Value)) {
    let mut encoded = serde_json::to_value(&g.state.rules.frame).unwrap();
    let search = &mut encoded["task"]["stage"]["search"];
    assert!(search.is_object(), "{search:?}");
    edit(search);
    g.state.rules.frame = serde_json::from_value(encoded).unwrap();
}

/// Use the normal encoder so restore reaches choice validation with a valid hash.
fn reject_forged_search_found(g: &Game, ids: &[u32]) {
    let mut forged = g.fork();
    forge_search(&mut forged, |search| {
        assert_eq!(search["phase"]["phase"], "pick");
        search["phase"]["found"] = json!(objects(g, ids));
    });
    let snapshot = forged.snapshot().unwrap();
    let Err(error) = Game::restore(g.prepared.as_ref().clone(), &snapshot) else {
        panic!("restored a forged partial search");
    };
    assert_eq!(error, "snapshot search continuation invariant");
}

/// Rampant Growth: "Search your library for a basic land card, put that card
/// onto the battlefield tapped, then shuffle." Only basic lands are offered;
/// finding none is allowed and the library is still shuffled (CR 701.23b).
#[test]
fn rampant_growth_offers_basic_lands_and_always_shuffles() {
    for find in [true, false] {
        let mut g = setup(
            &[RAMPANT_GROWTH],
            "profile=r4-library-witness; unstarted; empty; 0H Rampant Growth; 0B Forest*2; 0L Grizzly Bears; 0L Island; 0L Grizzly Bears; 0L Plains; 1L Forest",
        );
        exec(&mut g, "play 0 pay=1,2 prio");
        let lands = objects(&g, &[4, 6]);
        let d = g.next_choice();
        assert_eq!(d.reason, Reason::SearchLibrary);
        assert_eq!(offered(&d), lands);
        assert_eq!(d.candidates.len(), lands.len());
        let Shape::Pick { slots, .. } = &d.shape else {
            panic!("{d:?}")
        };
        assert_eq!((slots[0].min, slots[0].max), (0, 1));
        // CR 701.23a: the searcher looks at every card, not only matches.
        private_to(&mut g, 0, 4);
        // The chooser's view orders library rows by handle.
        let rows: Vec<_> = g
            .observe_seat(0)
            .view
            .objects
            .into_iter()
            .filter(|o| matches!(o.zone, Zone::Library { .. }))
            .map(|o| o.handle.0)
            .collect();
        assert_eq!(rows.len(), 4);
        assert!(rows.windows(2).all(|w| w[0] < w[1]));
        answer(
            &mut g,
            0,
            Reason::SearchLibrary,
            &lands[..usize::from(find)],
        );
        exec(&mut g, "settle");
        assert_eq!(shuffles(&g, 0), 1);
        assert_eq!(shuffles(&g, 1), 0);
        let island = g.current(g.obj(4)).unwrap().clone();
        if find {
            assert_eq!(island.zone, Zone::Battlefield);
            assert!(island.tapped);
            assert_eq!(island.controller, PlayerId(0));
            assert!(g.trace().occurrences().any(|row| {
                matches!(&row.proposed, ProposedEvent::Move { object, destination: Zone::Battlefield }
                    if *object == lands[0])
                    && row.actual.movement.as_ref().is_some_and(|movement| {
                        movement.successor == island.id && movement.destination == Zone::Battlefield
                    })
            }));
        } else {
            assert_eq!(island.zone, Zone::Library { owner: PlayerId(0) });
        }
        // The searched library holds exactly its remaining cards.
        let mut remaining = library(&g, 0);
        remaining.sort();
        let expected: Vec<_> = [3, 4, 5, 6]
            .into_iter()
            .filter(|id| !find || *id != 4)
            .map(CardId)
            .collect();
        assert_eq!(remaining, expected);
        // The card left the choice: nobody keeps a library handle.
        for seat in 0..2 {
            assert!(
                g.observe_seat(seat)
                    .view
                    .objects
                    .iter()
                    .all(|o| !matches!(o.zone, Zone::Library { .. }))
            );
        }
    }
}

/// Demonic Tutor: "Search your library for a card, put that card into your
/// hand, then shuffle." With no stated quality one card must be found
/// (CR 701.23d); it is not revealed (CR 701.23e).
#[test]
fn demonic_tutor_must_find_one_card_and_keeps_it_hidden() {
    let mut g = setup(
        &[DEMONIC_TUTOR],
        "profile=r4-library-witness; unstarted; empty; 0H Demonic Tutor; 0B Swamp*2; 0L Grizzly Bears; 0L Island; 0L Lightning Bolt; 1L Forest",
    );
    exec(&mut g, "cast 0; pay 1,2");
    let d = g.next_choice();
    assert_eq!(d.reason, Reason::SearchLibrary);
    assert_eq!(d.candidates.len(), 3);
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}")
    };
    assert_eq!((slots[0].min, slots[0].max), (1, 1));
    private_to(&mut g, 0, 3);
    reject_forged_search_found(&g, &[5]);
    let bolt = g.obj(5);
    answer(&mut g, 0, Reason::SearchLibrary, &[bolt]);
    exec(&mut g, "settle");
    check(&g, "zone 5=H0");
    assert!(g.observe_seat(1).view.known_searched_hand.is_empty());
    assert_eq!(shuffles(&g, 0), 1);
}

/// Evolving Wilds and Flooded Strand: the paid
/// sacrifice survives the source's departure; the found land enters tapped
/// for the Wilds and untapped for the Strand, which pays 1 life.
#[test]
fn fetch_lands_find_their_lands_after_sacrificing_themselves() {
    for (name, raw, tapped, life) in [
        ("Evolving Wilds", EVOLVING_WILDS, true, 0),
        ("Flooded Strand", FLOODED_STRAND, false, 1),
    ] {
        let mut g = setup(
            &[raw],
            &format!(
                "profile=r4-library-witness; unstarted; empty; 0B {name}; 0L Swamp; 0L Island; 0L Mountain; 1L Forest"
            ),
        );
        let mut expected = g.life(0);
        exec(&mut g, "act 0");
        let island = g.obj(2);
        let d = answer(&mut g, 0, Reason::SearchLibrary, &[island]);
        // The Strand finds a Plains or an Island; the Wilds any basic land.
        assert_eq!(d.candidates.len(), if life == 1 { 1 } else { 3 });
        exec(&mut g, "settle");
        check(
            &g,
            if tapped {
                "zone 0=G0; zone 2=B; tap 2=y"
            } else {
                "zone 0=G0; zone 2=B; tap 2=n"
            },
        );
        expected.add(&Quantity::from(-life));
        assert_eq!(g.life(0), expected);
        assert_eq!(shuffles(&g, 0), 1);
    }
}

/// Path to Exile: "Exile target creature. Its controller may search their
/// library for a basic land card, put that card onto the battlefield
/// tapped, then shuffle." The exiled creature's last-known controller makes
/// the choice and searches their own library (CR 608.2d, 608.2h).
#[test]
fn path_to_exile_offers_the_exiled_creatures_controller_a_basic_land() {
    for accept in [true, false] {
        let mut g = setup(
            &[PATH_TO_EXILE],
            "profile=r4-library-witness; unstarted; empty; 0H Path to Exile; 0B Plains; 1B Grizzly Bears; 0L Forest; 1L Grizzly Bears; 1L Swamp",
        );
        exec(&mut g, "cast 0; t 2; pay 1");
        assert_eq!(g.next_choice().reason, Reason::OptionalEffect);
        assert_recoverable((&g).into());
        optional(&mut g, 1, accept);
        if accept {
            private_to(&mut g, 1, 2);
            let mut forged = g.fork();
            let mut frame = serde_json::to_value(&forged.state.rules.frame).unwrap();
            let task = &mut frame["task"];
            assert_eq!(task["stage"]["progress"], "search");
            task["path"] = serde_json::json!([255]);
            forged.state.rules.frame = serde_json::from_value(frame).unwrap();
            let snapshot = forged.snapshot().unwrap();
            let Err(error) = Game::restore(g.prepared.as_ref().clone(), &snapshot) else {
                panic!("restored a search at the wrong checked step");
            };
            assert_eq!(error, "invalid kernel continuation address");
            let swamp = g.obj(5);
            answer(&mut g, 1, Reason::SearchLibrary, &[swamp]);
        }
        exec(&mut g, "settle");
        check(&g, "zone 2=E");
        check(
            &g,
            if accept {
                "zone 5=B; tap 5=y; ctrl 5=1"
            } else {
                "zone 5=L1"
            },
        );
        assert_eq!(shuffles(&g, 1), u64::from(accept));
        assert_eq!(shuffles(&g, 0), 0);
    }
}

/// CR 800.4a: when the exiled creature's controller leaves the game while
/// their choice waits, the choice is withdrawn and nothing is searched.
#[test]
fn path_to_exile_choice_is_withdrawn_when_its_chooser_concedes() {
    for during_search in [false, true] {
        let mut g = setup(
            &[PATH_TO_EXILE],
            "profile=r4-library-witness; empty; 0H Path to Exile; 0B Plains; 1B Grizzly Bears; 1L Swamp; 2L Forest",
        );
        exec(&mut g, "cast 0; t 2; pay 1");
        if during_search {
            optional(&mut g, 1, true);
            assert_eq!(g.next_choice().reason, Reason::SearchLibrary);
        } else {
            let d = g.next_choice();
            assert_eq!((d.player, d.reason), (PlayerId(1), Reason::OptionalEffect));
        }
        exec(&mut g, "concede 1; settle");
        check(&g, "live 1=n");
        assert_eq!(shuffles(&g, 1), 0);
    }
}

/// Opt: "Scry 1. Draw a card." Bottoming the top card draws the next one.
#[test]
fn opt_scries_one_then_draws() {
    for bottom in [true, false] {
        let mut g = setup(
            &[OPT],
            "profile=r4-library-witness; unstarted; empty; 0H Opt; 0B Island; 0L Grizzly Bears; 0L Island; 0L Swamp; 1L Forest",
        );
        exec(&mut g, "cast 0; pay 1");
        let bears = g.obj(2);
        private_to(&mut g, 0, 0);
        let d = answer(
            &mut g,
            0,
            TO_BOTTOM,
            &if bottom { vec![bears] } else { vec![] },
        );
        assert_eq!(d.candidates.len(), 1);
        exec(&mut g, "settle");
        let drawn = if bottom { 3 } else { 2 };
        assert_eq!(g.card_zone(drawn), Some(Zone::Hand { owner: PlayerId(0) }));
        let expected = if bottom {
            vec![CardId(4), CardId(2)]
        } else {
            vec![CardId(3), CardId(4)]
        };
        assert_eq!(library(&g, 0), expected);
        assert!(
            g.trace()
                .batches()
                .all(|batch| batch.player_losses().next().is_none())
        );
    }
}

/// Opt skips an empty scry. The failed draw is committed as a state-based
/// loss after resolution (CR 704.4, 704.5b).
#[test]
fn opt_with_an_empty_library_commits_one_failed_draw_loss() {
    let mut game = setup(
        &[OPT],
        "profile=r4-library-witness; unstarted; empty; 0H Opt; 0B Island; 1L Forest; 2L Forest; 3L Forest",
    );
    exec(&mut game, "play 0 pay=1 prio; settle");

    let mut waves = game
        .trace()
        .batches()
        .filter(|batch| batch.player_losses().next().is_some());
    let batch = waves.next().unwrap();
    assert!(waves.next().is_none());
    assert_eq!(batch.cause, BatchCause::StateBased);
    assert!(
        batch
            .player_losses()
            .eq([(PlayerId(0), PlayerLossReason::FailedDraw)])
    );
    assert_eq!(game.live_players(), [PlayerId(1), PlayerId(2), PlayerId(3)]);
}

/// Preordain: "Scry 2, then draw a card." Each partition asks only for the
/// orders it needs; the final library is exactly the chosen order.
#[test]
fn preordain_orders_top_and_bottom_cards() {
    for (bottom, order, reorder, remaining, drawn) in [
        (
            "pickc -",
            Some(Reason::OrderLibraryTop),
            "orderc 3,2",
            [2, 4],
            "zone 3=H0",
        ),
        (
            "pickc 3,2",
            Some(Reason::OrderLibraryBottom),
            "orderc 2,3",
            [2, 3],
            "zone 4=H0",
        ),
        ("pickc 2", None, "", [4, 2], "zone 3=H0"),
    ] {
        let mut g = setup(
            &[PREORDAIN],
            "profile=r4-library-witness; empty; 0H Preordain; 0B Island; 0L Grizzly Bears; 0L Lightning Bolt; 0L Swamp; 1L Forest",
        );
        exec(&mut g, "cast 0; pay 1");
        let choice = g.next_choice();
        assert_eq!(choice.reason, TO_BOTTOM);
        assert_eq!(choice.candidates.len(), 2);
        exec(&mut g, bottom);
        if let Some(reason) = order {
            assert_eq!(g.next_choice().reason, reason);
            private_to(&mut g, 0, 2);
            assert_recoverable((&g).into());
            exec(&mut g, reorder);
        }
        exec(&mut g, "settle");
        check(&g, drawn);
        assert_eq!(library(&g, 0), remaining.map(CardId));
    }
}

/// Consider: "Surveil 1. Draw a card." The surveilled card goes to the
/// graveyard as a public move.
#[test]
fn consider_surveils_into_the_graveyard_then_draws() {
    for graveyard in [true, false] {
        let mut g = setup(
            &[CONSIDER],
            "profile=r4-library-witness; unstarted; empty; 0H Consider; 0B Island; 0L Grizzly Bears; 0L Swamp; 1L Forest",
        );
        exec(&mut g, "cast 0; pay 1");
        assert_eq!(g.next_choice().reason, TO_GRAVEYARD);
        let (pick, expected) = if graveyard {
            ("pickc 2", "zone 2=G0; zone 3=H0")
        } else {
            ("pickc -", "zone 2=H0")
        };
        exec(&mut g, pick);
        exec(&mut g, "settle");
        check(&g, expected);
    }
}

/// Pass priority at `quantum` until the next decision that is not priority.
fn pending(g: &mut Game, quantum: u64) -> Decision<Rules> {
    for _ in 0..16 {
        let d = Driver::request(g, quantum);
        if d.reason != Reason::Priority {
            return d;
        }
        let pass = d
            .pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap();
        g.reply(&d, pass);
    }
    panic!("no choice within 16 priority passes")
}

fn offered(d: &Decision<Rules>) -> Vec<ObjectId> {
    d.candidates
        .iter()
        .map(|c| match c {
            Candidate::Object { object } => *object,
            other => panic!("{other:?}"),
        })
        .collect()
}

fn pick(g: &mut Game, d: &Decision<Rules>, objects: &[ObjectId]) {
    let picks = objects
        .iter()
        .map(|object| d.index(&Candidate::Object { object: *object }).unwrap())
        .collect();
    g.reply(d, Answer::Pick { picks: vec![picks] });
}

/// Cultivate, Kodama's Reach and Troop of Ponies: "Search your library for
/// up to two basic land cards, reveal those cards (them), put one onto the
/// battlefield tapped and the other into your hand, then shuffle." "One" and
/// "the other" divide the cards the search found (CR 608.2c, 701.23a): the
/// searcher picks the land that enters tapped while both revealed cards are
/// public (CR 701.20b), and the other goes to hand. A single found land
/// enters tapped with no split choice.
#[test]
fn split_basic_land_searches_put_one_found_land_onto_the_battlefield() {
    // The Troop shares the search effect and adds a sacrificed source.
    mtg_witness::catalog_executes(&[TROOP_OF_PONIES]);
    let modes = [
        TraceMode::Off,
        TraceMode::Compact,
        TraceMode::Stream,
        TraceMode::Detailed,
    ];
    for (mode, quantum, both) in modes
        .into_iter()
        .flat_map(|mode| [1, u64::MAX].map(|quantum| (mode, quantum)))
        .flat_map(|(mode, quantum)| [true, false].map(|both| (mode, quantum, both)))
    {
        let mut g = mtg_witness::board_executes(&[CULTIVATE])
            .seed(SEED)
            .hand(0, "Cultivate")
            .battlefield_n(0, "Forest", 3)
            .library_card("Island", 0)
            .library_card("Grizzly Bears", 0)
            .library_card("Plains", 0)
            .library_card("Forest", 0)
            .library_card("Forest", 1)
            .empty_libraries()
            .game(mode);
        g.play_spell(0)
            .quantum(quantum)
            .pay(&[1, 2, 3])
            .to_priority();
        let d = pending(&mut g, quantum);
        assert_eq!((d.player, &d.reason), (PlayerId(0), &Reason::SearchLibrary));
        let mut offered_lands = offered(&d);
        offered_lands.sort();
        assert_eq!(offered_lands, objects(&g, &[4, 6, 7]));
        let Shape::Pick { slots, .. } = &d.shape else {
            panic!("{d:?}")
        };
        assert_eq!((slots[0].min, slots[0].max), (0, 2));
        private_to(&mut g, 0, 4);
        assert_recoverable((&g).into());
        let found = objects(&g, if both { &[4, 6] } else { &[4] });
        pick(&mut g, &d, &found);
        assert_recoverable((&g).into());
        let (battlefield, hand) = if both {
            let d = pending(&mut g, quantum);
            assert_eq!(
                (d.player, &d.reason),
                (PlayerId(0), &Reason::SearchSplitBattlefield)
            );
            assert_eq!(offered(&d), found);
            // The other seat learns the two revealed identities, not their
            // library objects or positions.
            let o = g.observe_seat(1);
            let mut revealed = vec![
                (PlayerId(0), identity("Island")),
                (PlayerId(0), identity("Plains")),
            ];
            revealed.sort();
            assert_eq!(o.view.revealed_library_cards, revealed);
            assert!(
                o.view
                    .objects
                    .iter()
                    .all(|o| !matches!(o.zone, Zone::Library { .. }))
            );
            assert_restorable(&g);
            pick(&mut g, &d, &found[1..]);
            assert_recoverable((&g).into());
            (6, Some(4))
        } else {
            (4, None)
        };
        exec(&mut g, "settle");
        let land = g.current(g.obj(battlefield)).unwrap();
        assert_eq!(
            (land.zone, land.tapped, land.controller),
            (Zone::Battlefield, true, PlayerId(0))
        );
        if let Some(hand) = hand {
            assert_eq!(g.card_zone(hand), Some(Zone::Hand { owner: PlayerId(0) }));
        }
        let mut remaining = library(&g, 0);
        remaining.sort();
        let expected: Vec<_> = [4, 5, 6, 7]
            .into_iter()
            .filter(|id| *id != battlefield && Some(*id) != hand)
            .map(CardId)
            .collect();
        assert_eq!(remaining, expected);
        assert_eq!((shuffles(&g, 0), shuffles(&g, 1)), (1, 0));
    }
}

/// CR 608.2c, n, 701.24c: the resolving instant deals damage, then goes
/// back into its owner's library as part of shuffling it.
#[test]
fn beacon_of_destruction_shuffles_the_resolving_spell() {
    let mut g = setup(
        &[BEACON_OF_DESTRUCTION],
        "profile=r4-library-witness; unstarted; empty; 0H Beacon of Destruction; 0B Mountain*5; 0L Forest; 0L Island; 1L Plains",
    );
    let life = g.state.rules.players[1].life.clone();
    exec(&mut g, "play 0 t=p1 pay=1,2,3,4,5 check");
    check(&g, "zone 0=L0");
    let mut expected = life;
    expected.subtract(&Quantity::from(5));
    assert_eq!(g.state.rules.players[1].life, expected);
    assert_eq!(shuffles(&g, 0), 1);
    assert_eq!(shuffles(&g, 1), 0);
}

/// CR 401.2, 401.4, 701.20e: the entire selection and ordering are private
/// and do not publish hand identities or the bottom order.
#[test]
fn private_top_selection_replays_and_hides_bottom_order() {
    let mut worlds = Vec::new();
    for (order, expected) in [
        ("orderc 3,5,6", [7, 3, 5, 6]),
        ("orderc 6,5,3", [7, 6, 5, 3]),
    ] {
        let mut g = setup(
            &[IMPULSE],
            "profile=r4-library-witness; empty; 0H Impulse; 0B Island*2; 0L Island; 0L Grizzly Bears; 0L Forest; 0L Lightning Bolt; 0L Plains; 1L Forest",
        );
        exec(&mut g, "cast 0; pay 1,2");
        inspect_private_prefix(&mut g, 4, 4, 1, 1);
        private_to(&mut g, 0, 4);
        assert_restorable(&g);
        exec(&mut g, "pickc 4; choice");
        assert_eq!(g.req().reason, Reason::OrderLibraryBottom);
        check(&g, "zone 4=H0");
        private_to(&mut g, 0, 3);
        let pending = g.observe_seat(1);
        assert_restorable(&g);
        g.checked_recoverable();
        exec(&mut g, order);
        exec(&mut g, "settle");
        check(&g, "zone 4=H0");
        assert!(g.observe_seat(1).view.known_searched_hand.is_empty());
        assert_eq!(library(&g, 0), expected.map(CardId));
        assert_eq!(shuffles(&g, 0), 0);
        worlds.push((pending, opponent_tensors(&mut g)));
    }
    assert!(worlds[0] == worlds[1], "private bottom order leaked");
}

/// The chooser's library objects in their observation, in published order.
fn library_view(g: &Game, seat: u8) -> Vec<String> {
    g.observe_seat(seat)
        .view
        .objects
        .iter()
        .filter(|o| matches!(o.zone, Zone::Library { .. }))
        .map(|o| o.oracle_id.clone())
        .collect()
}

/// Demonic Tutor finding its owner's commander: CR 903.9b offers the command
/// zone instead of the hand, then the library is shuffled. Both answers
/// validate, round-trip and replay.
#[test]
fn demonic_tutor_finding_a_commander_offers_the_command_zone() {
    for to_command in [true, false] {
        let mut g = setup(
            &[DEMONIC_TUTOR],
            "profile=r4-library-witness; unstarted; empty; 0H Demonic Tutor; 0B Swamp*2; 0L! Isamaru, Hound of Konda; 0L Grizzly Bears; 1L Forest",
        );
        exec(&mut g, "cast 0; pay 1,2");
        let isamaru = g.obj(3);
        answer(&mut g, 0, Reason::SearchLibrary, &[isamaru]);
        let d = g.next_choice();
        assert_eq!(d.player, PlayerId(0));
        assert!(
            matches!(&d.reason, Reason::CommanderReturn { destination, .. }
                if *destination == Zone::Hand { owner: PlayerId(0) }),
            "{d:?}"
        );
        assert_restorable(&g);
        assert_recoverable((&g).into());
        let (flag, expected) = if to_command {
            ("flag cmd", "zone 3=C0")
        } else {
            ("flag dest", "zone 3=H0")
        };
        exec(&mut g, flag);
        exec(&mut g, "settle");
        check(&g, expected);
        assert_eq!(library(&g, 0), vec![CardId(4)]);
        assert_eq!(shuffles(&g, 0), 1);
    }
}

/// Seat 1's permitted view and its encoded observation tensors, at seat 1's
/// next priority after seat 0 passes.
fn opponent_tensors(g: &mut Game) -> (String, mtg_observe::Row) {
    exec(g, "pass");
    assert_eq!(g.req().player, PlayerId(1));
    let o = g.observe_seat(1);
    let d = o.decision.as_ref().expect("seat 1 decides");
    let catalog = mtg_observe::catalog::ObservationCatalog::new(g.prepared.catalog.clone());
    let mtg_observe::action::Step::Choose(choices) =
        mtg_observe::action::Composer::compose(d, &[], None).unwrap()
    else {
        panic!("seat 1 has a choice")
    };
    let row = mtg_observe::encode(&catalog, &o, 0, &choices, false).unwrap();
    (serde_json::to_string(&o.view).unwrap(), row)
}

/// Answer seat 0's pending entry life payment (CR 614.1c), checking the
/// suspended state first.
fn entry_payment(g: &mut Game, pay: bool) {
    let d = g.next_choice();
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(0), &Reason::OptionalEffect),
        "{d:?}"
    );
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}")
    };
    assert!(matches!(
        slots[0].subject.map(|i| &d.candidates[i as usize]),
        Some(Candidate::Object { .. })
    ));
    assert_restorable(g);
    assert_recoverable((&*g).into());
    let flag = if pay { Flag::Accept } else { Flag::Decline };
    g.reply(&d, d.pick_one(&Candidate::Flag { flag }).unwrap());
}

/// Farseek: "Search your library for a Plains, Island, Swamp, or Mountain
/// card, put it onto the battlefield tapped, then shuffle." CR 614.1c,
/// 614.12 and the shockland ruling ("If an effect puts this land onto the
/// battlefield tapped, you may pay 2 life, but it still enters tapped.",
/// Lorwyn Eclipsed release notes): Hallowed Fountain still offers its
/// payment and enters tapped either way.
#[test]
fn farseek_offers_a_shockland_payment_and_enters_it_tapped_either_way() {
    for pay in [true, false] {
        let mut g = setup(
            &[FARSEEK, HALLOWED_FOUNTAIN],
            "profile=r4-library-witness; unstarted; empty; 0H Farseek; 0B Forest*2; 0L Hallowed Fountain; 1L Forest",
        );
        let before = g.life(0);
        exec(&mut g, "cast 0; pay 1,2");
        let fountain = g.obj(3);
        answer(&mut g, 0, Reason::SearchLibrary, &[fountain]);
        entry_payment(&mut g, pay);
        exec(&mut g, "settle");
        check(&g, "zone 3=B; tap 3=y");
        assert_eq!(g.life(0), plus(&before, -if pay { 2 } else { 0 }));
        assert_eq!(shuffles(&g, 0), 1);
    }
}

/// Zur the Enchanter attacks; seat 1 controls Grizzly Bears (card 8)
/// unless it answers with Murder on Zur instead. Returns the game at the
/// trigger's search.
fn zur(murder: bool) -> Game {
    zur_with(murder, (!murder).then_some(1))
}

/// Zur with Grizzly Bears (card 8) under `bears`.
fn zur_with(murder: bool, bears: Option<u8>) -> Game {
    zur_finding(murder, (PACIFISM, "Pacifism"), bears.as_slice())
}

/// Zur with `aura` (card 5) in its library and Grizzly Bears (cards 8 on)
/// under each seat of `bears`.
fn zur_finding(murder: bool, aura: (&str, &str), bears: &[u8]) -> Game {
    let mut board = board(&[ZUR_THE_ENCHANTER, aura.0])
        .battlefield(0, "Zur the Enchanter")
        .hand(1, "Murder")
        .battlefield_n(1, "Swamp", 3)
        .library_card(aura.1, 0)
        .library_card("Grizzly Bears", 0)
        .library_card("Forest", 1);
    for &seat in bears {
        board = board.battlefield(seat, "Grizzly Bears");
    }
    let mut g = board.empty_libraries().game(TraceMode::Detailed);
    let zur = g.obj(0);
    let mut responded = !murder;
    for _ in 0..64 {
        let r = g.req();
        let answer = match &r.reason {
            Reason::Priority
                if !responded && r.player == PlayerId(1) && !g.state.rules.stack.is_empty() =>
            {
                responded = true;
                exec(&mut g, "cast 1");
                Driver::pick_object(&mut g, zur);
                exec(&mut g, "pay 2,3,4");
                continue;
            }
            Reason::Priority => default_answer(&r),
            Reason::Attackers => r.attack(vec![(zur, PlayerId(1))]),
            Reason::OptionalEffect if r.player == PlayerId(0) => {
                r.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap()
            }
            Reason::SearchLibrary => {
                assert_eq!(g.zone(zur) == Some(Zone::Battlefield), !murder);
                return g;
            }
            other => panic!("unexpected decision {other:?}"),
        };
        g.reply(&r, answer);
    }
    panic!("Zur's trigger never searched")
}

/// Pass to the postcombat main phase, declaring no blockers.
fn finish_combat(g: &mut Game) {
    for _ in 0..64 {
        let r = g.req();
        if g.state.rules.turn.step == TurnStep::PostcombatMain {
            return;
        }
        let answer = match &r.reason {
            Reason::Priority => default_answer(&r),
            Reason::Blockers => r.block(vec![]),
            other => panic!("unexpected decision {other:?}"),
        };
        g.reply(&r, answer);
    }
    panic!("combat never ended")
}

/// "Whenever Zur attacks, you may search your library for an enchantment
/// card with mana value 3 or less, put it onto the battlefield, then
/// shuffle." CR 303.4f: Pacifism, put onto the battlefield without being
/// cast, enchants a creature its controller chooses (not a target).
#[test]
fn zur_puts_pacifism_onto_a_chosen_creature() {
    let mut g = zur(false);
    let [zur, pacifism, bears] = [0, 5, 8].map(|id| g.obj(id));
    answer(&mut g, 0, Reason::SearchLibrary, &[pacifism]);
    let d = g.next_choice();
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(0), &Reason::EntryAttachment)
    );
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}")
    };
    assert_eq!(
        slots[0].subject.map(|i| d.candidates[i as usize].clone()),
        Some(Candidate::Object { object: pacifism })
    );
    let hosts: std::collections::BTreeSet<_> = slots[0]
        .allowed
        .iter()
        .map(|i| match &d.candidates[*i as usize] {
            Candidate::Object { object } => *object,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        hosts,
        std::collections::BTreeSet::from([zur, bears]),
        "both creatures"
    );
    assert!(library_view(&g, 1).is_empty());
    assert_restorable(&g);
    assert_recoverable((&g).into());
    g.reply(
        &d,
        d.pick_one(&Candidate::Object { object: bears }).unwrap(),
    );
    finish_combat(&mut g);
    let pacifism = g.current(g.obj(5)).unwrap().clone();
    assert_eq!(pacifism.zone, Zone::Battlefield);
    assert_eq!(pacifism.controller, PlayerId(0));
    assert_eq!(pacifism.attached_to, Some(AttachmentHost::Object(bears)));
    assert_eq!(shuffles(&g, 0), 1);
    assert_restorable(&g);
    assert_recoverable((&g).into());
}

const STOCK_UP: &str = record!("2251e34e-4ce8-4452-9dc6-d8cce8583996");
const DIG_THROUGH_TIME: &str = record!("f8b17b89-26ce-4208-874a-9e1d66514640");

fn inspect_private_prefix(
    game: &mut Game,
    size: usize,
    eligible: usize,
    minimum: u32,
    maximum: u32,
) -> Vec<Observation> {
    let d = game.next_choice();
    assert_eq!((d.player, d.reason), (PlayerId(0), Reason::ChooseInspected));
    let Shape::Pick { slots, .. } = d.shape else {
        panic!("private library selection must be a pick");
    };
    assert_eq!((slots[0].min, slots[0].max), (minimum, maximum));
    assert_eq!(d.candidates.len(), eligible);
    assert_eq!(library_view(game, 0).len(), size);
    // This proves snapshot/journal recovery with quanta 1 and u64::MAX
    // and all four trace modes, including the suspended private choice.
    assert_recoverable((&*game).into());
    (1..4)
        .map(|seat| {
            let o = game.observe_seat(seat);
            assert!(o.decision.is_none());
            assert!(
                o.view
                    .objects
                    .iter()
                    .all(|o| !matches!(o.zone, Zone::Library { .. }))
            );
            assert!(o.view.revealed_library_cards.is_empty());
            o
        })
        .collect()
}

#[test]
fn private_top_selection_takes_multiple_and_bottoms_the_exact_complement() {
    for (name, raw, mana, size) in [
        ("Stock Up", STOCK_UP, 3, 5),
        ("Dig Through Time", DIG_THROUGH_TIME, 8, 7),
    ] {
        let mut worlds = vec![];
        for hidden in ["Forest", "Plains"] {
            let mut setup = board(&[raw]).hand(0, name);
            setup = setup.battlefield_n(0, "Island", mana);
            for name in std::iter::repeat_n(hidden, size).chain(["Island"]) {
                setup = setup.library_card(name, 0);
            }
            let mut game = setup.empty_libraries().game(TraceMode::Detailed);
            exec(&mut game, "cast 0");
            Driver::pay(&mut game, &(1..=mana as u32).collect::<Vec<_>>());
            let pending = inspect_private_prefix(&mut game, size, size, 2, 2);
            let original = library(&game, 0);
            let selected = objects(&game, &[original[1].0, original[0].0]);
            answer(&mut game, 0, Reason::ChooseInspected, &selected);
            assert_eq!(game.next_choice().reason, Reason::OrderLibraryBottom);
            assert_recoverable((&game).into());
            let bottom = original[2..size].iter().rev().copied().collect::<Vec<_>>();
            let order = objects(&game, &bottom.iter().map(|c| c.0).collect::<Vec<_>>());
            answer(&mut game, 0, Reason::OrderLibraryBottom, &order);
            exec(&mut game, "settle");
            assert_eq!(
                library(&game, 0),
                [&original[size..], bottom.as_slice()].concat()
            );
            for card in &original[..2] {
                assert_eq!(
                    game.card_zone(card.0),
                    Some(Zone::Hand { owner: PlayerId(0) })
                );
            }
            worlds.push((
                pending,
                (1..4)
                    .map(|seat| game.observe_seat(seat))
                    .collect::<Vec<_>>(),
            ));
        }
        assert_eq!(worlds[0], worlds[1], "private subset of {name} leaked");
    }
}
