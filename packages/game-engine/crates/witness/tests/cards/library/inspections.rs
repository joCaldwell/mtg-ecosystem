//! CR 402.3, 701.20a, 701.20e: an inspection shows its cards to the looker
//! alone (a look) or to every player (a reveal) while the instructions that
//! read them resolve; afterwards the looker keeps only what it remembers.
//! Every board has four seats, so a card one player looks at stays hidden
//! from two bystanders as well as from its owner.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

/// "Look at target player's hand. Draw a card." (an instant)
const PEEK: &str = record!("873abbf4-c9b5-4b8f-8cd0-613cf3b9b1d5");
/// "Look at the top card of target player's library. You may put that card
/// into their graveyard." (a sorcery)
const EYE_SPY: &str = record!("0fef3f4f-18b6-452c-a634-c870709abcf5");
/// "{T}: Look at the top card of your library. If it's a land card, you may
/// reveal it and put it into your hand."
const DRYAD_GREENSEEKER: &str = record!("5c43c1d7-1899-45c1-992b-443873890d78");
/// "When this creature enters, reveal the top card of your library. If it's
/// a land card, put it onto the battlefield. Otherwise, put that card into
/// your hand."
const COILING_ORACLE: &str = record!("69fd4ddf-9ed8-4c56-bef3-9944daf05e4f");
/// "At the beginning of your upkeep, look at the top card of your library.
/// If it's a land card, you may put it onto the battlefield."
const INTO_THE_WILDS: &str = record!("70d6cd9c-6311-4d8e-b74a-8edc11d1c05e");

fn four(cards: &[&str]) -> Board {
    board(cards)
}

