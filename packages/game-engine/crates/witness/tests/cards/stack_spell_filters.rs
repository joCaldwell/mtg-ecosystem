//! CR 105.2b–c, 115.1, 202.3e, 608.2b, 700.2a, 707.10, 708.4: a stack
//! target chosen by a spell's colour reads the spell as it is on the stack.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [
        record!("5115eb6b-efae-4561-912a-f7909cc75775"), // Gainsay
        record!("3bdc96d9-7272-4e38-b81a-ec928dd49eaa"), // Douse
        record!("65e1558c-6b09-4ddc-b520-f19f4fb972af"), // Blue Elemental Blast
        record!("ec7699e3-ce56-46e4-9e4d-5ed2bd5fca83"), // Null Elemental Blast
        record!("713332c1-5bd8-400f-bfff-c1ca0697a043"), // Opt
        record!("34bcc217-dd91-45a0-90d7-a94d02f1f317"), // Growth Spiral
        record!("c6bdaf76-6a03-4695-9c4b-f040e73435af"), // Guttersnipe
        record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb"), // Twincast
        record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894"), // Thelonite Hermit
    ] {
        let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile_pinned(raw)
        else {
            panic!("stack spell filter witness must lower")
        };
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

/// Cards are numbered in the order they are added.
fn game(cards: &[(&str, PlayerId, bool)]) -> Game {
    let board = Board::new(catalog(), "cap57-stack-spell-filters").step(TurnStep::PrecombatMain);
    let board = cards.iter().fold(board, |board, (name, seat, hand)| {
        board.permanent_or_hand(name, seat.0, seat.0, *hand)
    });
    Game::new(board.libraries("Forest", 4).prepare())
}

fn select(game: &mut Game, candidate: Candidate<Rules>) {
    let request = Driver::request(game, u64::MAX);
    let answer = request.pick_one(&candidate).unwrap();
    game.respond(request.player, request.id, answer).unwrap();
}

fn cast(game: &mut Game, card: u32, target: Option<Candidate<Rules>>, lands: &[u32]) {
    Driver::cast(game, CardId(card));
    if let Some(target) = target {
        select(game, target);
    }
    Driver::pay(game, lands);
}

fn activate(game: &mut Game, card: u32) {
    let object = Driver::object(game, card);
    Driver::action(
        game,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
}

/// The offered stack targets are `expected`, the same in the permitted view.
fn assert_stack_targets(game: &Game, expected: &[StackId], name: &str) {
    let request = game.next_test_decision();
    assert!(matches!(request.reason, Reason::Targets { .. }), "{name}");
    let permitted = game.next_test_viewer_decision();
    assert_eq!(
        permitted.candidates.len(),
        request.candidates.len(),
        "{name}"
    );
    assert_eq!(request.candidates.len(), expected.len(), "{name}");
    for stack in expected {
        assert!(
            request
                .candidates
                .contains(&Candidate::Stack { stack: *stack }),
            "{name}"
        );
    }
}

fn offered_modes(game: &mut Game) -> Vec<u8> {
    let request = Driver::request(game, u64::MAX);
    assert_eq!(request.reason, Reason::ChooseModes);
    request
        .candidates
        .iter()
        .map(|candidate| match candidate {
            Candidate::Modes { mask, .. } => *mask,
            other => panic!("expected modes, got {other:?}"),
        })
        .collect()
}

fn choose_mode(game: &mut Game, mask: u8) {
    let request = Driver::request(game, u64::MAX);
    let candidate = request
        .candidates
        .iter()
        .find(|candidate| matches!(candidate, Candidate::Modes { mask: offered, .. } if *offered == mask))
        .unwrap()
        .clone();
    let answer = request.pick_one(&candidate).unwrap();
    game.respond(request.player, request.id, answer).unwrap();
}

/// Pass priority until the top stack object has resolved.
fn resolve_top(game: &mut Game) {
    let top = |game: &Game| game.state.rules.stack.last().map(|item| item.id);
    let resolving = top(game);
    for _ in 0..=game.live_players().len() {
        Driver::pass(game);
        Driver::request(game, u64::MAX);
        if top(game) != resolving {
            return;
        }
    }
    panic!("the top of the stack did not resolve");
}

fn offered(game: &mut Game, action: Action<Rules>) -> bool {
    Driver::request(game, u64::MAX)
        .index(&Candidate::Action { action })
        .is_some()
}

/// Each row: a producer, how it is put on the stack, the mode masks it
/// offers, and the stack targets of its first mode. The stack holds a
/// colourless artifact, a blue instant, a blue-green instant, a red instant
/// and a red creature's cast triggers; a face-down spell is colourless
/// (CR 708.4). A mode with no legal target is not offered (CR 700.2a).
#[test]
fn spell_targets_read_colour_on_the_stack() {
    let mut open = game(&[
        ("Guttersnipe", P0, false),
        ("Sol Ring", P0, true),
        ("Opt", P0, true),
        ("Growth Spiral", P0, true),
        ("Lightning Bolt", P0, true),
        ("Mountain", P0, false),
        ("Island", P0, false),
        ("Forest", P0, false),
        ("Island", P0, false),
        ("Mountain", P0, false),
        ("Gainsay", P1, true),
        ("Blue Elemental Blast", P1, true),
        ("Null Elemental Blast", P1, true),
        ("Douse", P1, false),
        ("Island", P1, false),
        ("Island", P1, false),
        ("Sol Ring", P1, false),
    ]);
    cast(&mut open, 1, None, &[5]);
    cast(&mut open, 2, None, &[6]);
    cast(&mut open, 3, None, &[7, 8]);
    cast(&mut open, 4, Some(Candidate::Player { player: P1 }), &[9]);
    Driver::pass(&mut open);
    let stack: Vec<_> = open.state.rules.stack.iter().map(|item| item.id).collect();
    let [_sol_ring, opt, _, spiral, _, bolt, _] = stack[..] else {
        panic!("expected four spells and three cast triggers, got {stack:?}")
    };

    let mut hidden = game(&[
        ("Guttersnipe", P0, false),
        ("Thelonite Hermit", P0, true),
        ("Island", P0, false),
        ("Island", P0, false),
        ("Island", P0, false),
        ("Gainsay", P1, true),
        ("Blue Elemental Blast", P1, true),
        ("Island", P1, false),
        ("Island", P1, false),
    ]);
    let hermit = Driver::object(&hidden, 1);
    Driver::action(&mut hidden, Action::CastFaceDown { card: hermit });
    Driver::pay(&mut hidden, &[2, 3, 4]);
    Driver::pass(&mut hidden);
    let gainsay = Driver::object(&hidden, 5);
    assert!(!offered(&mut hidden, Action::Cast { card: gainsay }));

    // (row, game, producer card, activated, offered modes, first-mode targets)
    for (name, game, card, activated, modes, targets) in [
        ("Gainsay", &open, 10, false, &[][..], &[opt, spiral][..]),
        ("Blue Elemental Blast", &open, 11, false, &[1, 2], &[bolt]),
        ("Null Elemental Blast", &open, 12, false, &[1], &[spiral]),
        ("Douse", &open, 13, true, &[], &[bolt]),
        (
            "Blue Elemental Blast, face down",
            &hidden,
            6,
            false,
            &[2],
            &[],
        ),
    ] {
        let mut game = game.fork();
        if activated {
            activate(&mut game, card);
        } else {
            Driver::cast(&mut game, CardId(card));
        }
        if !modes.is_empty() {
            assert_eq!(offered_modes(&mut game), modes, "{name}");
            if modes[0] != 1 {
                continue;
            }
            choose_mode(&mut game, 1);
        }
        assert_stack_targets(&game, targets, name);
    }
}

/// Douse counters two red spells in one turn; a Twincast copy of a blue
/// spell is a blue spell (CR 707.10) and is countered alone.
#[test]
fn filtered_counters_resolve_on_their_targets() {
    let mut game = game(&[
        ("Lightning Bolt", P0, true),
        ("Lightning Bolt", P0, true),
        ("Opt", P0, true),
        ("Twincast", P0, true),
        ("Mountain", P0, false),
        ("Mountain", P0, false),
        ("Island", P0, false),
        ("Island", P0, false),
        ("Island", P0, false),
        ("Gainsay", P1, true),
        ("Douse", P1, false),
        ("Island", P1, false),
        ("Island", P1, false),
        ("Island", P1, false),
        ("Island", P1, false),
        ("Island", P1, false),
        ("Island", P1, false),
    ]);
    let life = game.state.rules.players[1].life.clone();
    let bolt = Some(Candidate::Player { player: P1 });
    cast(&mut game, 0, bolt.clone(), &[4]);
    cast(&mut game, 1, bolt, &[5]);
    Driver::pass(&mut game);
    for (index, lands) in [(1, [11, 12]), (0, [13, 14])] {
        let stack = game.state.rules.stack[index].id;
        activate(&mut game, 10);
        select(&mut game, Candidate::Stack { stack });
        Driver::pay(&mut game, &lands);
    }
    resolve_top(&mut game);
    resolve_top(&mut game);
    assert!(game.state.rules.stack.is_empty());
    for card in [0, 1] {
        assert_eq!(
            game.current(Driver::object(&game, card)).unwrap().zone,
            Zone::Graveyard { owner: P0 }
        );
    }
    assert_eq!(game.state.rules.players[1].life, life);

    cast(&mut game, 2, None, &[6]);
    let opt = game.state.rules.stack[0].id;
    cast(&mut game, 3, Some(Candidate::Stack { stack: opt }), &[7, 8]);
    resolve_top(&mut game);
    let [original, copy] = game
        .state
        .rules
        .stack
        .iter()
        .map(|item| item.id)
        .collect::<Vec<_>>()[..]
    else {
        panic!("expected Opt and its copy")
    };
    assert_eq!(original, opt);
    Driver::pass(&mut game);
    Driver::cast(&mut game, CardId(9));
    assert_stack_targets(&game, &[opt, copy], "Gainsay on a copy");
    select(&mut game, Candidate::Stack { stack: copy });
    Driver::pay(&mut game, &[15, 16]);
    assert_recoverable(JournalCase::from(&game));
    resolve_top(&mut game);
    let stack: Vec<_> = game.state.rules.stack.iter().map(|item| item.id).collect();
    assert_eq!(stack, [opt]);
}
