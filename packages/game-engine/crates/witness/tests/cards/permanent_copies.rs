//! A token copy of any permanent (CR 707.2, 707.5, 707.8a, 708.2). Relm's
//! Sketching copies a target artifact, creature, or land of any controller,
//! and Cackling Counterpart a creature its caster controls. The copy has the
//! original's copiable values only, never its counters, pumps, status or
//! commander designation, and asks its own entry questions as it is created,
//! before it exists (CR 614.12a): life it pays is lost first (CR 119.4), a
//! card it reveals is revealed (CR 701.20a), and an Aura copy chooses what it
//! enchants, or isn't created without a legal host (CR 303.4f-g). Clone and
//! Sculpting Steel enter as a copy (CR 707.5, 614.1c): the copy's values
//! come from the chosen permanent's card, and what it started keeps them
//! after it leaves (CR 113.7a).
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
/// "You may have this creature enter as a copy of any creature on the
/// battlefield."
const CLONE: &str = record!("42226b87-0746-4ebf-9fd0-108d508462af");
/// "You may have this artifact enter as a copy of any artifact on the
/// battlefield."
const SCULPTING_STEEL: &str = record!("6c85271c-c711-49b0-a72e-9e576c33714d");
/// "This creature enters with two +1/+1 counters on it. / … / Remove a +1/+1
/// counter from this creature: You gain 2 life."
const SPIKE_FEEDER: &str = record!("5b147eab-39dd-4c2a-8f59-d778037788aa");
/// "When this creature enters, you gain 2 life. / When this creature dies,
/// draw a card."
const FILIGREE_FAMILIAR: &str = record!("b544f690-e4bf-4a5b-984d-9256518fd574");
/// "Once during each of your turns, you may cast a Zombie creature spell
/// from your graveyard."
const GISA_AND_GERALF: &str = record!("20e94d0f-6887-45f8-a137-877011d786c6");
/// A 2/2 Zombie for {B} that enters tapped.
const DIREGRAF_GHOUL: &str = record!("6048fc70-0dcc-4b54-977d-16e240225f82");
/// "Destroy target creature."
const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");
/// "…enter as a copy of a creature or planeswalker you control, except it
/// enters with an additional +1/+1 counter on it if it's a creature, it
/// enters with an additional loyalty counter on it if it's a planeswalker,
/// and it isn't legendary."
const SPARK_DOUBLE: &str = record!("8dcb35e5-ae44-455f-86e3-4a77d496ff34");
/// "…enter as a copy of any artifact or creature on the battlefield, except
/// it's an artifact in addition to its other types."
const PHYREXIAN_METAMORPH: &str = record!("340bbe8b-e987-4c3e-ab4e-9dee63e57d4f");
/// "As this artifact enters, you may have it become a copy of any creature
/// on the battlefield until end of turn, except it has haste."
const CURSED_MIRROR: &str = record!("4d67e2a7-4aa7-44cc-853b-500d7aac046d");
/// "You may have this land enter tapped as a copy of any land on the
/// battlefield."
const VESUVA: &str = record!("4001b868-ada1-43f4-92e2-27ab0e80c913");
const JACE_BELEREN: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");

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
        CLONE,
        SCULPTING_STEEL,
        SPIKE_FEEDER,
        FILIGREE_FAMILIAR,
        GISA_AND_GERALF,
        DIREGRAF_GHOUL,
        MURDER,
        SPARK_DOUBLE,
        PHYREXIAN_METAMORPH,
        CURSED_MIRROR,
        VESUVA,
        JACE_BELEREN,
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

/// The printed card (`VisibleObject::copied_oracle_id`) each seat's view
/// shows for its token and copy rows, sorted.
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
            .filter(|row| row.token.is_some() || row.copied_oracle_id.is_some())
            .map(|row| row.copied_oracle_id.clone())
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

