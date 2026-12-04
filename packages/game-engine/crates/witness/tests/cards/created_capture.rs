//! A delayed move or sacrifice at the next end step captures every token the immediately preceding
//! creation made, each as the incarnation that entered (CR 111.1, 400.7,
//! 603.7c, 607.3), from exact current-cut source on private boards:
//! - Rakdos Guildmage (activated) and Daring Piracy (triggered) exile their
//!   token at the next end step.
//! - Under Doubling Season the creation makes two tokens, and "it" names
//!   both (CR 614.1, 614.16).
//! - Activated during an end step, the trigger waits for the next turn's end
//!   step, and a same-recipe token from an earlier activation is not touched.
//! - A token that left the battlefield is not followed (CR 400.7).
//! - A noncreature (Treasure) token is captured the same way.
//! - The creator's instruction fixes membership even after the tokens cease to exist.
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

mod public_exile;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "{3}{B}, Discard a card: Target player loses 2 life. ... {3}{R}: Create a
/// 1/1 red Goblin creature token with haste. Exile it at the beginning of
/// the next end step."
const RAKDOS_GUILDMAGE: &str = record!("650949ca-609b-46c5-bc6b-6f782cdcb6d2");
/// "At the beginning of combat on your turn, create a 1/1 red Pirate
/// creature token with menace and haste. Exile it at the beginning of the
/// next end step."
const DARING_PIRACY: &str = record!("ae74efc6-4649-4783-a3a5-7a34d4667f64");
const DOUBLING_SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
const TIDAL_WAVE: &str = record!("c5f5b7e5-af1e-4c8a-8d44-3e2152955d4e");
const BALDUVIAN_DEAD: &str = record!("18d6b89a-3588-43d9-a247-4747a7d784fc");
const LAGOMOS: &str = record!("12c98c1e-7e02-473d-b494-ad8a0731fe82");
const CONTROL_MAGIC: &str = record!("cd0d7141-46d2-4aa3-bc77-6b3b4513803e");

const P0: PlayerId = PlayerId(0);
/// Rakdos Guildmage's "{3}{R}: Create ..." activated ability.
const GOBLIN: u32 = 1;

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("created-capture witness failed to lower: {result:?}");
    };
    *definition
}

fn board(definitions: Vec<Definition>) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.extend(definitions);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "s3d-d4-created-capture")
        .step(TurnStep::PrecombatMain)
        .seats(2)
        .seed([7; 32])
}

/// Card 0 is `source` on seat 0's battlefield, then `extra` cards, then
/// `mountains` Mountains.
fn game(
    definitions: Vec<Definition>,
    source: &str,
    extra: &[(&str, bool)],
    mountains: usize,
) -> Game {
    let mut b = board(definitions).permanent_or_hand(source, 0, 0, false);
    for (name, hand) in extra {
        b = b.permanent_or_hand(name, 0, 0, *hand);
    }
    for _ in 0..mountains {
        b = b.permanent_or_hand("Mountain", 0, 0, false);
    }
    Game::new(b.libraries("Island", 8).prepare())
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    assert_recoverable(g.into());
}

/// Activate the Guildmage's token ability, paying with `lands`.
fn activate(g: &mut Game, lands: &[u32]) {
    Driver::action(
        g,
        Action::ActivateAbility {
            object: Driver::object(g, 0),
            ability: ActivatedAbilityIdentity::Printed { index: GOBLIN },
        },
    );
    Driver::pay(g, lands);
}

