//! Frozen archive witnesses for pronoun antecedents and a spell's stack mana value.
//! CR 202.3e, 400.7, 603.2c, 603.10a, 608.2b-c, 608.2f, 608.2h.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::CounterKind;
use mtg_contracts::kir::{ExecutionTier, definition_tiers};
use mtg_core::testkit::*;

use mtg_witness::record;

const BOUNTEOUS_KIRIN: &str = record!("31d572b8-2c5e-4819-b2a6-e7ef90872d9e");
const SWALLOWING_PLAGUE: &str = record!("91cac048-90ca-41bc-9177-56c78453c4a2");
const SOMBERWALD_VIGILANTE: &str = record!("31c77036-8627-476a-996b-2a6b005c9e12");
const KOLAGHAN_ASPIRANT: &str = record!("334178f6-cf4b-4ea6-a24f-c7375d1b38de");
const QUAGMIRE_LAMPREY: &str = record!("f5b374d8-bf22-44f7-a18a-18c096a84640");
const GLOOM_SOWER: &str = record!("e5cc1492-c9cc-48f0-8c11-02ead883675c");

fn board(cards: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in cards {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("frozen antecedent witness failed: {result:?}");
        };
        assert!(
            definition_tiers(&definition)
                .unwrap()
                .admits(ExecutionTier::Executes)
        );
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::from_catalog(catalog, "r4-verb-operands")
}

/// Pass priority until the stack is empty, answering each target request
/// with `targets` and accepting each optional effect.
fn drive(game: &mut Game, mut targets: impl FnMut(&Decision<Rules>) -> Answer) {
    for _ in 0..64 {
        let request = Driver::request(game, 1);
        let answer = match &request.reason {
            Reason::Priority if game.state.rules.stack.is_empty() => {
                game.validate_state().unwrap();
                assert_recoverable((&*game).into());
                return;
            }
            Reason::Priority => default_answer(&request),
            Reason::Targets { .. } => targets(&request),
            Reason::OptionalEffect => request
                .pick_one(&Candidate::Flag { flag: Flag::Accept })
                .unwrap(),
            reason => panic!("unexpected decision {reason:?}"),
        };
        game.reply(&request, answer);
    }
    panic!("no empty-stack priority");
}

/// CR 601.2c, 608.2b, 608.2h: announce a creature you control, then use
/// both of its current stats if it is still a legal target on resolution.
#[test]
fn predators_rapport_reads_both_current_stats_of_its_declared_target() {
    let manifest = mtg_witness::CURRENT_MANIFEST;
    let raw = mtg_witness::record!("7121b877-d262-4627-acd8-a159f8a779b1");
    let result = mtg_witness::compile(manifest, raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen Predator's Rapport witness failed: {result:?}");
    };
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(*definition);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));

    for (response, mana, gain) in [("Giant Growth", "Forest", 10), ("Unsummon", "Island", 0)] {
        let prepared = Board::from_catalog(catalog.clone(), "r4-verb-operands")
            .hand(0, "Predator's Rapport")
            .battlefield_n(0, "Forest", 3)
            .battlefield(0, "Grizzly Bears")
            .battlefield(1, "Grizzly Bears")
            .hand(0, response)
            .battlefield(0, mana)
            .libraries("Forest", 4)
            .prepare();
        let mut game = Game::with_trace(prepared, TraceMode::Detailed);
        let target = game.obj(4);
        let mut expected = game.life(0);
        expected.add(&gain.into());
        Driver::cast(&mut game, CardId(0));
        let decision = Driver::request(&mut game, 1);
        assert_eq!(decision.candidates, [Candidate::Object { object: target }]);
        Driver::pick_object(&mut game, target);
        Driver::pay(&mut game, &[1, 2, 3]);
        Driver::cast(&mut game, CardId(6));
        Driver::pick_object(&mut game, target);
        Driver::pay(&mut game, &[7]);
        drive(&mut game, |request| {
            panic!("unexpected target choice: {request:?}")
        });
        assert_eq!(game.life(0), expected, "response: {response}");
    }
}

