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
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::Definition;
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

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
/// "Oozes you control get +1/+1. / At the beginning of your upkeep, if you
/// control a commander, create a token that's a copy of this creature."
const BIOWASTE_BLOB: &str = record!("7fa8647a-7668-4db9-a77d-87e004b160e1");
/// "When this creature dies, if it isn't a token, create a token that's a
/// copy of it."
const SPHINX_OF_FALSE_CONCLUSIONS: &str = record!("9f004382-c57b-4fde-af97-0c85516c3cf4");
/// "Whenever this creature attacks, create a tapped and attacking token
/// that's a copy of it. ..."
const SUN_BLESSED_GUARDIAN: &str = record!("0b34581e-66df-4e2f-91fb-dddba632d203");
/// "Create a token that's a copy of target non-Frog creature, except it's a
/// 1/1 green Frog."
const CROAKING_COUNTERPART: &str = record!("142b2f24-49f6-4ef8-9731-9ae2e513f796");
/// "At the beginning of your upkeep, create a token that's a copy of
/// enchanted creature."
const FOLLOWED_FOOTSTEPS: &str = record!("732b1314-68bb-4d3d-9f3f-7e66e763caf5");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn lowered(raw: &str) -> Definition {
    let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile_pinned(raw)
    else {
        panic!("source copy witness card did not lower");
    };
    *definition
}

/// Thraben Gargoyle with Myr Propagator's self-copy ability on its back
/// face only, so the copy is made by the transformed permanent.
fn transforming_propagator() -> Definition {
    let mut gargoyle = lowered(THRABEN_GARGOYLE);
    let copy = lowered(MYR_PROPAGATOR).activated[0].clone();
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
    .map(lowered)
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
    Board::new(catalog, "source-copies").step(TurnStep::PrecombatMain)
}

/// Seat 0's first precombat main phase with `cards`, in `mode`.
fn game_in(mode: TraceMode, cards: impl FnOnce(Board) -> Board) -> Game {
    let mut g = Game::with_trace(cards(board()).libraries("Forest", 20).prepare(), mode);
    Driver::settle(&mut g, u64::MAX);
    assert_eq!(g.state.rules.turn.number, 1);
    assert_eq!(g.active_player(), Some(P0));
    g
}

fn game(cards: impl FnOnce(Board) -> Board) -> Game {
    game_in(TraceMode::Detailed, cards)
}

/// `count` untapped `land`s for `seat`.
fn lands(mut board: Board, land: &str, seat: u8, count: usize) -> Board {
    for _ in 0..count {
        board = board.permanent_or_hand(land, seat, seat, false);
    }
    board
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    assert_restorable(g);
}

/// Every decision until the stack is empty: priority passes, and `answer`
/// answers the rest, each checked for restore and recovery first.
fn resolve(g: &mut Game, mut answer: impl FnMut(&Game, &Decision<Rules>) -> Answer) {
    for _ in 0..60 {
        let d = Driver::request(g, u64::MAX);
        let reply = match d.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => return,
            Reason::Priority => mtg_witness::temporary::pass(&d),
            _ => {
                checked(g);
                assert_recoverable_pending(g);
                answer(g, &d)
            }
        };
        g.respond(d.player, d.id, reply).unwrap();
    }
    panic!("stack did not resolve");
}

fn unexpected(_: &Game, d: &Decision<Rules>) -> Answer {
    panic!("unexpected decision {d:?}")
}

/// Seat 0 accepts its optional copy.
fn accept(_: &Game, d: &Decision<Rules>) -> Answer {
    assert_eq!(
        (d.player, &d.reason),
        (P0, &Reason::OptionalEffect),
        "{d:?}"
    );
    d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap()
}

/// Activate printed ability `index` of `object` and pay with `lands`.
fn activate(g: &mut Game, object: ObjectId, index: u32, lands: &[u32]) {
    Driver::action(
        g,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index },
        },
    );
    Driver::pay(g, lands);
}

