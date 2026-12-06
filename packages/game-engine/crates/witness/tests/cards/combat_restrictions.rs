//! CR 608.2b, 611.2a-c, 508.1c, 509.1b: a resolving combat restriction on
//! one announced creature with a printed qualifier. The qualifier is
//! rechecked as resolution starts; the restriction follows the target's
//! battlefield incarnation (CR 400.7) until cleanup (CR 514.2), and outlasts
//! its controller leaving the game (CR 800.4a ends only control effects).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{CombatProhibitionScope, CombatRequirement, Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const CARDS: [&str; 5] = [
    record!("2138533a-d33c-477a-9765-7369d1ec30b0"), // Tawnos's Wand
    record!("69e5df2f-be1f-4608-a90f-3e2f51e2fea4"), // Thassa, God of the Sea
    record!("6ac470a1-c2be-4971-a5ca-10bb189ebe4d"), // Frenzied Goblin
    record!("24472823-d33c-4d96-add1-233116f6f4f7"), // Wild Cantor
    record!("876ac6f6-74de-4666-84c6-83d81f054723"), // Celestial Colonnade
];

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in CARDS {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("combat-restriction witness did not lower: {result:?}")
        };
        definition.validate().unwrap();
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            Tiers::EXECUTES,
            "{}",
            definition.name
        );
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

/// Seat 0's turn at `step`. Each entry is (name, controller, in hand);
/// object ids follow the order, libraries come after.
fn game(seats: u8, step: TurnStep, cards: &[(&str, u8, bool)]) -> Game {
    let mut board = Board::new(catalog(), "cap26-combat-restrictions")
        .step(step)
        .seats(seats);
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    Game::with_trace(
        board.libraries("Island", 6).seed([26; 32]).prepare(),
        TraceMode::Detailed,
    )
}

/// Every step leaves a restorable, recoverable state.
fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// The stored combat restrictions: (restricted object, restriction).
fn restricted(g: &Game) -> Vec<(ObjectId, CombatRequirement)> {
    g.state
        .rules
        .effects
        .iter()
        .filter_map(|e| match &e.kind {
            ResolvedEffectKind::CombatProhibition {
                affects: CombatProhibitionScope::Target { target },
                restriction,
            } => Some((*target, *restriction)),
            _ => None,
        })
        .collect()
}