fn target_player(g: &mut Game, player: u8) {
    let d = Driver::request(g, 1);
    let answer = d
        .pick_one(&Candidate::Player {
            player: PlayerId(player),
        })
        .unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

fn activate(g: &mut Game, card: u32) {
    let object = Driver::object(g, card);
    Driver::action(
        g,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
}

/// The cards of the hidden zone `zone` whose identity `seat` sees now.
fn shown(g: &Game, seat: u8, zone: Zone) -> usize {
    observation(g, seat)
        .view
        .objects
        .iter()
        .filter(|object| object.zone == zone)
        .count()
}

fn known_hand(g: &Game, seat: u8) -> Vec<(PlayerId, String)> {
    let mut rows = observation(g, seat).view.known_searched_hand;
    rows.sort();
    rows
}

fn known_tops(g: &Game, seat: u8) -> Vec<(PlayerId, u32, String)> {
    observation(g, seat)
        .view
        .known_library_positions
        .into_iter()
        .map(|p| (p.library_owner, p.position, p.oracle_id))
        .collect()
}

/// CR 402.3, 701.20e: Peek shows the target's hand to its caster alone. The
/// caster remembers each identity; the owner and both bystanders learn
/// nothing, so worlds that differ only in that hand look the same to the
/// bystanders.
#[test]
fn peek_shows_a_hand_to_its_caster_alone() {
    let hand = Zone::Hand { owner: PlayerId(1) };
    let mut bystanders = vec![];
    for hidden in ["Plains", "Swamp"] {
        let mut g = Game::with_trace(
            four(&[PEEK])
                .permanent_or_hand("Peek", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .card("Forest", 1, 1, hand)
                .card(hidden, 1, 1, hand)
                .library_card("Island", 0)
                .empty_libraries()
                .prepare(),
            TraceMode::Detailed,
        );
        Driver::cast(&mut g, CardId(0));
        target_player(&mut g, 1);
        Driver::pay(&mut g, &[1]);
        settle(&mut g);
        let mut looked = vec![
            (PlayerId(1), identity("Forest")),
            (PlayerId(1), identity(hidden)),
        ];
        looked.sort();
        assert_eq!(known_hand(&g, 0), looked);
        for seat in 1..4 {
            assert!(
                known_hand(&g, seat).is_empty(),
                "seat {seat} learned a hand"
            );
        }
        // The look ended with the spell: only memory remains.
        assert_eq!(shown(&g, 0, hand), 0);
        bystanders.push((observation(&g, 2), observation(&g, 3)));
    }
    assert!(bystanders[0] == bystanders[1], "the looked-at hand leaked");
}

/// CR 701.20e, 608.2d: while Eye Spy's choice is pending its caster alone
/// sees the target's top card. Declined, the card stays on top and only the
/// caster remembers it, until its owner shuffles (CR 701.24a); taken, it is
/// milled and nothing is remembered.
#[test]
fn eye_spy_shows_the_top_card_only_while_it_resolves() {
    let library = Zone::Library { owner: PlayerId(1) };
    for accept in [false, true] {
        let mut g = Game::with_trace(
            four(&[EYE_SPY, EVOLVING_WILDS])
                .permanent_or_hand("Eye Spy", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .library_card("Grizzly Bears", 1)
                .library_card("Forest", 1)
                .library_card("Island", 0)
                .permanent_or_hand("Evolving Wilds", 1, 1, false)
                .empty_libraries()
                .prepare(),
            TraceMode::Detailed,
        );
        Driver::cast(&mut g, CardId(0));
        target_player(&mut g, 1);
        Driver::pay(&mut g, &[1]);
        let d = next_choice(&mut g);
        assert_eq!(
            (d.player, &d.reason),
            (PlayerId(0), &Reason::OptionalEffect)
        );
        assert_recoverable((&g).into());
        assert_eq!(shown(&g, 0, library), 1, "the looker sees the card");
        for seat in 1..4 {
            assert_eq!(shown(&g, seat, library), 0, "seat {seat} saw the card");
            assert!(observation(&g, seat).decision.is_none());
        }
        optional(&mut g, 0, accept);
        settle(&mut g);
        let bears = Driver::object(&g, 2);
        assert_eq!(shown(&g, 0, library), 0, "the look ended with the spell");
        for seat in 1..4 {
            assert!(known_tops(&g, seat).is_empty());
        }
        if accept {
            assert_eq!(g.zone(bears), Some(Zone::Graveyard { owner: PlayerId(1) }));
            assert!(known_tops(&g, 0).is_empty());
            continue;
        }
        assert_eq!(g.zone(bears), Some(library));
        assert_eq!(
            known_tops(&g, 0),
            [(PlayerId(1), 1, identity("Grizzly Bears"))]
        );
        // The library's owner shuffles it: the remembered position is gone.
        let pass = Driver::request(&mut g, 1);
        assert_eq!(pass.player, PlayerId(0));
        g.respond(
            pass.player,
            pass.id,
            pass.pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap(),
        )
        .unwrap();
        activate(&mut g, 5);
        let forest = Driver::object(&g, 3);
        answer(&mut g, 1, Reason::SearchLibrary, &[forest]);
        settle(&mut g);
        assert_eq!(shuffles(&g, 1), 1);
        for seat in 0..4 {
            assert!(known_tops(&g, seat).is_empty(), "seat {seat} kept a top");
        }
    }
}

/// CR 701.20a, 701.20e, 402.3: Dryad Greenseeker's look is private, and
/// only a land it takes is revealed. Its looker is asked whatever the card
/// is, so while the question is pending every other seat sees the same
/// thing whether or not the card is a land. A taken land is known in hand to
/// every seat; a declined land and a non-land card look the same to every
/// other seat afterwards too.
#[test]
fn dryad_greenseeker_reveals_only_the_land_it_takes() {
    let library = Zone::Library { owner: PlayerId(0) };
    let mut pending = vec![];
    let mut quiet = vec![];
    for (top, accept) in [
        ("Forest", true),
        ("Forest", false),
        ("Grizzly Bears", true),
        ("Grizzly Bears", false),
    ] {
        let mut g = Game::with_trace(
            four(&[DRYAD_GREENSEEKER])
                .permanent_or_hand("Dryad Greenseeker", 0, 0, false)
                .library_card(top, 0)
                .library_card("Island", 0)
                .empty_libraries()
                .prepare(),
            TraceMode::Detailed,
        );
        activate(&mut g, 0);
        let d = next_choice(&mut g);
        assert_eq!(
            (d.player, &d.reason),
            (PlayerId(0), &Reason::OptionalEffect)
        );
        assert_recoverable((&g).into());
        assert_eq!(shown(&g, 0, library), 1);
        for seat in 1..4 {
            assert_eq!(shown(&g, seat, library), 0, "seat {seat} saw the look");
        }
        pending.push((1..4).map(|seat| observation(&g, seat)).collect::<Vec<_>>());
        optional(&mut g, 0, accept);
        settle(&mut g);
        let card = Driver::object(&g, 1);
        if top == "Forest" && accept {
            assert_eq!(g.zone(card), Some(Zone::Hand { owner: PlayerId(0) }));
            for seat in 0..4 {
                assert_eq!(known_hand(&g, seat), [(PlayerId(0), identity("Forest"))]);
            }
            continue;
        }
        assert_eq!(g.zone(card), Some(library));
        quiet.push((1..4).map(|seat| observation(&g, seat)).collect::<Vec<_>>());
    }
    assert!(
        pending.iter().all(|views| *views == pending[0]),
        "a pending question showed whether the looked-at card matched"
    );
    assert!(
        quiet.iter().all(|views| *views == quiet[0]),
        "a declined land differs from no land"
    );
}

/// CR 402.3, 609.3: Into the Wilds asks its controller whatever the
/// looked-at card is, without reading whether that card could enter the
/// battlefield: an instant on top (which can't) and a land leave every
/// other seat the same pending question, and the same game when nothing
/// enters. Accepting for the instant does nothing.
#[test]
fn into_the_wilds_asks_whatever_its_top_card_is() {
    let library = Zone::Library { owner: PlayerId(0) };
    let mut pending = vec![];
    let mut quiet = vec![];
    for (top, accept) in [
        ("Forest", true),
        ("Forest", false),
        ("Lightning Bolt", true),
        ("Lightning Bolt", false),
    ] {
        let mut g = Game::with_trace(
            four(&[INTO_THE_WILDS])
                .permanent_or_hand("Into the Wilds", 0, 0, false)
                .library_card(top, 0)
                .libraries("Island", 8)
                .prepare(),
            TraceMode::Detailed,
        );
        let card = Driver::object(&g, 1);
        let turn = g.state.rules.turn.number;
        let d = (0..400)
            .find_map(|_| {
                let d = Driver::request(&mut g, 1);
                let answer = match d.reason {
                    Reason::OptionalEffect => return Some(d),
                    Reason::Priority => mtg_witness::temporary::pass(&d),
                    Reason::Attackers => d.attack(vec![]),
                    ref reason => panic!("unexpected decision {reason:?}"),
                };
                g.respond(d.player, d.id, answer).unwrap();
                None
            })
            .expect("Into the Wilds asks at its controller's upkeep");
        assert!(g.state.rules.turn.number > turn);
        assert_eq!(d.player, PlayerId(0));
        assert_eq!(g.zone(card), Some(library));
        assert_recoverable((&g).into());
        assert_eq!(shown(&g, 0, library), 1);
        for seat in 1..4 {
            assert_eq!(shown(&g, seat, library), 0, "seat {seat} saw the look");
        }
        pending.push((1..4).map(|seat| observation(&g, seat)).collect::<Vec<_>>());
        optional(&mut g, 0, accept);
        settle(&mut g);
        if top == "Forest" && accept {
            assert_eq!(g.zone(Driver::object(&g, 1)), Some(Zone::Battlefield));
            continue;
        }
        assert_eq!(g.zone(card), Some(library));
        quiet.push((1..4).map(|seat| observation(&g, seat)).collect::<Vec<_>>());
    }
    assert!(
        pending.iter().all(|views| *views == pending[0]),
        "a pending question showed whether the looked-at card could enter"
    );
    assert!(
        quiet.iter().all(|views| *views == quiet[0]),
        "a declined land differs from an instant"
    );
}

/// CR 701.20a: Coiling Oracle reveals its top card to every seat; a non-land
/// card it puts into its controller's hand stays known there to all four.
#[test]
fn coiling_oracle_card_put_into_hand_is_known_to_every_seat() {
    let mut g = Game::with_trace(
        four(&[COILING_ORACLE])
            .permanent_or_hand("Coiling Oracle", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .library_card("Grizzly Bears", 0)
            .library_card("Island", 0)
            .empty_libraries()
            .prepare(),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 3)),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
    for seat in 0..4 {
        assert_eq!(
            known_hand(&g, seat),
            [(PlayerId(0), identity("Grizzly Bears"))]
        );
    }
}
