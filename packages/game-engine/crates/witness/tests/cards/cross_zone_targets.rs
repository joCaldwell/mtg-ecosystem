//! CR 109.2b, 115.2b, 400.7 and 608.2b: one announced target can be
//! a spell or a permanent, with the chosen branch fixed by its incarnation.
//!
//! CAP-61 cell 1: a resolved colour change reaches a spell (CR 611.2c, 109.2b) and
//! continues on the permanent it becomes (CR 400.7a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const VENSER: &str = record!("0f41cefc-d6ff-4db7-ba35-502b7e081de1");
const UNSUBSTANTIATE: &str = record!("c387f46f-ad91-4964-8dc6-acefe537fe3c");
const REPRIEVE: &str = record!("f0449cbd-855c-4c20-a1f5-f76a395d8d39");
const VERDICT: &str = record!("0230de18-8d15-4cfa-9d42-7ccddd9f9570");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const ISAMARU: &str = record!("cfb756dd-6fe1-430a-8f04-8b10cac62a86");
const CAVERN: &str = record!("3763de30-28e1-4689-a71c-07d2fea3a466");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
/// "Target spell or permanent becomes red."
const CHAOSLACE: &str = record!("08842aa3-f923-46e9-a106-f542331e9cc1");
/// "{T}: Target spell becomes colorless." / "{T}: Target permanent becomes
/// colorless until end of turn."
const ERSATZ_GNOMES: &str = record!("ea016b84-7f77-42e7-bd14-2e62a1e35f3b");
/// "Protection from red"
const CRIMSON_ACOLYTE: &str = record!("969626f0-19d9-47ae-8766-4d59269e389c");
/// "Return target creature to its owner's hand."
const UNSUMMON: &str = record!("837182db-1bf3-4a2c-bd01-1af9d9873561");
/// "{T}: Target instant or sorcery spell becomes the color of your choice."
const VODALIAN_MYSTIC: &str = record!("c7feecf0-5229-4c12-806a-16c9ab38e147");
/// "Protection from blue"
const GOBLIN_PILEDRIVER: &str = record!("4d74d12b-1ffb-482f-8bac-635a8d4d32e9");
/// "Counter target blue spell."
const GAINSAY: &str = record!("5115eb6b-efae-4561-912a-f7909cc75775");
const BOLT: &str = record!("4457ed35-7c10-48c8-9776-456485fdf070");
/// "{1}{U}: Target spell or permanent becomes the color of your choice until
/// end of turn."
const BLIND_SEER: &str = record!("f905b72d-734a-44e8-b118-c8de889994a9");
/// "{1}: Target spell or permanent becomes white until end of turn."
const EIGHT_AND_A_HALF_TAILS: &str = record!("01c8d29f-4924-4d55-80bc-0c0c06bcb733");
const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn board(records: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("cross-zone fixture did not lower: {result:?}");
        };
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "cross-zone-targets").step(TurnStep::PrecombatMain)
}

fn lands(mut board: Board, seat: u8, names: &[&str]) -> Board {
    for name in names {
        board = board.permanent_or_hand(name, seat, seat, false);
    }
    board
}

fn game(board: Board) -> Game {
    Game::with_trace(board.libraries("Forest", 6).prepare(), TraceMode::Detailed)
}

fn zone(game: &Game, card: u32) -> Option<Zone> {
    game.object_id(CardId(card))
        .and_then(|object| game.zone(object))
}

fn hand(game: &Game, seat: PlayerId) -> usize {
    game.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Hand { owner: seat })
        .count()
}

fn top(game: &Game) -> StackId {
    game.state.rules.stack.last().unwrap().id
}

fn pick(game: &mut Game, request: &Decision<Rules>, candidate: Candidate<Rules>) {
    let answer = request
        .pick_one(&candidate)
        .unwrap_or_else(|_| panic!("{candidate:?} was missing from {request:?}"));
    game.respond(request.player, request.id, answer).unwrap();
}

