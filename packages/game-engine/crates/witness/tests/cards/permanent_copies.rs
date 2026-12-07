//! A token copy of any permanent (CR 707.2, 707.5, 707.8a, 708.2). Relm's
//! Sketching copies a target artifact, creature, or land of any controller,
//! and Cackling Counterpart a creature its caster controls. The copy has the
//! original's copiable values only, never its counters, pumps, status or
//! commander designation, and asks its own entry questions as it is created,
//! before it exists (CR 614.12a): life it pays is lost first (CR 119.4), a
//! card it reveals is revealed (CR 701.20a), and an Aura copy chooses what it
//! enchants, or isn't created without a legal host (CR 303.4f-g).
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

/// "Create a token that's a copy of target artifact, creature, or land."
const RELMS_SKETCHING: &str = record!("dd6601c6-810d-4883-89d2-5d31419fb1cc");
/// "Create a token that's a copy of target creature you control. Flashback
/// {5}{U}{U}"
const CACKLING_COUNTERPART: &str = record!("9e2adca5-f39c-4a09-bcce-8238ebac2c4a");
/// "As this land enters, you may pay 2 life. If you don't, it enters tapped."
const BREEDING_POOL: &str = record!("20283c4a-f1f0-42f0-bc08-6da87474426b");
/// "As this land enters, you may reveal an Elf card from your hand. If you
/// don't, this land enters tapped."
const GILT_LEAF_PALACE: &str = record!("85573a3d-2993-491a-8f8d-bbdb844fa84e");
/// Witch Enchanter // Witch-Blessed Meadow: "As this land enters, you may
/// pay 3 life. If you don't, it enters tapped."
const WITCH_ENCHANTER: &str = record!("0355249a-8e4e-41db-9cea-1b901faffbe6");
/// "Morph {2}{W}{W}"
const EXALTED_ANGEL: &str = record!("2f6e9ab8-6951-4c5f-bcde-0e96e0fe87f2");
/// "{T}: Target permanent becomes an artifact in addition to its other types
/// until end of turn."
const LIQUIMETAL_COATING: &str = record!("f4bdc551-c2eb-4a34-a3e3-b4a017c925af");
/// "Enchant creature you control / When this Aura enters, draw a card."
const SETESSAN_TRAINING: &str = record!("3ff3b9c4-80ec-44d9-99ec-6fea3a86468b");
/// Isamaru, Hound of Konda: a legendary 2/2 for {W}.
const ISAMARU: &str = record!("cfb756dd-6fe1-430a-8f04-8b10cac62a86");

const P0: PlayerId = PlayerId(0);
const P2: PlayerId = PlayerId(2);

fn lowered(raw: &str) -> Definition {
    let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile_pinned(raw)
    else {
        panic!("permanent copy witness card did not lower");
    };
    *definition
}

fn board(life: i64) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [
        RELMS_SKETCHING,
        CACKLING_COUNTERPART,
        BREEDING_POOL,
        GILT_LEAF_PALACE,
        WITCH_ENCHANTER,
        EXALTED_ANGEL,
        LIQUIMETAL_COATING,
        SETESSAN_TRAINING,
        ISAMARU,
    ] {
        let definition = lowered(raw);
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
    Board::new(catalog, "permanent-copies")
        .step(TurnStep::PrecombatMain)
        .life(P0, life.into())
}

/// Seat 0's first precombat main phase with `cards`, in `mode`.
fn game_in(mode: TraceMode, life: i64, cards: impl FnOnce(Board) -> Board) -> Game {
    let mut g = Game::with_trace(cards(board(life)).libraries("Forest", 20).prepare(), mode);
    Driver::settle(&mut g, u64::MAX);
    assert_eq!(g.state.rules.turn.number, 1);
    assert_eq!(g.active_player(), Some(P0));
    g
}