/// Pass priority, declare no attackers or blockers, until `done` holds at a
/// priority decision.
fn run_until(g: &mut Game, quantum: u64, done: impl Fn(&Game, &Decision<Rules>) -> bool) {
    for _ in 0..400 {
        let d = Driver::request(g, quantum);
        let answer = match d.reason {
            Reason::Priority if done(g, &d) => return,
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("did not reach the expected priority at {:?}", g.turn());
}

fn settled(g: &Game, _: &Decision<Rules>) -> bool {
    g.state.rules.stack.is_empty()
}

/// Seat 0 holds priority in turn `turn`'s end step with its trigger waiting.
fn end_step_trigger(turn: u64) -> impl Fn(&Game, &Decision<Rules>) -> bool {
    move |g, d| {
        g.state.rules.turn.number == turn
            && g.state.rules.turn.step == TurnStep::End
            && !g.state.rules.stack.is_empty()
            && d.player == P0
    }
}

/// Turn `turn`'s end step after its triggers resolved.
fn end_step_done(turn: u64) -> impl Fn(&Game, &Decision<Rules>) -> bool {
    move |g, _| {
        g.state.rules.turn.number == turn
            && g.state.rules.turn.step == TurnStep::End
            && g.state.rules.stack.is_empty()
    }
}

/// The battlefield tokens.
fn tokens(g: &Game) -> Vec<ObjectId> {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card))
        .map(|o| o.id)
        .collect()
}

/// The objects any committed event moved to exile.
fn exiled(g: &Game) -> Vec<ObjectId> {
    g.trace()
        .occurrences()
        .filter_map(|event| event.actual.movement.as_ref())
        .filter(|movement| movement.destination == Zone::Exile)
        .map(|movement| movement.previous)
        .collect()
}

fn sacrificed(g: &Game) -> Vec<(u64, PlayerId, ObjectId)> {
    g.trace()
        .occurrences()
        .filter_map(|event| match event.proposed {
            ProposedEvent::Sacrifice { player, object } => Some((event.id.batch, player, object)),
            _ => None,
        })
        .collect()
}

fn restore_rejection(g: &Game, edit: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut snapshot: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    edit(&mut snapshot["state"]);
    snapshot["state_sha256"] = mtg_contracts::digest(&snapshot["state"]).unwrap().into();
    Game::restore(g.prepared.as_ref().clone(), &snapshot.to_string())
        .err()
        .expect("forged capture restored")
}

/// Rakdos Guildmage, activated in the precombat main phase and again in
/// response to that token's end-step trigger. The first token is exiled at
/// this end step. The second was made during the end step, so "next" is the
/// following turn's end step (CR 603.7c), and the earlier trigger leaves this
/// same-source, same-recipe token alone (CR 400.7, 607.3).
#[test]
fn rakdos_guildmage_exiles_each_token_at_its_next_end_step() {
    for quantum in [1, u64::MAX] {
        let mut g = game(vec![lowered(RAKDOS_GUILDMAGE)], "Rakdos Guildmage", &[], 8);
        let turn = g.state.rules.turn.number;
        activate(&mut g, &[1, 2, 3, 4]);
        run_until(&mut g, quantum, settled);
        let [first] = tokens(&g)[..] else {
            panic!("expected one Goblin: {:?}", tokens(&g));
        };
        checked(&g);
        run_until(&mut g, quantum, end_step_trigger(turn));
        checked(&g);
        activate(&mut g, &[5, 6, 7, 8]);
        run_until(&mut g, quantum, settled);
        let [second] = tokens(&g)[..] else {
            panic!("expected only the second Goblin: {:?}", tokens(&g));
        };
        assert_ne!(second.card, first.card);
        assert_eq!(exiled(&g), [first]);
        checked(&g);
        run_until(&mut g, quantum, |g, _| {
            g.state.rules.turn.number == turn + 1 && g.state.rules.turn.step == TurnStep::End
        });
        assert_eq!(tokens(&g), [second]);
        checked(&g);
        run_until(&mut g, quantum, end_step_done(turn + 1));
        assert!(tokens(&g).is_empty());
        assert_eq!(exiled(&g), [first, second]);
        checked(&g);
    }
}

