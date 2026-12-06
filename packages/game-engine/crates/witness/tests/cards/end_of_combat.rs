//! CR 500.5a, 511.2, 511.3, 506.4: an effect "until end of combat" lasts
//! through the end of combat step and ends with the combat phase, in the
//! same transition that removes every combatant. The checker admits the
//! bound only from a program that runs inside a combat phase (CR 506.1).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{KirError, Node, Until, Verb, definition_tiers};
use mtg_contracts::{ActivationWindow, Definition, Instruction, SpellProgram};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const MURK_DWELLERS: &str = record!("00358a89-2058-448b-a2fd-389f639ba2da");
const JADE_STATUE: &str = record!("96162b22-41e7-4559-aa1b-c18f42abcb52");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("end-of-combat witness did not lower: {result:?}")
    };
    definition.validate().unwrap();
    definition_tiers(&definition).unwrap();
    *definition
}

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for definition in [MURK_DWELLERS, JADE_STATUE].map(lowered) {
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    catalog
}

/// Seat 0's precombat main phase with two seats; each entry is (name,
/// controller) on the battlefield, object ids in order.
fn game(cards: &[(&str, u8)]) -> Game {
    let mut board = Board::new(catalog(), "cap35-end-of-combat")
        .step(TurnStep::PrecombatMain)
        .seats(2);
    for &(name, seat) in cards {
        board = board.permanent_or_hand(name, seat, seat, false);
    }
    Game::with_trace(
        board.libraries("Island", 8).seed([35; 32]).prepare(),
        TraceMode::Detailed,
    )
}