/// "Whenever you cast a Spirit or Arcane spell, you may gain life equal to
/// that spell's mana value": Swallowing Plague with X = 2 is mana value 4,
/// and then gains its own 2 life as it kills the targeted Grizzly Bears.
#[test]
fn bounteous_kirin_gains_the_arcane_spells_mana_value_with_x() {
    let prepared = board(&[BOUNTEOUS_KIRIN, SWALLOWING_PLAGUE])
        .battlefield(0, "Bounteous Kirin")
        .hand(0, "Swallowing Plague")
        .battlefield_n(0, "Swamp", 4)
        .battlefield(1, "Grizzly Bears")
        .libraries("Swamp", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    let bears = game.obj(6);
    let before = game.life(0);
    Driver::cast(&mut game, CardId(1));
    let x = game.req();
    assert_eq!(x.reason, Reason::AnnounceX);
    game.reply(&x, Answer::Number { value: 2.into() });
    let plague = game.req();
    let answer = plague.entity_targets(vec![TargetEntity::Object { object: bears }]);
    game.reply(&plague, answer);
    Driver::pay(&mut game, &[2, 3, 4, 5]);
    drive(&mut game, |request| {
        panic!("unexpected targets {request:?}")
    });
    assert!(game.current(bears).is_err());
    let mut expected = before;
    expected.add(&6.into());
    assert_eq!(game.life(0), expected);
}

/// Attack with `attacker` and have `blocker` block it, then resolve the
/// declare-blockers triggers to an empty stack.
fn attack_into_block(game: &mut Game, attacker: ObjectId, blocker: ObjectId) {
    let mut declared = false;
    for _ in 0..128 {
        let request = game.req();
        if declared
            && request.reason == Reason::Priority
            && game.state.rules.stack.is_empty()
            && game.state.rules.pending_triggers.is_empty()
        {
            assert_eq!(game.state.rules.turn.step, TurnStep::DeclareBlockers);
            game.validate_state().unwrap();
            return;
        }
        let answer = match &request.reason {
            Reason::Priority => default_answer(&request),
            Reason::Attackers => request.attack(vec![(attacker, PlayerId(1))]),
            Reason::Blockers => {
                declared = true;
                request.block(vec![(blocker, attacker)])
            }
            reason => panic!("unexpected decision {reason:?}"),
        };
        game.reply(&request, answer);
    }
    panic!("the block never resolved");
}

/// "Whenever this creature becomes blocked by a creature, this creature
/// deals 1 damage to that creature" / "put a -1/-1 counter on that
/// creature" / "that creature's controller loses 2 life and you gain 2
/// life": "that creature" is the blocking Grizzly Bears (CR 509.3d,
/// 608.2c), never the attacker the trigger is printed on.
#[test]
fn becomes_blocked_by_a_creature_binds_the_blocker() {
    for (raw, name) in [
        (SOMBERWALD_VIGILANTE, "Somberwald Vigilante"),
        (KOLAGHAN_ASPIRANT, "Kolaghan Aspirant"),
        (QUAGMIRE_LAMPREY, "Quagmire Lamprey"),
        (GLOOM_SOWER, "Gloom Sower"),
    ] {
        let prepared = board(&[raw])
            .step(TurnStep::BeginningCombat)
            .battlefield(0, name)
            .battlefield(1, "Grizzly Bears")
            .libraries("Plains", 4)
            .prepare();
        let mut game = Game::with_trace(prepared, TraceMode::Detailed);
        let (attacker, bears) = (game.obj(0), game.obj(1));
        let before = [game.life(0), game.life(1)];
        attack_into_block(&mut game, attacker, bears);
        let blocker = game.current(bears).unwrap();
        let own = game.current(attacker).unwrap();
        let minus_one = CounterKind::MinusOneMinusOne;
        // (blocker damage, blocker -1/-1 counters, life change of each seat)
        let (damage, counters, drain) = match name {
            "Quagmire Lamprey" => (0, 1, 0),
            "Gloom Sower" => (0, 0, 2),
            _ => (1, 0, 0),
        };
        assert_eq!(blocker.marked_damage, damage.into(), "{name}");
        assert_eq!(blocker.counter_count(&minus_one), counters.into(), "{name}");
        assert_eq!(own.marked_damage, 0.into(), "{name}");
        assert_eq!(own.counter_count(&minus_one), 0.into(), "{name}");
        let [mine, theirs] = before;
        assert_eq!(game.life(0), plus(&mine, drain), "{name}");
        assert_eq!(game.life(1), plus(&theirs, -drain), "{name}");
        assert_recoverable((&game).into());
    }
}
