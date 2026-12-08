//! CR 602.5, 605.1a, 101.2: a static rule that forbids activating the
//! activated abilities of the permanents it affects. The ban reads current
//! characteristics, control and attachment, covers granted and intrinsic
//! mana abilities, and applies on the battlefield only (CR 109.2).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{ActivationBan, Tiers, definition_tiers};
use mtg_core::mana_advice::{PaymentAdvice, payment_advice, plan_for};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// The rule sources and their consumers, each executable.
const RULES: [&str; 7] = [
    record!("2f83ca86-e23d-40f7-8085-6928d8cfef9b"), // Null Rod
    record!("10403a8c-2534-421e-8809-5fc019623452"), // Damping Matrix
    record!("88dadc31-dfac-41b3-bf2a-65fa89e3c16d"), // Linvala, Keeper of Silence
    record!("81728b98-8cf9-4734-a318-69184bb4d15c"), // Arrest
    record!("6225a704-430a-4f56-ad87-0e8d87f285f5"), // Cursed Totem
    record!("12c63a45-7eb2-4262-b571-3358182f5610"), // Stony Silence
    record!("f1266a1b-bae6-4ded-b4d5-7586a5b6c5d0"), // Clarion Conqueror
];

/// Neighbours that only need to lower.
const OTHERS: [&str; 7] = [
    record!("f4bdc551-c2eb-4a34-a3e3-b4a017c925af"), // Liquimetal Coating
    record!("09726c3d-f700-4bf4-a9e7-326fe41b0a4a"), // Skybox Ferry
    record!("be9d1346-4416-4ade-ae84-7a4121e0bd12"), // Dregscape Zombie
    record!("043f869d-b11c-4c0d-9591-2bf0df7bde55"), // Cryptolith Rite
    record!("9d08af23-9f4a-4097-9abc-3b17475ab744"), // Act of Treason
    record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a"), // Disenchant
    record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba"), // Jace Beleren
];

const P0: PlayerId = PlayerId(0);

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for (raw, executes) in RULES
        .iter()
        .map(|raw| (raw, true))
        .chain(OTHERS.iter().map(|raw| (raw, false)))
    {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("activation-ban witness did not lower: {result:?}")
        };
        definition.validate().unwrap();
        if executes {
            assert_eq!(
                definition_tiers(&definition).unwrap(),
                Tiers::EXECUTES,
                "{}",
                definition.name
            );
        }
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

/// Seat 0's main phase; each entry is (name, controller, in hand).
fn game(cards: &[(&str, u8, bool)]) -> Game {
    let mut board = Board::new(catalog(), "activation-bans").step(TurnStep::PrecombatMain);
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    Game::new(board.libraries("Island", 4).prepare())
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable_pending(g);
}

fn actions(g: &mut Game) -> Vec<Action<Rules>> {
    let d = Driver::request(g, u64::MAX);
    assert_eq!(d.reason, Reason::Priority);
    checked(g);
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

fn visible<'a>(o: &'a Observation, name: &str) -> Vec<&'a VisibleObject> {
    o.view
        .objects
        .iter()
        .filter(|object| {
            object.zone == Zone::Battlefield
                && object
                    .names
                    .as_ref()
                    .is_some_and(|names| names.iter().any(|n| n == name))
        })
        .collect()
}

fn pool(g: &Game) -> Vec<(Color, Quantity)> {
    g.state.rules.players[0]
        .mana
        .iter()
        .filter(|(_, n)| **n > Quantity::zero())
        .map(|(c, n)| (*c, n.clone()))
        .collect()
}

