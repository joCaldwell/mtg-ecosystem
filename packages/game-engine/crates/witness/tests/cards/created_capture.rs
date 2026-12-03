//! S3-D D4: "Create a token. Exile it at the beginning of the next end
//! step." The delayed trigger captures every token the immediately preceding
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
//! - A forged capture member is rejected when the state is validated.
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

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
        let mut state = serde_json::to_value(&g.state).unwrap();
        let mut found = 0;
        visit(&mut state, &mut |value| {
            if let Some(created) = value
                .get_mut("capture")
                .and_then(|capture| capture.get_mut("created"))
                .and_then(serde_json::Value::as_array_mut)
            {
                edit(created);
                found += 1;
            }
        });
        assert_eq!(found, 1);
        let mut branch = g.fork();
        branch.state = serde_json::from_value(state).unwrap();
        branch.validate_state().unwrap_err()
    };
    let invariant = "resolution trigger created capture invariant";
    let forge = |edit: &dyn Fn(&mut Vec<serde_json::Value>)| {
        forge(&|created: &mut Vec<serde_json::Value>| {
            assert_eq!(created.len(), goblins.len());
            edit(created);
        })
    };
    // One member of the creation alone: the other has the same source,
    // recipe and entry, so the capture is not the whole creation.
    assert_eq!(forge(&|created| drop(created.pop())), invariant);
    // A member the creation did not make: a Mountain.
    let mountain = serde_json::to_value(Driver::object(g, 2)).unwrap();
    assert_eq!(forge(&|created| created[1] = mountain.clone()), invariant);
    // The Guildmage itself, a nontoken.
    let source = serde_json::to_value(Driver::object(g, 0)).unwrap();
    assert_eq!(forge(&|created| created[0] = source.clone()), invariant);
}

fn visit(value: &mut serde_json::Value, f: &mut dyn FnMut(&mut serde_json::Value)) {
    f(value);
    match value {
        serde_json::Value::Array(items) => items.iter_mut().for_each(|v| visit(v, f)),
        serde_json::Value::Object(map) => map.values_mut().for_each(|v| visit(v, f)),
        _ => {}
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

/// A noncreature artifact token is captured and exiled the same way (CR
/// 111.10a). "Synthetic Treasure Guildmage" is a test definition: Rakdos
/// Guildmage's frozen record whose token ability creates a Treasure, since
/// no pinned card pairs a noncreature token with this delayed exile.
#[test]
fn a_treasure_token_is_captured_and_exiled() {
    use mtg_contracts::Instruction;
    use mtg_contracts::PredefinedToken;
    use mtg_contracts::kir::{Node, TokenSpec, Verb};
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
        assert_eq!(exiled(&g), [treasure]);
        checked(&g);
    }
}
