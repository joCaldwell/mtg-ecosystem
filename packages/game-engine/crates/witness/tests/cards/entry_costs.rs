//! CR 400.7d, 603.4, 607.2i, 702.33d–e, 702.74a, 707.2, 707.10:
//! an own-entry intervening condition reads the spell that made that entry.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use crate::entry_x::{check_sampled_completion, permanent_spell_copier};
use history_query::{CompletedSpell, HistoryFact};
use mtg_contracts::kir::{ExecutionTier, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const RELIC: &str = record!("eb44b65d-6b56-4f20-a4fb-c5dd147a54c4");
const JIN: &str = record!("f5daadc1-98ff-480a-82bb-fe7bfaa7b60e");
const WOODREADERS: &str = record!("a4555bd2-be42-442a-8ead-3398318e91c5");
const SERGEANT: &str = record!("2ea95e03-b95d-4ccf-afc6-1a26ac6cf354");
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");
const MULLDRIFTER: &str = record!("24d0f5e7-0d9e-4b76-900e-a7274e80312d");

fn catalog(rows: &[&str]) -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in rows {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("expected a whole entry-cost card: {result:?}");
        };
        assert!(
            definition_tiers(&definition)
                .unwrap()
                .admits(ExecutionTier::Executes)
        );
        if catalog
            .definition_by_oracle_id(&definition.oracle_id)
            .is_none()
        {
            catalog.definitions.push(*definition);
        }
    }
    catalog
}

fn game(catalog: Catalog, cards: impl FnOnce(Board) -> Board, library: usize) -> Game {
    let mut catalog = catalog;
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let board = Board::new(catalog, "entry-cost-witness").step(TurnStep::PrecombatMain);
    Game::with_trace(
        cards(board).libraries("Island", library).prepare(),
        TraceMode::Detailed,
    )
}

fn lands(mut board: Board, name: &str, count: usize) -> Board {
    for _ in 0..count {
        board = board.permanent_or_hand(name, 0, 0, false);
    }
    board
}

fn cast_with_cost(game: &mut Game, card: u32, identity: Option<&str>, lands: &[u32]) -> StackId {
    Driver::cast(game, CardId(card));
    let d = Driver::request(game, 1);
    assert_eq!(d.reason, Reason::AdditionalCosts);
    let picks = identity.map_or_else(Vec::new, |identity| {
        let index = d.candidates.iter().position(|candidate| {
            matches!(candidate, Candidate::AdditionalCost { id, .. } if id == identity)
        }).unwrap();
        vec![u32::try_from(index).unwrap()]
    });
    game.respond(d.player, d.id, Answer::Pick { picks: vec![picks] })
        .unwrap();
    Driver::request(game, 1);
    let id = game.state.rules.stack.last().unwrap().id;
    Driver::pay(game, lands);
    id
}

fn cast_targeting_spell(game: &mut Game, card: u32, stack: StackId, lands: &[u32]) {
    Driver::cast(game, CardId(card));
    let d = Driver::request(game, 1);
    game.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Stack { stack }).unwrap(),
    )
    .unwrap();
    Driver::pay(game, lands);
}

fn pass_until(game: &mut Game, done: impl Fn(&Game) -> bool) {
    for _ in 0..80 {
        let d = Driver::request(game, 1);
        match d.reason {
            Reason::Priority if done(game) => return,
            Reason::Priority => Driver::pass(game),
            Reason::OrderTriggers => {
                let order = (0..u32::try_from(d.candidates.len()).unwrap()).collect();
                game.respond(d.player, d.id, Answer::Order { order })
                    .unwrap();
            }
            _ => panic!("unexpected decision: {d:?}"),
        }
    }
    panic!("priority window never reached")
}

fn stack_empty(game: &Game) -> bool {
    game.state.rules.stack.is_empty()
}

fn top_is_trigger(game: &Game) -> bool {
    game.state
        .rules
        .stack
        .last()
        .is_some_and(|entry| matches!(entry.kind, StackKind::Triggered { .. }))
}