/// Pass priority, attack with `attackers` and declare no blocks until
/// `stop` accepts a decision, which is returned unanswered.
fn until(
    g: &mut Game,
    attackers: &[(ObjectId, PlayerId)],
    stop: impl Fn(&Game, &Decision<Rules>) -> bool,
) -> Decision<Rules> {
    for _ in 0..128 {
        let d = Driver::request(g, u64::MAX);
        if stop(g, &d) {
            return d;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(attackers.to_vec()),
            Reason::Blockers => d.block(vec![]),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("never stopped");
}

/// Until `seat` holds priority on an empty stack.
fn settled(g: &mut Game, seat: PlayerId) {
    until(g, &[], |g, d| {
        d.reason == Reason::Priority && d.player == seat && g.state.rules.stack.is_empty()
    });
    checked(g);
}

/// Activate `source`'s first printed ability at `target`, paying with
/// `lands`.
fn activate(g: &mut Game, source: ObjectId, target: ObjectId, lands: &[u32]) {
    Driver::action(
        g,
        Action::ActivateAbility {
            object: source,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let d = Driver::request(g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{:?}", d.reason);
    g.respond(d.player, d.id, d.targets(vec![target])).unwrap();
    Driver::pay(g, lands);
}

/// The defending player's blockers decision: `blocker` may not block
/// `attacker`, and no block is declared.
fn unblockable(g: &mut Game, attackers: &[(ObjectId, PlayerId)], blocker: ObjectId) {
    let d = until(g, attackers, |_, d| d.reason == Reason::Blockers);
    checked(g);
    let attacker = attackers[0].0;
    assert!(
        g.respond(d.player, d.id, d.block(vec![(blocker, attacker)]))
            .is_err()
    );
    g.respond(d.player, d.id, d.block(vec![])).unwrap();
}

/// Tawnos's Wand: "{2}, {T}: Target creature with power 2 or less can't be
/// blocked this turn." Cards: 0 the Wand, 1-2 Islands, 3 seat 0's Grizzly
/// Bears, 4 seat 1's Grizzly Bears. The Bears attack unblockably; the
/// restriction ends in cleanup.
#[test]
fn tawnos_wand_makes_a_small_creature_unblockable_this_turn() {
    let mut g = game(
        2,
        TurnStep::PrecombatMain,
        &[
            ("Tawnos's Wand", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 1, false),
        ],
    );
    let [wand, bears, blocker] = [0, 3, 4].map(|id| Driver::object(&g, id));
    activate(&mut g, wand, bears, &[1, 2]);
    settled(&mut g, P0);
    assert_eq!(restricted(&g), [(bears, CombatRequirement::CantBeBlocked)]);
    unblockable(&mut g, &[(bears, P1)], blocker);
    until(&mut g, &[(bears, P1)], |g, d| {
        d.reason == Reason::Priority && g.state.rules.active == Some(P1)
    });
    checked(&g);
    assert!(restricted(&g).is_empty());
}

/// Tawnos's Wand at seat 0's Bears; seat 1 answers with Giant Growth. The
/// Bears have power 5 as the ability resolves, so its only target is
/// illegal (CR 608.2b) and nothing is restricted: seat 1's Bears block.
/// Cards as above, then 5 Giant Growth in seat 1's hand and 6 its Forest.
#[test]
fn tawnos_wand_restricts_nothing_once_its_target_outgrows_the_filter() {
    let mut g = game(
        2,
        TurnStep::PrecombatMain,
        &[
            ("Tawnos's Wand", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 1, false),
            ("Giant Growth", 1, true),
            ("Forest", 1, false),
        ],
    );
    let [wand, bears, blocker] = [0, 3, 4].map(|id| Driver::object(&g, id));
    activate(&mut g, wand, bears, &[1, 2]);
    let d = until(&mut g, &[], |_, d| {
        d.reason == Reason::Priority && d.player == P1
    });
    let growth = Driver::object(&g, 5);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Action {
            action: Action::Cast { card: growth },
        })
        .unwrap(),
    )
    .unwrap();
    let d = Driver::request(&mut g, u64::MAX);
    g.respond(d.player, d.id, d.targets(vec![bears])).unwrap();
    Driver::pay(&mut g, &[6]);
    checked(&g);
    settled(&mut g, P0);
    let power = g.characteristics(bears).unwrap().power.unwrap();
    assert_eq!(power, Quantity::from(5));
    assert!(restricted(&g).is_empty());
    let d = until(&mut g, &[(bears, P1)], |_, d| d.reason == Reason::Blockers);
    g.respond(d.player, d.id, d.block(vec![(blocker, bears)]))
        .unwrap();
    checked(&g);
}

/// Frenzied Goblin: "Whenever this creature attacks, you may pay {R}. If you
/// do, target creature can't block this turn." Its target is Wild Cantor
/// ("Sacrifice this creature: Add one mana of any color."), which pays the
/// {R}. The target was legal as resolution began, but that incarnation has
/// left (CR 400.7), so nothing is restricted. Cards: 0 the Goblin, 1 Wild
/// Cantor, 2 seat 1's Grizzly Bears.
#[test]
fn frenzied_goblin_restricts_nothing_when_its_target_pays_the_cost() {
    let mut g = game(
        2,
        TurnStep::BeginningCombat,
        &[
            ("Frenzied Goblin", 0, false),
            ("Wild Cantor", 0, false),
            ("Grizzly Bears", 1, false),
        ],
    );
    let [goblin, cantor] = [0, 1].map(|id| Driver::object(&g, id));
    let d = until(&mut g, &[(goblin, P1)], |_, d| {
        matches!(d.reason, Reason::Targets { .. })
    });
    g.respond(d.player, d.id, d.targets(vec![cantor])).unwrap();
    let d = until(&mut g, &[(goblin, P1)], |_, d| {
        d.reason == Reason::OptionalEffect
    });
    checked(&g);
    let accept = d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap();
    g.respond(d.player, d.id, accept).unwrap();
    let d = Driver::request(&mut g, u64::MAX);
    g.respond(d.player, d.id, d.activate_mana(cantor)).unwrap();
    let d = Driver::request(&mut g, u64::MAX);
    assert!(
        matches!(d.reason, Reason::ManaColor { .. }),
        "{:?}",
        d.reason
    );
    let red = d.pick_one(&Candidate::Color { color: Color::R }).unwrap();
    g.respond(d.player, d.id, red).unwrap();
    Driver::pay(&mut g, &[]);
    // A completed payment keeps the sacrifice; an abandoned one would
    // return the Cantor (CR 601.2h, 605.3b).
    assert_eq!(g.zone(cantor), None);
    assert_eq!(
        g.zone(Driver::object(&g, 1)),
        Some(Zone::Graveyard { owner: P0 })
    );
    checked(&g);
    assert!(restricted(&g).is_empty());
    until(&mut g, &[(goblin, P1)], |g, d| {
        d.reason == Reason::Priority && g.state.rules.stack.is_empty()
    });
    checked(&g);
    assert!(restricted(&g).is_empty());
}

/// Thassa, God of the Sea (not a creature: devotion to blue is 1): "{1}{U}:
/// Target creature you control can't be blocked this turn." Its target is
/// Celestial Colonnade, a land that its own ability made a 4/4 flying
/// creature until end of turn; Storm Crow, which could block a flyer,
/// cannot block it. Cards: 0 Thassa, 1 Colonnade, 2-4 Islands, 5 Plains,
/// 6-8 Forests, 9 seat 1's Storm Crow.
#[test]
fn thassa_makes_an_animated_land_unblockable() {
    let mut g = game(
        2,
        TurnStep::PrecombatMain,
        &[
            ("Thassa, God of the Sea", 0, false),
            ("Celestial Colonnade", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Plains", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Storm Crow", 1, false),
        ],
    );
    let [thassa, colonnade, crow] = [0, 1, 9].map(|id| Driver::object(&g, id));
    assert!(
        !g.characteristics(thassa)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: colonnade,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[2, 5, 6, 7, 8]);
    settled(&mut g, P0);
    assert!(
        g.characteristics(colonnade)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    activate(&mut g, thassa, colonnade, &[3, 4]);
    settled(&mut g, P0);
    assert_eq!(
        restricted(&g),
        [(colonnade, CombatRequirement::CantBeBlocked)]
    );
    unblockable(&mut g, &[(colonnade, P1)], crow);
}

/// Three seats. Seat 1 activates Tawnos's Wand during seat 0's turn at
/// seat 0's Grizzly Bears, then concedes. The Wand leaves the game with it
/// (CR 800.4a), but the restriction is not a control effect and stays:
/// seat 2's Bears cannot block. It ends in cleanup. Cards: 0 seat 0's
/// Bears, 1 the Wand, 2-3 seat 1's Islands, 4 seat 2's Bears.
#[test]
fn a_restriction_outlasts_its_departed_controller_until_cleanup() {
    let mut g = game(
        3,
        TurnStep::PrecombatMain,
        &[
            ("Grizzly Bears", 0, false),
            ("Tawnos's Wand", 1, false),
            ("Island", 1, false),
            ("Island", 1, false),
            ("Grizzly Bears", 2, false),
        ],
    );
    let [bears, wand, blocker] = [0, 1, 4].map(|id| Driver::object(&g, id));
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!((d.reason.clone(), d.player), (Reason::Priority, P0));
    g.respond(d.player, d.id, mtg_witness::temporary::pass(&d))
        .unwrap();
    activate(&mut g, wand, bears, &[2, 3]);
    settled(&mut g, P0);
    assert_eq!(restricted(&g), [(bears, CombatRequirement::CantBeBlocked)]);
    g.concede(P1).unwrap();
    settled(&mut g, P0);
    assert_ne!(g.state.rules.players[1].status, PlayerStatus::Live);
    assert_eq!(g.zone(wand), None);
    assert_eq!(restricted(&g), [(bears, CombatRequirement::CantBeBlocked)]);
    unblockable(&mut g, &[(bears, P2)], blocker);
    until(&mut g, &[(bears, P2)], |g, d| {
        d.reason == Reason::Priority && g.state.rules.active == Some(P2)
    });
    checked(&g);
    assert!(restricted(&g).is_empty());
}