/// Under Doubling Season the creation makes two Goblins (CR 614.1, 614.16),
/// and "it" names both: each is exiled at the end step (CR 111.1, 607.3).
/// Validation rejects a capture that drops a member or names an object the
/// creation did not make.
#[test]
fn doubling_season_goblins_are_both_exiled() {
    for quantum in [1, u64::MAX] {
        let mut g = game(
            vec![lowered(RAKDOS_GUILDMAGE), lowered(DOUBLING_SEASON)],
            "Rakdos Guildmage",
            &[("Doubling Season", false)],
            4,
        );
        let turn = g.state.rules.turn.number;
        activate(&mut g, &[2, 3, 4, 5]);
        run_until(&mut g, quantum, settled);
        let goblins = tokens(&g);
        assert_eq!(goblins.len(), 2);
        checked(&g);
        forged_captures_are_rejected(&g, &goblins);
        run_until(&mut g, quantum, end_step_trigger(turn));
        checked(&g);
        run_until(&mut g, quantum, end_step_done(turn));
        assert!(tokens(&g).is_empty());
        let mut moved = exiled(&g);
        moved.sort();
        assert_eq!(moved, goblins);
        checked(&g);
    }
}

/// The capture is private state; reach it through the snapshot encoding.
fn forged_captures_are_rejected(g: &Game, goblins: &[ObjectId]) {
    let forge = |edit: &dyn Fn(&mut Vec<serde_json::Value>)| {
        restore_rejection(g, |state| {
            let rows = state["resolution_triggers"].as_object_mut().unwrap();
            assert_eq!(rows.len(), 1);
            let row = rows.values_mut().next().unwrap();
            let created = row["capture"]["created"].as_array_mut().unwrap();
            assert_eq!(created.len(), goblins.len());
            edit(created);
        })
    };
    let invariant = "resolution trigger created capture invariant";
    // One member of the creation alone: the other has the same source,
    // recipe and entry, so the capture is not the whole creation.
    assert_eq!(forge(&|created| drop(created.pop())), invariant);
    assert_eq!(forge(&Vec::clear), invariant);
    // A member the creation did not make: a Mountain.
    let mountain = serde_json::to_value(Driver::object(g, 2)).unwrap();
    assert_eq!(forge(&|created| created[1] = mountain.clone()), invariant);
    // The Guildmage itself, a nontoken.
    let source = serde_json::to_value(Driver::object(g, 0)).unwrap();
    assert_eq!(forge(&|created| created[0] = source.clone()), invariant);
}

/// CR 603.7c: two activations of the same permanent make distinct sets.
/// After cessation no current entry timestamp can separate their results.
#[test]
fn restore_rejects_a_swapped_creation_even_after_cessation() {
    for quantum in [1, u64::MAX] {
        let mut g = game(
            vec![lowered(RAKDOS_GUILDMAGE)],
            "Rakdos Guildmage",
            &[("Lightning Bolt", true), ("Lightning Bolt", true)],
            10,
        );
        activate(&mut g, &[3, 4, 5, 6]);
        run_until(&mut g, quantum, settled);
        activate(&mut g, &[7, 8, 9, 10]);
        run_until(&mut g, quantum, settled);
        let [first, second] = tokens(&g)[..] else {
            panic!("expected two Goblins")
        };
        let swap = |state: &mut serde_json::Value| {
            let rows = state["resolution_triggers"].as_object_mut().unwrap();
            assert_eq!(rows.len(), 2);
            for row in rows.values_mut() {
                let created = &mut row["capture"]["created"][0];
                let original: ObjectId = serde_json::from_value(created.clone()).unwrap();
                *created =
                    serde_json::to_value(if original == first { second } else { first }).unwrap();
            }
        };
        // Both members enter with the same timestamp in this invariant fixture.
        let mut tied = g.fork();
        let mut state = serde_json::to_value(&tied.state).unwrap();
        let time = "battlefield_entry_timestamp";
        state["objects"][second.card.0.to_string()][time] =
            state["objects"][first.card.0.to_string()][time].clone();
        tied.state = serde_json::from_value(state.clone()).unwrap();
        tied.validate_state().unwrap();
        assert_eq!(
            serde_json::to_value(tied.current(first).unwrap()).unwrap()[time],
            serde_json::to_value(tied.current(second).unwrap()).unwrap()[time]
        );
        swap(&mut state);
        tied.state = serde_json::from_value(state).unwrap();
        assert_eq!(
            tied.validate_state().unwrap_err(),
            "resolution trigger created capture invariant"
        );

        for (spell, land, token) in [(1, 11, first), (2, 12, second)] {
            Driver::cast(&mut g, CardId(spell));
            Driver::pick_object(&mut g, token);
            Driver::pay(&mut g, &[land]);
            run_until(&mut g, quantum, settled);
        }
        assert!(tokens(&g).is_empty());
        checked(&g);
        assert_eq!(
            restore_rejection(&g, swap),
            "resolution trigger created capture invariant"
        );
    }
}