fn completions(game: &Game) -> impl Iterator<Item = (&CompletedSpell, Option<StackId>)> {
    game.state
        .rules
        .history
        .records
        .iter()
        .filter_map(|row| match &row.fact {
            HistoryFact::Moved {
                completing_spell: Some(spell),
                completed_cast,
                ..
            } => Some((spell, *completed_cast)),
            _ => None,
        })
}

fn draws(game: &Game, seat: usize) -> usize {
    turn_history(game, seat)
        .filter(|fact| matches!(fact, HistoryFact::Drew {}))
        .count()
}

fn assert_forged_rejected(game: &Game, forge: impl FnOnce(&mut [serde_json::Value]), error: &str) {
    let mut wire: serde_json::Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    forge(wire["state"]["history"]["records"].as_array_mut().unwrap());
    let mut snapshot: Snapshot = serde_json::from_value(wire).unwrap();
    snapshot.state_sha256 = digest(&snapshot.state).unwrap();
    let wire = canonical(&snapshot).unwrap();
    match Game::read_snapshot(game.prepared.as_ref().clone(), &wire) {
        Err(actual) => assert!(actual.contains(error), "{actual}"),
        Ok(_) => panic!("forged entry history was accepted"),
    }
}

/// CR 707.10f: Jin's spell copy enters first and keeps kicker. CR 707.2:
/// the two tapped battlefield copies its trigger makes have no completing
/// spell. The original then triggers once, producing two more copies.
#[test]
fn jin_copies_skyclave_relic_with_its_announced_kicker() {
    for kicked in [false, true] {
        let mut game = game(
            catalog(&[RELIC, JIN, WOODREADERS]),
            |board| {
                lands(
                    board
                        .permanent_or_hand("Skyclave Relic", 0, 0, true)
                        .permanent_or_hand("Jin-Gitaxias, Progress Tyrant", 0, 0, false),
                    "Island",
                    6,
                )
            },
            20,
        );
        let payment = if kicked {
            &[2, 3, 4, 5, 6, 7][..]
        } else {
            &[2, 3, 4][..]
        };
        let original = cast_with_cost(&mut game, 0, kicked.then_some(KICKER_COST), payment);
        if kicked {
            pass_until(&mut game, |game| {
                top_is_trigger(game) && completions(game).next().is_some()
            });
            let [(copy, joined)] = completions(&game).collect::<Vec<_>>()[..] else {
                panic!("only the spell copy has entered")
            };
            assert_ne!(copy.stack_id, original);
            assert_eq!(joined, None);
            assert_eq!(copy.costs.selected, [KICKER_COST]);
            assert_recoverable((&game).into());
            let woodreaders = oracle_id(&game.prepared.catalog, "Citanul Woodreaders").to_owned();
            for (field, value, expected) in [
                (
                    "selected",
                    serde_json::json!(["foreign"]),
                    "completing spell movement invariant",
                ),
                (
                    "selected",
                    serde_json::json!([KICKER_COST, KICKER_COST]),
                    "completing spell movement invariant",
                ),
                (
                    "selected",
                    serde_json::json!([]),
                    "trigger match condition proof",
                ),
                (
                    "oracle_id",
                    serde_json::json!(woodreaders),
                    "completing spell movement invariant",
                ),
            ] {
                assert_forged_rejected(
                    &game,
                    |rows| {
                        let row = rows
                            .iter_mut()
                            .find(|row| row["fact"]["completing_spell"].is_object())
                            .unwrap();
                        row["fact"]["completing_spell"]["costs"][field] = value;
                    },
                    expected,
                );
            }
            assert_forged_rejected(
                &game,
                |rows| {
                    let row = rows
                        .iter_mut()
                        .find(|row| row["fact"]["completing_spell"].is_object())
                        .unwrap();
                    row["fact"]
                        .as_object_mut()
                        .unwrap()
                        .remove("completing_spell");
                },
                "completing spell movement invariant",
            );
        }
        pass_until(&mut game, stack_empty);
        let tokens = game
            .state
            .rules
            .objects
            .values()
            .filter(|object| {
                object.zone == Zone::Battlefield
                    && game.state.rules.tokens.contains_key(&object.id.card)
            })
            .collect::<Vec<_>>();
        assert_eq!(tokens.len(), if kicked { 5 } else { 1 });
        assert_eq!(
            tokens.iter().filter(|object| object.tapped).count(),
            if kicked { 4 } else { 0 }
        );
        let receipts = completions(&game).collect::<Vec<_>>();
        assert_eq!(receipts.len(), 2);
        assert_eq!(receipts[1].1, Some(original));
        assert!(
            receipts
                .iter()
                .all(|(spell, _)| spell.costs.selected.len() == usize::from(kicked))
        );
        if kicked {
            assert_forged_rejected(
                &game,
                |rows| {
                    let mut rows = rows
                        .iter_mut()
                        .filter(|row| row["fact"]["completing_spell"].is_object());
                    let copy = rows.next().unwrap();
                    let original = rows.next().unwrap();
                    std::mem::swap(
                        &mut copy["fact"]["completing_spell"],
                        &mut original["fact"]["completing_spell"],
                    );
                },
                "completing spell movement invariant",
            );
        }
        assert_recoverable((&game).into());
    }
}

