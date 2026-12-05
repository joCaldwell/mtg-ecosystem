//! CR 109.2b, 115.2b, 400.7 and 608.2b: one announced target can be
//! a spell or a permanent, with the chosen branch fixed by its incarnation.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const VENSER: &str = record!("0f41cefc-d6ff-4db7-ba35-502b7e081de1");
const UNSUBSTANTIATE: &str = record!("c387f46f-ad91-4964-8dc6-acefe537fe3c");
const REPRIEVE: &str = record!("f0449cbd-855c-4c20-a1f5-f76a395d8d39");
const COVEN: &str = record!("9357fc7f-c9d0-4ce2-a6dd-0ff1f24bfc56");
const VERDICT: &str = record!("0230de18-8d15-4cfa-9d42-7ccddd9f9570");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const RAISE: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const ISAMARU: &str = record!("cfb756dd-6fe1-430a-8f04-8b10cac62a86");
const CAVERN: &str = record!("3763de30-28e1-4689-a71c-07d2fea3a466");
const ORRERY: &str = record!("60d640a4-032b-4279-ac75-8f200ca776fb");
const MOON: &str = record!("339a7418-9a29-4eae-a3c2-ea590d175936");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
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
    Board::new(catalog, "cross-zone-targets")
        .step(TurnStep::PrecombatMain)
        .seats(2)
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

