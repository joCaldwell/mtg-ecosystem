//! CR 701.35a: detain is two rule changes on one announced permanent until
//! its controller's next turn: it can't attack or block (CR 508.1a, 509.1a)
//! and its activated abilities can't be activated (CR 602.5), mana and
//! loyalty abilities included (CR 605.1a, 606.2). Both follow the
//! battlefield incarnation the target names (CR 400.7), whoever controls it,
//! and end as the detaining player's next turn begins, or would have begun
//! once they have left the game (CR 800.4m).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::Instruction;
use mtg_contracts::kir::{
    ActivationBan, ActivationProhibition, CombatProhibitionScope, CombatRequirement,
    InstallableRule, Node, Ref, Tiers, Until, Verb, definition_tiers,
};
use mtg_core::mana_advice::plan_for;
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// The detain producers and their neighbours, each executable.
const CARDS: [&str; 9] = [
    record!("3f2a27a1-f9cf-4dac-a248-5c6af4de3722"), // Azorius Arrester
    record!("191ec087-7817-4c56-b2d5-66de5c663536"), // Lyev Skyknight
    record!("ace64875-ca4b-45c7-8b46-29ef2f2629dd"), // Lyev Decree
    record!("dfcf9f38-eb26-4033-b7c0-45ed29417aa5"), // Martial Law
    record!("8f0179fe-6d7d-49cc-ab06-d3b402c6fc8d"), // Living Lands
    record!("9d08af23-9f4a-4097-9abc-3b17475ab744"), // Act of Treason
    record!("6879f5ce-7a1b-4606-bad1-885779b0d456"), // Cloudshift
    record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba"), // Jace Beleren
    record!("51092634-308e-4779-aa51-182715dbc734"), // March of the Machines
];

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in CARDS {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("detain witness did not lower: {result:?}")
        };
        definition.validate().unwrap();
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            Tiers::EXECUTES,
            "{}",
            definition.name
        );
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