/// The original ability still reads the kicked entry after Cloudshift.
/// The new incarnation has a separate movement and contributes no trigger.
#[test]
fn woodreaders_keeps_its_entry_after_leaving_and_returning() {
    let mut game = game(
        catalog(&[WOODREADERS, CLOUDSHIFT]),
        |board| {
            lands(
                board
                    .permanent_or_hand("Citanul Woodreaders", 0, 0, true)
                    .permanent_or_hand("Cloudshift", 0, 0, true)
                    .permanent_or_hand("Plains", 0, 0, false),
                "Forest",
                6,
            )
        },
        20,
    );
    cast_with_cost(&mut game, 0, Some(KICKER_COST), &[3, 4, 5, 6, 7, 8]);
    pass_until(&mut game, top_is_trigger);
    let first = Driver::object(&game, 0);
    assert_recoverable((&game).into());
    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, first);
    Driver::pay(&mut game, &[2]);
    pass_until(&mut game, |game| {
        Driver::object(game, 0) != first
            && game.state.rules.stack.len() == 1
            && top_is_trigger(game)
    });
    assert_eq!(draws(&game, 0), 0);
    assert_recoverable((&game).into());
    pass_until(&mut game, stack_empty);
    assert_eq!(draws(&game, 0), 2);
    assert_recoverable((&game).into());
}

#[test]
fn reanimated_woodreaders_has_no_paid_cost() {
    let mut game = game(
        catalog(&[WOODREADERS, REANIMATE]),
        |board| {
            board
                .card(
                    "Citanul Woodreaders",
                    0,
                    0,
                    Zone::Graveyard { owner: PlayerId(0) },
                )
                .permanent_or_hand("Reanimate", 0, 0, true)
                .permanent_or_hand("Swamp", 0, 0, false)
        },
        20,
    );
    Driver::cast(&mut game, CardId(1));
    let woodreaders = Driver::object(&game, 0);
    Driver::pick_object(&mut game, woodreaders);
    Driver::pay(&mut game, &[2]);
    pass_until(&mut game, stack_empty);
    assert_eq!(game.zone(Driver::object(&game, 0)), Some(Zone::Battlefield));
    assert_eq!(draws(&game, 0), 0);
    assert!(completions(&game).next().is_none());
    assert_recoverable((&game).into());
}