fn game(cards: impl FnOnce(Board) -> Board) -> Game {
    game_in(TraceMode::Detailed, 40, cards)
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

/// Cast board card `spell` at `original` with `lands`.
fn cast_at(g: &mut Game, spell: u32, original: ObjectId, lands: &[u32]) {
    Driver::cast(g, CardId(spell));
    Driver::pick_object(g, original);
    Driver::pay(g, lands);
}

/// Cast board card `spell` at `original` with `lands`, and resolve it with
/// `answer`.
fn copy(
    g: &mut Game,
    spell: u32,
    original: ObjectId,
    lands: &[u32],
    answer: impl FnMut(&Game, &Decision<Rules>) -> Answer,
) {
    cast_at(g, spell, original, lands);
    resolve(g, answer);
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

fn life(g: &Game, seat: usize) -> Quantity {
    g.state.rules.players[seat].life.clone()
}

fn hand(g: &Game, seat: u8) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone
                == Zone::Hand {
                    owner: PlayerId(seat),
                }
        })
        .count()
}

fn flag(d: &Decision<Rules>, accept: bool) -> Answer {
    let flag = if accept { Flag::Accept } else { Flag::Decline };
    d.pick_one(&Candidate::Flag { flag }).unwrap()
}

fn view(g: &Game, seat: u8) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(view)) =
        g.observe(PlayerId(seat), Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    view
}

fn restore(g: &Game) -> Game {
    restore_snapshot(g, &g.snapshot().unwrap())
}

/// The printed card (`VisibleToken::copied_oracle_id`) each seat's view
/// shows for its token rows, sorted.
pub(crate) fn shown(g: &Game) -> [Vec<Option<String>>; 4] {
    std::array::from_fn(|seat| {
        let QueryResult::Complete(QueryValue::Observation(view)) =
            g.observe(PlayerId(seat as u8), Budget::unlimited())
        else {
            panic!("observation unavailable");
        };
        let mut shown: Vec<_> = view
            .view
            .objects
            .iter()
            .filter_map(|row| row.token.as_ref().map(|t| t.copied_oracle_id.clone()))
            .collect();
        shown.sort();
        shown
    })
}

/// Every seat's token rows show exactly `printed`.
pub(crate) fn shown_to_all(printed: &[Option<&str>]) -> [Vec<Option<String>>; 4] {
    let mut printed: Vec<_> = printed.iter().map(|p| p.map(str::to_owned)).collect();
    printed.sort();
    std::array::from_fn(|_| printed.clone())
}

pub(crate) fn oracle_of(g: &Game, card: CardId) -> String {
    g.definition(card).unwrap().oracle_id.clone()
}

/// CR 707.2, 707.3: a snapshot of `g` in which `token` saves `printed` as
/// the card it shows (nothing when `None`) is refused as an invalid copy.
pub(crate) fn assert_forged_printed_refused(g: &Game, token: ObjectId, printed: Option<&str>) {
    let mut forged: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    let spec = forged["state"]["tokens"]
        .get_mut(token.card.0.to_string())
        .expect("token identity in snapshot")
        .get_mut("spec")
        .unwrap()
        .as_object_mut()
        .unwrap();
    match printed {
        Some(printed) => {
            spec.insert("copied_oracle_id".into(), printed.into());
        }
        None => {
            spec.remove("copied_oracle_id");
        }
    }
    forged["state_sha256"] = mtg_contracts::digest(&forged["state"]).unwrap().into();
    let error = Game::restore(g.prepared.as_ref().clone(), &forged.to_string())
        .err()
        .unwrap_or_else(|| panic!("forged printed card {printed:?} restored"));
    assert!(error.contains("copy provenance invariant"), "{error}");
}