/// Cast board card `spell` at `target` with `lands`.
fn cast_at(g: &mut Game, spell: u32, target: ObjectId, lands: &[u32]) {
    Driver::cast(g, CardId(spell));
    Driver::pick_object(g, target);
    Driver::pay(g, lands);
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

fn view(g: &Game, seat: u8) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(view)) =
        g.observe(PlayerId(seat), Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    view
}

/// Every seat sees the same public token rows, one per battlefield token.
fn views_agree(g: &Game) {
    let rows = |seat: u8| {
        let mut rows: Vec<_> = view(g, seat)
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

fn restore(g: &Game) -> Game {
    restore_snapshot(g, &g.snapshot().unwrap())
}

/// Pass every decision, declaring no attackers, until `stop` holds at a
/// priority decision, which is left unanswered.
fn walk(g: &mut Game, mut stop: impl FnMut(&Game, &Decision<Rules>) -> bool) {
    for _ in 0..2_000 {
        let d = Driver::request(g, u64::MAX);
        if d.reason == Reason::Priority && stop(g, &d) {
            return;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(vec![]),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            _ => unexpected(g, &d),
        };
        g.respond(d.player, d.id, answer).unwrap();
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
    for mode in [
        TraceMode::Detailed,
        TraceMode::Off,
        TraceMode::Compact,
        TraceMode::Stream,
    ] {
        let mut g = game_in(mode, |b| {
            lands(
                b.permanent_or_hand("Myr Propagator", 0, 0, false)
                    .permanent_or_hand("Giant Growth", 0, 0, true),
                "Forest",
                0,
                4,
            )
        });
        let myr = Driver::object(&g, 0);
        cast_at(&mut g, 1, myr, &[2]);
        resolve(&mut g, unexpected);
        assert_eq!(power(&g, myr), Some(4.into()));

        activate(&mut g, myr, 0, &[3, 4, 5]);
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
        assert_eq!(restore(&g).characteristics(token).unwrap(), values);
        checked(&g);
        assert_recoverable((&g).into());
    }
}

/// Myr Propagator activated (Forests 5-7), then destroyed in response by
/// Murder (card 1, Swamps 2-4): the ability still resolves and creates a
/// copy of the Myr as it last existed (CR 608.2h). A restore with the
/// original in the graveyard reads the same token.
#[test]
fn propagator_destroyed_in_response_is_copied_as_it_last_existed() {
    let mut g = game(|b| {
        lands(
            lands(
                b.permanent_or_hand("Myr Propagator", 0, 0, false)
                    .permanent_or_hand("Murder", 0, 0, true),
                "Swamp",
                0,
                3,
            ),
            "Forest",
            0,
            3,
        )
    });
    let myr = Driver::object(&g, 0);
    activate(&mut g, myr, 0, &[5, 6, 7]);
    cast_at(&mut g, 1, myr, &[2, 3, 4]);
    resolve(&mut g, unexpected);
    assert_eq!(
        g.current(Driver::object(&g, 0)).unwrap().zone,
        Zone::Graveyard { owner: P0 }
    );
    let token = the_token(&g);
    assert_eq!(name(&g, token), "Myr Propagator");
    assert_eq!(original(&g, token), myr);
    assert_eq!(power(&g, token), Some(1.into()));
    assert_eq!(g.current(token).unwrap().controller, P0);
    views_agree(&g);
    let values = g.characteristics(token).unwrap();
    assert_eq!(restore(&g).characteristics(token).unwrap(), values);
    checked(&g);
    assert_recoverable((&g).into());
}

/// A Thraben Gargoyle given the self-copy ability on its back face only
/// (card 0) transforms ({6}, Forests 3-8) and activates it (Forests 9-11);
/// Cloudshift (card 1, Plains 2) flickers it in response, and it returns as
/// a new object, front face up (CR 400.7, 712.14). The token copies the
/// incarnation that left: it has both faces with the back face up (CR
/// 707.8a), a Gargoyle Horror, not the returned Gargoyle.
#[test]
fn a_transformed_source_that_left_and_returned_is_copied_back_face_up() {
    let mut g = game(|b| {
        lands(
            b.permanent_or_hand("Thraben Gargoyle", 0, 0, false)
                .permanent_or_hand("Cloudshift", 0, 0, true)
                .permanent_or_hand("Plains", 0, 0, false),
            "Forest",
            0,
            9,
        )
    });
    let gargoyle = Driver::object(&g, 0);
    activate(&mut g, gargoyle, 0, &[3, 4, 5, 6, 7, 8]);
    resolve(&mut g, unexpected);
    let antagonizer = Driver::object(&g, 0);
    assert_eq!(antagonizer, gargoyle);
    assert_eq!(g.current(antagonizer).unwrap().face(), CardFace::Back);

    activate(&mut g, antagonizer, 0, &[9, 10, 11]);
    cast_at(&mut g, 1, antagonizer, &[2]);
    resolve(&mut g, unexpected);
    let returned = Driver::object(&g, 0);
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
    assert_eq!(restore(&g).characteristics(token).unwrap(), values);
    checked(&g);
    assert_recoverable((&g).into());
}

/// Seat 0 activates Myr Propagator (Forests 1-3) and passes; seat 1 takes
/// it with Act of Aggression (card 4, Mountains 5-9, paying red for both
/// Phyrexian symbols) before the ability
/// resolves. The ability's controller is still seat 0, so seat 0 creates
/// and controls the token (CR 111.2, 113.8), while seat 1 controls the Myr.
#[test]
fn a_source_taken_before_resolution_still_makes_its_activators_token() {
    let mut g = game(|b| {
        lands(
            lands(
                b.permanent_or_hand("Myr Propagator", 0, 0, false),
                "Forest",
                0,
                3,
            )
            .permanent_or_hand("Act of Aggression", 1, 1, true),
            "Mountain",
            1,
            5,
        )
    });
    let myr = Driver::object(&g, 0);
    activate(&mut g, myr, 0, &[1, 2, 3]);
    Driver::pass(&mut g);
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!(d.player, P1);
    Driver::cast(&mut g, CardId(4));
    // Both Phyrexian symbols are paid with red mana.
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!(d.reason, Reason::ManaCostChoices);
    g.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: vec![vec![0], vec![0]],
        },
    )
    .unwrap();
    Driver::pick_object(&mut g, myr);
    Driver::pay(&mut g, &[5, 6, 7, 8, 9]);
    resolve(&mut g, unexpected);
    assert_eq!(g.current(myr).unwrap().controller, P1);
    let token = the_token(&g);
    assert_eq!(original(&g, token), myr);
    let copy = g.current(token).unwrap();
    assert_eq!(g.state.rules.cards[&token.card].owner, P0);
    assert_eq!(copy.controller, P0);
    for seat in 1..4 {
        assert_ne!(copy.controller, PlayerId(seat));
    }
    views_agree(&g);
    checked(&g);
    assert_recoverable((&g).into());
}

/// Myr Propagator (Forests 5-7) makes a token on turn 1. On seat 0's next
/// turn the token activates its own copy of the ability (Forests 5-7) and
/// is destroyed by Murder (card 1, Swamps 2-4) in response, ceasing to
/// exist (CR 111.7). Its ability still copies it as it last existed (CR
/// 707.3, 608.2h): the new token copies the ceased one.
#[test]
fn a_token_copy_that_ceased_in_response_is_copied() {
    let mut g = game(|b| {
        lands(
            lands(
                b.permanent_or_hand("Myr Propagator", 0, 0, false)
                    .permanent_or_hand("Murder", 0, 0, true),
                "Swamp",
                0,
                3,
            ),
            "Forest",
            0,
            3,
        )
    });
    let myr = Driver::object(&g, 0);
    activate(&mut g, myr, 0, &[5, 6, 7]);
    resolve(&mut g, unexpected);
    let first = the_token(&g);
    walk(&mut g, |g, d| {
        let rules = &g.state.rules;
        rules.turn.number > 1
            && rules.turn_owner == P0
            && rules.turn.step == TurnStep::PrecombatMain
            && d.player == P0
    });

    activate(&mut g, first, 0, &[5, 6, 7]);
    cast_at(&mut g, 1, first, &[2, 3, 4]);
    resolve(&mut g, unexpected);
    assert!(!g.state.rules.objects.contains_key(&first.card));
    let second = the_token(&g);
    assert_ne!(second, first);
    assert_eq!(name(&g, second), "Myr Propagator");
    assert_eq!(original(&g, second), first);
    assert_eq!(g.current(second).unwrap().controller, P0);
    views_agree(&g);
    let values = g.characteristics(second).unwrap();
    assert_eq!(restore(&g).characteristics(second).unwrap(), values);
    checked(&g);
    assert_recoverable((&g).into());
}

/// Improvised Arsenal (card 0) equips seat 0's Grizzly Bears (card 1,
/// Mountain 2), then copies itself (Mountains 3-7). The copy is a
/// noncreature Equipment that enters unattached (CR 301.5, 707.2); the
/// original stays on the Bears, which now count two artifacts.
#[test]
fn arsenal_copies_itself_unattached() {
    let mut g = game(|b| {
        lands(
            b.permanent_or_hand("Improvised Arsenal", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false),
            "Mountain",
            0,
            6,
        )
    });
    let arsenal = Driver::object(&g, 0);
    let bears = Driver::object(&g, 1);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: arsenal,
            ability: ActivatedAbilityIdentity::Printed { index: 1 },
        },
    );
    Driver::pick_object(&mut g, bears);
    Driver::pay(&mut g, &[2]);
    resolve(&mut g, unexpected);
    assert_eq!(
        g.current(arsenal).unwrap().attached_to,
        Some(AttachmentHost::Object(bears))
    );
    assert_eq!(power(&g, bears), Some(3.into()));

    activate(&mut g, arsenal, 0, &[3, 4, 5, 6, 7]);
    resolve(&mut g, unexpected);
    let token = the_token(&g);
    assert_eq!(name(&g, token), "Improvised Arsenal");
    assert_eq!(original(&g, token), arsenal);
    assert_eq!(g.characteristics(token).unwrap().kind, CardKind::Artifact);
    assert_eq!(g.current(token).unwrap().attached_to, None);
    assert_eq!(
        g.current(arsenal).unwrap().attached_to,
        Some(AttachmentHost::Object(bears))
    );
    assert_eq!(power(&g, bears), Some(4.into()));
    views_agree(&g);
    checked(&g);
    assert_recoverable((&g).into());
}