/// A paid declaration is linked by identity. A private synthetic optional
/// cost gives the frozen Sergeant trigger a different paid identity.
#[test]
fn sergeant_requires_its_own_kicker_identity() {
    const OTHER: &str = "different-optional-cost";
    for identity in [KICKER_COST, OTHER] {
        let mut catalog = catalog(&[SERGEANT]);
        let sergeant = catalog
            .definitions
            .iter_mut()
            .find(|d| d.name == "Sergeant-at-Arms")
            .unwrap();
        let declarations = &mut sergeant.spell.as_mut().unwrap().optional_additional_costs;
        let cost = OptionalCostDeclaration {
            identity: OTHER.into(),
            ..declarations[0].clone()
        };
        declarations.push(cost);
        sergeant.source_labels = None;
        let mut game = game(
            catalog,
            |board| {
                lands(
                    board.permanent_or_hand("Sergeant-at-Arms", 0, 0, true),
                    "Plains",
                    6,
                )
            },
            20,
        );
        cast_with_cost(&mut game, 0, Some(identity), &[1, 2, 3, 4, 5, 6]);
        pass_until(&mut game, stack_empty);
        assert_eq!(
            game.state.rules.tokens.len(),
            if identity == KICKER_COST { 2 } else { 0 }
        );
        let (spell, _) = completions(&game).next().unwrap();
        assert_eq!(spell.costs.selected, [identity]);
        assert_recoverable((&game).into());
    }
}

#[test]
fn a_copy_of_a_kicked_spell_copy_keeps_its_payment_after_both_predecessors_leave() {
    let mut catalog = catalog(&[RELIC, JIN, COUNTERSPELL]);
    catalog.definitions.push(permanent_spell_copier());
    let mut game = game(
        catalog,
        |board| {
            lands(
                board
                    .permanent_or_hand("Skyclave Relic", 0, 0, true)
                    .permanent_or_hand("Synthetic Permanent Spell Copier", 0, 0, true)
                    .permanent_or_hand("Counterspell", 0, 0, true)
                    .permanent_or_hand("Counterspell", 0, 0, true)
                    .permanent_or_hand("Jin-Gitaxias, Progress Tyrant", 0, 0, false),
                "Island",
                12,
            )
        },
        20,
    );
    let original = cast_with_cost(&mut game, 0, Some(KICKER_COST), &[5, 6, 7, 8, 9, 10]);
    pass_until(&mut game, |game| {
        game.state
            .rules
            .stack
            .last()
            .is_some_and(|entry| entry.kind.is_spell() && entry.id != original)
    });
    let first_copy = game.state.rules.stack.last().unwrap().id;
    cast_targeting_spell(&mut game, 1, first_copy, &[11, 12]);
    pass_until(&mut game, |game| {
        game.state.rules.stack.last().is_some_and(|entry| {
            game.definition(entry.source.unwrap().card).unwrap().name == "Skyclave Relic"
                && entry.id != first_copy
                && entry.id != original
        })
    });
    let final_copy = game.state.rules.stack.last().unwrap().id;
    for (card, target, mana) in [(2, original, [13, 14]), (3, first_copy, [15, 16])] {
        cast_targeting_spell(&mut game, card, target, &mana);
        pass_until(&mut game, |game| {
            game.state
                .rules
                .stack
                .last()
                .is_some_and(|entry| entry.id == final_copy)
                && game
                    .state
                    .rules
                    .stack
                    .iter()
                    .all(|entry| entry.id != target)
        });
    }
    pass_until(&mut game, top_is_trigger);
    let [(completion, cast)] = completions(&game).collect::<Vec<_>>()[..] else {
        panic!("only the surviving spell copy completed")
    };
    assert_eq!((completion.stack_id, cast), (final_copy, None));
    assert_eq!(completion.costs.selected, [KICKER_COST]);
    assert_recoverable((&game).into());
    pass_until(&mut game, stack_empty);
    assert_eq!(
        game.state
            .rules
            .objects
            .values()
            .filter(|object| {
                object.zone == Zone::Battlefield
                    && game.state.rules.tokens.contains_key(&object.id.card)
            })
            .count(),
        3
    );
    assert_recoverable((&game).into());
}