/// Relm's Sketching (card 4, Islands 0-3) copying seat 2's Breeding Pool
/// (card 5): the caster owns and controls the copy, and the copy, not yet a
/// permanent, asks the caster to pay 2 life (CR 614.12a). Paid, the life is
/// lost before the copy is created, in the same batch (CR 119.4), and it
/// enters untapped; declined, it enters tapped. At 1 life the payment is
/// impossible and not offered. The original keeps its controller and status.
/// The paid case runs in every trace mode.
#[test]
fn sketching_copies_an_opponents_shockland_and_pays_as_it_is_created() {
    let cases = [
        (TraceMode::Detailed, 40, Some(true)),
        (TraceMode::Off, 40, Some(true)),
        (TraceMode::Compact, 40, Some(true)),
        (TraceMode::Stream, 40, Some(true)),
        (TraceMode::Detailed, 40, Some(false)),
        (TraceMode::Detailed, 1, None),
    ];
    for (mode, start, pay) in cases {
        let mut g = game_in(mode, start, |b| {
            lands(b, "Island", 0, 4)
                .permanent_or_hand("Relm's Sketching", 0, 0, true)
                .permanent_or_hand("Breeding Pool", 2, 2, false)
        });
        let pool = Driver::object(&g, 5);
        let mut asked = 0;
        copy(&mut g, 4, pool, &[0, 1, 2, 3], |_, d| {
            asked += 1;
            assert_eq!(d.player, P0, "{d:?}");
            assert_eq!(d.reason, Reason::OptionalEffect, "{d:?}");
            flag(d, pay.unwrap())
        });
        assert_eq!(asked, usize::from(pay.is_some()), "{mode:?}");
        let token = the_token(&g);
        let copy = g.current(token).unwrap();
        assert_eq!(
            (g.state.rules.cards[&token.card].owner, copy.controller),
            (P0, P0)
        );
        assert_eq!(copy.tapped, pay != Some(true));
        assert_eq!(name(&g, token), "Breeding Pool");
        // CR 707.2: every seat is shown the card the copy's values came
        // from; the row's own `oracle_id` stays empty.
        let pool_oracle = oracle_of(&g, pool.card);
        assert_eq!(shown(&g), shown_to_all(&[Some(&pool_oracle)]));
        assert_eq!(shown(&restore(&g)), shown(&g));
        assert!(
            view(&g, 1)
                .view
                .objects
                .iter()
                .filter(|row| row.token.is_some())
                .all(|row| row.oracle_id.is_empty())
        );
        if mode == TraceMode::Detailed && pay == Some(true) {
            let sketching = oracle_of(&g, CardId(4));
            assert_forged_printed_refused(&g, token, Some(&sketching));
            assert_forged_printed_refused(&g, token, None);
        }
        let paid = if pay == Some(true) { 2 } else { 0 };
        assert_eq!(life(&g, 0), Quantity::from(start - paid));
        let original = g.current(pool).unwrap();
        assert_eq!((original.controller, original.tapped), (P2, false));
        if mode == TraceMode::Detailed && pay == Some(true) {
            let occurrences: Vec<_> = g.trace().occurrences().collect();
            let lost = occurrences
                .iter()
                .find(|o| matches!(o.proposed, ProposedEvent::LoseLife { player, .. } if player == P0))
                .unwrap();
            let created = occurrences
                .iter()
                .find(|o| o.actual.creation.is_some())
                .unwrap();
            assert_eq!(lost.id.batch, created.id.batch);
            assert!(lost.id.path < created.id.path);
        }
        checked(&g);
        assert_recoverable((&g).into());
    }
}

/// Relm's Sketching copying seat 2's Gilt-Leaf Palace: the copy asks the
/// caster to reveal an Elf from hand (CR 701.20a). Revealing Llanowar Elves,
/// it enters untapped; declining, tapped. With no Elf in hand the question
/// is still asked, offering only to decline, as for a played Palace, so the
/// question tells no one what the hand holds.
#[test]
fn sketching_copies_gilt_leaf_palace_and_asks_for_a_reveal() {
    for (elf, reveal) in [(true, true), (true, false), (false, false)] {
        let mut g = game(|b| {
            lands(b, "Island", 0, 4)
                .permanent_or_hand("Relm's Sketching", 0, 0, true)
                .permanent_or_hand("Gilt-Leaf Palace", 2, 2, false)
                .permanent_or_hand(
                    if elf {
                        "Llanowar Elves"
                    } else {
                        "Grizzly Bears"
                    },
                    0,
                    0,
                    true,
                )
        });
        let palace = Driver::object(&g, 5);
        let elves = Driver::object(&g, 6);
        let mut asked = 0;
        copy(&mut g, 4, palace, &[0, 1, 2, 3], |_, d| {
            asked += 1;
            assert_eq!(d.player, P0, "{d:?}");
            assert_eq!(d.reason, Reason::OptionalEffect, "{d:?}");
            assert_eq!(d.candidates.len(), 1 + usize::from(elf), "{d:?}");
            if reveal {
                d.pick_one(&Candidate::Object { object: elves }).unwrap()
            } else {
                flag(d, false)
            }
        });
        assert_eq!(asked, 1, "{elf} {reveal}");
        let token = the_token(&g);
        assert_eq!(name(&g, token), "Gilt-Leaf Palace");
        assert_eq!(g.current(token).unwrap().tapped, !reveal);
        assert_eq!(g.current(elves).unwrap().zone, Zone::Hand { owner: P0 });
        checked(&g);
        assert_recoverable((&g).into());
    }
}