fn cast_target(game: &mut Game, card: u32, candidate: Candidate<Rules>, payment: &[u32]) {
    Driver::cast(game, CardId(card));
    let request = Driver::request(game, 1);
    assert!(
        matches!(request.reason, Reason::Targets { .. }),
        "{request:?}"
    );
    pick(game, &request, candidate);
    Driver::pay(game, payment);
}

fn priority(game: &mut Game, seat: PlayerId) -> Decision<Rules> {
    for _ in game.live_players() {
        let request = Driver::request(game, 1);
        assert_eq!(request.reason, Reason::Priority);
        if request.player == seat {
            return request;
        }
        Driver::pass(game);
    }
    panic!("seat {seat:?} did not receive priority");
}

fn resolve_top(game: &mut Game, quantum: u64) -> Decision<Rules> {
    let resolving = top(game);
    for _ in 0..=game.live_players().len() {
        let request = Driver::request(game, quantum);
        if request.reason != Reason::Priority
            || game
                .state
                .rules
                .stack
                .last()
                .is_none_or(|entry| entry.id != resolving)
        {
            return request;
        }
        Driver::pass(game);
    }
    panic!("stack item {resolving:?} did not resolve");
}

fn observe(game: &Game, seat: PlayerId) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(seen)) =
        game.observe(seat, Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    seen
}

fn check_stack_label(game: &Game, request: &Decision<Rules>, stack: StackId, label: &str) {
    let index = request.index(&Candidate::Stack { stack }).unwrap() as usize;
    let seen = super::checked_decision_labels(game, request);
    let Candidate::Stack { stack } = &seen.decision.unwrap().candidates[index] else {
        panic!("stack target projected without its candidate tag");
    };
    assert!(
        seen.view
            .stack
            .iter()
            .any(|card| card.handle.as_ref() == Some(stack))
    );
    assert_eq!(seen.decision_context.unwrap().candidates[index].text, label);
}

#[test]
fn venser_targets_its_own_source_a_noncreature_and_an_uncounterable_spell() {
    let setup = board(&[VENSER, VERDICT])
        .permanent_or_hand("Venser, Shaper Savant", 1, 1, true)
        .permanent_or_hand("Supreme Verdict", 0, 0, true)
        .permanent_or_hand("Sol Ring", 0, 1, false);
    let setup = lands(setup, 0, &["Plains", "Plains", "Island", "Island"]);
    let setup = lands(setup, 1, &["Island"; 4]);
    let mut g = game(setup);
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[3, 4, 5, 6]);
    let verdict = top(&g);
    priority(&mut g, P1);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[7, 8, 9, 10]);

    let request = resolve_top(&mut g, 1);
    assert!(matches!(request.reason, Reason::Targets { .. }));
    assert_eq!(request.player, P1);
    let ring = Driver::object(&g, 2);
    let venser = Driver::object(&g, 0);
    assert_eq!(request.candidates.len(), 11);
    let choices = [
        (Candidate::Stack { stack: verdict }, 1, P0),
        (Candidate::Object { object: ring }, 2, P0),
        (Candidate::Object { object: venser }, 0, P1),
    ];
    check_stack_label(&g, &request, verdict, "Supreme Verdict");
    assert_recoverable((&g).into());
    let pending = g.snapshot().unwrap();
    for (candidate, card, owner) in choices {
        let mut fork = restore_snapshot(&g, &pending);
        let request = Driver::request(&mut fork, u64::MAX);
        pick(&mut fork, &request, candidate);
        assert_eq!(Driver::request(&mut fork, 1).reason, Reason::Priority);
        assert_recoverable((&fork).into());
        let after = resolve_top(&mut fork, u64::MAX);
        assert_eq!(after.reason, Reason::Priority);
        assert_eq!(after.player, P0);
        assert_eq!(zone(&fork, card), Some(Zone::Hand { owner }));
        assert_eq!(fork.state.rules.stack.len(), usize::from(card != 1));
        assert_recoverable((&fork).into());
    }
}