/// Seat 0's Mirror-Sigil Sergeant (card 0) with Storm Crow (card 1), its
/// blue permanent. No other seat's upkeep triggers it (CR 503.1a). At seat
/// 0's next upkeep it triggers once, and seat 0 accepts: one token. At the
/// upkeep after, the Sergeant and its token, a copy with the same ability
/// (CR 707.2), both trigger: three. If the Sergeant is destroyed by Murder
/// (card 2, Swamps 3-5) in response to its trigger, the trigger still
/// resolves, and the token copies the Sergeant as it last existed (CR
/// 608.2h).
#[test]
fn sergeant_copies_itself_at_its_controllers_upkeep_only() {
    for departs in [false, true] {
        let mut g = game(|b| {
            lands(
                b.permanent_or_hand("Mirror-Sigil Sergeant", 0, 0, false)
                    .permanent_or_hand("Storm Crow", 0, 0, false)
                    .permanent_or_hand("Murder", 0, 0, true),
                "Swamp",
                0,
                3,
            )
        });
        let sergeant = Driver::object(&g, 0);
        let mut upkeeps = vec![];
        // Upkeeps of turns 2-4 pass with an empty stack; turn 5's is seat
        // 0's, with the trigger on the stack.
        let mut seat_zero_upkeep = |g: &Game, _: &Decision<Rules>| {
            let rules = &g.state.rules;
            if rules.turn.step != TurnStep::Upkeep {
                return false;
            }
            if rules.turn_owner != P0 {
                assert!(rules.stack.is_empty());
                if upkeeps.last() != Some(&rules.turn_owner) {
                    upkeeps.push(rules.turn_owner);
                }
                assert_eq!(tokens(g).len(), 0);
                return false;
            }
            rules.turn.number > 1 && !rules.stack.is_empty()
        };
        walk(&mut g, &mut seat_zero_upkeep);
        assert_eq!(upkeeps, [PlayerId(1), PlayerId(2), PlayerId(3)]);
        assert_eq!(g.state.rules.stack.len(), 1);
        if departs {
            cast_at(&mut g, 2, sergeant, &[3, 4, 5]);
        }
        resolve(&mut g, accept);
        let token = the_token(&g);
        assert_eq!(name(&g, token), "Mirror-Sigil Sergeant");
        assert_eq!(original(&g, token), sergeant);
        assert_eq!(g.current(token).unwrap().controller, P0);
        views_agree(&g);
        if departs {
            assert_eq!(
                g.current(Driver::object(&g, 0)).unwrap().zone,
                Zone::Graveyard { owner: P0 }
            );
            let values = g.characteristics(token).unwrap();
            assert_eq!(restore(&g).characteristics(token).unwrap(), values);
        } else {
            let turn = g.state.rules.turn.number;
            walk(&mut g, |g, _| {
                let rules = &g.state.rules;
                if rules.turn.step == TurnStep::Upkeep && rules.turn_owner != P0 {
                    assert!(rules.stack.is_empty());
                    assert_eq!(tokens(g).len(), 1);
                }
                rules.turn.number > turn
                    && rules.turn_owner == P0
                    && rules.turn.step == TurnStep::Upkeep
                    && !rules.stack.is_empty()
            });
            assert_eq!(g.state.rules.stack.len(), 2);
            resolve(&mut g, accept);
            assert_eq!(tokens(&g).len(), 3);
            views_agree(&g);
        }
        checked(&g);
        assert_recoverable((&g).into());
    }
}

