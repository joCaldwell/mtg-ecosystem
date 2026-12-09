//! A token copy of the ability's own source (CR 111.1, 707.2). The source is
//! read as the ability resolves; once it has left the battlefield, as it
//! last existed (CR 608.2h), even if it has returned as a new object (CR
//! 400.7). The ability's controller creates and controls the copy (CR
//! 111.2), and "tapped" is the copy's entry status, not a copied value
//! (CR 110.5, 707.2). No producer here prints "each opponent".
//!
//! Four seats, each with a library of twenty Forests; seat 0 acts in its
//! first precombat main phase unless a witness says otherwise, and each
//! question is checked for restore and recovery.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::Definition;
use mtg_core::testkit::*;

use mtg_witness::record;

/// "{3}, {T}: Create a token that's a copy of this creature."
const MYR_PROPAGATOR: &str = record!("d071e2fc-3be8-4168-afa9-ba34edad18b9");
/// "Equipped creature gets +1/+0 for each artifact you control. / {4}{R}:
/// Create a token that's a copy of this Equipment. / Equip {R}"
const IMPROVISED_ARSENAL: &str = record!("4f02aa99-481c-4089-8f7c-cfe7eaa7dda0");
/// "Trample / At the beginning of your upkeep, if you control a blue
/// permanent, you may create a token that's a copy of this creature."
const MIRROR_SIGIL_SERGEANT: &str = record!("c021c808-dc58-4386-8758-68b858badbd5");
/// "At the beginning of your end step, if a creature died this turn, create
/// a tapped token that's a copy of this creature."
const COMPY_SWARM: &str = record!("f5bd96dd-0d1f-4923-a014-6c8dcb3b2266");
/// "Whenever you sacrifice another permanent, you may pay {3}. If you do,
/// create a token that's a copy of this creature."
const SORCERERS_BROOM: &str = record!("e73efb04-30ac-4484-b11b-e98f0353b9b6");
/// "Each player sacrifices two creatures of their choice."
const BARTER_IN_BLOOD: &str = record!("9167998d-5cac-47d7-99f2-f38122f7b8e7");
/// Thraben Gargoyle // Stonewing Antagonizer: "{6}: Transform this
/// creature." The back face is a flying Gargoyle Horror.
const THRABEN_GARGOYLE: &str = record!("9b5cf592-8385-4115-b27a-98f42bdf6329");
/// "Gain control of target creature an opponent controls until end of
/// turn. Untap that creature. It gains haste until end of turn."
const ACT_OF_AGGRESSION: &str = record!("9d7624ea-ffff-470b-928b-bbac66ddbd1c");
/// "Exile target creature you control, then return that card to the
/// battlefield under your control."
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

/// Thraben Gargoyle with Myr Propagator's self-copy ability on its back
/// face only, so the copy is made by the transformed permanent.
fn transforming_propagator() -> Definition {
    let mut gargoyle = mtg_witness::lower(THRABEN_GARGOYLE);
    let copy = mtg_witness::lower(MYR_PROPAGATOR).activated[0].clone();
    let back = gargoyle.back_face.as_mut().unwrap();
    back.activated.push(copy);
    // The appended ability is labelled with the face's first printed block.
    back.source_labels.as_mut().unwrap().activated.push(0);
    back.capabilities = back.requirements();
    gargoyle.capabilities = gargoyle.requirements();
    gargoyle
}

fn board() -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let definitions = [
        MYR_PROPAGATOR,
        IMPROVISED_ARSENAL,
        MIRROR_SIGIL_SERGEANT,
        COMPY_SWARM,
        SORCERERS_BROOM,
        BARTER_IN_BLOOD,
        ACT_OF_AGGRESSION,
        CLOUDSHIFT,
    ]
    .map(mtg_witness::lower)
    .into_iter()
    .chain([transforming_propagator()]);
    for definition in definitions {
        if !catalog
            .definitions
            .iter()
            .any(|d| d.oracle_id == definition.oracle_id)
        {
            catalog.definitions.push(definition);
        }
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    Board::from_catalog(catalog, "source-copies")
}