#[test]
fn a_completing_spell_keeps_payment_when_the_caster_no_longer_controls_it() {
    let mut game = game(
        catalog(&[WOODREADERS]),
        |board| {
            lands(
                board.permanent_or_hand("Citanul Woodreaders", 0, 0, true),
                "Forest",
                6,
            )
        },
        20,
    );
    let id = cast_with_cost(&mut game, 0, Some(KICKER_COST), &[1, 2, 3, 4, 5, 6]);
    // Aethersnatch's stack control change is outside this cell. Set the
    // post-change controller as a fixture and retain the original cast.
    game.state.rules.stack.last_mut().unwrap().controller = PlayerId(1);
    game.state
        .rules
        .objects
        .get_mut(&CardId(0))
        .unwrap()
        .controller = PlayerId(1);
    pass_until(&mut game, top_is_trigger);
    let [(receipt, cast)] = completions(&game).collect::<Vec<_>>()[..] else {
        panic!("one completing spell");
    };
    assert_eq!((receipt.stack_id, cast), (id, None));
    assert_eq!(receipt.costs.selected, [KICKER_COST]);
    assert_eq!(
        game.state.rules.stack.last().unwrap().controller,
        PlayerId(1)
    );
    assert_forged_rejected(
        &game,
        |rows| {
            let row = rows
                .iter_mut()
                .find(|row| row["fact"]["completing_spell"].is_object())
                .unwrap();
            row["fact"]["completing_spell"]["costs"]["selected"] = serde_json::json!([]);
        },
        "completing spell movement invariant",
    );
    pass_until(&mut game, stack_empty);
    assert_eq!(draws(&game, 0), 0);
    assert_eq!(draws(&game, 1), 2);
    game.validate_state().unwrap();
}

/// The fixture copier widens Twincast's target. Mulldrifter is frozen. Both
/// spell resolutions draw and sacrifice through the same linked condition.
#[test]
fn a_spell_copy_of_evoked_mulldrifter_is_sacrificed() {
    let mut catalog = catalog(&[MULLDRIFTER]);
    catalog.definitions.push(permanent_spell_copier());
    let mut game = game(
        catalog,
        |board| {
            lands(
                board
                    .permanent_or_hand("Mulldrifter", 0, 0, true)
                    .permanent_or_hand("Synthetic Permanent Spell Copier", 0, 0, true),
                "Island",
                5,
            )
        },
        20,
    );
    let original = cast_with_cost(&mut game, 0, Some(EVOKE_COST), &[2, 3, 4]);
    cast_targeting_spell(&mut game, 1, original, &[5, 6]);
    pass_until(&mut game, |game| {
        top_is_trigger(game) && completions(game).next().is_some()
    });
    assert_recoverable((&game).into());
    pass_until(&mut game, stack_empty);
    assert_eq!(draws(&game, 0), 4);
    assert_eq!(
        game.zone(Driver::object(&game, 0)),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    assert!(
        game.state.rules.objects.values().all(|object| !game
            .state
            .rules
            .tokens
            .contains_key(&object.id.card))
    );
    assert_eq!(
        completions(&game)
            .filter(|(spell, _)| spell.costs.selected == [EVOKE_COST])
            .count(),
        2
    );
    assert_recoverable((&game).into());
}

#[test]
fn sampled_history_carries_the_public_declaration_and_paid_identity() {
    let mut game = game(
        catalog(&[WOODREADERS]),
        |board| {
            lands(
                board.permanent_or_hand("Citanul Woodreaders", 0, 0, true),
                "Forest",
                6,
            )
            .library_card("Island", 0)
            .library_card("Island", 0)
        },
        92,
    );
    cast_with_cost(&mut game, 0, Some(KICKER_COST), &[1, 2, 3, 4, 5, 6]);
    pass_until(&mut game, stack_empty);
    let expected = &completions(&game).next().unwrap().0.costs;
    check_sampled_completion(&game, |sample| {
        let [(receipt, None)] = completions(sample).collect::<Vec<_>>()[..] else {
            panic!("a sampled entry keeps its own receipt");
        };
        assert_eq!(&receipt.costs, expected);
        assert_eq!(receipt.costs.selected, [KICKER_COST]);
        assert!(receipt.stack_id.0 < sample.state.rules.next_stack_id);
    });
}