/// Every step leaves a restorable, recoverable state.
fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// Pass priority, declare `attackers` and no blockers until seat 0 holds
/// priority on an empty stack in `step`.
fn at(g: &mut Game, step: TurnStep, attackers: &[ObjectId]) {
    for _ in 0..256 {
        let d = Driver::request(g, u64::MAX);
        if d.reason == Reason::Priority
            && d.player == P0
            && g.state.rules.active == Some(P0)
            && g.state.rules.turn.step == step
            && g.state.rules.stack.is_empty()
        {
            checked(g);
            return;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(attackers.iter().map(|&a| (a, P1)).collect()),
            Reason::Blockers => d.block(vec![]),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("never reached {step:?}");
}

fn is_creature(g: &Game, object: ObjectId) -> bool {
    let c = g.characteristics(object).unwrap();
    c.kind == CardKind::Creature || c.additional_types.contains(&CardKind::Creature)
}

fn power(g: &Game, object: ObjectId) -> Option<Quantity> {
    g.characteristics(object).unwrap().power
}

fn less(life: &Quantity, damage: i64) -> Quantity {
    let mut life = life.clone();
    life.subtract(&damage.into());
    life
}

fn attacking(g: &Game, object: ObjectId) -> bool {
    g.state.rules.combat.iter().any(|a| a.attacker == object)
}

fn end_of_combat(g: &Game) -> Vec<EffectId> {
    g.state
        .rules
        .effects
        .iter()
        .filter(|e| e.duration.until == Until::EndOfCombat)
        .map(|e| e.id)
        .collect()
}

/// The one `Until` of `program`'s continuous effect, inside any sequence.
fn continuous_until(program: &SpellProgram) -> &Until {
    fn walk(node: &Node) -> Option<&Until> {
        match node {
            Node::Do(Verb::Continuous { until, .. }) => Some(until),
            Node::Seq(nodes) => nodes.iter().find_map(walk),
            _ => None,
        }
    }
    program
        .instructions
        .iter()
        .find_map(|Instruction::Kernel { node, .. }| walk(node))
        .unwrap()
}

/// Jade Statue's activation, paid with `lands`, then the stack resolves.
fn animate(g: &mut Game, statue: ObjectId, lands: &[u32], step: TurnStep) {
    Driver::action(
        g,
        Action::ActivateAbility {
            object: statue,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(g, lands);
    at(g, step, &[]);
}

/// Murk Dwellers' trigger (attacks and isn't blocked) and Jade Statue's
/// activation (only during combat) both lower to an effect until end of
/// combat; each producer runs only inside a combat phase.
#[test]
fn both_producers_lower_until_end_of_combat_inside_combat() {
    let dwellers = lowered(MURK_DWELLERS);
    let trigger = &dwellers.triggered[0];
    assert!(trigger.condition.only_in_combat());
    assert_eq!(continuous_until(&trigger.program), &Until::EndOfCombat);

    let statue = lowered(JADE_STATUE);
    let ability = &statue.activated[0];
    assert_eq!(
        ability.restriction.as_ref().unwrap().window,
        Some(ActivationWindow::Combat)
    );
    assert!(ability.only_in_combat());
    assert_eq!(continuous_until(&ability.program), &Until::EndOfCombat);
}

/// CR 506.1, 500.5a: the same activation with no combat window could make
/// the effect outside a combat phase, so it is refused by name. A synthetic
/// program from Jade Statue's lowered face.
#[test]
fn an_end_of_combat_effect_outside_combat_is_refused() {
    let mut statue = lowered(JADE_STATUE);
    statue.activated[0].restriction.as_mut().unwrap().window = None;
    assert_eq!(
        definition_tiers(&statue),
        Err(KirError::Unaudited(
            "end of combat outside a combat phase".into()
        ))
    );
}

/// CR 500.5a, 511.2: Murk Dwellers attacks and isn't blocked; it deals 4
/// and is still 4/2 in the end of combat step, then 2/2 in the postcombat
/// main phase. Cards: 0 Murk Dwellers.
#[test]
fn murk_dwellers_pump_lasts_through_the_end_of_combat_step() {
    let mut g = game(&[("Murk Dwellers", 0)]);
    let dwellers = Driver::object(&g, 0);
    let life = g.state.rules.players[1].life.clone();
    at(&mut g, TurnStep::CombatDamage, &[dwellers]);
    assert_eq!(power(&g, dwellers), Some(4.into()));
    assert_eq!(g.state.rules.players[1].life, less(&life, 4));
    at(&mut g, TurnStep::EndCombat, &[]);
    assert_eq!(power(&g, dwellers), Some(4.into()));
    assert_eq!(end_of_combat(&g).len(), 1);
    at(&mut g, TurnStep::PostcombatMain, &[]);
    assert_eq!(power(&g, dwellers), Some(2.into()));
    assert!(end_of_combat(&g).is_empty());
}

/// CR 506.1, 500.5a: Jade Statue animated in the beginning of combat step
/// with no attackers declared stays a 3/6 creature through the end of
/// combat step and is a noncreature artifact after it. Cards: 0 Jade
/// Statue, 1-2 Islands.
#[test]
fn jade_statue_stays_animated_through_a_combat_with_no_attackers() {
    let mut g = game(&[("Jade Statue", 0), ("Island", 0), ("Island", 0)]);
    let statue = Driver::object(&g, 0);
    at(&mut g, TurnStep::BeginningCombat, &[]);
    assert!(!is_creature(&g, statue));
    animate(&mut g, statue, &[1, 2], TurnStep::BeginningCombat);
    assert!(is_creature(&g, statue));
    assert_eq!(power(&g, statue), Some(3.into()));
    at(&mut g, TurnStep::EndCombat, &[]);
    assert!(is_creature(&g, statue));
    assert_eq!(power(&g, statue), Some(3.into()));
    at(&mut g, TurnStep::PostcombatMain, &[]);
    assert!(!is_creature(&g, statue));
    assert!(end_of_combat(&g).is_empty());
}

/// CR 511.3, 506.4, 500.5a: Jade Statue animated at the beginning of combat
/// attacks. In the end of combat step it is still an attacking creature;
/// the one transition out of that step removes it from combat and ends the
/// animation together. The invariant refuses the effect anywhere after the
/// combat phase. Cards: 0 Jade Statue, 1-2 Islands.
#[test]
fn jade_statue_leaves_combat_and_stops_being_a_creature_in_one_transition() {
    let mut g = game(&[("Jade Statue", 0), ("Island", 0), ("Island", 0)]);
    let statue = Driver::object(&g, 0);
    let life = g.state.rules.players[1].life.clone();
    at(&mut g, TurnStep::BeginningCombat, &[]);
    animate(&mut g, statue, &[1, 2], TurnStep::BeginningCombat);
    at(&mut g, TurnStep::EndCombat, &[statue]);
    assert_eq!(g.state.rules.players[1].life, less(&life, 3));
    assert!(is_creature(&g, statue));
    assert!(attacking(&g, statue));
    let ids = end_of_combat(&g);
    assert_eq!(ids.len(), 1);
    let effect = g.state.rules.effects[0].clone();
    assert_eq!(effect.id, ids[0]);
    let records = g.trace().records.len();

    at(&mut g, TurnStep::PostcombatMain, &[]);
    assert!(!is_creature(&g, statue));
    assert!(!attacking(&g, statue));
    assert!(g.state.rules.combat.is_empty());
    let transitions: Vec<_> = g
        .trace()
        .records
        .iter()
        .skip(records)
        .filter_map(|record| {
            let EvidenceRecord::Batch { batch } = &record.record else {
                return None;
            };
            batch.occurrences.iter().find_map(|occurrence| {
                let turn = occurrence.actual.turn.as_ref()?;
                (turn.previous.step == TurnStep::EndCombat)
                    .then(|| occurrence.actual.expired_effects.clone())
            })
        })
        .collect();
    assert_eq!(transitions, vec![ids]);

    // The effect cannot exist once the combat phase is over.
    let mut forged = g.fork();
    forged.state.rules.effects.push(effect);
    assert_eq!(
        forged.validate_state().unwrap_err().to_string(),
        "end of combat duration invariant"
    );
}