/// Witch-Blessed Meadow played back face up (card 0, declining its 3 life so
/// it enters tapped), then copied by Relm's Sketching: the copy has the
/// whole two-faced card with the same face up (CR 707.8a, 712.10) and asks
/// that face's payment. Paid, the copy enters untapped.
#[test]
fn sketching_copies_a_back_face_land_with_its_back_up() {
    let mut g = game(|b| {
        lands(
            b.permanent_or_hand("Witch Enchanter", 0, 0, true),
            "Island",
            0,
            4,
        )
        .permanent_or_hand("Relm's Sketching", 0, 0, true)
    });
    let card = Driver::object(&g, 0);
    Driver::action(&mut g, Action::PlayLandBackFace { object: card });
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!(d.reason, Reason::OptionalEffect, "{d:?}");
    g.respond(d.player, d.id, flag(&d, false)).unwrap();
    Driver::request(&mut g, u64::MAX);
    let meadow = Driver::object(&g, 0);
    assert_eq!(meadow.face, CardFace::Back);
    assert!(g.current(meadow).unwrap().tapped);

    let mut asked = 0;
    copy(&mut g, 5, meadow, &[1, 2, 3, 4], |_, d| {
        asked += 1;
        assert_eq!(d.reason, Reason::OptionalEffect, "{d:?}");
        flag(d, true)
    });
    assert_eq!(asked, 1);
    let token = the_token(&g);
    assert_eq!(token.face, CardFace::Back);
    let definition = &g.state.rules.tokens[&token.card].definition;
    assert!(definition.face(CardFace::Front).is_some());
    assert!(definition.face(CardFace::Back).is_some());
    assert!(!g.current(token).unwrap().tapped);
    assert_eq!(life(&g, 0), Quantity::from(37));
    // CR 707.8a: the table draws the copied card with the face the row
    // names as up.
    let witch = oracle_of(&g, meadow.card);
    assert_eq!(shown(&g), shown_to_all(&[Some(&witch)]));
    let row = view(&g, 2)
        .view
        .objects
        .into_iter()
        .find(|row| row.token.is_some())
        .unwrap();
    assert_eq!(row.faces.unwrap().active_face, Some(CardFace::Back));
    checked(&g);
    assert_recoverable((&g).into());
}

