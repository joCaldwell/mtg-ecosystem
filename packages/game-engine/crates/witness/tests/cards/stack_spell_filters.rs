//! CR 105.2b–c, 109.5, 115.1, 202.3e, 608.2b, 700.2a, 707.10, 708.4: a
//! stack target chosen by a spell's colour, mana value or controller reads
//! the spell as it is on the stack.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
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
        record!("d04356f1-0e1a-4689-8e54-f88c4c6dd936"), // Nivix Guildmage
        record!("34778e85-cd02-40c8-855c-4f4529aa458b"), // Izzet Guildmage
        record!("cd271e61-0135-484f-ae02-5aaca57c1124"), // Deluge
        record!("cf751552-156f-4f81-ac94-9814dce099f9"), // Strionic Resonator
        record!("3a272fa9-5f28-43a4-95de-10cb511f1b43"), // Kirol, Attentive First-Year
        record!("6bc8fd7e-7616-484a-ac23-04d37c93733b"), // Piranha Marsh
        record!("b3b00911-ece7-4484-bc36-f211ce72b6cc"), // Stifle
        record!("10777360-c046-43e3-ab44-9d0b926fbbf8"), // Peter Parker's Camera
        record!("edad60c6-80de-4033-af1b-a703ac332983"), // Goblin Bombardment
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