/// Seat 0's Compy Swarm (card 0). Lightning Bolt (card 1, Mountain 3) kills
/// seat 1's Grizzly Bears (card 5) on turn 1, so at seat 0's end step the
/// Swarm makes a tapped copy (CR 603.4). On seat 1's turn seat 0's second
/// Bolt (card 2, Mountain 4) kills seat 2's Bears (card 6): no end step of
/// seats 1-3 makes anything. On seat 0's next turn no creature dies, and
/// its end step makes nothing either.
#[test]
fn compy_swarm_makes_a_tapped_copy_only_at_its_end_step_after_a_death() {
    let mut g = game(|b| {
        lands(
            b.permanent_or_hand("Compy Swarm", 0, 0, false)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Lightning Bolt", 0, 0, true),
            "Mountain",
            0,
            2,
        )
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 2, 2, false)
    });
    let swarm = Driver::object(&g, 0);
    let bears = [5, 6].map(|card| Driver::object(&g, card));
    cast_at(&mut g, 1, bears[0], &[3]);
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

    cast_at(&mut g, 2, bears[1], &[4]);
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
    checked(&g);
    assert_recoverable((&g).into());
}

/// Seat 0's Sorcerer's Broom (card 0) and Grizzly Bears (card 1), its only
/// creatures. Barter in Blood (card 2, Swamps 3-6) makes it sacrifice both
/// at once. The Broom sees the Bears sacrificed by looking back (CR
/// 603.10a), though it has left too, and seat 0 may pay {3} (Forests 7-9):
/// paid, the token copies the Broom as it last existed (CR 608.2h);
/// declined, nothing is created. No other seat controls a creature.
#[test]
fn broom_sacrificed_with_another_permanent_copies_itself_as_it_last_existed() {
    for pay in [true, false] {
        let mut g = game(|b| {
            lands(
                lands(
                    b.permanent_or_hand("Sorcerer's Broom", 0, 0, false)
                        .permanent_or_hand("Grizzly Bears", 0, 0, false)
                        .permanent_or_hand("Barter in Blood", 0, 0, true),
                    "Swamp",
                    0,
                    4,
                ),
                "Forest",
                0,
                3,
            )
        });
        let broom = Driver::object(&g, 0);
        Driver::cast(&mut g, CardId(2));
        Driver::pay(&mut g, &[3, 4, 5, 6]);
        let mut asked = vec![];
        resolve(&mut g, |g, d| {
            asked.push(d.reason.clone());
            match d.reason {
                Reason::ForcedSacrifice { .. } => Answer::Pick {
                    picks: vec![vec![0, 1]],
                },
                Reason::OptionalEffect => d
                    .pick_one(&Candidate::Flag {
                        flag: if pay { Flag::Accept } else { Flag::Decline },
                    })
                    .unwrap(),
                // Forests 7-9, one at a time, then finish.
                Reason::Mana { .. } => Answer::Pay {
                    pay: if d.candidates.is_empty() {
                        PayAnswer::Finish {
                            undo_on_failure: true,
                        }
                    } else {
                        PayAnswer::Activate { source: 0 }
                    },
                },
                Reason::SpendMana { .. } => Answer::Pay {
                    pay: PayAnswer::Spend {
                        unrestricted: [(Color::G, Quantity::from(3))].into(),
                    },
                },
                _ => unexpected(g, d),
            }
        });
        assert!(matches!(asked[0], Reason::ForcedSacrifice { .. }));
        assert_eq!(asked[1], Reason::OptionalEffect);
        for card in [0, 1] {
            assert_eq!(
                g.current(Driver::object(&g, card)).unwrap().zone,
                Zone::Graveyard { owner: P0 }
            );
        }
        if !pay {
            assert_eq!(asked.len(), 2);
            assert!(tokens(&g).is_empty());
        } else {
            let token = the_token(&g);
            assert_eq!(name(&g, token), "Sorcerer's Broom");
            assert_eq!(original(&g, token), broom);
            assert_eq!(g.current(token).unwrap().controller, P0);
            assert!((7..10).all(|land| g.current(Driver::object(&g, land)).unwrap().tapped));
            let values = g.characteristics(token).unwrap();
            assert_eq!(restore(&g).characteristics(token).unwrap(), values);
        }
        views_agree(&g);
        checked(&g);
        assert_recoverable((&g).into());
    }
}