/// A Goblin that dies before the end step is a new object (CR 400.7): the
/// trigger still resolves and exiles nothing.
#[test]
fn a_goblin_that_left_is_not_followed() {
    for quantum in [1, u64::MAX] {
        let mut g = game(
            vec![lowered(RAKDOS_GUILDMAGE)],
            "Rakdos Guildmage",
            &[("Lightning Bolt", true)],
            5,
        );
        let turn = g.state.rules.turn.number;
        activate(&mut g, &[2, 3, 4, 5]);
        run_until(&mut g, quantum, settled);
        let [goblin] = tokens(&g)[..] else {
            panic!("expected one Goblin");
        };
        Driver::cast(&mut g, CardId(1));
        Driver::pick_object(&mut g, goblin);
        Driver::pay(&mut g, &[6]);
        run_until(&mut g, quantum, settled);
        assert!(tokens(&g).is_empty());
        run_until(&mut g, quantum, end_step_trigger(turn));
        checked(&g);
        run_until(&mut g, quantum, end_step_done(turn));
        assert!(exiled(&g).is_empty());
        checked(&g);
    }
}

/// Daring Piracy's beginning-of-combat trigger makes a Pirate, which its
/// delayed trigger exiles at the end step: the triggered path (CR 603.7c).
#[test]
fn daring_piracy_exiles_its_pirate() {
    for quantum in [1, u64::MAX] {
        let mut g = game(vec![lowered(DARING_PIRACY)], "Daring Piracy", &[], 0);
        let turn = g.state.rules.turn.number;
        run_until(&mut g, quantum, |g, _| {
            !tokens(g).is_empty() && g.state.rules.stack.is_empty()
        });
        let [pirate] = tokens(&g)[..] else {
            panic!("expected one Pirate");
        };
        checked(&g);
        run_until(&mut g, quantum, end_step_trigger(turn));
        checked(&g);
        run_until(&mut g, quantum, end_step_done(turn));
        assert!(tokens(&g).is_empty());
        assert_eq!(exiled(&g), [pirate]);
        checked(&g);
    }
}