fn choose(game: &mut Game, candidate: Candidate<Rules>) {
    let request = Driver::request(game, 1);
    pick(game, &request, candidate);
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
fn unsubstantiate_casts_with_only_a_spell_and_rechecks_a_stale_permanent() {
    for phased in [false, true] {
        let setup = board(&[UNSUBSTANTIATE, THINK_TWICE])
            .permanent_or_hand("Think Twice", 0, 0, true)
            .permanent_or_hand("Unsubstantiate", 1, 1, true)
            .permanent_or_hand("Sol Ring", 0, 0, false);
        let setup = lands(setup, 0, &["Island"; 2]);
        let setup = lands(setup, 1, &["Island"; 2]);
        let mut g = game(if phased {
            setup.permanent_or_hand("Grizzly Bears", 0, 0, false)
        } else {
            setup
        });
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[3, 4]);
        let spell = top(&g);
        let priority = priority(&mut g, P1);
        let unsubstantiate = Driver::object(&g, 1);
        assert!(
            priority
                .index(&Candidate::Action {
                    action: Action::Cast {
                        card: unsubstantiate
                    }
                })
                .is_some()
        );
        let bears = if phased {
            let bears = Driver::object(&g, 7);
            let mut hidden = restore_snapshot(&g, &g.snapshot().unwrap());
            hidden
                .phase_out_permanents(phasing::PhaseSelection::Target(bears))
                .unwrap();
            Driver::cast(&mut hidden, CardId(1));
            assert_eq!(
                Driver::request(&mut hidden, 1).candidates,
                vec![Candidate::Stack { stack: spell }]
            );
            hidden.validate_state().unwrap();
            Some(bears)
        } else {
            None
        };
        Driver::cast(&mut g, CardId(1));
        let d = Driver::request(&mut g, 1);
        if !phased {
            assert_eq!(d.candidates, vec![Candidate::Stack { stack: spell }]);
        }
        pick(
            &mut g,
            &d,
            bears.map_or(Candidate::Stack { stack: spell }, |object| {
                Candidate::Object { object }
            }),
        );
        Driver::pay(&mut g, &[5, 6]);
        assert_recoverable((&g).into());
        if let Some(bears) = bears {
            g.phase_out_permanents(phasing::PhaseSelection::Target(bears))
                .unwrap();
            g.validate_state().unwrap();
        }
        assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
        if let Some(bears) = bears {
            assert_eq!(g.object_id(CardId(7)), Some(bears));
            assert_eq!(top(&g), spell);
        } else {
            assert_eq!(zone(&g, 0), Some(Zone::Hand { owner: P0 }));
            assert!(g.state.rules.stack.is_empty());
            assert_recoverable((&g).into());
        }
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
fn bouncing_flashback_uses_its_stack_departure_replacement() {
    let setup = board(&[UNSUBSTANTIATE, THINK_TWICE])
        .card("Think Twice", 0, 0, Zone::Graveyard { owner: P0 })
        .permanent_or_hand("Unsubstantiate", 1, 1, true);
    let setup = lands(setup, 0, &["Island"; 3]);
    let setup = lands(setup, 1, &["Island"; 2]);
    let mut g = game(setup);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[2, 3, 4]);
    let spell = top(&g);
    priority(&mut g, P1);
    cast_target(&mut g, 1, Candidate::Stack { stack: spell }, &[5, 6]);
    assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
    assert_eq!(zone(&g, 0), Some(Zone::Exile));
    assert!(g.state.rules.stack.is_empty());
    assert_eq!(hand(&g, P0), 0);
    assert_recoverable((&g).into());
}

#[test]
fn an_adventure_goes_to_hand_only_when_its_invocation_is_bounced() {
    for bounce in [false, true] {
        let setup = board(&[COVEN, UNSUBSTANTIATE, THINK_TWICE])
            .permanent_or_hand("Think Twice", 0, 0, true)
            .permanent_or_hand("Spellscorn Coven", 1, 1, true)
            .permanent_or_hand("Unsubstantiate", 0, 0, true);
        let setup = lands(setup, 0, &["Island"; 4]);
        let setup = lands(setup, 1, &["Island"; 3]);
        let mut g = game(setup);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[3, 4]);
        let spell = top(&g);
        priority(&mut g, P1);
        let card = Driver::object(&g, 1);
        Driver::action(&mut g, Action::CastBackFace { card });
        choose(&mut g, Candidate::Stack { stack: spell });
        Driver::pay(&mut g, &[7, 8, 9]);
        assert_eq!(Driver::object(&g, 1).face, CardFace::Back);
        if bounce {
            let adventure = top(&g);
            priority(&mut g, P0);
            Driver::cast(&mut g, CardId(2));
            let d = Driver::request(&mut g, 1);
            check_stack_label(&g, &d, adventure, "Take It Back");
            pick(&mut g, &d, Candidate::Stack { stack: adventure });
            Driver::pay(&mut g, &[5, 6]);
        }
        assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
        let object = g.current(Driver::object(&g, 1)).unwrap();
        assert_eq!(object.id.face, CardFace::Front);
        if bounce {
            assert_eq!(object.zone, Zone::Hand { owner: P1 });
            assert_eq!(object.adventure_player, None);
            assert_eq!(top(&g), spell);
        } else {
            assert_eq!(object.zone, Zone::Exile);
            assert_eq!(object.adventure_player, Some(P1));
            assert_eq!(zone(&g, 0), Some(Zone::Hand { owner: P0 }));
        }
        assert_recoverable((&g).into());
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

#[test]
fn a_token_and_a_spell_copy_cessation_follow_the_owner_hand_move() {
    for copy in [false, true] {
        let setup = board(&[UNSUBSTANTIATE, THINK_TWICE, TWINCAST, RAISE])
            .permanent_or_hand(
                if copy {
                    "Think Twice"
                } else {
                    "Raise the Alarm"
                },
                0,
                0,
                true,
            )
            .permanent_or_hand("Twincast", 1, 1, true)
            .permanent_or_hand("Unsubstantiate", 0, 0, true);
        let setup = lands(setup, 0, &["Plains", "Island", "Island", "Island"]);
        let setup = lands(setup, 1, &["Island"; 2]);
        let mut g = game(setup);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[3, 4]);
        let (candidate, target, owner) = if copy {
            let spell = top(&g);
            priority(&mut g, P1);
            cast_target(&mut g, 1, Candidate::Stack { stack: spell }, &[7, 8]);
            assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
            let entry = g.state.rules.stack.last().unwrap();
            (
                Candidate::Stack { stack: entry.id },
                entry.source.unwrap(),
                P1,
            )
        } else {
            assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
            let token = g
                .state
                .rules
                .objects
                .values()
                .find(|o| {
                    o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card)
                })
                .unwrap()
                .id;
            (Candidate::Object { object: token }, token, P0)
        };
        assert_eq!(hand(&g, P0), 1);
        assert_eq!(hand(&g, P1), usize::from(!copy));
        cast_target(&mut g, 2, candidate, &[5, 6]);
        g.actual_journal = Some(Box::default());
        assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
        let journal = g.actual_journal.as_ref().unwrap();
        let movement = journal
            .actuals
            .iter()
            .find_map(|actual| {
                actual
                    .zone_change()
                    .filter(|m| m.successor.card == target.card)
            })
            .unwrap();
        assert_eq!(movement.destination, Zone::Hand { owner });
        assert!(g.object_id(target.card).is_none());
        assert_eq!(hand(&g, P0), 0);
        assert_eq!(hand(&g, P1), usize::from(!copy));
        assert!(
            observe(&g, P0)
                .view
                .objects
                .iter()
                .all(|o| o.zone != Zone::Hand { owner: P1 })
        );
        assert_recoverable((&g).into());
    }
}