/// Each producer copies an original not proved a token, so it requires
/// `PermanentCopyTokensV1` beside `PopulateV1`; a build without it refuses
/// them.
#[test]
fn source_copies_require_their_capability() {
    for raw in [
        MYR_PROPAGATOR,
        IMPROVISED_ARSENAL,
        MIRROR_SIGIL_SERGEANT,
        COMPY_SWARM,
        SORCERERS_BROOM,
    ] {
        let definition = lowered(raw);
        assert_eq!(definition.capabilities, definition.requirements());
        for capability in [Capability::PopulateV1, Capability::PermanentCopyTokensV1] {
            assert!(
                definition.capabilities.contains(&capability),
                "{}: {capability:?}",
                definition.name
            );
        }
    }
}

/// Neighbours stay refused by name: a dies trigger's "it" is the event's
/// object, not the source (Sphinx); attacking entry, an "except" and an
/// enchanted creature are outside this slice; Biowaste Blob's commander
/// condition is unsupported apart from its copy.
#[test]
fn neighbouring_copies_stay_refused_by_name() {
    for (raw, reason) in [
        (
            SPHINX_OF_FALSE_CONCLUSIONS,
            "operand:object:pronoun:departed_event",
        ),
        (SUN_BLESSED_GUARDIAN, "operand:token:copy_of:entry"),
        (CROAKING_COUNTERPART, "operand:token:copy_of:except"),
        (FOLLOWED_FOOTSTEPS, "operand:token:copy_of:original"),
        (BIOWASTE_BLOB, "intervening_if:commander_at_announcement"),
    ] {
        let mtg_compiler::CompileResult::Unsupported {
            reason: refused, ..
        } = mtg_witness::compile_pinned(raw)
        else {
            panic!("{reason}: not refused");
        };
        assert_eq!(refused, reason);
    }
}