#[test]
fn reprieve_draws_only_after_a_legal_target_resolves() {
    for counter_first in [false, true] {
        let setup = board(&[REPRIEVE, THINK_TWICE, COUNTERSPELL])
            .permanent_or_hand("Think Twice", 0, 0, true)
            .permanent_or_hand("Reprieve", 1, 1, true)
            .permanent_or_hand("Counterspell", 0, 0, true);
        let setup = lands(setup, 0, &["Island"; 4]);
        let setup = lands(setup, 1, &["Plains"; 2]);
        let mut g = game(setup);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[3, 4]);
        let spell = top(&g);
        priority(&mut g, P1);
        cast_target(&mut g, 1, Candidate::Stack { stack: spell }, &[7, 8]);
        if counter_first {
            priority(&mut g, P0);
            cast_target(&mut g, 2, Candidate::Stack { stack: spell }, &[5, 6]);
            assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
        }
        assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
        assert_eq!(
            zone(&g, 0),
            Some(if counter_first {
                Zone::Graveyard { owner: P0 }
            } else {
                Zone::Hand { owner: P0 }
            })
        );
        assert_eq!(hand(&g, P1), usize::from(!counter_first));
        assert_recoverable((&g).into());
    }
}

#[test]
fn each_mixed_branch_offers_the_commanders_owner_the_hand_replacement() {
    for on_stack in [false, true] {
        for quantum in [1, u64::MAX] {
            let setup = board(&[UNSUBSTANTIATE, ISAMARU])
                .permanent_or_hand("Unsubstantiate", 1, 1, true)
                .permanent_or_hand("Isamaru, Hound of Konda", 0, 0, on_stack)
                .commander(CardId(1));
            let setup = lands(setup, 0, &["Plains"]);
            let setup = lands(setup, 1, &["Island"; 2]);
            let mut g = game(setup);
            let candidate = if on_stack {
                Driver::cast(&mut g, CardId(1));
                Driver::pay(&mut g, &[2]);
                Candidate::Stack { stack: top(&g) }
            } else {
                Candidate::Object {
                    object: Driver::object(&g, 1),
                }
            };
            priority(&mut g, P1);
            cast_target(&mut g, 0, candidate, &[3, 4]);
            let request = resolve_top(&mut g, quantum);
            assert_eq!(request.player, P0);
            assert!(matches!(
                request.reason,
                Reason::CommanderReturn {
                    destination: Zone::Hand { owner: P0 },
                    ..
                }
            ));
            assert_recoverable((&g).into());
            let pending = g.snapshot().unwrap();
            for (flag, destination) in [
                (Flag::Destination, Zone::Hand { owner: P0 }),
                (Flag::CommandZone, Zone::Command { owner: P0 }),
            ] {
                let mut fork = restore_snapshot(&g, &pending);
                let restored = Driver::request(&mut fork, quantum);
                assert_eq!(restored, request);
                fork.actual_journal = Some(Box::default());
                pick(&mut fork, &restored, Candidate::Flag { flag });
                assert_eq!(Driver::request(&mut fork, quantum).reason, Reason::Priority);
                assert_eq!(zone(&fork, 1), Some(destination));
                let journal = fork.actual_journal.as_ref().unwrap();
                assert_eq!(
                    journal
                        .actuals
                        .iter()
                        .filter(|actual| {
                            actual
                                .zone_change()
                                .is_some_and(|movement| movement.previous.card == CardId(1))
                        })
                        .count(),
                    1
                );
                assert!(fork.state.rules.stack.is_empty());
                assert_recoverable((&fork).into());
            }
        }
    }
}