/// Take the first action of the next decision that `pick` accepts.
fn act(g: &mut Game, pick: impl Fn(&Action<Rules>) -> bool) {
    let d = Driver::request(g, u64::MAX);
    let action = d
        .candidates
        .iter()
        .find(|c| matches!(c, Candidate::Action { action } if pick(action)))
        .unwrap_or_else(|| panic!("no such action in {:?}", d.candidates))
        .clone();
    g.respond(d.player, d.id, d.pick_one(&action).unwrap())
        .unwrap();
}

/// Cast board card `spell` with `lands`, and have it enter as a copy of
/// `original` (CR 707.5, 614.1c).
fn enter_as(g: &mut Game, spell: u32, original: ObjectId, lands: &[u32]) {
    Driver::cast(g, CardId(spell));
    Driver::pay(g, lands);
    resolve(g, |_, d| {
        assert!(matches!(d.reason, Reason::Replacement { .. }), "{d:?}");
        let original = Candidate::Object { object: original };
        assert!(d.candidates.contains(&original), "{d:?}");
        d.pick_one(&original).unwrap()
    });
}

fn plus_one(g: &Game, object: ObjectId) -> Quantity {
    g.current(object)
        .unwrap()
        .counter_count(&mtg_contracts::kir::CounterKind::PlusOnePlusOne)
}

fn hand_size(g: &Game, seat: PlayerId) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Hand { owner: seat })
        .count()
}

/// Seat 0 casts Spike Feeder (card 0), then Clone (card 2) as a copy of it: the copy
/// enters with Spike Feeder's two +1/+1 counters (CR 707.5, 614.1c), and
/// every seat is shown Spike Feeder's card (CR 707.2). Removing both
/// counters for "You gain 2 life" twice, the 0/0 copy dies (CR 704.5f) with
/// both abilities still on the stack; each resolves as Spike Feeder's
/// (CR 113.7a). A second Clone (card 3) copies Filigree Familiar (card 1)
/// and gains 2 life as it enters; Sculpting Steel (card 4) copies that
/// Clone and is a Filigree Familiar too, a copy of a copy (CR 707.3).
/// Murder (card 5) on the second Clone draws a card from its copied dies
/// trigger (CR 603.10a).
#[test]
fn clone_enters_as_a_copy() {
    let mut g = game(|b| {
        let b = b
            .permanent_or_hand("Spike Feeder", 0, 0, true)
            .permanent_or_hand("Filigree Familiar", 0, 0, false)
            .permanent_or_hand("Clone", 0, 0, true)
            .permanent_or_hand("Clone", 0, 0, true)
            .permanent_or_hand("Sculpting Steel", 0, 0, true)
            .permanent_or_hand("Murder", 0, 0, true);
        lands(
            lands(lands(b, "Island", 0, 12), "Swamp", 0, 3),
            "Forest",
            0,
            3,
        )
    });
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[21, 22, 23]);
    resolve(&mut g, unexpected);
    let (feeder, familiar) = (Driver::object(&g, 0), Driver::object(&g, 1));
    enter_as(&mut g, 2, feeder, &[6, 7, 8, 9]);
    let clone = Driver::object(&g, 2);
    assert_eq!(plus_one(&g, clone), 2.into());
    assert_eq!(
        g.characteristics(clone).unwrap(),
        g.characteristics(feeder).unwrap()
    );
    let feeder_oracle = oracle_of(&g, feeder.card);
    assert_eq!(shown(&g), shown_to_all(&[Some(&feeder_oracle)]));
    assert_eq!(shown(&restore(&g)), shown(&g));

    let gain = |action: &Action<Rules>| {
        matches!(action, Action::ActivateAbility { object, ability }
            if *object == clone && ability.printed_index() == Some(1))
    };
    act(&mut g, gain);
    act(&mut g, gain);
    Driver::request(&mut g, u64::MAX);
    assert_eq!(
        g.current(Driver::object(&g, 2)).unwrap().zone,
        Zone::Graveyard { owner: P0 }
    );
    assert_eq!(g.state.rules.stack.len(), 2);
    checked(&g);
    resolve(&mut g, unexpected);
    assert_eq!(life(&g, 0), Quantity::from(44));

    enter_as(&mut g, 3, familiar, &[10, 11, 12, 13]);
    let second = Driver::object(&g, 3);
    enter_as(&mut g, 4, second, &[14, 15, 16, 17]);
    let steel = Driver::object(&g, 4);
    assert_eq!(life(&g, 0), Quantity::from(48));
    assert_eq!(
        g.current(steel).unwrap().copy,
        g.current(second).unwrap().copy
    );
    assert_eq!(
        g.characteristics(steel).unwrap(),
        g.characteristics(familiar).unwrap()
    );
    let familiar_oracle = oracle_of(&g, familiar.card);
    assert_eq!(
        shown(&g),
        shown_to_all(&[Some(&familiar_oracle), Some(&familiar_oracle)])
    );

    // Murder leaves the hand and the copied dies trigger draws a card.
    let hand = hand_size(&g, P0);
    copy(&mut g, 5, second, &[18, 19, 20], unexpected);
    assert_eq!(hand_size(&g, P0), hand);
    assert_eq!(
        g.current(Driver::object(&g, 3)).unwrap().zone,
        Zone::Graveyard { owner: P0 }
    );
    checked(&g);
    assert_recoverable((&g).into());
}