/// Seat 0's turn at `step`. Each entry is (name, controller, in hand);
/// object ids follow the order, libraries come after.
fn game(step: TurnStep, cards: &[(&str, u8, bool)]) -> Game {
    let mut board = Board::new(catalog(), "cap26-detain").step(step);
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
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

/// The stored detain halves: (combat-restricted objects, banned objects).
fn detained(g: &Game) -> (Vec<ObjectId>, Vec<ObjectId>) {
    let mut combat = vec![];
    let mut banned = vec![];
    for e in &g.state.rules.effects {
        match &e.kind {
            ResolvedEffectKind::CombatProhibition {
                affects: CombatProhibitionScope::Target { target },
                restriction: CombatRequirement::CantAttackOrBlock,
            } => {
                assert_eq!(e.duration.until, Until::ControllerNextTurn);
                combat.push(*target);
            }
            ResolvedEffectKind::ActivationProhibition {
                target,
                abilities: ActivationBan::All,
            } => {
                assert_eq!(e.duration.until, Until::ControllerNextTurn);
                banned.push(*target);
            }
            _ => {}
        }
    }
    (combat, banned)
}

/// Both halves on exactly `objects`.
fn assert_detained(g: &Game, objects: &[ObjectId]) {
    assert_eq!(detained(g), (objects.to_vec(), objects.to_vec()));
}

/// Pass priority, answer targets with `targets`, attack with `attackers`
/// and declare no blocks until `stop` accepts a decision, which is
/// returned unanswered.
fn until(
    g: &mut Game,
    targets: &[ObjectId],
    attackers: &[(ObjectId, PlayerId)],
    stop: impl Fn(&Game, &Decision<Rules>) -> bool,
) -> Decision<Rules> {
    for _ in 0..256 {
        let d = Driver::request(g, u64::MAX);
        if stop(g, &d) {
            return d;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Targets { .. } => d.targets(targets.to_vec()),
            Reason::Attackers => d.attack(attackers.to_vec()),
            Reason::Blockers => d.block(vec![]),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("never stopped");
}

/// Until `seat` holds priority on an empty stack in `seat`'s main phase.
fn main_phase(g: &mut Game, targets: &[ObjectId], seat: PlayerId) {
    until(g, targets, &[], |g, d| {
        d.reason == Reason::Priority
            && d.player == seat
            && g.state.rules.active == Some(seat)
            && g.state.rules.turn.step == TurnStep::PrecombatMain
            && g.state.rules.stack.is_empty()
    });
    checked(g);
}

/// Until priority in live `seat`'s end step.
fn end_step(g: &mut Game, seat: PlayerId) {
    until(g, &[], &[], |g, d| {
        d.reason == Reason::Priority
            && g.state.rules.active == Some(seat)
            && g.state.rules.turn.step == TurnStep::End
    });
    checked(g);
}

/// Until the stack is empty and `seat` holds priority.
fn settled(g: &mut Game, targets: &[ObjectId], seat: PlayerId) {
    until(g, targets, &[], |g, d| {
        d.reason == Reason::Priority && d.player == seat && g.state.rules.stack.is_empty()
    });
    checked(g);
}

/// The actions offered to the player holding priority.
fn actions(g: &mut Game) -> Vec<Action<Rules>> {
    let d = Driver::request(g, u64::MAX);
    assert_eq!(d.reason, Reason::Priority);
    d.candidates
        .into_iter()
        .filter_map(|c| match c {
            Candidate::Action { action } => Some(action),
            _ => None,
        })
        .collect()
}

fn mana(object: ObjectId) -> Action<Rules> {
    Action::ActivateMana { object }
}

fn ability(object: ObjectId, index: u32) -> Action<Rules> {
    Action::ActivateAbility {
        object,
        ability: ActivatedAbilityIdentity::Printed { index },
    }
}

fn observe(g: &Game, seat: PlayerId) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(o)) = g.observe(seat, Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    o
}

/// For `seat`: the published ban on each battlefield `name`, and how many
/// visible detain bans until a turn name one of them now.
fn published(g: &Game, seat: PlayerId, name: &str) -> (Vec<Option<ActivationBan>>, usize) {
    let o = observe(g, seat);
    let objects: Vec<_> = o
        .view
        .objects
        .iter()
        .filter(|object| {
            object.zone == Zone::Battlefield
                && object
                    .names
                    .as_ref()
                    .is_some_and(|names| names.iter().any(|n| n == name))
        })
        .collect();
    let effects = o
        .view
        .effects
        .iter()
        .filter(|e| {
            matches!(e, VisibleEffect::ActivationProhibition {
                target,
                abilities: ActivationBan::All,
                duration: VisibleDuration::UntilTurnOf { .. },
                ..
            } if objects.iter().any(|object| target.current.as_ref() == Some(&object.handle)))
        })
        .count();
    (objects.iter().map(|o| o.activation_ban).collect(), effects)
}

/// Whether `object` has an attacker slot in an attackers decision.
fn may_attack(d: &Decision<Rules>, object: ObjectId) -> bool {
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("expected an attackers pick, got {:?}", d.shape);
    };
    let subject = d.index(&Candidate::Object { object });
    subject.is_some() && slots.iter().any(|slot| slot.subject == subject)
}

/// Seat `seat`'s attackers decision: none of `banned` may attack, each of
/// `free` may, and no attack is declared.
fn declare(g: &mut Game, seat: PlayerId, banned: &[ObjectId], free: &[ObjectId]) {
    let d = until(g, &[], &[], |g, d| {
        d.reason == Reason::Attackers && g.state.rules.active == Some(seat)
    });
    checked(g);
    for &object in banned {
        assert!(
            !may_attack(&d, object),
            "{object:?} may attack while detained"
        );
    }
    for &object in free {
        assert!(may_attack(&d, object), "{object:?} may not attack");
    }
    g.respond(d.player, d.id, d.attack(vec![])).unwrap();
}

/// Cast `card` from hand at `targets`, paying with `lands`.
fn cast_at(g: &mut Game, card: u32, targets: Vec<ObjectId>, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    let d = Driver::request(g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{:?}", d.reason);
    // A counted occurrence is one slot holding every pick (CR 115.1d).
    let answer = match &d.shape {
        Shape::Pick { slots, .. } if slots.len() == 1 && targets.len() > 1 => Answer::Pick {
            picks: vec![
                targets
                    .iter()
                    .map(|object| d.index(&Candidate::Object { object: *object }).unwrap())
                    .collect(),
            ],
        },
        _ => d.targets(targets),
    };
    g.respond(d.player, d.id, answer).unwrap();
    Driver::pay(g, lands);
}

/// The holder of priority passes.
fn pass(g: &mut Game) {
    let d = Driver::request(g, u64::MAX);
    assert_eq!(d.reason, Reason::Priority);
    g.respond(d.player, d.id, mtg_witness::temporary::pass(&d))
        .unwrap();
}

fn printed(index: u32) -> ActivatedAbilityIdentity<ObjectId> {
    ActivatedAbilityIdentity::Printed { index }
}

/// Seat `seat`'s mana plan for {`generic`}, as source names.
fn planned(g: &Game, seat: PlayerId, generic: u64) -> Option<Vec<String>> {
    let o = observe(g, seat);
    let cost = mtg_contracts::ManaCost {
        generic: Quantity::from_u64(generic),
        colored: vec![],
    };
    let plan = plan_for(&g.prepared.catalog, &o.view, &cost, None)?;
    Some(
        plan.iter()
            .map(|step| {
                o.view
                    .objects
                    .iter()
                    .find(|object| object.handle == step.source)
                    .and_then(|object| object.names.as_ref()?.first().cloned())
                    .unwrap()
            })
            .collect(),
    )
}

/// Each detain producer lowers to two top-level instructions on one target
/// slot, both until its controller's next turn; "up to two" lowers to one
/// such pair per slot, in runs of one leaf per member. "Detain each" is a captured set and stays rejected.
#[test]
fn detain_lowers_to_a_combat_restriction_and_an_activation_ban_per_slot() {
    let slots = |raw: &str| -> Vec<(u32, &'static str)> {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("did not lower: {result:?}")
        };
        let instructions = definition
            .spell
            .iter()
            .map(|spell| spell.instructions.clone())
            .chain(
                definition
                    .triggered
                    .iter()
                    .map(|t| t.program.instructions.clone()),
            )
            .find(|instructions| {
                instructions.iter().any(|i| {
                    matches!(
                        i,
                        Instruction::Kernel {
                            node: Node::Do(Verb::RestrictCombat { .. }),
                            ..
                        }
                    )
                })
            })
            .expect("a detain program");
        instructions
            .iter()
            .filter_map(|i| match *i {
                Instruction::Kernel {
                    node:
                        Node::Do(Verb::RestrictCombat {
                            affects:
                                CombatProhibitionScope::Target {
                                    target: Ref::Target { slot },
                                },
                            restriction: CombatRequirement::CantAttackOrBlock,
                            until: Until::ControllerNextTurn,
                        }),
                    ..
                } => Some((slot, "combat")),
                Instruction::Kernel {
                    node:
                        Node::Do(Verb::InstallRule {
                            rule:
                                InstallableRule::Activation(ActivationProhibition {
                                    affects: Ref::Target { slot },
                                    abilities: ActivationBan::All,
                                }),
                            until: Until::ControllerNextTurn,
                        }),
                    ..
                } => Some((slot, "ban")),
                _ => None,
            })
            .collect()
    };
    assert_eq!(slots(CARDS[0]), [(0, "combat"), (0, "ban")]);
    assert_eq!(slots(CARDS[1]), [(0, "combat"), (0, "ban")]);
    assert_eq!(
        slots(CARDS[2]),
        [(0, "combat"), (1, "combat"), (0, "ban"), (1, "ban")]
    );
    assert!(matches!(
        mtg_witness::compile_pinned(record!("55df6fa3-3d24-46d5-b325-099336c3f0fd")),
        mtg_compiler::CompileResult::Unsupported { .. }
    ));
}

/// W1. Azorius Arrester detains seat 1's Seeker of Skybreak. Seat 0 then
/// takes it with Act of Treason (CR 701.35a, "that permanent"): it has
/// haste yet can't attack, and its ability is neither offered nor
/// accepted. Through seat 1's turn it still can't attack or activate while
/// Llanowar Elves can; both halves stand at seats 1, 2 and 3's end steps
/// and are gone as seat 0's next turn begins. Cards: 0 Arrester, 1 Act of Treason, 2-3
/// Plains, 4-6 Mountains, 7 seat 0's Bears, 8 Seeker, 9 Elves.
#[test]
fn azorius_arrester_detains_until_its_controllers_next_turn_under_any_controller() {
    let mut g = game(
        TurnStep::PrecombatMain,
        &[
            ("Azorius Arrester", 0, true),
            ("Act of Treason", 0, true),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Grizzly Bears", 0, false),
            ("Seeker of Skybreak", 1, false),
            ("Llanowar Elves", 1, false),
        ],
    );
    let [bears, seeker, elves] = [7, 8, 9].map(|id| Driver::object(&g, id));
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[2, 3]);
    settled(&mut g, &[seeker], P0);
    assert_detained(&g, &[seeker]);
    for seat in [P0, P1] {
        assert_eq!(
            published(&g, seat, "Seeker of Skybreak"),
            (vec![Some(ActivationBan::All)], 1)
        );
        assert_eq!(published(&g, seat, "Llanowar Elves"), (vec![None], 0));
    }

    cast_at(&mut g, 1, vec![seeker], &[4, 5, 6]);
    settled(&mut g, &[], P0);
    assert_eq!(g.current(seeker).unwrap().controller, P0);
    assert_detained(&g, &[seeker]);
    assert!(!actions(&mut g).contains(&ability(seeker, 0)));
    assert!(g.validate_activation(P0, seeker, printed(0)).is_err());
    declare(&mut g, P0, &[seeker], &[bears]);

    main_phase(&mut g, &[], P1);
    assert_eq!(g.current(seeker).unwrap().controller, P1);
    let offered = actions(&mut g);
    assert!(!offered.contains(&ability(seeker, 0)));
    assert!(offered.contains(&mana(elves)));
    assert!(g.validate_activation(P1, seeker, printed(0)).is_err());
    declare(&mut g, P1, &[seeker], &[elves]);
    for seat in [P1, P2, P3] {
        end_step(&mut g, seat);
        assert_detained(&g, &[seeker]);
    }

    until(&mut g, &[], &[], |g, d| {
        d.reason == Reason::Priority && g.state.rules.active == Some(P0)
    });
    checked(&g);
    assert_detained(&g, &[]);
    assert_eq!(published(&g, P1, "Seeker of Skybreak"), (vec![None], 0));
    assert!(g.validate_activation(P1, seeker, printed(0)).is_ok());
}

