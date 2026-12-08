//! CR 707.2, 707.10, 111.13, 708.2 and 715.3c: the object row of a copy of
//! a spell names the printed card whose values it has (`oracle_id`) while it
//! is not a token, and a row never publishes a copy's made-up id.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const WILD_RICOCHET: &str = record!("8c35fd11-be45-4984-bd83-6e4f3fbc47a9");
const BORROWER: &str = record!("c7b044c3-3cfa-407e-bf20-2875e8e04b7b");
const HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const Q: u64 = 1;

fn lower(raw: &str) -> Definition {
    match mtg_witness::compile_pinned(raw) {
        mtg_compiler::CompileResult::Lowered { definition } => *definition,
        outcome => panic!("spell copy witness did not lower: {outcome:?}"),
    }
}

fn board(extra: &[Definition]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for definition in extra {
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(definition.clone());
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "spell-copy-rows").step(TurnStep::PrecombatMain)
}

fn game(board: Board) -> Game {
    Game::with_trace(board.libraries("Forest", 8).prepare(), TraceMode::Detailed)
}

fn answer(g: &mut Game, d: &Decision<Rules>, picks: &[ObjectId]) {
    let candidates: Vec<_> = picks
        .iter()
        .map(|&object| Candidate::Object { object })
        .collect();
    let picks = vec![candidates.iter().map(|c| d.index(c).unwrap()).collect()];
    g.respond(d.player, d.id, Answer::Pick { picks }).unwrap();
}

/// Pass priority until `done` holds at a priority window.
fn pass_until(g: &mut Game, done: impl Fn(&Game) -> bool) {
    for _ in 0..32 {
        assert_eq!(Driver::request(g, Q).reason, Reason::Priority);
        if done(g) {
            return;
        }
        Driver::pass(g);
    }
    panic!("priority window never reached");
}

/// Pass priority until the top of the stack is no longer `id`; returns the
/// first decision that is not that priority window.
fn resolve(g: &mut Game, id: StackId) -> Decision<Rules> {
    for _ in 0..32 {
        let d = Driver::request(g, Q);
        if d.reason != Reason::Priority || g.state.rules.stack.last().is_none_or(|e| e.id != id) {
            return d;
        }
        Driver::pass(g);
    }
    panic!("{id:?} did not resolve");
}

/// Wild Ricochet (`ricochet`, controlled by seat 1) copies the spell on top
/// of the stack; each new-target choice it offers picks `retarget` when that
/// is offered and otherwise keeps the target.
fn ricochet(g: &mut Game, ricochet: u32, lands: &[u32], retarget: ObjectId) -> StackId {
    let original = g.state.rules.stack.last().unwrap().id;
    pass_until(g, |g| g.state.rules.priority == PlayerId(1));
    Driver::cast(g, CardId(ricochet));
    let d = Driver::request(g, Q);
    let target = d.pick_one(&Candidate::Stack { stack: original }).unwrap();
    g.respond(d.player, d.id, target).unwrap();
    Driver::pay(g, lands);
    let wild = g.state.rules.stack.last().unwrap().id;
    let mut d = resolve(g, wild);
    while d.reason == Reason::ResolveEntityChoice {
        let offered = d.index(&Candidate::Object { object: retarget }).is_some();
        let picks = [retarget];
        answer(g, &d, if offered { &picks } else { &[] });
        d = Driver::request(g, Q);
    }
    assert_eq!(d.reason, Reason::Priority);
    original
}

fn observation(g: &Game, seat: PlayerId) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(view)) = g.observe(seat, Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    view
}

/// Every live seat's row for `object`.
fn rows(g: &Game, object: ObjectId) -> Vec<VisibleObject> {
    g.live_players()
        .into_iter()
        .map(|seat| {
            let view = observation(g, seat);
            let handle = g.handle_for(seat, object).unwrap();
            view.view
                .objects
                .into_iter()
                .find(|row| row.handle == handle)
                .unwrap_or_else(|| panic!("seat {seat:?} has no row for {object:?}"))
        })
        .collect()
}

/// No seat's view publishes a made-up id: an `oracle_id` names a printed
/// card or is empty (CR 707.2).
fn assert_no_made_up_ids(g: &Game) {
    for seat in g.live_players() {
        for row in observation(g, seat).view.objects {
            assert!(
                !row.oracle_id.starts_with("token:"),
                "seat {seat:?}: {row:?}"
            );
        }
    }
}

fn copy_object(g: &Game) -> ObjectId {
    let entry = g.state.rules.stack.last().unwrap();
    assert!(matches!(entry.kind, StackKind::Spell { .. }), "{entry:?}");
    let card = g
        .state
        .rules
        .objects
        .iter()
        .find(|(_, o)| o.zone == Zone::Stack && g.state.rules.tokens.contains_key(&o.id.card))
        .map(|(card, _)| card)
        .expect("a copy on the stack");
    Driver::object(g, card.0)
}