/// Exalted Angel cast face down for {3} (card 0, Islands 1-3), then copied
/// by Relm's Sketching (Islands 4-7): the copy is a face-up nameless 2/2
/// with no morph cost (CR 707.2, 708.2), and nothing any seat sees, before
/// or after a restore, names the Angel through it. Seat 0 may look at its
/// own face-down card (CR 708.5); the copy adds no mention of it.
#[test]
fn sketching_copies_a_face_down_morph_as_a_nameless_two_two() {
    let mut g = game(|b| {
        lands(
            b.permanent_or_hand("Exalted Angel", 0, 0, true),
            "Island",
            0,
            7,
        )
        .permanent_or_hand("Relm's Sketching", 0, 0, true)
    });
    let angel = Driver::object(&g, 0);
    Driver::action(&mut g, Action::CastFaceDown { card: angel });
    Driver::request(&mut g, u64::MAX);
    Driver::pay(&mut g, &[1, 2, 3]);
    resolve(&mut g, unexpected);
    let angel = Driver::object(&g, 0);
    assert!(g.current(angel).unwrap().face_down);
    let oracle = g.definition(angel.card).unwrap().oracle_id.clone();
    let mentions = |g: &Game| -> [usize; 4] {
        std::array::from_fn(|seat| {
            let text = serde_json::to_string(&view(g, seat as u8)).unwrap();
            text.matches(&oracle).count() + text.matches("Exalted Angel").count()
        })
    };
    let before = mentions(&g);
    assert_eq!(&before[1..], [0, 0, 0]);

    copy(&mut g, 8, angel, &[4, 5, 6, 7], unexpected);
    let token = the_token(&g);
    let copy = g.current(token).unwrap();
    assert!(!copy.face_down);
    let values = g.characteristics(token).unwrap();
    assert_eq!(values.kind, CardKind::Creature);
    assert!(values.subtypes.is_empty() && values.colors.is_empty());
    assert_eq!(
        (values.power.clone(), values.toughness.clone()),
        (Some(2.into()), Some(2.into()))
    );
    let identity = &g.state.rules.tokens[&token.card];
    assert!(matches!(
        identity.spec,
        tokens::TokenTemplate::TokenCopy {
            original_face_down: true,
            ..
        }
    ));
    assert!(identity.definition.face_down.is_none());
    assert_eq!(mentions(&g), before);
    // CR 708.2: no seat is shown a printed card, not even the controller,
    // who may look at the original (CR 708.5).
    assert_eq!(shown(&g), shown_to_all(&[None]));
    assert_forged_printed_refused(&g, token, Some(&oracle));
    let restored = restore(&g);
    assert_eq!(mentions(&restored), before);
    assert_eq!(shown(&restored), shown_to_all(&[None]));
    assert_eq!(restored.characteristics(token).unwrap(), values);
    checked(&g);
    assert_recoverable((&g).into());
}

/// Exalted Angel cast face down (card 0, Islands 1-3) and copied by Relm's
/// Sketching (card 8, Islands 4-7), then turned face up for {2}{W}{W}
/// (Plains 9-12), then a second Sketching (card 13, Islands 14-17) copies
/// the nameless copy. What wasn't known as the first copy was made is never
/// shown: neither token names the Angel to any seat, before or after a
/// restore (CR 707.3, 708.2), and a snapshot that names it on either is
/// refused. Runs in every trace mode.
#[test]
fn a_copy_of_a_face_down_copy_names_nothing_after_the_original_turns_up() {
    for mode in [
        TraceMode::Detailed,
        TraceMode::Off,
        TraceMode::Compact,
        TraceMode::Stream,
    ] {
        let mut g = game_in(mode, 40, |b| {
            let b = lands(
                b.permanent_or_hand("Exalted Angel", 0, 0, true),
                "Island",
                0,
                7,
            )
            .permanent_or_hand("Relm's Sketching", 0, 0, true);
            lands(
                lands(b, "Plains", 0, 4).permanent_or_hand("Relm's Sketching", 0, 0, true),
                "Island",
                0,
                4,
            )
        });
        let angel = Driver::object(&g, 0);
        Driver::action(&mut g, Action::CastFaceDown { card: angel });
        Driver::request(&mut g, u64::MAX);
        Driver::pay(&mut g, &[1, 2, 3]);
        resolve(&mut g, unexpected);
        let angel = Driver::object(&g, 0);
        copy(&mut g, 8, angel, &[4, 5, 6, 7], unexpected);
        let anonymous = the_token(&g);

        Driver::action(&mut g, Action::TurnFaceUp { object: angel });
        Driver::request(&mut g, u64::MAX);
        Driver::pay(&mut g, &[9, 10, 11, 12]);
        let angel = Driver::object(&g, 0);
        assert!(!g.current(angel).unwrap().face_down, "{mode:?}");
        assert_eq!(shown(&g), shown_to_all(&[None]), "{mode:?}");

        copy(&mut g, 13, anonymous, &[14, 15, 16, 17], unexpected);
        let [first, second] = tokens(&g)[..] else {
            panic!("{:?}", tokens(&g));
        };
        assert_eq!(first, anonymous);
        assert!(matches!(
            &g.state.rules.tokens[&second.card].spec,
            tokens::TokenTemplate::TokenCopy {
                original,
                original_face_down: false,
                copied_oracle_id: None,
            } if *original == anonymous
        ));
        assert_eq!(shown(&g), shown_to_all(&[None, None]), "{mode:?}");
        assert_eq!(shown(&restore(&g)), shown(&g), "{mode:?}");
        if mode == TraceMode::Detailed {
            let printed = oracle_of(&g, angel.card);
            assert_forged_printed_refused(&g, anonymous, Some(&printed));
            assert_forged_printed_refused(&g, second, Some(&printed));
        }
        checked(&g);
        assert_recoverable((&g).into());
    }
}