/// Seat 0's Clone (card 1) copies seat 2's Gisa and Geralf (card 0), so
/// seat 0 may cast Diregraf Ghoul (card 2) from its graveyard (CR 601.3).
/// Holding priority, seat 0 Murders the Clone (card 3); the Ghoul's cast
/// was legal when it was made, so it stays on the stack and resolves
/// (CR 601.2a, 113.7a).
#[test]
fn clone_casts_with_a_copied_permission_and_dies_in_response() {
    let mut g = game(|b| {
        let b = b
            .permanent_or_hand("Gisa and Geralf", 2, 2, false)
            .permanent_or_hand("Clone", 0, 0, true)
            .card("Diregraf Ghoul", 0, 0, Zone::Graveyard { owner: P0 })
            .permanent_or_hand("Murder", 0, 0, true);
        lands(lands(b, "Island", 0, 4), "Swamp", 0, 4)
    });
    let gisa = Driver::object(&g, 0);
    enter_as(&mut g, 1, gisa, &[4, 5, 6, 7]);
    let clone = Driver::object(&g, 1);
    let ghoul = Driver::object(&g, 2);
    act(
        &mut g,
        |action| matches!(action, Action::CastGranted { card, .. } if *card == ghoul),
    );
    Driver::pay(&mut g, &[8]);
    cast_at(&mut g, 3, clone, &[9, 10, 11]);
    resolve(&mut g, unexpected);
    assert_eq!(
        g.current(Driver::object(&g, 1)).unwrap().zone,
        Zone::Graveyard { owner: P0 }
    );
    let ghoul = g.current(Driver::object(&g, 2)).unwrap();
    assert_eq!((ghoul.zone, ghoul.tapped), (Zone::Battlefield, true));
    checked(&g);
    assert_recoverable((&g).into());
}