#[test]
fn a_face_down_spell_has_a_permitted_handle_and_is_revealed_on_return() {
    let setup = board(&[UNSUBSTANTIATE, CAVERN])
        .permanent_or_hand("Zoetic Cavern", 0, 0, true)
        .permanent_or_hand("Unsubstantiate", 1, 1, true);
    let setup = lands(setup, 0, &["Island"; 3]);
    let setup = lands(setup, 1, &["Island"; 2]);
    let mut g = game(setup.permanent_or_hand("Sol Ring", 0, 0, true));
    let cavern = Driver::object(&g, 0);
    Driver::action(&mut g, Action::CastFaceDown { card: cavern });
    Driver::pay(&mut g, &[2, 3, 4]);
    let spell = top(&g);
    priority(&mut g, P1);
    Driver::cast(&mut g, CardId(1));
    let d = Driver::request(&mut g, 1);
    check_stack_label(&g, &d, spell, "Face-down spell");
    assert!(observe(&g, P1).view.known_searched_hand.is_empty());
    pick(&mut g, &d, Candidate::Stack { stack: spell });
    Driver::pay(&mut g, &[5, 6]);
    assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
    let oracle_id = "3763de30-28e1-4689-a71c-07d2fea3a466";
    assert_eq!(zone(&g, 0), Some(Zone::Hand { owner: P0 }));
    assert!(!g.current(Driver::object(&g, 0)).unwrap().face_down);
    for viewer in g.live_players() {
        let seen = observe(&g, viewer);
        assert_eq!(seen.view.known_searched_hand, [(P0, oracle_id.to_owned())]);
        assert_eq!(
            seen.view
                .objects
                .iter()
                .any(|r| r.oracle_id == oracle_id && r.zone == Zone::Hand { owner: P0 }),
            viewer == P0
        );
    }
    assert_recoverable((&g).into());
}

#[test]
fn a_copied_mixed_slot_can_retarget_into_either_branch() {
    for original_is_stack in [false, true] {
        let setup = board(&[UNSUBSTANTIATE, THINK_TWICE, TWINCAST])
            .permanent_or_hand("Think Twice", 0, 0, true)
            .permanent_or_hand("Twincast", 0, 0, true)
            .permanent_or_hand("Unsubstantiate", 1, 1, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Sol Ring", 0, 0, false);
        let setup = lands(setup, 0, &["Island"; 4]);
        let setup = lands(setup, 1, &["Island"; 2]);
        let mut g = game(setup);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[5, 6]);
        let spell = top(&g);
        let bears = Driver::object(&g, 3);
        priority(&mut g, P1);
        let (before, after) = if original_is_stack {
            (
                Candidate::Stack { stack: spell },
                Candidate::Object { object: bears },
            )
        } else {
            (
                Candidate::Object { object: bears },
                Candidate::Stack { stack: spell },
            )
        };
        cast_target(&mut g, 2, before, &[9, 10]);
        let original = top(&g);
        priority(&mut g, P0);
        cast_target(&mut g, 1, Candidate::Stack { stack: original }, &[7, 8]);
        let d = resolve_top(&mut g, 1);
        assert_eq!(d.reason, Reason::ResolveEntityChoice);
        assert!(d.index(&Candidate::Stack { stack: original }).is_some());
        assert_eq!(
            d.index(&Candidate::Object { object: bears }).is_some(),
            original_is_stack
        );
        assert!(
            d.index(&Candidate::Object {
                object: Driver::object(&g, 4)
            })
            .is_none()
        );
        assert_recoverable((&g).into());
        for (after, bounced) in [
            (after, if original_is_stack { 3 } else { 0 }),
            (Candidate::Stack { stack: original }, 2),
        ] {
            let mut g = restore_snapshot(&g, &g.snapshot().unwrap());
            let request = Driver::request(&mut g, 1);
            assert_eq!(request, d);
            pick(&mut g, &request, after);
            assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
            assert_eq!(g.state.rules.stack.len(), 3);
            assert_recoverable((&g).into());
            assert_eq!(resolve_top(&mut g, u64::MAX).reason, Reason::Priority);
            assert_eq!(
                zone(&g, bounced),
                Some(Zone::Hand {
                    owner: if bounced == 2 { P1 } else { P0 },
                })
            );
            assert_recoverable((&g).into());
        }
    }
}