fn activate(game: &mut Game, card: u32, index: u32) {
    let object = Driver::object(game, card);
    Driver::action(
        game,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index },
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
/// offers, and the stack targets of its first mode. The stack holds the
/// first player's colourless artifact, blue instant, blue-green instant, red
/// instant and a red creature's cast triggers, then the second player's blue
/// instants of mana value 1 and 3; a face-down spell is colourless (CR
/// 708.4). A mode with no legal target is not offered (CR 700.2a). "You
/// control" reads the spell's controller (CR 109.5), and Nivix Guildmage's
/// copy of its controller's own spell resolves (CR 707.10).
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
        ("Nivix Guildmage", P1, false),
        ("Izzet Guildmage", P1, false),
        ("Opt", P1, true),
        ("Deluge", P1, true),
        ("Island", P1, false),
        ("Island", P1, false),
        ("Island", P1, false),
        ("Island", P1, false),
        ("Mountain", P1, false),
    ]);
    cast(&mut open, 1, None, &[5]);
    cast(&mut open, 2, None, &[6]);
    cast(&mut open, 3, None, &[7, 8]);
    cast(&mut open, 4, Some(Candidate::Player { player: P1 }), &[9]);
    Driver::pass(&mut open);
    cast(&mut open, 19, None, &[21]);
    cast(&mut open, 20, None, &[22, 23, 24]);
    let stack: Vec<_> = open.state.rules.stack.iter().map(|item| item.id).collect();
    let [_sol_ring, opt, _, spiral, _, bolt, _, own_opt, deluge] = stack[..] else {
        panic!("expected six spells and three cast triggers, got {stack:?}")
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

    // (row, game, producer card, activated ability, offered modes,
    // first-mode targets)
    for (name, game, card, ability, modes, targets) in [
        (
            "Gainsay",
            &open,
            10,
            None,
            &[][..],
            &[opt, spiral, own_opt, deluge][..],
        ),
        ("Blue Elemental Blast", &open, 11, None, &[1, 2], &[bolt]),
        ("Null Elemental Blast", &open, 12, None, &[1, 2], &[spiral]),
        ("Douse", &open, 13, Some(0), &[], &[bolt]),
        (
            "Nivix Guildmage",
            &open,
            17,
            Some(1),
            &[],
            &[own_opt, deluge],
        ),
        ("Izzet Guildmage", &open, 18, Some(0), &[], &[own_opt]),
        (
            "Blue Elemental Blast, face down",
            &hidden,
            6,
            None,
            &[2],
            &[],
        ),
    ] {
        let mut game = game.fork();
        if let Some(index) = ability {
            activate(&mut game, card, index);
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

    activate(&mut open, 17, 1);
    select(&mut open, Candidate::Stack { stack: own_opt });
    Driver::pay(&mut open, &[14, 16, 25]);
    resolve_top(&mut open);
    let copy = open.state.rules.stack.last().unwrap();
    assert!(!stack.contains(&copy.id));
    assert_eq!(copy.controller, P1);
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
        activate(&mut game, 10, 0);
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

/// Strionic Resonator and Kirol copy their controller's Piranha Marsh
/// trigger, and Peter Parker's Camera copies Goblin Bombardment's activated
/// ability (CR 707.10): the copy is controlled by its copier, keeps the
/// original's sacrificed object, keeps its target player or takes a new one
/// (CR 707.10c), and resolves after Stifle counters the original, since a
/// copy is independent of it.
#[test]
fn abilities_copy_on_the_stack() {
    let open = game(&[
        ("Strionic Resonator", P0, false),
        ("Kirol, Attentive First-Year", P0, false),
        ("Grizzly Bears", P0, false),
        ("Island", P0, false),
        ("Island", P0, false),
        ("Piranha Marsh", P0, true),
        ("Stifle", P1, true),
        ("Island", P1, false),
        ("Peter Parker's Camera", P0, true),
        ("Goblin Bombardment", P0, false),
        ("Island", P0, false),
    ]);

    // (row, copier card, the original's source card, the copy's new target
    // player, restore)
    for (name, card, original, retarget, restore) in [
        ("Strionic Resonator", 0, 5, Some(P0), true),
        ("Kirol", 1, 5, None, false),
        ("Peter Parker's Camera", 8, 9, Some(P0), true),
    ] {
        let mut game = open.fork();
        if card == 8 {
            // It enters with its film counters.
            cast(&mut game, 8, None, &[10]);
            resolve_top(&mut game);
        }
        if original == 5 {
            let land = Driver::object(&game, 5);
            Driver::action(&mut game, Action::PlayLand { object: land });
            select(&mut game, Candidate::Player { player: P1 });
        } else {
            activate(&mut game, original, 0);
            select(&mut game, Candidate::Player { player: P1 });
            let bears = Driver::object(&game, 2);
            Driver::pick_object(&mut game, bears);
        }
        let original = game.state.rules.stack[0].id;
        activate(&mut game, card, 0);
        assert_stack_targets(&game, &[original], name);
        select(&mut game, Candidate::Stack { stack: original });
        if card == 1 {
            for creature in [1, 2] {
                let creature = Driver::object(&game, creature);
                Driver::pick_object(&mut game, creature);
            }
        } else {
            Driver::pay(&mut game, &[3, 4]);
        }
        // Every seat passes; the copy's controller may choose new targets.
        let request = loop {
            let request = Driver::request(&mut game, u64::MAX);
            if request.reason != Reason::Priority {
                break request;
            }
            Driver::pass(&mut game);
        };
        let answer = match retarget {
            Some(player) => request.pick_one(&Candidate::Player { player }).unwrap(),
            None => Answer::Pick {
                picks: vec![vec![]],
            },
        };
        assert_eq!(request.player, P0, "{name}");
        Driver::answer(&mut game, u64::MAX, answer);
        Driver::request(&mut game, u64::MAX);
        let stack = &game.state.rules.stack;
        let copy = stack.last().unwrap();
        assert_eq!(copy.controller, P0, "{name}");
        // CR 707.10: the copy refers to the object the original sacrificed.
        assert_eq!(copy.sacrificed, stack[0].sacrificed, "{name}");
        assert_eq!(copy.sacrificed.is_some(), card == 8, "{name}");
        let copy = copy.id;

        Driver::pass(&mut game);
        cast(
            &mut game,
            6,
            Some(Candidate::Stack { stack: original }),
            &[7],
        );
        if restore {
            assert_recoverable(JournalCase::from(&game));
        }
        resolve_top(&mut game);
        let stack: Vec<_> = game.state.rules.stack.iter().map(|item| item.id).collect();
        assert_eq!(stack, [copy], "{name}");
        resolve_top(&mut game);
        let target = retarget.unwrap_or(P1);
        for player in [P0, P1] {
            let life = if player == target { 39 } else { 40 };
            assert_eq!(
                game.state.rules.players[usize::from(player.0)].life,
                Quantity::from(life),
                "{name}"
            );
        }
    }
}