#[test]
fn a_creature_that_becomes_a_land_stops_being_the_selected_target() {
    let setup = board(&[UNSUBSTANTIATE, ORRERY, MOON])
        .permanent_or_hand("Unsubstantiate", 0, 0, true)
        .permanent_or_hand("Imprisoned in the Moon", 1, 1, true)
        .permanent_or_hand("Vedalken Orrery", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false);
    let setup = lands(setup, 0, &["Island"; 2]);
    let setup = lands(setup, 1, &["Island"; 3]);
    let mut g = game(setup);
    let bears = Driver::object(&g, 3);
    cast_target(&mut g, 0, Candidate::Object { object: bears }, &[4, 5]);
    priority(&mut g, P1);
    cast_target(&mut g, 1, Candidate::Object { object: bears }, &[6, 7, 8]);
    assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
    assert_eq!(g.object_id(CardId(3)), Some(bears));
    assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
    assert_eq!(g.zone(bears), Some(Zone::Battlefield));
    assert_eq!(zone(&g, 0), Some(Zone::Graveyard { owner: P0 }));
    assert!(g.state.rules.stack.is_empty());
    assert_recoverable((&g).into());
}

#[test]
fn a_new_stack_invocation_does_not_replace_the_selected_one() {
    let setup = board(&[UNSUBSTANTIATE, THINK_TWICE, COUNTERSPELL])
        .permanent_or_hand("Think Twice", 0, 0, true)
        .permanent_or_hand("Unsubstantiate", 1, 1, true)
        .permanent_or_hand("Counterspell", 0, 0, true);
    let setup = lands(setup, 0, &["Island"; 7]);
    let setup = lands(setup, 1, &["Island"; 2]);
    let mut g = game(setup);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[3, 4]);
    let old_stack = top(&g);
    let old_object = Driver::object(&g, 0);
    priority(&mut g, P1);
    cast_target(&mut g, 1, Candidate::Stack { stack: old_stack }, &[10, 11]);
    priority(&mut g, P0);
    cast_target(&mut g, 2, Candidate::Stack { stack: old_stack }, &[5, 6]);
    assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[7, 8, 9]);
    assert_ne!(top(&g), old_stack);
    assert_ne!(Driver::object(&g, 0), old_object);
    assert_eq!(g.state.rules.stack[0].stack_targets, [old_stack]);
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    assert_recoverable((&g).into());
    assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
    assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
    assert_eq!(zone(&g, 0), Some(Zone::Exile));
    assert_eq!(hand(&g, P1), 0);
    assert_recoverable((&g).into());
}