/// Cackling Counterpart copying seat 0's commander, Isamaru, Hound of
/// Konda (card 0), pumped by Giant Growth: the copy is a legendary 2/2 with
/// no pump (CR 707.2) and is not a commander (CR 903.3). The legend rule
/// asks which to keep (CR 704.5j); keeping the copy, the original goes to
/// the graveyard and its owner is offered the command zone (CR 903.9a).
/// Every seat still sees one commander, and a restore with the original
/// gone reads the same copy.
#[test]
fn counterpart_copies_printed_values_of_a_pumped_commander() {
    let mut g = game(|b| {
        lands(
            b.permanent_or_hand("Isamaru, Hound of Konda", 0, 0, false)
                .permanent_or_hand("Giant Growth", 0, 0, true)
                .permanent_or_hand("Cackling Counterpart", 0, 0, true),
            "Island",
            0,
            3,
        )
        .permanent_or_hand("Forest", 0, 0, false)
        .commander(CardId(0))
    });
    let isamaru = Driver::object(&g, 0);
    copy(&mut g, 1, isamaru, &[6], unexpected);
    assert_eq!(g.characteristics(isamaru).unwrap().power, Some(5.into()));

    let mut asked = vec![];
    copy(&mut g, 2, isamaru, &[3, 4, 5], |g, d| {
        asked.push(d.reason.clone());
        match d.reason {
            Reason::LegendRule { .. } => {
                let token = the_token(g);
                assert_eq!(
                    d.candidates,
                    [token, isamaru].map(|object| Candidate::Object { object })
                );
                assert_eq!(g.characteristics(token).unwrap().power, Some(2.into()));
                d.pick_one(&Candidate::Object { object: token }).unwrap()
            }
            Reason::CommanderReturn { designation, .. } => {
                assert_eq!(designation, CardId(0));
                d.pick_one(&Candidate::Flag {
                    flag: Flag::CommandZone,
                })
                .unwrap()
            }
            _ => unexpected(g, d),
        }
    });
    assert_eq!(asked.len(), 2, "{asked:?}");
    let token = the_token(&g);
    assert_eq!(name(&g, token), "Isamaru, Hound of Konda");
    let values = g.characteristics(token).unwrap();
    assert!(values.legendary);
    assert_eq!(
        (values.power.clone(), values.toughness.clone()),
        (Some(2.into()), Some(2.into()))
    );
    assert_eq!(
        g.current(Driver::object(&g, 0)).unwrap().zone,
        Zone::Command { owner: P0 }
    );
    for seat in 0..4 {
        assert_eq!(view(&g, seat).view.commanders.len(), 1);
    }
    let restored = restore(&g);
    assert_eq!(restored.characteristics(token).unwrap(), values);
    checked(&g);
    assert_recoverable((&g).into());
}

