//! CR 701.35a: detain is two rule changes on one announced permanent until
//! its controller's next turn: it can't attack or block (CR 508.1a, 509.1a)
//! and its activated abilities can't be activated (CR 602.5), mana and
//! loyalty abilities included (CR 605.1a, 606.2). Both follow the
//! battlefield incarnation the target names (CR 400.7), whoever controls it,
//! and end as the detaining player's next turn begins, or would have begun
//! once they have left the game (CR 800.4m).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{
    ActivationBan, CombatProhibitionScope, CombatRequirement, Tiers, Until, definition_tiers,
};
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

fn printed(index: u32) -> ActivatedAbilityIdentity<ObjectId, mtg_core::EffectKey> {
    ActivatedAbilityIdentity::Printed { index }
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