#[test]
fn a_returned_and_replayed_permanent_is_a_different_target() {
    let setup = board(&[UNSUBSTANTIATE, ORRERY])
        .permanent_or_hand("Unsubstantiate", 0, 0, true)
        .permanent_or_hand("Unsummon", 1, 1, true)
        .permanent_or_hand("Vedalken Orrery", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false);
    let setup = lands(setup, 0, &["Island"; 2]);
    let setup = lands(setup, 1, &["Island", "Forest", "Forest"]);
    let mut g = game(setup);
    let stale = Driver::object(&g, 3);
    cast_target(&mut g, 0, Candidate::Object { object: stale }, &[4, 5]);
    priority(&mut g, P1);
    cast_target(&mut g, 1, Candidate::Object { object: stale }, &[6]);
    resolve_top(&mut g, 1);
    priority(&mut g, P1);
    Driver::cast(&mut g, CardId(3));
    Driver::pay(&mut g, &[7, 8]);
    assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
    let replayed = Driver::object(&g, 3);
    assert_ne!(replayed, stale);
    assert_eq!(g.state.rules.stack[0].targets, [stale]);
    assert_recoverable((&g).into());
    assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
    assert_eq!(g.zone(replayed), Some(Zone::Battlefield));
    assert_recoverable((&g).into());
}

#[test]
fn a_mixed_slot_excludes_abilities_and_restore_rejects_forged_columns() {
    let setup = board(&[UNSUBSTANTIATE, THINK_TWICE])
        .permanent_or_hand("Think Twice", 0, 0, true)
        .permanent_or_hand("Unsubstantiate", 1, 1, true)
        .permanent_or_hand("Icy Manipulator", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Sol Ring", 0, 0, false);
    let setup = lands(setup, 0, &["Island"; 3]);
    let setup = lands(setup, 1, &["Island"; 2]);
    let mut g = game(setup);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[5, 6]);
    let spell = top(&g);
    let object = Driver::object(&g, 2);
    let bears = Driver::object(&g, 3);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    choose(&mut g, Candidate::Object { object: bears });
    Driver::pay(&mut g, &[7]);
    let ability = top(&g);
    priority(&mut g, P1);
    Driver::cast(&mut g, CardId(1));
    let d = Driver::request(&mut g, 1);
    assert_eq!(d.candidates.len(), 2);
    assert!(d.index(&Candidate::Stack { stack: spell }).is_some());
    assert!(d.index(&Candidate::Object { object: bears }).is_some());
    assert!(d.index(&Candidate::Stack { stack: ability }).is_none());
    assert!(d.index(&Candidate::Stack { stack: top(&g) }).is_none());

    let mut bound_object = restore_snapshot(&g, &g.snapshot().unwrap());
    let restored = Driver::request(&mut bound_object, 1);
    pick(
        &mut bound_object,
        &restored,
        Candidate::Object { object: bears },
    );
    Driver::pay(&mut bound_object, &[8, 9]);
    assert_recoverable((&bound_object).into());
    pick(&mut g, &d, Candidate::Stack { stack: spell });
    Driver::pay(&mut g, &[8, 9]);
    assert_recoverable((&g).into());

    let targets = bound_object.state.rules.stack.last().unwrap().clone();
    let snapshot = g.snapshot().unwrap();
    for (change, reason) in [
        (0, "snapshot mixed target binding invariant"),
        (1, "snapshot mixed spell target handle invariant"),
        (2, "snapshot mixed spell target handle invariant"),
    ] {
        let mut forged: Snapshot = serde_json::from_str(&snapshot).unwrap();
        let stack = &mut forged.state.rules;
        let entry = stack.stack.last_mut().unwrap();
        match change {
            0 => {
                entry.targets.clone_from(&targets.targets);
                entry
                    .announced_targets
                    .clone_from(&targets.announced_targets);
            }
            1 => entry.stack_targets[0] = ability,
            2 => entry.announced_stack_targets[0] = entry.announced_stack_targets[1].clone(),
            _ => unreachable!(),
        }
        forged.state_sha256 = mtg_contracts::digest(&forged.state).unwrap();
        assert!(
            matches!(
                Game::restore(g.prepared.as_ref().clone(), &mtg_contracts::canonical(&forged).unwrap()),
                Err(error) if error.contains(reason)
            ),
            "forgery {change} restored"
        );
    }
}