/// Seat 0's first precombat main phase with `cards`, in `mode`.
fn game_in(mode: TraceMode, cards: impl FnOnce(Board) -> Board) -> Game {
    let mut g = cards(board()).libraries("Forest", 20).game(mode);
    Driver::settle(&mut g, u64::MAX);
    assert_eq!(g.state.rules.turn.number, 1);
    assert_eq!(g.active_player(), Some(P0));
    g
}

/// `count` untapped `land`s for `seat`.
fn lands(mut board: Board, land: &str, seat: u8, count: usize) -> Board {
    board = board.battlefield_n(seat, land, count);
    board
}

/// Every decision until the stack is empty: priority passes, and `answer`
/// answers the rest, each checked for restore and recovery first.
fn resolve(g: &mut Game, mut answer: impl FnMut(&Game, &Decision<Rules>) -> Answer) {
    for _ in 0..60 {
        let d = g.req();
        let reply = match d.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => return,
            Reason::Priority => default_answer(&d),
            _ => {
                assert_restorable(g);
                assert_recoverable_pending(g);
                answer(g, &d)
            }
        };
        g.reply(&d, reply);
    }
    panic!("stack did not resolve");
}

fn unexpected(_: &Game, d: &Decision<Rules>) -> Answer {
    panic!("unexpected decision {d:?}")
}

/// Battlefield tokens in creation order.
fn tokens(g: &Game) -> Vec<ObjectId> {
    let mut ids: Vec<_> = g
        .state
        .rules
        .tokens
        .keys()
        .filter_map(|card| g.state.rules.objects.get(card))
        .filter(|o| o.zone == Zone::Battlefield)
        .map(|o| o.id)
        .collect();
    ids.sort();
    ids
}

fn the_token(g: &Game) -> ObjectId {
    let [token] = tokens(g)[..] else {
        panic!("{:?}", tokens(g));
    };
    token
}

fn name(g: &Game, object: ObjectId) -> String {
    g.state.rules.tokens[&object.card].definition.name.clone()
}

/// The incarnation `token` copies.
fn original(g: &Game, token: ObjectId) -> ObjectId {
    let tokens::TokenTemplate::TokenCopy { original, .. } = g.state.rules.tokens[&token.card].spec
    else {
        panic!("{token:?} is not a token copy");
    };
    original
}

fn power(g: &Game, object: ObjectId) -> Option<Quantity> {
    g.characteristics(object).unwrap().power
}

/// Every seat sees the same public token rows, one per battlefield token.
fn views_agree(g: &Game) {
    let rows = |seat: u8| {
        let mut rows: Vec<_> = g
            .observe_seat(seat)
            .view
            .objects
            .into_iter()
            .filter(|o| o.token.is_some() && o.zone == Zone::Battlefield)
            .map(|o| {
                (
                    o.oracle_id,
                    o.owner,
                    o.controller,
                    o.tapped,
                    o.characteristics,
                    o.names,
                    o.attached_to.is_some(),
                )
            })
            .collect();
        rows.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
        rows
    };
    let seat0 = rows(0);
    assert_eq!(seat0.len(), tokens(g).len());
    for seat in 1..4 {
        assert_eq!(rows(seat), seat0, "seat {seat}");
    }
}

/// Pass every decision, declaring no attackers, until `stop` holds at a
/// priority decision, which is left unanswered.
fn walk(g: &mut Game, mut stop: impl FnMut(&Game, &Decision<Rules>) -> bool) {
    for _ in 0..2_000 {
        let d = g.req();
        if d.reason == Reason::Priority && stop(g, &d) {
            return;
        }
        let answer = match &d.reason {
            Reason::Priority => default_answer(&d),
            Reason::Attackers => d.attack(vec![]),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            _ => unexpected(g, &d),
        };
        g.reply(&d, answer);
    }
    panic!("stop not reached");
}