/// The planner's plan for `cost` from seat 0's view, as source names.
fn planned(g: &Game, generic: u64, colored: Vec<Color>) -> Option<Vec<String>> {
    let o = observe(g, P0);
    let cost = mtg_contracts::ManaCost {
        generic: Quantity::from_u64(generic),
        colored,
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

/// Cast a spell from hand at `target`, paying with untapped lands.
fn cast_at(g: &mut Game, card: u32, target: ObjectId) {
    Driver::cast(g, CardId(card));
    let r = Driver::request(g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![target])).unwrap();
    mtg_witness::equipped::pay_and_resolve(g, u64::MAX, vec![]);
    checked(g);
}

/// Null Rod: "Activated abilities of artifacts can't be activated." Sol Ring
/// is not offered at priority, is not a source while paying, and neither the
/// live payment advice nor the planner names it. A basic land is not an
/// artifact and keeps its intrinsic mana.
#[test]
fn null_rod_stops_an_artifacts_mana_by_hand_in_advice_and_in_the_planner() {
    for rod in [false, true] {
        let mut cards = vec![
            ("Grizzly Bears", 0, true),
            ("Sol Ring", 0, false),
            ("Forest", 0, false),
        ];
        if rod {
            cards.push(("Null Rod", 1, false));
        }
        let mut g = game(&cards);
        let (ring, forest) = (Driver::object(&g, 1), Driver::object(&g, 2));
        let offered = actions(&mut g);
        assert_eq!(offered.contains(&mana(ring)), !rod);
        assert!(offered.contains(&mana(forest)));
        let o = observe(&g, P0);
        assert_eq!(
            visible(&o, "Sol Ring")[0].activation_ban,
            rod.then_some(ActivationBan::All)
        );
        assert_eq!(visible(&o, "Forest")[0].activation_ban, None);
        let ring_plan = planned(&g, 2, vec![]);
        if rod {
            assert_eq!(ring_plan, None, "one Forest cannot pay {{2}}");
            assert_eq!(planned(&g, 1, vec![]), Some(vec!["Forest".into()]));
        } else {
            assert!(ring_plan.unwrap().iter().any(|name| name == "Sol Ring"));
        }

        // Paying for Grizzly Bears: Sol Ring is a source only without the Rod.
        Driver::cast(&mut g, CardId(0));
        let d = Driver::request(&mut g, u64::MAX);
        let Shape::Pay {
            step: PayStep::Produce { sources },
            ..
        } = &d.shape
        else {
            panic!("expected a payment, got {:?}", d.shape);
        };
        let offered_ring = d
            .index(&Candidate::Action { action: mana(ring) })
            .is_some_and(|i| sources.contains(&i));
        assert_eq!(offered_ring, !rod);
        checked(&g);
        let o = observe(&g, P0);
        let ring_handle = &visible(&o, "Sol Ring")[0].handle;
        match payment_advice(&g.prepared.catalog, &o) {
            Some(PaymentAdvice::Plan { activations, .. }) => {
                assert!(!rod, "Forest alone cannot pay {{1}}{{G}}");
                assert!(activations.iter().any(|step| &step.source == ring_handle));
            }
            None => assert!(rod),
            Some(other) => panic!("unexpected advice {other:?}"),
        }
    }
}

/// Damping Matrix: "Activated abilities of artifacts and creatures can't be
/// activated unless they're mana abilities." Llanowar Elves and Sol Ring
/// still make mana and the planner still uses them; Kamahl's and Icy
/// Manipulator's non-mana abilities are not offered. The Elves' mana
/// ability activates and adds {G}.
#[test]
fn damping_matrix_leaves_mana_abilities_and_stops_the_rest() {
    for matrix in [false, true] {
        let mut cards = vec![
            ("Llanowar Elves", 0, false),
            ("Kamahl, Pit Fighter", 0, false),
            ("Icy Manipulator", 0, false),
            ("Sol Ring", 0, false),
        ];
        if matrix {
            cards.push(("Damping Matrix", 1, false));
        }
        let mut g = game(&cards);
        let [elves, kamahl, icy, ring] = [0, 1, 2, 3].map(|i| Driver::object(&g, i));
        let offered = actions(&mut g);
        assert!(offered.contains(&mana(elves)));
        assert!(offered.contains(&mana(ring)));
        assert_eq!(offered.contains(&ability(kamahl, 0)), !matrix);
        assert_eq!(offered.contains(&ability(icy, 0)), !matrix);
        let o = observe(&g, P0);
        for name in ["Llanowar Elves", "Kamahl, Pit Fighter", "Sol Ring"] {
            assert_eq!(
                visible(&o, name)[0].activation_ban,
                matrix.then_some(ActivationBan::NonMana),
                "{name}"
            );
        }
        let mut plan = planned(&g, 2, vec![Color::G]).unwrap();
        plan.sort();
        assert_eq!(plan, ["Llanowar Elves", "Sol Ring"]);

        let answer = g.next_test_decision().activate_mana(elves);
        Driver::answer(&mut g, u64::MAX, answer);
        let d = Driver::request(&mut g, u64::MAX);
        assert_eq!(d.reason, Reason::Priority);
        assert_eq!(pool(&g), vec![(Color::G, 1.into())]);
        checked(&g);
    }
}

/// Clarion Conqueror: "Activated abilities of artifacts, creatures, and
/// planeswalkers can't be activated." Loyalty abilities are activated
/// abilities (CR 606.3), so neither of Jace Beleren's affordable loyalty
/// abilities is offered; Sol Ring's and Llanowar Elves' mana abilities are
/// forbidden too, and the planner finds no source left.
#[test]
fn clarion_conqueror_forbids_loyalty_and_mana_abilities() {
    for conqueror in [false, true] {
        let mut cards = vec![
            ("Jace Beleren", 0, true),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Sol Ring", 0, false),
            ("Llanowar Elves", 0, false),
        ];
        if conqueror {
            cards.push(("Clarion Conqueror", 1, false));
        }
        let mut g = game(&cards);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3]);
        while !g.state.rules.stack.is_empty() {
            Driver::pass(&mut g);
            Driver::request(&mut g, u64::MAX);
        }
        let [jace, ring, elves] = [0, 4, 5].map(|i| Driver::object(&g, i));
        let offered = actions(&mut g);
        for index in [0, 1] {
            assert_eq!(
                offered.contains(&ability(jace, index)),
                !conqueror,
                "Jace Beleren loyalty ability {index}"
            );
        }
        assert_eq!(offered.contains(&mana(ring)), !conqueror);
        assert_eq!(offered.contains(&mana(elves)), !conqueror);
        let o = observe(&g, P0);
        for name in ["Jace Beleren", "Sol Ring", "Llanowar Elves"] {
            assert_eq!(
                visible(&o, name)[0].activation_ban,
                conqueror.then_some(ActivationBan::All),
                "{name}"
            );
        }
        assert_eq!(planned(&g, 1, vec![]).is_some(), !conqueror);
    }
}