/// CR 715.3c, 707.10: Wild Ricochet copies Petty Theft cast as Brazen
/// Borrower's Adventure. The copy has only that face, so its row names
/// Brazen Borrower with the Adventure's name and no face pair; the
/// original keeps its pair. A restore shows the same rows.
#[test]
fn a_copy_of_petty_theft_names_brazen_borrower() {
    let mut g = game(
        board(&[lower(WILD_RICOCHET), lower(BORROWER)])
            .permanent_or_hand("Brazen Borrower", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Wild Ricochet", 1, 1, true)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false),
    );
    let borrower = g.definition(CardId(0)).unwrap().oracle_id.clone();
    let card = Driver::object(&g, 0);
    Driver::action(&mut g, Action::CastBackFace { card });
    let d = Driver::request(&mut g, Q);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let bears = Driver::object(&g, 3);
    answer(&mut g, &d, &[bears]);
    Driver::pay(&mut g, &[1, 2]);
    let original = Driver::object(&g, 0);
    let retarget = Driver::object(&g, 9);
    ricochet(&mut g, 4, &[5, 6, 7, 8], retarget);
    assert_eq!(g.state.rules.stack.len(), 2);
    let copy = copy_object(&g);

    for row in rows(&g, copy) {
        assert_eq!(row.oracle_id, borrower);
        assert_eq!(row.names.as_deref(), Some(&["Petty Theft".to_owned()][..]));
        assert_eq!(row.faces, None);
        assert_eq!(row.token, None);
    }
    for row in rows(&g, original) {
        assert_eq!(row.oracle_id, borrower);
        assert!(row.faces.is_some());
    }
    assert_no_made_up_ids(&g);
    assert_restorable(&g);
    let restored = restore_snapshot(&g, &g.snapshot().unwrap());
    assert_eq!(rows(&restored, copy), rows(&g, copy));
}

/// CR 707.10: a copy of a one-faced instant names that card to every seat.
#[test]
fn a_copy_of_unsummon_names_unsummon() {
    let mut g = game(
        board(&[lower(WILD_RICOCHET)])
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Wild Ricochet", 1, 1, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 1, 1, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false),
    );
    let unsummon = g.definition(CardId(0)).unwrap().oracle_id.clone();
    Driver::cast(&mut g, CardId(0));
    let d = Driver::request(&mut g, Q);
    let bears = Driver::object(&g, 3);
    answer(&mut g, &d, &[bears]);
    Driver::pay(&mut g, &[4]);
    let retarget = Driver::object(&g, 2);
    ricochet(&mut g, 1, &[5, 6, 7, 8], retarget);
    let copy = copy_object(&g);
    for row in rows(&g, copy) {
        assert_eq!(row.oracle_id, unsummon);
        assert_eq!(row.names.as_deref(), Some(&["Unsummon".to_owned()][..]));
        assert_eq!(row.token, None);
    }
    assert_no_made_up_ids(&g);
}

/// CR 707.10, 111.13, 608.3f: a copy of a permanent spell names its card
/// on the stack; once it resolves it is a token, whose `token` row names the
/// card and whose `oracle_id` is empty. The copier is the synthetic
/// permanent spell copier (Twincast widened to any spell).
#[test]
fn a_copy_of_a_permanent_spell_names_its_card_then_becomes_its_token() {
    let mut g = game(
        board(&[super::entry_x::permanent_spell_copier()])
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .permanent_or_hand("Synthetic Permanent Spell Copier", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false),
    );
    let bears = g.definition(CardId(0)).unwrap().oracle_id.clone();
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[2, 3]);
    let original = g.state.rules.stack.last().unwrap().id;
    pass_until(&mut g, |g| g.state.rules.priority == PlayerId(0));
    Driver::cast(&mut g, CardId(1));
    let d = Driver::request(&mut g, Q);
    let target = d.pick_one(&Candidate::Stack { stack: original }).unwrap();
    g.respond(d.player, d.id, target).unwrap();
    Driver::pay(&mut g, &[4, 5]);
    let copier = g.state.rules.stack.last().unwrap().id;
    assert_eq!(resolve(&mut g, copier).reason, Reason::Priority);
    assert_eq!(g.state.rules.stack.len(), 2);
    let copy = copy_object(&g);
    for row in rows(&g, copy) {
        assert_eq!(row.oracle_id, bears);
        assert_eq!(row.token, None);
    }
    assert_no_made_up_ids(&g);

    let copied = g.state.rules.stack.last().unwrap().id;
    resolve(&mut g, copied);
    let token = g
        .state
        .rules
        .objects
        .values()
        .find(|o| o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card))
        .expect("the copy became a token")
        .id;
    for row in rows(&g, token) {
        assert_eq!(row.oracle_id, "");
        assert_eq!(
            row.token.and_then(|t| t.copied_oracle_id).as_deref(),
            Some(bears.as_str())
        );
    }
    assert_no_made_up_ids(&g);
}

/// CR 708.2: a copy of a face-down spell has the face-down values, which
/// come from no card, so its row names no card to any seat, the face-down
/// spell's controller included.
#[test]
fn a_copy_of_a_face_down_spell_names_no_card() {
    let mut g = game(
        board(&[super::entry_x::permanent_spell_copier(), lower(HERMIT)])
            .permanent_or_hand("Thelonite Hermit", 0, 0, true)
            .permanent_or_hand("Synthetic Permanent Spell Copier", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false),
    );
    let card = Driver::object(&g, 0);
    Driver::action(&mut g, Action::CastFaceDown { card });
    Driver::request(&mut g, Q);
    Driver::pay(&mut g, &[2, 3, 4]);
    let original = g.state.rules.stack.last().unwrap().id;
    pass_until(&mut g, |g| g.state.rules.priority == PlayerId(0));
    Driver::cast(&mut g, CardId(1));
    let d = Driver::request(&mut g, Q);
    let target = d.pick_one(&Candidate::Stack { stack: original }).unwrap();
    g.respond(d.player, d.id, target).unwrap();
    Driver::pay(&mut g, &[5, 6]);
    let copier = g.state.rules.stack.last().unwrap().id;
    assert_eq!(resolve(&mut g, copier).reason, Reason::Priority);
    let copy = copy_object(&g);
    for row in rows(&g, copy) {
        assert_eq!(row.oracle_id, "");
        assert_eq!(row.token, None);
    }
    assert_no_made_up_ids(&g);
}