/// Chaoslace makes a blue spell red, so the creature it targets has
/// protection from it and it doesn't resolve (CR 702.16b, 608.2b). Ersatz
/// Gnomes makes a creature spell and an enchantment spell colourless, and
/// each permanent enters colourless (CR 400.7a). Other seats see the
/// changed spell. Vodalian Mystic makes a red instant blue, so a creature
/// with protection from blue has protection from it, and a spell that
/// counters a blue spell can target it.
#[test]
fn a_spell_keeps_a_colour_change() {
    let setup = board(&[CHAOSLACE, ERSATZ_GNOMES, CRIMSON_ACOLYTE, UNSUMMON])
        .permanent_or_hand("Unsummon", 0, 0, true)
        .permanent_or_hand("Chaoslace", 1, 1, true)
        .permanent_or_hand("Crimson Acolyte", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .permanent_or_hand("Glorious Anthem", 0, 0, true)
        .permanent_or_hand("Ersatz Gnomes", 0, 0, false)
        .permanent_or_hand("Ersatz Gnomes", 0, 0, false);
    let setup = lands(setup, 0, &["Island", "Forest", "Forest"]);
    let setup = lands(setup, 0, &["Plains", "Plains", "Plains"]);
    let setup = lands(setup, 1, &["Mountain"]);
    let mut g = game(setup);
    let colors = |g: &Game, card: u32| g.characteristics(Driver::object(g, card)).unwrap().colors;
    let acolyte = Driver::object(&g, 2);

    cast_target(&mut g, 0, Candidate::Object { object: acolyte }, &[7]);
    let unsummon = top(&g);
    priority(&mut g, P1);
    cast_target(&mut g, 1, Candidate::Stack { stack: unsummon }, &[13]);
    assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
    assert_eq!(colors(&g, 0), [Color::R]);
    let seen = observe(&g, P1);
    let spell = seen
        .view
        .objects
        .iter()
        .find(|o| o.zone == Zone::Stack)
        .unwrap();
    assert_eq!(spell.characteristics.as_ref().unwrap().colors, [Color::R]);
    assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
    assert_eq!(zone(&g, 0), Some(Zone::Graveyard { owner: P0 }));
    assert_eq!(g.zone(acolyte), Some(Zone::Battlefield));

    for (card, printed, gnomes, payment) in [
        (3, Color::G, 5, &[8, 9][..]),
        (4, Color::W, 6, &[10, 11, 12][..]),
    ] {
        Driver::cast(&mut g, CardId(card));
        Driver::pay(&mut g, payment);
        let stack = top(&g);
        let spell = Driver::object(&g, card);
        let gnomes = Driver::object(&g, gnomes);
        assert_eq!(colors(&g, card), [printed]);
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: gnomes,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        let request = Driver::request(&mut g, 1);
        pick(&mut g, &request, Candidate::Stack { stack });
        assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
        assert_eq!(colors(&g, card), []);
        assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
        assert_eq!(zone(&g, card), Some(Zone::Battlefield));
        assert_ne!(Driver::object(&g, card), spell);
        assert_eq!(colors(&g, card), []);
    }
    assert_recoverable((&g).into());

    let setup = board(&[VODALIAN_MYSTIC, GOBLIN_PILEDRIVER, GAINSAY, BOLT])
        .permanent_or_hand("Lightning Bolt", 0, 0, true)
        .permanent_or_hand("Vodalian Mystic", 0, 0, false)
        .permanent_or_hand("Goblin Piledriver", 1, 1, false)
        .permanent_or_hand("Gainsay", 1, 1, true);
    let setup = lands(setup, 0, &["Mountain"]);
    let setup = lands(setup, 1, &["Island", "Island"]);
    let mut g = game(setup);
    let piledriver = Driver::object(&g, 2);
    cast_target(&mut g, 0, Candidate::Object { object: piledriver }, &[4]);
    let bolt = top(&g);
    let mystic = Driver::object(&g, 1);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: mystic,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let request = Driver::request(&mut g, 1);
    pick(&mut g, &request, Candidate::Stack { stack: bolt });
    let request = resolve_top(&mut g, 1);
    pick(&mut g, &request, Candidate::Color { color: Color::U });
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    assert_eq!(colors(&g, 0), [Color::U]);
    let pending = g.snapshot().unwrap();
    for counter in [false, true] {
        let mut g = restore_snapshot(&g, &pending);
        if counter {
            priority(&mut g, P1);
            cast_target(&mut g, 3, Candidate::Stack { stack: bolt }, &[5, 6]);
        }
        assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
        assert!(g.state.rules.stack.is_empty());
        assert_eq!(zone(&g, 0), Some(Zone::Graveyard { owner: P0 }));
        assert_eq!(g.zone(piledriver), Some(Zone::Battlefield));
    }
}

/// CR 602.2b, 601.2c: an activated ability targets a spell or a permanent
/// as a spell does.
#[test]
fn an_activated_ability_targets_a_spell_or_permanent() {
    let setup = board(&[BLIND_SEER, EIGHT_AND_A_HALF_TAILS, CRIMSON_ACOLYTE])
        .permanent_or_hand("Blind Seer", 0, 0, false)
        .permanent_or_hand("Eight-and-a-Half-Tails", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .permanent_or_hand("Crimson Acolyte", 1, 1, false);
    let setup = lands(setup, 0, &["Island", "Forest", "Forest", "Plains"]);
    let open = game(setup);
    let colors = |g: &Game, card: u32| g.characteristics(Driver::object(g, card)).unwrap().colors;

    // (row, source card, ability, target a spell, payment, chosen colour, colour)
    for (name, source, index, spell, payment, chosen, color) in [
        (
            "Blind Seer, spell",
            0,
            0,
            true,
            &[4, 7][..],
            Some(Color::B),
            Color::B,
        ),
        (
            "Blind Seer, permanent",
            0,
            0,
            false,
            &[4, 7][..],
            Some(Color::B),
            Color::B,
        ),
        (
            "Eight-and-a-Half-Tails, spell",
            1,
            1,
            true,
            &[7][..],
            None,
            Color::W,
        ),
        (
            "Eight-and-a-Half-Tails, permanent",
            1,
            1,
            false,
            &[7][..],
            None,
            Color::W,
        ),
    ] {
        let mut g = open.fork();
        let (target, candidate) = if spell {
            Driver::cast(&mut g, CardId(2));
            Driver::pay(&mut g, &[5, 6]);
            (2, Candidate::Stack { stack: top(&g) })
        } else {
            let object = Driver::object(&g, 3);
            (3, Candidate::Object { object })
        };
        let object = Driver::object(&g, source);
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object,
                ability: ActivatedAbilityIdentity::Printed { index },
            },
        );
        let request = Driver::request(&mut g, 1);
        assert!(matches!(request.reason, Reason::Targets { .. }), "{name}");
        pick(&mut g, &request, candidate);
        Driver::pay(&mut g, payment);
        let request = resolve_top(&mut g, 1);
        if let Some(color) = chosen {
            pick(&mut g, &request, Candidate::Color { color });
        }
        assert_eq!(
            Driver::request(&mut g, 1).reason,
            Reason::Priority,
            "{name}"
        );
        assert_eq!(colors(&g, target), [color], "{name}");
        if spell && chosen.is_some() {
            assert_recoverable((&g).into());
        }
    }
}