/// Tidal Wave creates the complete set, then its delayed ability sacrifices
/// the members its controller can still sacrifice (CR 603.7d, 701.21a).
#[test]
fn tidal_wave_sacrifices_its_controlled_walls_after_the_spell_leaves() {
    for quantum in [1, u64::MAX] {
        for steal in [false, true] {
            let mut g = Game::new(
                board(vec![
                    lowered(TIDAL_WAVE),
                    lowered(DOUBLING_SEASON),
                    lowered(CONTROL_MAGIC),
                ])
                .permanent_or_hand("Tidal Wave", 0, 0, true)
                .permanent_or_hand("Doubling Season", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Control Magic", 1, 1, true)
                .permanent_or_hand("Island", 1, 1, false)
                .permanent_or_hand("Island", 1, 1, false)
                .permanent_or_hand("Island", 1, 1, false)
                .permanent_or_hand("Island", 1, 1, false)
                .libraries("Island", 8)
                .prepare(),
            );
            let turn = g.turn().number + 1;
            run_until(&mut g, quantum, |g, d| {
                g.turn().number == turn
                    && g.turn().step == TurnStep::PrecombatMain
                    && d.player == P0
            });
            Driver::cast(&mut g, CardId(0));
            Driver::pay(&mut g, &[2, 3, 4]);
            run_until(&mut g, quantum, settled);
            let [first, second] = tokens(&g)[..] else {
                panic!("expected two Walls")
            };
            let spell = Driver::object(&g, 0);
            assert_eq!(g.zone(spell), Some(Zone::Graveyard { owner: P0 }));
            checked(&g);
            assert_eq!(
                restore_rejection(&g, |state| {
                    let row = state["resolution_triggers"]
                        .as_object_mut()
                        .unwrap()
                        .values_mut()
                        .next()
                        .unwrap();
                    row["creator_program"]["mode"] = 1.into();
                }),
                "missing resolution trigger creator program"
            );

            if steal {
                let p1 = PlayerId(1);
                run_until(&mut g, quantum, |_, decision| decision.player == p1);
                Driver::cast(&mut g, CardId(5));
                Driver::pick_object(&mut g, first);
                Driver::pay(&mut g, &[6, 7, 8, 9]);
                run_until(&mut g, quantum, settled);
                assert_eq!(g.current(first).unwrap().controller, p1);
            }
            run_until(&mut g, quantum, end_step_trigger(turn));
            let trigger = g.state.rules.stack.last().unwrap();
            assert_eq!(trigger.controller, P0);
            let source = trigger.source.unwrap();
            assert_eq!(source.card, spell.card);
            assert!(source.incarnation < spell.incarnation);
            checked(&g);
            run_until(&mut g, quantum, end_step_done(turn));
            let moves = sacrificed(&g);
            let batch = moves[0].0;
            if steal {
                assert_eq!(moves, [(batch, P0, second)]);
                assert_eq!(tokens(&g), [first]);
            } else {
                assert_eq!(moves, [(batch, P0, first), (batch, P0, second)]);
                assert!(tokens(&g).is_empty());
            }
            checked(&g);
        }
    }
}

/// The other printed creators use the same checked sacrifice as Tidal Wave.
#[test]
fn balduvian_dead_and_lagomos_sacrifice_their_tokens() {
    for quantum in [1, u64::MAX] {
        for (raw, name) in [
            (BALDUVIAN_DEAD, "Balduvian Dead"),
            (LAGOMOS, "Lagomos, Hand of Hatred"),
        ] {
            let creature_in_yard = Zone::Graveyard { owner: P0 };
            let mut g = Game::new(
                board(vec![lowered(raw)])
                    .permanent_or_hand(name, 0, 0, false)
                    .permanent_or_hand("Mountain", 0, 0, false)
                    .permanent_or_hand("Mountain", 0, 0, false)
                    .permanent_or_hand("Mountain", 0, 0, false)
                    .card("Grizzly Bears", 0, 0, creature_in_yard)
                    .libraries("Island", 8)
                    .prepare(),
            );
            let turn = g.turn().number;
            if name == "Balduvian Dead" {
                let object = Driver::object(&g, 0);
                Driver::action(
                    &mut g,
                    Action::ActivateAbility {
                        object,
                        ability: ActivatedAbilityIdentity::Printed { index: 0 },
                    },
                );
                Driver::pay(&mut g, &[1, 2, 3]);
                let bear = Driver::object(&g, 4);
                Driver::pick_object(&mut g, bear);
            }
            run_until(&mut g, quantum, |g, d| {
                settled(g, d) && !tokens(g).is_empty()
            });
            let [token] = tokens(&g)[..] else {
                panic!("expected one token")
            };
            checked(&g);
            run_until(&mut g, quantum, end_step_trigger(turn));
            run_until(&mut g, quantum, end_step_done(turn));
            assert!(tokens(&g).is_empty());
            let [(_, actor, object)] = sacrificed(&g)[..] else {
                panic!("expected one sacrifice")
            };
            assert_eq!((actor, object), (P0, token));
            checked(&g);
        }
    }
}

/// A noncreature artifact token is captured and sacrificed the same way (CR
/// 111.10a). "Synthetic Treasure Guildmage" is a test definition: Rakdos
/// Guildmage's frozen record whose token ability creates a Treasure, since
/// the printed cards in these witnesses all create creature tokens.
#[test]
fn a_treasure_token_is_captured_and_sacrificed() {
    use mtg_contracts::Instruction;
    use mtg_contracts::PredefinedToken;
    use mtg_contracts::kir::{Context, Node, PlayerExpr, SetExpr, TokenSpec, Verb};
    let mut guildmage = lowered(RAKDOS_GUILDMAGE);
    guildmage.oracle_id = "4c1b9e2a-6d3f-4e8a-9b07-2f5d8c1a3e64".into();
    guildmage.name = "Synthetic Treasure Guildmage".into();
    let Instruction::Kernel {
        node: Node::Do(Verb::CreateTokens { token, .. }),
        ..
    } = &mut guildmage.activated[GOBLIN as usize].program.instructions[0]
    else {
        panic!("Rakdos Guildmage's creation changed shape");
    };
    *token = TokenSpec::Predefined {
        kind: PredefinedToken::Treasure,
    };
    let Instruction::Kernel {
        node: Node::Delayed { program, .. },
        ..
    } = &mut guildmage.activated[GOBLIN as usize].program.instructions[1]
    else {
        panic!("expected a delayed Guildmage body");
    };
    let Instruction::Kernel { node, .. } = &mut program.instructions[0];
    *node = Node::Do(Verb::Sacrifice {
        player: PlayerExpr::you(Context::Triggered),
        count: None,
        what: SetExpr::Captured {},
        greatest_power: false,
    });
    guildmage.capabilities = guildmage.requirements();
    guildmage.validate().unwrap();
    mtg_contracts::kir::definition_tiers(&guildmage).unwrap();
    for quantum in [1, u64::MAX] {
        let mut g = game(
            vec![guildmage.clone()],
            "Synthetic Treasure Guildmage",
            &[],
            4,
        );
        let turn = g.state.rules.turn.number;
        activate(&mut g, &[1, 2, 3, 4]);
        run_until(&mut g, quantum, settled);
        let [treasure] = tokens(&g)[..] else {
            panic!("expected one Treasure");
        };
        let treasure_types = g.characteristics(treasure).unwrap();
        assert!(
            treasure_types.has_type(CardKind::Artifact),
            "{treasure_types:?}"
        );
        assert!(
            !treasure_types.has_type(CardKind::Creature),
            "{treasure_types:?}"
        );
        checked(&g);
        run_until(&mut g, quantum, end_step_trigger(turn));
        checked(&g);
        run_until(&mut g, quantum, end_step_done(turn));
        assert!(tokens(&g).is_empty());
        let [(_, actor, object)] = sacrificed(&g)[..] else {
            panic!("expected one sacrifice")
        };
        assert_eq!((actor, object), (P0, treasure));
        checked(&g);
    }
}

/// CR 603.7a, 609.3: the delayed ability still fires if the creation's
/// measured quantity was zero. Its proved capture is empty.
#[test]
fn an_empty_creation_registers_a_delayed_ability() {
    use mtg_contracts::Instruction;
    use mtg_contracts::kir::{Amount, Atom, Node, Pred, SetExpr, Verb};
    let mut spell = lowered(TIDAL_WAVE);
    let Instruction::Kernel {
        node: Node::Do(Verb::CreateTokens { count, .. }),
        ..
    } = &mut spell.spell.as_mut().unwrap().instructions[0]
    else {
        panic!("expected Tidal Wave to create tokens");
    };
    *count = Amount::Count {
        set: SetExpr::battlefield(Pred(vec![Atom::Type {
            kind: CardKind::Enchantment,
        }])),
    };
    spell.capabilities = spell.requirements();
    for quantum in [1, u64::MAX] {
        let mut g = Game::new(
            board(vec![spell.clone()])
                .permanent_or_hand("Tidal Wave", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .libraries("Island", 8)
                .prepare(),
        );
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3]);
        run_until(&mut g, quantum, settled);
        let turn = g.turn().number;
        assert!(tokens(&g).is_empty());
        checked(&g);
        run_until(&mut g, quantum, end_step_trigger(turn));
        checked(&g);
        run_until(&mut g, quantum, end_step_done(turn));
        assert!(sacrificed(&g).is_empty());
        checked(&g);
    }
}