/// Seat 0's Myr Propagator (card 0) pumped by Giant Growth (card 1, Forest
/// 2), then activated with Forests 3-5: the token has the original's
/// copiable values only, without the pump (CR 707.2); the cost tapped the
/// source and the token enters untapped. Seat 0 creates and controls it, and
/// every seat sees the same token. Runs in every trace mode.
#[test]
fn propagator_copies_itself_without_its_pump_or_status() {
    for mode in [TraceMode::Detailed, TraceMode::Off] {
        let mut g = game_in(mode, |b| {
            lands(
                b.battlefield(0, "Myr Propagator").hand(0, "Giant Growth"),
                "Forest",
                0,
                4,
            )
        });
        let myr = g.obj(0);
        g.play_spell(1).target_obj(myr).pay(&[2]).to_priority();
        resolve(&mut g, unexpected);
        assert_eq!(power(&g, myr), Some(4.into()));

        g.play_ability(myr.card.0, 0).pay(&[3, 4, 5]).to_priority();
        resolve(&mut g, unexpected);
        let token = the_token(&g);
        assert_eq!(name(&g, token), "Myr Propagator");
        assert_eq!(original(&g, token), myr);
        assert_eq!(power(&g, token), Some(1.into()));
        let copy = g.current(token).unwrap();
        assert_eq!(
            (g.state.rules.cards[&token.card].owner, copy.controller),
            (P0, P0)
        );
        assert!(!copy.tapped);
        assert!(g.current(myr).unwrap().tapped);
        views_agree(&g);
        let values = g.characteristics(token).unwrap();
        assert_eq!(
            restore_snapshot(&g, &g.snapshot().unwrap())
                .characteristics(token)
                .unwrap(),
            values
        );
        g.checked_recoverable();
    }
}

/// Myr Propagator activated (Forests 5-7), then destroyed in response by
/// Murder (card 1, Swamps 2-4): the ability still resolves and creates a
/// copy of the Myr as it last existed (CR 608.2h). A restore with the
/// original in the graveyard reads the same token.
#[test]
fn propagator_destroyed_in_response_is_copied_as_it_last_existed() {
    let mut g = game_in(TraceMode::Detailed, |b| {
        lands(
            lands(
                b.battlefield(0, "Myr Propagator").hand(0, "Murder"),
                "Swamp",
                0,
                3,
            ),
            "Forest",
            0,
            3,
        )
    });
    let myr = g.obj(0);
    g.play_ability(myr.card.0, 0).pay(&[5, 6, 7]).to_priority();
    g.play_spell(1)
        .target_obj(myr)
        .pay(&[2, 3, 4])
        .to_priority();
    resolve(&mut g, unexpected);
    assert_eq!(
        g.current(g.obj(0)).unwrap().zone,
        Zone::Graveyard { owner: P0 }
    );
    let token = the_token(&g);
    assert_eq!(name(&g, token), "Myr Propagator");
    assert_eq!(original(&g, token), myr);
    assert_eq!(power(&g, token), Some(1.into()));
    assert_eq!(g.current(token).unwrap().controller, P0);
    views_agree(&g);
    let values = g.characteristics(token).unwrap();
    assert_eq!(
        restore_snapshot(&g, &g.snapshot().unwrap())
            .characteristics(token)
            .unwrap(),
        values
    );
    g.checked_recoverable();
}