/// Copy exceptions are copied values (CR 707.9a-b). Spark Double (card 3)
/// copies seat 0's legendary Isamaru (card 0): it isn't legendary, so both
/// stay (CR 704.5j), and its additional +1/+1 counter is there because the
/// copy is a creature (CR 707.9f). Another (card 4) copies Jace Beleren
/// (card 1) and enters with four loyalty counters, one placement (CR 122.6,
/// 306.5b). Phyrexian Metamorph (card 5) copying Exalted Angel (card 2) is
/// an artifact too, and so is a Clone (card 6) copying the Metamorph
/// (CR 707.3). Vesuva (card 8) copies a Vesuva that never copied anything
/// (card 7), so that one's rule applies too (CR 614.12): it enters tapped
/// as a copy of an Island. A Metamorph (card 28) copying a face-down Angel
/// (card 27) is a 2/2 artifact creature (CR 707.9b, 708.2).
///
/// Cursed Mirror (card 25) is an Angel with haste until end of turn; a Clone
/// (card 26) copying it keeps that for good (CR 707.2), and the Mirror is
/// itself again after cleanup (CR 514.2, 611.2a). On seat 1's turn its
/// Metamorph (card 29) copies the Mirror, whose rule then makes it an Angel
/// with haste until cleanup, when it is an artifact Mirror (CR 614.12,
/// 613.7). Search refuses a game with copies rather than lose them.
#[test]
fn entry_copy_exceptions_are_copied_values() {
    use mtg_contracts::{CardKind, kir::CounterKind};
    let mut g = game(|b| {
        let b = b
            .permanent_or_hand("Isamaru, Hound of Konda", 0, 0, false)
            .permanent_or_hand("Jace Beleren", 0, 0, false)
            .permanent_or_hand("Exalted Angel", 0, 0, false)
            .permanent_or_hand("Spark Double", 0, 0, true)
            .permanent_or_hand("Spark Double", 0, 0, true)
            .permanent_or_hand("Phyrexian Metamorph", 0, 0, true)
            .permanent_or_hand("Clone", 0, 0, true)
            .permanent_or_hand("Vesuva", 0, 0, false)
            .permanent_or_hand("Vesuva", 0, 0, true);
        let b = lands(b, "Island", 0, 16)
            .permanent_or_hand("Cursed Mirror", 0, 0, true)
            .permanent_or_hand("Clone", 0, 0, true)
            .permanent_or_hand("Exalted Angel", 0, 0, true)
            .permanent_or_hand("Phyrexian Metamorph", 0, 0, true)
            .permanent_or_hand("Phyrexian Metamorph", 1, 1, true)
            .permanent_or_hand("Mountain", 0, 0, false);
        lands(lands(b, "Island", 0, 11), "Island", 1, 3)
    });
    let [isamaru, jace, angel] = [0, 1, 2].map(|card| Driver::object(&g, card));
    let types = |g: &Game, card: u32| g.characteristics(Driver::object(g, card)).unwrap();
    let on_battlefield =
        |g: &Game, card: u32| g.current(Driver::object(g, card)).unwrap().zone == Zone::Battlefield;
    let haste = |g: &Game, card: u32| {
        g.current_keywords(Driver::object(g, card))
            .contains(&KeywordAbility::Haste)
    };
    let ends = |g: &Game, card: u32| {
        g.current(Driver::object(g, card))
            .unwrap()
            .copy_ends
            .is_some()
    };
    // CR 107.4f: a Metamorph's Phyrexian symbol is paid with 2 life.
    let metamorph = |g: &mut Game, card: u32, lands: &[u32], picks: &[ObjectId]| {
        Driver::cast(g, CardId(card));
        let d = Driver::request(g, u64::MAX);
        let life = Candidate::HybridPayment {
            payment: mtg_contracts::HybridPayment::PayTwoLife,
        };
        g.respond(d.player, d.id, d.pick_one(&life).unwrap())
            .unwrap();
        Driver::pay(g, lands);
        let mut picks = picks.iter().map(|&object| Candidate::Object { object });
        resolve(g, |_, d| d.pick_one(&picks.next().unwrap()).unwrap());
        assert_eq!(picks.len(), 0);
    };

    enter_as(&mut g, 3, isamaru, &[9, 10, 11, 12]);
    enter_as(&mut g, 4, jace, &[13, 14, 15, 16]);
    metamorph(&mut g, 5, &[17, 18, 19], &[angel]);
    let copied = Driver::object(&g, 5);
    enter_as(&mut g, 6, copied, &[20, 21, 22, 23]);
    let vesuva = Driver::object(&g, 8);
    Driver::action(&mut g, Action::PlayLand { object: vesuva });
    let mut picks = [7, 9]
        .map(|card| Candidate::Object {
            object: Driver::object(&g, card),
        })
        .into_iter();
    resolve(&mut g, |_, d| d.pick_one(&picks.next().unwrap()).unwrap());
    assert_eq!(picks.len(), 0);
    let face_down = Driver::object(&g, 27);
    Driver::action(&mut g, Action::CastFaceDown { card: face_down });
    Driver::request(&mut g, u64::MAX);
    Driver::pay(&mut g, &[31, 32, 33]);
    resolve(&mut g, unexpected);
    let face_down = Driver::object(&g, 27);
    metamorph(&mut g, 28, &[34, 35, 36], &[face_down]);
    let c = types(&g, 28);
    assert_eq!((c.power, c.toughness), (Some(2.into()), Some(2.into())));
    for (card, artifact, counters) in [
        (3, false, 1),
        (4, false, 4),
        (5, true, 0),
        (6, true, 0),
        (28, true, 0),
    ] {
        let c = types(&g, card);
        assert_eq!(
            (c.legendary, c.has_type(CardKind::Artifact)),
            (false, artifact),
            "card {card}"
        );
        let object = g.current(Driver::object(&g, card)).unwrap();
        let placed = if card == 4 {
            object.loyalty_counters.clone()
        } else {
            object.counter_count(&CounterKind::PlusOnePlusOne)
        };
        assert_eq!(placed, counters.into(), "card {card}");
    }
    assert!([0, 1, 3, 4].iter().all(|&card| on_battlefield(&g, card)));
    assert!(g.current(Driver::object(&g, 8)).unwrap().tapped);
    assert!(types(&g, 8).subtypes.iter().any(|s| s == "Island"));
    // Every seat is shown how the exceptions change the copied card.
    assert!(
        view(&g, 1)
            .view
            .objects
            .iter()
            .any(|row| !row.copy_exceptions.is_empty())
    );
    checked(&g);
    // COR-28 cell 1: search refuses a game whose permanents are copies.
    assert!(matches!(
        SearchWorldWitness::new(&g).capture(P0, Budget::unlimited()),
        Err(SearchRejection::UnsupportedHistory(path)) if path.ends_with("].state")
    ));

    enter_as(&mut g, 25, angel, &[30, 24, 37]);
    let mirror = Driver::object(&g, 25);
    enter_as(&mut g, 26, mirror, &[38, 39, 40, 41]);
    assert!(haste(&g, 25) && haste(&g, 26) && ends(&g, 25) && !ends(&g, 26));
    checked(&g);
    next_turn_of(&mut g, PlayerId(1));
    assert!(!types(&g, 25).has_type(CardKind::Creature) && !haste(&g, 25));
    assert!(types(&g, 26).has_type(CardKind::Creature) && haste(&g, 26));
    metamorph(&mut g, 29, &[42, 43, 44], &[mirror, angel]);
    let c = types(&g, 29);
    assert!(c.has_type(CardKind::Creature) && !c.has_type(CardKind::Artifact));
    assert!(haste(&g, 29) && ends(&g, 29));
    checked(&g);
    assert_recoverable((&g).into());
    next_turn_of(&mut g, PlayerId(2));
    assert_eq!(types(&g, 29), types(&g, 25));
    assert!(!ends(&g, 29));
    checked(&g);
}

/// Pass every decision until `seat`'s next precombat main phase.
fn next_turn_of(g: &mut Game, seat: PlayerId) {
    let start = g.state.rules.turn.number;
    for _ in 0..800 {
        let d = Driver::request(g, u64::MAX);
        let rules = &g.state.rules;
        if rules.turn.number > start
            && rules.turn_owner == seat
            && rules.turn.step == TurnStep::PrecombatMain
            && d.reason == Reason::Priority
            && rules.stack.is_empty()
        {
            return;
        }
        let answer = match &d.reason {
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            _ => mtg_witness::temporary::pass(&d),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("{seat:?}'s next turn not reached");
}
