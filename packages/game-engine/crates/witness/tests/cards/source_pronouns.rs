//! A pronoun the ability's account binds to its source ("put a +1/+1
//! counter on this creature and it gains flying") names the source's
//! incarnation, as an announced target would (CR 608.2c). An effect never
//! applies to a new object the source became (CR 400.7). A counter or an
//! untap reaches the source whatever its card types (CR 122.1, 701.26b), and
//! power and toughness apply only while it is a creature (CR 208.3). Each
//! board runs at quanta 1 and u64::MAX, and every resolved board is checked
//! for state validity, a snapshot round trip and journal recovery.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Change, Ref, SetExpr, Verb};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "Whenever you cast your second spell each turn, put a +1/+1 counter on
/// this creature and it gains flying until end of turn."
const INFERNAL_PET: &str = record!("831b7dad-ab5a-4980-a52d-65c5633d474a");
/// "Whenever this creature blocks or becomes blocked, target opponent gains
/// control of it. (This removes this creature from combat.)"
const GOBLIN_CADETS: &str = record!("32dc847a-d8e9-4bc5-aa73-dfe69ff330a2");
/// "At the beginning of your end step, if this creature didn't attack this
/// turn, put a +1/+1 counter on it."
const AIR_NOMAD_STUDENT: &str = record!("a468f6ab-c0a8-4295-8b01-7147d3f889b4");
/// "Whenever you cast an instant or sorcery spell, this creature gets +1/+1
/// until end of turn. Untap it."
const BLISTERCOIL_WEIRD: &str = record!("bf9b24e1-60d4-4739-808a-535336e191c2");
/// "Enchanted permanent is an enchantment and loses all other card types."
const ONE_WITH_THE_STARS: &str = record!("0ab43fc3-53ec-4686-873d-8dbeee2634f4");
/// "Destroy target artifact or enchantment."
const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
/// "Exile target creature you control, then return that card to the
/// battlefield under your control."
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
/// "At the beginning of combat on your turn, put a +1/+1 counter on target
/// creature you control. It gains lifelink until end of turn."
const ROSA: &str = record!("9c4fdd20-0396-40b7-8687-43b1035b6956");
/// "~ deals 3 damage to any target. If a creature is dealt damage this way,
/// it gets +5/+0 until end of turn."
const PROVOKE_THE_TROLLS: &str = record!("ac844303-487b-49e9-9170-02892153ca6a");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen source-pronoun witness failed: {result:?}");
    };
    *definition
}

fn game(records: &[&str], cards: &[(&str, u8, bool)]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        let definition = lowered(raw);
        if !catalog
            .definitions
            .iter()
            .any(|d| d.oracle_id == definition.oracle_id)
        {
            catalog.definitions.push(definition);
        }
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut b = Board::new(catalog, "cap17-source-pronouns-witness")
        .step(TurnStep::PrecombatMain)
        .seats(2);
    for &(name, seat, hand) in cards {
        b = b.permanent_or_hand(name, seat, seat, hand);
    }
    Game::with_trace(
        b.libraries("Island", 6).seed([17; 32]).prepare(),
        TraceMode::Detailed,
    )
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    let snapshot = g.snapshot().unwrap();
    let restored = Game::restore(g.prepared.as_ref().clone(), &snapshot).unwrap();
    assert_eq!(restored.snapshot().unwrap(), snapshot);
    assert_recoverable(g.into());
}