/// A Thraben Gargoyle given the self-copy ability on its back face only
/// (card 0) transforms ({6}, Forests 3-8) and activates it (Forests 9-11);
/// Cloudshift (card 1, Plains 2) flickers it in response, and it returns as
/// a new object, front face up (CR 400.7, 712.11). The token copies the
/// incarnation that left: it has both faces with the back face up (CR
/// 707.8a), a Gargoyle Horror, not the returned Gargoyle.
#[test]
fn a_transformed_source_that_left_and_returned_is_copied_back_face_up() {
    let mut g = game_in(TraceMode::Detailed, |b| {
        lands(
            b.battlefield(0, "Thraben Gargoyle")
                .hand(0, "Cloudshift")
                .battlefield(0, "Plains"),
            "Forest",
            0,
            9,
        )
    });
    let gargoyle = g.obj(0);
    g.play_ability(gargoyle.card.0, 0)
        .pay(&[3, 4, 5, 6, 7, 8])
        .to_priority();
    resolve(&mut g, unexpected);
    let antagonizer = g.obj(0);
    assert_eq!(antagonizer, gargoyle);
    assert_eq!(g.current(antagonizer).unwrap().face(), CardFace::Back);

    g.play_ability(antagonizer.card.0, 0)
        .pay(&[9, 10, 11])
        .to_priority();
    g.play_spell(1)
        .target_obj(antagonizer)
        .pay(&[2])
        .to_priority();
    resolve(&mut g, unexpected);
    let returned = g.obj(0);
    assert_ne!(returned, antagonizer);
    assert_eq!(g.current(returned).unwrap().face(), CardFace::Front);
    assert_eq!(g.current(returned).unwrap().zone, Zone::Battlefield);

    let token = the_token(&g);
    assert_eq!(g.current(token).unwrap().face(), CardFace::Back);
    assert_eq!(original(&g, token), antagonizer);
    let definition = &g.state.rules.tokens[&token.card].definition;
    assert!(definition.face(CardFace::Front).is_some());
    assert!(definition.face(CardFace::Back).is_some());
    let horror = |g: &Game, object| {
        g.characteristics(object)
            .unwrap()
            .subtypes
            .contains(&"Horror".to_string())
    };
    assert!(horror(&g, token));
    assert!(!horror(&g, returned));
    views_agree(&g);
    let values = g.characteristics(token).unwrap();
    assert_eq!(
        restore_snapshot(&g, &g.snapshot().unwrap())
            .characteristics(token)
            .unwrap(),
        values
    );
    g.checked_recoverable();
}

/// Seat 0's Compy Swarm (card 0). Lightning Bolt (card 1, Mountain 3) kills
/// seat 1's Grizzly Bears (card 5) on turn 1, so at seat 0's end step the
/// Swarm makes a tapped copy (CR 603.4). On seat 1's turn seat 0's second
/// Bolt (card 2, Mountain 4) kills seat 2's Bears (card 6): no end step of
/// seats 1-3 makes anything. On seat 0's next turn no creature dies, and
/// its end step makes nothing either.
#[test]
fn compy_swarm_makes_a_tapped_copy_only_at_its_end_step_after_a_death() {
    let mut g = game_in(TraceMode::Detailed, |b| {
        lands(
            b.battlefield(0, "Compy Swarm")
                .hand(0, "Lightning Bolt")
                .hand(0, "Lightning Bolt"),
            "Mountain",
            0,
            2,
        )
        .battlefield(1, "Grizzly Bears")
        .battlefield(2, "Grizzly Bears")
    });
    let swarm = g.obj(0);
    let bears = [5, 6].map(|card| g.obj(card));
    g.play_spell(1).target_obj(bears[0]).pay(&[3]).to_priority();
    resolve(&mut g, unexpected);
    assert!(tokens(&g).is_empty());

    walk(&mut g, |g, d| {
        g.state.rules.turn_owner == P1 && d.player == P0
    });
    let token = the_token(&g);
    assert_eq!(name(&g, token), "Compy Swarm");
    assert_eq!(original(&g, token), swarm);
    assert!(g.current(token).unwrap().tapped);
    assert!(!g.current(swarm).unwrap().tapped);
    views_agree(&g);

    g.play_spell(2).target_obj(bears[1]).pay(&[4]).to_priority();
    resolve(&mut g, unexpected);
    walk(&mut g, |g, _| {
        let rules = &g.state.rules;
        if rules.turn_owner != P0 {
            assert_eq!(tokens(g), [token]);
        }
        rules.turn.number == 5 && rules.turn.step == TurnStep::PrecombatMain
    });
    assert_eq!(tokens(&g), [token]);
    walk(&mut g, |g, _| g.state.rules.turn.number == 6);
    assert_eq!(tokens(&g), [token]);
    views_agree(&g);
    g.checked_recoverable();
}