/// Arrest: "Enchanted creature can't attack or block, and its activated
/// abilities can't be activated." Its host's mana ability is forbidden and the
/// planner drops it; another Llanowar Elves is untouched.
#[test]
fn arrest_forbids_its_hosts_mana_ability() {
    let mut g = game(&[
        ("Arrest", 0, true),
        ("Llanowar Elves", 0, false),
        ("Llanowar Elves", 0, false),
        ("Plains", 0, false),
        ("Plains", 0, false),
        ("Plains", 0, false),
    ]);
    let (arrested, free) = (Driver::object(&g, 1), Driver::object(&g, 2));
    assert_eq!(
        planned(&g, 0, vec![Color::G, Color::G]).map(|plan| plan.len()),
        Some(2)
    );
    cast_at(&mut g, 0, arrested);
    let offered = actions(&mut g);
    assert!(!offered.contains(&mana(arrested)));
    assert!(offered.contains(&mana(free)));
    let o = observe(&g, P0);
    let mut bans: Vec<_> = visible(&o, "Llanowar Elves")
        .iter()
        .map(|elves| elves.activation_ban)
        .collect();
    bans.sort();
    assert_eq!(bans, [None, Some(ActivationBan::All)]);
    assert_eq!(
        planned(&g, 0, vec![Color::G]),
        Some(vec!["Llanowar Elves".into()])
    );
    assert_eq!(planned(&g, 0, vec![Color::G, Color::G]), None);
    assert_recoverable((&g).into());
}