/// Relm's Sketching at seat 1's Grizzly Bears (card 5), answered by
/// Unsummon (card 6): the target is gone, so nothing is created (CR 608.2b).
/// Then Cackling Counterpart copies seat 0's Bears (card 7), and a second
/// Sketching (card 8) copies that token: a copy of a copy has the same
/// copiable values (CR 707.3).
#[test]
fn sketching_without_its_target_creates_nothing_and_a_copy_copies_a_copy() {
    let mut g = game(|b| {
        lands(b, "Island", 0, 4)
            .permanent_or_hand("Relm's Sketching", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Relm's Sketching", 0, 0, true)
            .permanent_or_hand("Cackling Counterpart", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
    });
    let bears = Driver::object(&g, 5);
    cast_at(&mut g, 4, bears, &[0, 1, 2, 3]);
    Driver::request(&mut g, u64::MAX);
    cast_at(&mut g, 6, bears, &[10]);
    resolve(&mut g, unexpected);
    assert!(tokens(&g).is_empty());
    assert_eq!(
        g.current(Driver::object(&g, 5)).unwrap().zone,
        Zone::Hand { owner: PlayerId(1) }
    );

    let mine = Driver::object(&g, 7);
    copy(&mut g, 9, mine, &[11, 12, 13], unexpected);
    let first = the_token(&g);
    copy(&mut g, 8, first, &[14, 15, 16, 17], unexpected);
    let [_, second] = tokens(&g)[..] else {
        panic!("{:?}", tokens(&g));
    };
    for token in [first, second] {
        assert_eq!(name(&g, token), "Grizzly Bears");
        assert_eq!(g.current(token).unwrap().controller, P0);
    }
    // CR 707.3: the copy of the copy shows the card the first copy shows.
    let bears = oracle_of(&g, mine.card);
    assert!(matches!(
        &g.state.rules.tokens[&second.card].spec,
        tokens::TokenTemplate::TokenCopy {
            original,
            original_face_down: false,
            copied_oracle_id: Some(printed),
        } if *original == first && *printed == bears
    ));
    assert_eq!(shown(&g), shown_to_all(&[Some(&bears), Some(&bears)]));
    assert_eq!(shown(&restore(&g)), shown(&g));
    let counterpart = oracle_of(&g, CardId(9));
    assert_forged_printed_refused(&g, second, Some(&counterpart));
    assert_forged_printed_refused(&g, second, None);
    checked(&g);
    assert_recoverable((&g).into());
}

/// Both cards copy an original not proved a token, so each requires
/// `PermanentCopyTokensV1` beside `PopulateV1`; a build without it refuses
/// them.
#[test]
fn copies_of_any_permanent_require_their_capability() {
    for raw in [RELMS_SKETCHING, CACKLING_COUNTERPART] {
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

/// Pass every decision until `seat`'s precombat main phase of its next turn.
fn next_turn_of(g: &mut Game, seat: PlayerId) {
    let start = g.state.rules.turn.number;
    for _ in 0..800 {
        let d = Driver::request(g, u64::MAX);
        let rules = &g.state.rules;
        if rules.turn.number > start
            && rules.turn_owner == seat
            && rules.turn.step == TurnStep::PrecombatMain
            && d.reason == Reason::Priority
            && d.player == seat
            && rules.stack.is_empty()
        {
            return;
        }
        let answer = match &d.reason {
            Reason::Attackers => d.attack(vec![]),
            _ => mtg_witness::temporary::pass(&d),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("{seat:?}'s next turn not reached");
}

/// Tap Liquimetal Coating (board card `coating`) to make `target` an
/// artifact until end of turn.
fn coat(g: &mut Game, coating: u32, target: ObjectId) {
    let coating = Driver::object(g, coating);
    let d = Driver::request(g, u64::MAX);
    let activate = d
        .candidates
        .iter()
        .find(|c| {
            matches!(c, Candidate::Action { action: Action::ActivateAbility { object, .. } }
                if *object == coating)
        })
        .unwrap()
        .clone();
    g.respond(d.player, d.id, d.pick_one(&activate).unwrap())
        .unwrap();
    Driver::pick_object(g, target);
    resolve(g, unexpected);
}

/// Liquimetal Coating (card 1) makes seat 0's The Birth of Meletis (card 0)
/// an artifact, and Relm's Sketching (card 2) copies it: the Saga copy
/// enters with its own lore counter (CR 714.3a) and its chapter I triggers,
/// while the original's lore count is unchanged.
#[test]
fn sketching_copies_a_saga_with_its_own_lore() {
    let mut g = game(|b| {
        lands(
            // Chapter I's search shuffles, so the match is seeded.
            b.seed([7; 32])
                .permanent_or_hand("The Birth of Meletis", 0, 0, false)
                .permanent_or_hand("Liquimetal Coating", 0, 0, false)
                .permanent_or_hand("Relm's Sketching", 0, 0, true),
            "Island",
            0,
            4,
        )
    });
    let saga = Driver::object(&g, 0);
    let lore = |g: &Game, object: ObjectId| {
        g.current(object)
            .unwrap()
            .counter_count(&mtg_contracts::kir::CounterKind::Lore)
    };
    let before = lore(&g, saga);
    coat(&mut g, 1, saga);
    // The copy's chapter I searches a library with no Plains.
    let mut searched = 0;
    copy(&mut g, 2, saga, &[3, 4, 5, 6], |_, d| {
        assert_eq!(d.reason, Reason::SearchLibrary);
        searched += 1;
        Answer::Pick {
            picks: vec![vec![]],
        }
    });
    assert_eq!(searched, 1);
    let token = the_token(&g);
    assert_eq!(name(&g, token), "The Birth of Meletis");
    assert_eq!(lore(&g, token), 1.into());
    assert_eq!(lore(&g, saga), before);
    checked(&g);
    assert_recoverable((&g).into());
}

/// Seat 2 enchants its Grizzly Bears (card 1) with Setessan Training
/// (card 0) on its turn and draws. On seat 0's next turn Liquimetal Coating
/// (card 4) makes the Aura an artifact, so Relm's Sketching (card 5) can
/// target it. A copy of an Aura that isn't cast chooses what it enchants as
/// it is created (CR 303.4f): seat 0 picks its own Grizzly Bears (card 10),
/// the only creature it controls, and the copy's own entry trigger draws
/// seat 0 a card. Without a creature of seat 0's, nothing is created
/// (CR 303.4g) and nothing triggers.
#[test]
fn sketching_copies_an_aura_onto_a_creature_of_its_casters() {
    for host in [true, false] {
        let mut g = game(|b| {
            let b = lands(
                b.permanent_or_hand("Setessan Training", 2, 2, true)
                    .permanent_or_hand("Grizzly Bears", 2, 2, false)
                    .permanent_or_hand("Forest", 2, 2, false)
                    .permanent_or_hand("Forest", 2, 2, false)
                    .permanent_or_hand("Liquimetal Coating", 0, 0, false)
                    .permanent_or_hand("Relm's Sketching", 0, 0, true),
                "Island",
                0,
                4,
            );
            if host {
                b.permanent_or_hand("Grizzly Bears", 0, 0, false)
            } else {
                b.permanent_or_hand("Forest", 1, 1, false)
            }
        });
        next_turn_of(&mut g, P2);
        let training = Driver::object(&g, 0);
        let theirs = Driver::object(&g, 1);
        Driver::cast(&mut g, training.card);
        Driver::pick_object(&mut g, theirs);
        Driver::pay(&mut g, &[2, 3]);
        resolve(&mut g, unexpected);
        let training = Driver::object(&g, 0);
        assert_eq!(g.current(training).unwrap().zone, Zone::Battlefield);
        next_turn_of(&mut g, P0);

        coat(&mut g, 4, training);

        let cards = hand(&g, 0);
        let mine = Driver::object(&g, 10);
        let mut asked = 0;
        copy(&mut g, 5, training, &[6, 7, 8, 9], |_, d| {
            asked += 1;
            // Only seat 0's creature; seat 2's enchanted Bears are not
            // "creature you control" for the copy's controller.
            assert_eq!(d.reason, Reason::EntryAttachment, "{d:?}");
            assert_eq!(d.candidates, [Candidate::Object { object: mine }]);
            d.pick_one(&Candidate::Object { object: mine }).unwrap()
        });
        if host {
            assert_eq!(asked, 1);
            let token = the_token(&g);
            assert_eq!(name(&g, token), "Setessan Training");
            assert_eq!(
                g.current(token).unwrap().attached_to,
                Some(AttachmentHost::Object(mine))
            );
            // Sketching left the hand and the copy's trigger drew one.
            assert_eq!(hand(&g, 0), cards);
        } else {
            assert_eq!(asked, 0);
            assert!(tokens(&g).is_empty());
            assert_eq!(hand(&g, 0), cards - 1);
        }
        assert_eq!(
            g.current(training).unwrap().attached_to,
            Some(AttachmentHost::Object(Driver::object(&g, 1)))
        );
        checked(&g);
        assert_recoverable((&g).into());
    }
}