/// W2 and W6 (mana). Lyev Skyknight detains seat 1's Sol Ring, a
/// noncreature artifact. In seat 1's turn its mana ability is not offered,
/// a direct activation is rejected, the planner leaves it out, and paying
/// for March of the Machines offers it as no source (CR 602.5, 605.1a).
/// Once March makes it a 1/1 artifact creature, it can't attack either
/// (CR 611.2c: the rule reads it as it is now). Cards: 0 Skyknight, 1
/// Plains, 2-3 Islands, 4 Sol Ring, 5 March, 6-9 seat 1's Islands, 10 seat
/// 1's Bears.
#[test]
fn lyev_skyknight_detains_an_artifact_that_later_animates() {
    let mut g = game(
        TurnStep::PrecombatMain,
        &[
            ("Lyev Skyknight", 0, true),
            ("Plains", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Sol Ring", 1, false),
            ("March of the Machines", 1, true),
            ("Island", 1, false),
            ("Island", 1, false),
            ("Island", 1, false),
            ("Island", 1, false),
            ("Grizzly Bears", 1, false),
        ],
    );
    let [ring, bears] = [4, 10].map(|id| Driver::object(&g, id));
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    settled(&mut g, &[ring], P0);
    assert_detained(&g, &[ring]);

    main_phase(&mut g, &[], P1);
    assert!(!actions(&mut g).contains(&mana(ring)));
    assert!(g.validate_mana_activation(P1, ring).is_err());
    assert_eq!(
        published(&g, P1, "Sol Ring"),
        (vec![Some(ActivationBan::All)], 1)
    );
    let plan = planned(&g, P1, 4).expect("four Islands pay {4}");
    assert!(!plan.iter().any(|name| name == "Sol Ring"), "{plan:?}");
    assert_eq!(planned(&g, P1, 5), None, "Sol Ring makes no mana");

    Driver::cast(&mut g, CardId(5));
    let d = Driver::request(&mut g, u64::MAX);
    let Shape::Pay {
        step: PayStep::Produce { sources },
        ..
    } = &d.shape
    else {
        panic!("expected a payment, got {:?}", d.shape);
    };
    assert!(
        !d.index(&Candidate::Action { action: mana(ring) })
            .is_some_and(|i| sources.contains(&i))
    );
    Driver::pay(&mut g, &[6, 7, 8, 9]);
    settled(&mut g, &[], P1);
    assert!(
        g.characteristics(ring)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    assert_detained(&g, &[ring]);
    declare(&mut g, P1, &[ring], &[bears]);
}

/// W3. Lyev Decree at seat 1's Seeker of Skybreak and Llanowar Elves; seat
/// 1 answers by flickering the Seeker with Cloudshift. Its slot is illegal
/// at resolution (CR 608.2b, 400.7), so only the Elves get either half. In
/// seat 1's turn the returned Seeker may attack and activate while the
/// Elves can do neither. Cards: 0 Decree, 1-2 Plains, 3 Seeker, 4 Elves, 5
/// Cloudshift, 6 seat 1's Plains, 7 seat 1's Bears.
#[test]
fn lyev_decree_detains_only_its_legal_slot() {
    let mut g = game(
        TurnStep::PrecombatMain,
        &[
            ("Lyev Decree", 0, true),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Seeker of Skybreak", 1, false),
            ("Llanowar Elves", 1, false),
            ("Cloudshift", 1, true),
            ("Plains", 1, false),
            ("Grizzly Bears", 1, false),
        ],
    );
    let [seeker, elves, bears] = [3, 4, 7].map(|id| Driver::object(&g, id));
    cast_at(&mut g, 0, vec![seeker, elves], &[1, 2]);
    pass(&mut g);
    cast_at(&mut g, 5, vec![seeker], &[6]);
    settled(&mut g, &[], P0);
    let returned = Driver::object(&g, 3);
    assert_ne!(returned, seeker);
    assert_detained(&g, &[elves]);

    main_phase(&mut g, &[], P1);
    let offered = actions(&mut g);
    assert!(offered.contains(&ability(returned, 0)));
    assert!(!offered.contains(&mana(elves)));
    assert!(g.validate_mana_activation(P1, elves).is_err());
    declare(&mut g, P1, &[elves], &[returned, bears]);
}

/// W4. Seat 0's Arrester detains seat 1's Seeker; seat 0 concedes in seat
/// 1's turn. The detain is not a control effect (CR 800.4a), so both halves
/// stand through seats 1, 2 and 3's end steps and
/// end where seat 0's next turn would have begun (CR 800.4m): as seat 1's
/// next turn begins. Cards: 0 Arrester, 1-2 Plains, 3 Seeker, 4 seat 1's
/// Bears.
#[test]
fn a_detain_ends_where_its_departed_controllers_turn_would_have_begun() {
    let mut g = game(
        TurnStep::PrecombatMain,
        &[
            ("Azorius Arrester", 0, true),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Seeker of Skybreak", 1, false),
            ("Grizzly Bears", 1, false),
        ],
    );
    let [seeker, bears] = [3, 4].map(|id| Driver::object(&g, id));
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    settled(&mut g, &[seeker], P0);
    assert_detained(&g, &[seeker]);
    main_phase(&mut g, &[], P1);
    g.concede(P0).unwrap();
    checked(&g);
    assert_detained(&g, &[seeker]);
    declare(&mut g, P1, &[seeker], &[bears]);
    assert_ne!(g.state.rules.players[0].status, PlayerStatus::Live);
    for seat in [P1, P2, P3] {
        end_step(&mut g, seat);
        assert_detained(&g, &[seeker]);
    }
    main_phase(&mut g, &[], P1);
    assert_detained(&g, &[]);
    assert!(g.validate_activation(P1, seeker, printed(0)).is_ok());
}

/// W4, own-turn variant. Martial Law detains seat 1's Seeker in seat 0's
/// upkeep, and seat 0 concedes in that same upkeep. Its next turn would
/// have begun only after seat 3's turn, so the detain lasts a full cycle
/// and ends as seat 1's second turn begins (CR 800.4m). Cards: 0 Martial
/// Law, 1 Seeker, 2 seat 1's Bears.
#[test]
fn a_detain_from_a_controller_who_leaves_in_their_own_turn_lasts_a_full_cycle() {
    let mut g = game(
        TurnStep::Untap,
        &[
            ("Martial Law", 0, false),
            ("Seeker of Skybreak", 1, false),
            ("Grizzly Bears", 1, false),
        ],
    );
    let [seeker, bears] = [1, 2].map(|id| Driver::object(&g, id));
    // The upkeep trigger resolves (CR 503.1a); seat 0 still holds priority
    // in its own upkeep.
    until(&mut g, &[seeker], &[], |g, d| {
        d.reason == Reason::Priority
            && g.state.rules.turn.step == TurnStep::Upkeep
            && g.state.rules.stack.is_empty()
            && !detained(g).0.is_empty()
    });
    checked(&g);
    assert_eq!(g.state.rules.active, Some(P0));
    assert_detained(&g, &[seeker]);
    g.concede(P0).unwrap();
    checked(&g);
    main_phase(&mut g, &[], P1);
    assert_ne!(g.state.rules.players[0].status, PlayerStatus::Live);
    assert_detained(&g, &[seeker]);
    declare(&mut g, P1, &[seeker], &[bears]);
    for seat in [P1, P2, P3] {
        end_step(&mut g, seat);
        assert_detained(&g, &[seeker]);
    }
    main_phase(&mut g, &[], P1);
    assert_detained(&g, &[]);
}

/// W5. After the detain resolves, seat 1 flickers its Seeker with
/// Cloudshift. The returned object is new (CR 400.7): in seat 1's turn it
/// may attack and activate, though the stored halves still name the old
/// incarnation until they expire. Cards: 0 Arrester, 1-2 Plains, 3 Seeker,
/// 4 Cloudshift, 5 seat 1's Plains.
#[test]
fn a_flickered_permanent_returns_free_of_its_detain() {
    let mut g = game(
        TurnStep::PrecombatMain,
        &[
            ("Azorius Arrester", 0, true),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Seeker of Skybreak", 1, false),
            ("Cloudshift", 1, true),
            ("Plains", 1, false),
        ],
    );
    let seeker = Driver::object(&g, 3);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    settled(&mut g, &[seeker], P0);
    assert_detained(&g, &[seeker]);
    pass(&mut g);
    cast_at(&mut g, 4, vec![seeker], &[5]);
    settled(&mut g, &[], P0);
    let returned = Driver::object(&g, 3);
    assert_ne!(returned, seeker);
    assert_detained(&g, &[seeker]);
    assert_eq!(published(&g, P1, "Seeker of Skybreak"), (vec![None], 0));

    main_phase(&mut g, &[], P1);
    assert!(actions(&mut g).contains(&ability(returned, 0)));
    declare(&mut g, P1, &[], &[returned]);
}

/// W6 (intrinsic mana). Under seat 0's Living Lands, seat 1's Forest is a
/// 1/1 creature, and Azorius Arrester detains it. Its intrinsic "{T}: Add
/// {G}" is a mana ability of the land (CR 305.6), so in seat 1's turn it is
/// neither offered nor accepted, the planner can't use it, and the Forest
/// can't attack. Cards: 0 Arrester, 1-2 Plains, 3 Living Lands, 4 seat 1's
/// Forest, 5 seat 1's Bears.
#[test]
fn a_detained_creature_land_makes_no_mana() {
    let mut g = game(
        TurnStep::PrecombatMain,
        &[
            ("Azorius Arrester", 0, true),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Living Lands", 0, false),
            ("Forest", 1, false),
            ("Grizzly Bears", 1, false),
        ],
    );
    let [forest, bears] = [4, 5].map(|id| Driver::object(&g, id));
    assert!(
        g.characteristics(forest)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    settled(&mut g, &[forest], P0);
    assert_detained(&g, &[forest]);
    main_phase(&mut g, &[], P1);
    assert!(!actions(&mut g).contains(&mana(forest)));
    assert!(g.validate_mana_activation(P1, forest).is_err());
    assert_eq!(planned(&g, P1, 1), None);
    declare(&mut g, P1, &[forest], &[bears]);
}

/// W7. Lyev Skyknight detains seat 1's Jace Beleren: in seat 1's main
/// phase no loyalty ability is offered or accepted (CR 606.2, 602.5).
/// Cards: 0 Skyknight, 1 Plains, 2-3 Islands, 4 Jace.
#[test]
fn a_detained_planeswalker_offers_no_loyalty_ability() {
    let mut g = game(
        TurnStep::PrecombatMain,
        &[
            ("Lyev Skyknight", 0, true),
            ("Plains", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Jace Beleren", 1, false),
        ],
    );
    let jace = Driver::object(&g, 4);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    settled(&mut g, &[jace], P0);
    assert_detained(&g, &[jace]);
    main_phase(&mut g, &[], P1);
    let offered = actions(&mut g);
    for index in 0..3 {
        assert!(!offered.contains(&ability(jace, index)), "loyalty {index}");
    }
    assert!(g.validate_activation(P1, jace, printed(0)).is_err());
    main_phase(&mut g, &[], P0);
    assert_detained(&g, &[]);
}