/// Answer every decision at `quantum` until `done`, attacking with
/// `attackers` once and blocking `attack` with `block` once.
fn drive(
    g: &mut Game,
    quantum: u64,
    attackers: &[(ObjectId, PlayerId)],
    block: &[(ObjectId, ObjectId)],
    mut done: impl FnMut(&Game) -> bool,
) {
    let (mut attacked, mut blocked) = (false, false);
    for _ in 0..80 {
        let d = Driver::request(g, quantum);
        if d.reason == Reason::Priority && done(g) {
            return;
        }
        let answer = match d.reason {
            Reason::Attackers if !attacked => {
                attacked = true;
                d.attack(attackers.to_vec())
            }
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers if !blocked => {
                blocked = true;
                d.block(block.to_vec())
            }
            Reason::Blockers => d.block(vec![]),
            Reason::Targets { .. } => d.pick_one(&Candidate::Player { player: P1 }).unwrap(),
            Reason::Priority => mtg_witness::temporary::pass(&d),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("condition not reached");
}

/// Pass priority at `quantum` until the stack is empty, then check.
fn resolve(g: &mut Game, quantum: u64) {
    drive(g, quantum, &[], &[], |g| g.state.rules.stack.is_empty());
    checked(g);
}

/// Cast `card` at `object`, paying with `lands`, and resolve it.
fn cast_at(g: &mut Game, card: u32, object: ObjectId, lands: &[u32], quantum: u64) {
    Driver::cast(g, CardId(card));
    Driver::pick_object(g, object);
    Driver::pay(g, lands);
    resolve(g, quantum);
}

/// Cast Lightning Bolt (`card`) at seat 1 with `land`.
fn bolt(g: &mut Game, card: u32, land: u32) {
    Driver::cast(g, CardId(card));
    let d = Driver::request(g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let answer = d.pick_one(&Candidate::Player { player: P1 }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    Driver::pay(g, &[land]);
}

fn flying(g: &Game, object: ObjectId) -> bool {
    g.current_keywords(object).contains(&KeywordAbility::Flying)
}

fn on_source(set: &SetExpr) -> bool {
    *set == SetExpr::source()
}

/// The pronoun bound to the source lowers to the source: a counter and a
/// keyword grant (Infernal Pet), a P/T change and an untap (Blistercoil
/// Weird), a control change (Goblin Cadets).
#[test]
fn the_source_pronoun_lowers_to_the_source() {
    let pet = lowered(INFERNAL_PET);
    assert!(super::has_verb(&pet, |verb| matches!(
        verb, Verb::PutCounters { on, .. } if on_source(on)
    )));
    assert!(super::has_verb(&pet, |verb| matches!(
        verb,
        Verb::Continuous { what, changes, .. }
            if on_source(what) && matches!(changes.as_slice(), [Change::AddKeywords { .. }])
    )));
    let weird = lowered(BLISTERCOIL_WEIRD);
    assert!(super::has_verb(&weird, |verb| matches!(
        verb, Verb::Untap { what } if on_source(what)
    )));
    let cadets = lowered(GOBLIN_CADETS);
    assert!(super::has_verb(&cadets, |verb| matches!(
        verb,
        Verb::Continuous { what, changes, .. }
            if on_source(what) && matches!(changes.as_slice(), [Change::Controller { .. }])
    )));
}

/// Negative neighbours. Rosa's "it" names the announced target, not Rosa,
/// so both steps keep the target slot. Provoke the Trolls' "it" is bound
/// to the spell, which is not a permanent (CR 110.1), and rejects at a
/// located code.
#[test]
fn other_pronouns_keep_their_referent() {
    let rosa = lowered(ROSA);
    let target = |set: &SetExpr| {
        matches!(
            set,
            SetExpr::One {
                object: Ref::Target { slot: 0 }
            }
        )
    };
    assert!(super::has_verb(&rosa, |verb| matches!(
        verb, Verb::PutCounters { on, .. } if target(on)
    )));
    assert!(super::has_verb(&rosa, |verb| matches!(
        verb, Verb::Continuous { what, .. } if target(what)
    )));
    assert!(!super::has_verb(&rosa, |verb| matches!(
        verb,
        Verb::PutCounters { on: what, .. } | Verb::Continuous { what, .. } if on_source(what)
    )));
    match mtg_witness::compile_pinned(PROVOKE_THE_TROLLS) {
        mtg_compiler::CompileResult::Unsupported { reason, .. } => {
            assert_eq!(reason, "operand:object:pronoun:spell_source");
        }
        other => panic!("expected the spell-source rejection: {other:?}"),
    }
}

/// Infernal Pet sees its controller's second spell: it gets the counter and
/// flying, and the flying ends in that turn's cleanup step (CR 514.2) while
/// the counter stays. When the Pet is flickered with Cloudshift in
/// response, the trigger's pronoun still names the Pet that left; the new
/// Pet gets neither (CR 400.7).
#[test]
fn infernal_pet_gains_flying_until_cleanup_and_never_its_new_object() {
    for quantum in [1, u64::MAX] {
        for flicker in [false, true] {
            let mut g = game(
                &[INFERNAL_PET, CLOUDSHIFT],
                &[
                    ("Infernal Pet", 0, false),
                    ("Lightning Bolt", 0, true),
                    ("Lightning Bolt", 0, true),
                    ("Cloudshift", 0, true),
                    ("Mountain", 0, false),
                    ("Mountain", 0, false),
                    ("Plains", 0, false),
                ],
            );
            let pet = Driver::object(&g, 0);
            bolt(&mut g, 1, 4);
            resolve(&mut g, quantum);
            bolt(&mut g, 2, 5);
            let d = Driver::request(&mut g, u64::MAX);
            assert_eq!((d.reason, d.player), (Reason::Priority, P0));
            assert_eq!(g.state.rules.stack.len(), 2, "the trigger is above Bolt");
            if flicker {
                cast_at(&mut g, 3, pet, &[6], quantum);
                let new = Driver::object(&g, 0);
                assert_ne!(new, pet);
                assert!(g.current(pet).is_err());
                assert_eq!(g.current(new).unwrap().plus_one_counters, 0.into());
                assert!(!flying(&g, new));
                continue;
            }
            resolve(&mut g, quantum);
            assert_eq!(g.current(pet).unwrap().plus_one_counters, 1.into());
            assert!(flying(&g, pet));
            let turn = g.state.rules.turn.number;
            drive(&mut g, quantum, &[], &[], |g| {
                g.state.rules.turn.number > turn
            });
            assert!(!flying(&g, pet));
            assert_eq!(g.current(pet).unwrap().plus_one_counters, 1.into());
            checked(&g);
        }
    }
}

/// Seat 0's Goblin Cadets attack and seat 1's Grizzly Bears block: seat 1
/// gains control of the Cadets, which leave combat (CR 506.4), so neither
/// creature is dealt combat damage.
#[test]
fn goblin_cadets_change_control_and_leave_combat() {
    for quantum in [1, u64::MAX] {
        let mut g = game(
            &[GOBLIN_CADETS],
            &[("Goblin Cadets", 0, false), ("Grizzly Bears", 1, false)],
        );
        let cadets = Driver::object(&g, 0);
        let bears = Driver::object(&g, 1);
        let mut left_combat = false;
        drive(&mut g, quantum, &[(cadets, P1)], &[(bears, cadets)], |g| {
            if g.state.rules.stack.is_empty() && g.current(cadets).unwrap().controller == P1 {
                left_combat |= !g
                    .state
                    .rules
                    .combat
                    .iter()
                    .any(|attack| attack.attacker == cadets);
            }
            g.state.rules.turn.step == TurnStep::PostcombatMain && g.state.rules.stack.is_empty()
        });
        assert!(left_combat);
        assert_eq!(g.current(cadets).unwrap().controller, P1);
        assert_eq!(g.current(cadets).unwrap().marked_damage, 0.into());
        assert_eq!(g.current(bears).unwrap().marked_damage, 0.into());
        checked(&g);
    }
}

/// Air Nomad Student is an enchantment under One with the Stars. At its
/// end step it gets the +1/+1 counter through "it" though it is not a
/// creature (CR 122.1), and has no power or toughness (CR 208.3). Once the
/// Aura is destroyed it is a creature again and the counter applies: 3/3.
#[test]
fn a_noncreature_source_gets_its_counter_through_the_pronoun() {
    for quantum in [1, u64::MAX] {
        let mut g = game(
            &[AIR_NOMAD_STUDENT, ONE_WITH_THE_STARS, DISENCHANT],
            &[
                ("Air Nomad Student", 0, false),
                ("One with the Stars", 0, true),
                ("Disenchant", 0, true),
                ("Island", 0, false),
                ("Island", 0, false),
                ("Island", 0, false),
                ("Island", 0, false),
                ("Plains", 0, false),
                ("Plains", 0, false),
            ],
        );
        let student = Driver::object(&g, 0);
        cast_at(&mut g, 1, student, &[3, 4, 5, 6], quantum);
        assert_eq!(
            g.characteristics(student).unwrap().kind,
            CardKind::Enchantment
        );
        drive(&mut g, quantum, &[], &[], |g| {
            g.state.rules.turn.step == TurnStep::End && g.state.rules.stack.is_empty()
        });
        let c = g.characteristics(student).unwrap();
        assert_eq!(g.current(student).unwrap().plus_one_counters, 1.into());
        assert!(!c.has_type(CardKind::Creature));
        assert_eq!((c.power, c.toughness), (None, None));
        checked(&g);
        let aura = Driver::object(&g, 1);
        cast_at(&mut g, 2, aura, &[7, 8], quantum);
        let c = g.characteristics(student).unwrap();
        assert!(c.has_type(CardKind::Creature));
        assert_eq!((c.power, c.toughness), (Some(3.into()), Some(3.into())));
    }
}

/// Blistercoil Weird attacks, then becomes an enchantment under One with
/// the Stars. Its controller casts Lightning Bolt: "untap it" untaps the
/// noncreature source (CR 701.26b), and its +1/+1 has no power or
/// toughness to change (CR 208.3).
#[test]
fn a_noncreature_source_is_untapped_through_the_pronoun() {
    for quantum in [1, u64::MAX] {
        let mut g = game(
            &[BLISTERCOIL_WEIRD, ONE_WITH_THE_STARS],
            &[
                ("Blistercoil Weird", 0, false),
                ("One with the Stars", 0, true),
                ("Lightning Bolt", 0, true),
                ("Island", 0, false),
                ("Island", 0, false),
                ("Island", 0, false),
                ("Island", 0, false),
                ("Mountain", 0, false),
            ],
        );
        let weird = Driver::object(&g, 0);
        drive(&mut g, quantum, &[(weird, P1)], &[], |g| {
            g.state.rules.turn.step == TurnStep::PostcombatMain && g.state.rules.stack.is_empty()
        });
        assert!(g.current(weird).unwrap().tapped);
        cast_at(&mut g, 1, weird, &[3, 4, 5, 6], quantum);
        bolt(&mut g, 2, 7);
        resolve(&mut g, quantum);
        assert!(!g.current(weird).unwrap().tapped);
        let c = g.characteristics(weird).unwrap();
        assert_eq!(c.kind, CardKind::Enchantment);
        assert_eq!((c.power, c.toughness), (None, None));
    }
}
