//! CR 602.5, 101.2: a rule that forbids players to begin to activate
//! abilities. Grand Abolisher's "During your turn, your opponents can't ...
//! activate abilities of artifacts, creatures, or enchantments" is a static
//! rule over permanents by their current types (CR 109.2), mana abilities
//! included (CR 605.1a): no list offers a banned source, a payment neither
//! offers nor plans one, and a forged activation is refused. Abeyance's
//! "that player can't activate abilities that aren't mana abilities" is the
//! same rule installed for one player until end of turn (CR 611.2c, 514.2),
//! in every zone, loyalty abilities included. An ability already on the
//! stack, a triggered ability and a special action are untouched (CR 602.5,
//! 603.2, 116.2b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{ActivationBan, Atom, PlayerAction, Pred, Tiers, definition_tiers};
use mtg_core::mana_advice::plan_for;
use mtg_core::testkit::*;
use mtg_witness::equipped::pay_to_priority;
use std::sync::OnceLock;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// The rule sources, each executable.
const RULES: [&str; 4] = [
    record!("c749f23c-40c0-4159-b84c-a70cbb062c14"), // Grand Abolisher
    record!("6300de53-6e71-4f0e-87e1-b0acd25c59a8"), // Abeyance
    record!("503094aa-6f8f-42c1-ad5a-9305934e5f0c"), // Myrel, Shield of Argive
    record!("0c4bc9ea-a5fd-4f44-96a1-5448eee228c4"), // Collector Ouphe
];

/// Neighbours that only need to lower.
const OTHERS: [&str; 7] = [
    record!("3617c4ec-dc70-4fa8-94f3-fbc48abcaeea"), // Indatha Crystal
    record!("1ff62220-be95-4901-b8d8-812b9a1a1b0a"), // Greed
    record!("f4bdc551-c2eb-4a34-a3e3-b4a017c925af"), // Liquimetal Coating
    record!("be9d1346-4416-4ade-ae84-7a4121e0bd12"), // Dregscape Zombie
    record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba"), // Jace Beleren
    record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894"), // Thelonite Hermit
    record!("b1544f21-7e98-461b-aed5-e748b0168c52"), // Swords to Plowshares
];

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);

fn catalog() -> Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG
        .get_or_init(|| {
            let mut catalog = FixtureCatalog::Witness.get().clone();
            for (raw, rule) in RULES
                .iter()
                .map(|raw| (raw, true))
                .chain(OTHERS.iter().map(|raw| (raw, false)))
            {
                let result = mtg_witness::compile_pinned(raw);
                let mtg_compiler::CompileResult::Lowered { definition } = result else {
                    panic!("player activation-ban witness did not lower: {result:?}")
                };
                definition.validate().unwrap();
                if rule {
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
        })
        .clone()
}

#[derive(Clone, Copy)]
enum At {
    Hand,
    Battlefield,
    Graveyard,
}
use At::*;

/// Seat 0's main phase in a four-seat game. Each entry is (name,
/// controller, where); object ids follow the order.
fn game(cards: &[(&str, u8, At)]) -> Game {
    let mut board = Board::new(catalog(), "player-activation-bans").step(TurnStep::PrecombatMain);
    for &(name, seat, at) in cards {
        board = match at {
            Hand => board.permanent_or_hand(name, seat, seat, true),
            Battlefield => board.permanent_or_hand(name, seat, seat, false),
            Graveyard => board.card(
                name,
                seat,
                seat,
                Zone::Graveyard {
                    owner: PlayerId(seat),
                },
            ),
        };
    }
    let mut g = Game::with_trace(board.libraries("Island", 8).prepare(), TraceMode::Detailed);
    Driver::request(&mut g, u64::MAX);
    checked(&g);
    g
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable_pending(g);
}

/// The next priority decision, which belongs to `seat`.
fn priority(g: &mut Game, seat: PlayerId) -> Decision<Rules> {
    let d = Driver::request(g, u64::MAX);
    assert_eq!((d.reason.clone(), d.player), (Reason::Priority, seat));
    d
}

/// The actions `seat`'s priority offers. Each one offered can be picked.
fn actions(g: &mut Game, seat: PlayerId) -> Vec<Action<Rules>> {
    let d = priority(g, seat);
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

fn printed(index: u32) -> ActivatedAbilityIdentity<ObjectId> {
    ActivatedAbilityIdentity::Printed { index }
}

fn ability(object: ObjectId, index: u32) -> Action<Rules> {
    Action::ActivateAbility {
        object,
        ability: printed(index),
    }
}

/// Cycling from hand: Indatha Crystal's only activated ability that is not
/// a mana ability.
fn cycling(crystal: ObjectId) -> Action<Rules> {
    ability(crystal, 0)
}

fn player(player: PlayerId) -> TargetEntity {
    TargetEntity::Player { player }
}

fn observe(g: &Game, seat: PlayerId) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(o)) = g.observe(seat, Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    o
}

/// The published ban on each battlefield `name` that `controller`
/// controls, read by `viewer`.
fn published(
    g: &Game,
    viewer: PlayerId,
    name: &str,
    controller: PlayerId,
) -> Vec<Option<ActivationBan>> {
    observe(g, viewer)
        .view
        .objects
        .iter()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && o.controller == controller
                && o.names
                    .as_ref()
                    .is_some_and(|names| names.iter().any(|n| n == name))
        })
        .map(|o| o.activation_ban)
        .collect()
}

/// Each seat's player rules, read by seat 0.
fn restrictions(g: &Game) -> Vec<Vec<PlayerAction>> {
    observe(g, P0)
        .view
        .players
        .iter()
        .map(|p| p.restrictions.clone())
        .collect()
}

/// The planner's plan for `generic` from `seat`'s view, as source names.
fn planned(g: &Game, seat: PlayerId, generic: u64) -> Option<Vec<String>> {
    let o = observe(g, seat);
    let cost = mtg_contracts::ManaCost {
        generic: Quantity::from_u64(generic),
        colored: vec![],
    };
    let plan = plan_for(&g.prepared.catalog, &o.view, &cost, None)?;
    let mut names: Vec<String> = plan
        .iter()
        .map(|step| {
            o.view
                .objects
                .iter()
                .find(|object| object.handle == step.source)
                .and_then(|object| object.names.as_ref()?.first().cloned())
                .unwrap()
        })
        .collect();
    names.sort();
    Some(names)
}

/// The sources a payment decision offers.
fn payment_sources(d: &Decision<Rules>) -> Vec<ObjectId> {
    let Shape::Pay {
        step: PayStep::Produce { sources },
        ..
    } = &d.shape
    else {
        panic!("expected a payment, got {:?}", d.shape);
    };
    sources
        .iter()
        .filter_map(|&i| match &d.candidates[i as usize] {
            Candidate::Action {
                action: Action::ActivateMana { object },
            } => Some(*object),
            _ => None,
        })
        .collect()
}

/// Pass priority, declaring no attackers or blockers, until `holder` holds
/// priority on an empty stack in `owner`'s `step`.
fn at(g: &mut Game, holder: PlayerId, owner: PlayerId, step: TurnStep) {
    for _ in 0..512 {
        let d = Driver::request(g, u64::MAX);
        if d.reason == Reason::Priority
            && d.player == holder
            && g.state.rules.turn_owner == owner
            && g.state.rules.turn.step == step
            && g.state.rules.stack.is_empty()
        {
            checked(g);
            return;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("never reached {owner:?} {step:?}");
}

/// Pass priority until the stack is empty.
fn settle(g: &mut Game) {
    for _ in 0..64 {
        let d = Driver::request(g, u64::MAX);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if g.state.rules.stack.is_empty() {
            checked(g);
            return;
        }
        Driver::pass(g);
    }
    panic!("the stack never emptied");
}

fn abolisher_ban() -> PlayerAction {
    let of = |kind| Pred(vec![Atom::Type { kind }]);
    PlayerAction::Activate {
        abilities: ActivationBan::All,
        sources: Some(Pred(vec![Atom::AnyOf {
            alternatives: vec![
                of(CardKind::Artifact),
                of(CardKind::Creature),
                of(CardKind::Enchantment),
            ],
        }])),
    }
}

fn abolisher_rules() -> Vec<PlayerAction> {
    vec![
        PlayerAction::Cast {
            spells: Pred(vec![]),
        },
        abolisher_ban(),
    ]
}

const ABEYANCE_BAN: PlayerAction = PlayerAction::Activate {
    abilities: ActivationBan::NonMana,
    sources: None,
};

/// Grand Abolisher, in seat 0's turn. Seat 0 activates freely, its own Sol
/// Ring and Liquimetal Coating included; the Coating makes seat 1's first
/// Forest an artifact. Seat 1 is then offered neither Sol Ring's nor
/// Llanowar Elves' mana ability, nor Greed's or Kamahl's ability, nor the
/// coated Forest's intrinsic mana ability (CR 305.6), and each forged
/// activation is refused. It is offered its other Forest, its Swamp, and
/// cycling Indatha Crystal from hand: an artifact card in hand is not an
/// artifact permanent (CR 109.2). Paying for the cycling offers only the two
/// lands, and the planner plans from them alone. Each seat sees the rule on seats 1 to 3, and the ban
/// on seat 1's permanents only. The planner leaves Sol Ring out. Swords to
/// Plowshares exiles Grand Abolisher, and the ban ends at once.
#[test]
fn grand_abolisher_stops_opponents_activating_in_your_turn() {
    let mut g = game(&[
        ("Grand Abolisher", 0, Battlefield),
        ("Sol Ring", 0, Battlefield),
        ("Liquimetal Coating", 0, Battlefield),
        ("Swords to Plowshares", 0, Hand),
        ("Plains", 0, Battlefield),
        ("Sol Ring", 1, Battlefield),
        ("Llanowar Elves", 1, Battlefield),
        ("Greed", 1, Battlefield),
        ("Kamahl, Pit Fighter", 1, Battlefield),
        ("Forest", 1, Battlefield),
        ("Forest", 1, Battlefield),
        ("Swamp", 1, Battlefield),
        ("Indatha Crystal", 1, Hand),
    ]);
    let [abolisher, own_ring, coating] = [0, 1, 2].map(|i| Driver::object(&g, i));
    let [ring, elves, greed, kamahl, coated, forest, swamp, crystal] =
        [5, 6, 7, 8, 9, 10, 11, 12].map(|i| Driver::object(&g, i));

    let offered = actions(&mut g, P0);
    assert!(offered.contains(&mana(own_ring)));
    assert!(offered.contains(&ability(coating, 0)));
    Driver::action(&mut g, ability(coating, 0));
    pay_to_priority(
        &mut g,
        u64::MAX,
        vec![TargetEntity::Object { object: coated }],
    );
    settle(&mut g);
    assert!(
        g.characteristics(coated)
            .unwrap()
            .has_type(CardKind::Artifact)
    );
    assert_eq!(
        restrictions(&g),
        [
            vec![],
            abolisher_rules(),
            abolisher_rules(),
            abolisher_rules()
        ]
    );

    Driver::pass(&mut g);
    let offered = actions(&mut g, P1);
    for banned in [
        mana(ring),
        mana(elves),
        mana(coated),
        ability(greed, 0),
        ability(kamahl, 0),
    ] {
        assert!(!offered.contains(&banned), "{banned:?}");
    }
    for free in [mana(forest), mana(swamp), cycling(crystal)] {
        assert!(offered.contains(&free), "{free:?}");
    }
    for source in [ring, elves, coated] {
        assert!(g.validate_mana_activation(P1, source).is_err());
    }
    assert!(g.validate_activation(P1, greed, printed(0)).is_err());
    assert!(g.validate_activation(P1, kamahl, printed(0)).is_err());
    assert!(g.validate_mana_activation(P1, forest).is_ok());
    assert!(g.validate_activation(P1, crystal, printed(0)).is_ok());

    for viewer in [P0, P1] {
        assert_eq!(
            published(&g, viewer, "Sol Ring", P1),
            [Some(ActivationBan::All)]
        );
        assert_eq!(published(&g, viewer, "Sol Ring", P0), [None]);
        assert_eq!(published(&g, viewer, "Grand Abolisher", P0), [None]);
        let mut forests = published(&g, viewer, "Forest", P1);
        forests.sort();
        assert_eq!(forests, [None, Some(ActivationBan::All)]);
    }
    assert_eq!(
        planned(&g, P1, 2),
        Some(vec!["Forest".into(), "Swamp".into()])
    );
    assert_eq!(planned(&g, P1, 3), None, "Sol Ring makes no mana");

    Driver::action(&mut g, cycling(crystal));
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!(d.player, P1);
    let mut sources = payment_sources(&d);
    sources.sort();
    let mut lands = vec![forest, swamp];
    lands.sort();
    assert_eq!(sources, lands);
    checked(&g);
    Driver::pay(&mut g, &[10, 11]);
    assert_eq!(
        g.zone(Driver::object(&g, 12)),
        Some(Zone::Graveyard { owner: P1 })
    );
    settle(&mut g);

    // Seat 0 holds priority again once the stack is empty.
    let target = TargetEntity::Object { object: abolisher };
    mtg_witness::equipped::cast(&mut g, u64::MAX, 3, vec![target]);
    checked(&g);
    assert_eq!(g.zone(Driver::object(&g, 0)), Some(Zone::Exile));
    assert_eq!(restrictions(&g), vec![vec![]; 4]);
    assert_eq!(published(&g, P1, "Sol Ring", P1), [None]);
    Driver::pass(&mut g);
    let offered = actions(&mut g, P1);
    for free in [mana(ring), mana(elves), mana(coated), ability(kamahl, 0)] {
        assert!(offered.contains(&free), "{free:?}");
    }
    assert_recoverable((&g).into());
}

/// Grand Abolisher restricts only its controller's turn: in seat 1's turn
/// seat 1 is offered every ability the rule would ban, and no seat's view
/// shows the rule.
#[test]
fn grand_abolisher_lets_opponents_activate_in_their_own_turn() {
    let mut g = game(&[
        ("Grand Abolisher", 0, Battlefield),
        ("Sol Ring", 1, Battlefield),
        ("Llanowar Elves", 1, Battlefield),
        ("Greed", 1, Battlefield),
        ("Kamahl, Pit Fighter", 1, Battlefield),
        ("Swamp", 1, Battlefield),
    ]);
    let [ring, elves, greed, kamahl] = [1, 2, 3, 4].map(|i| Driver::object(&g, i));
    at(&mut g, P1, P1, TurnStep::PrecombatMain);
    assert_eq!(restrictions(&g), vec![vec![]; 4]);
    let offered = actions(&mut g, P1);
    for free in [
        mana(ring),
        mana(elves),
        ability(greed, 0),
        ability(kamahl, 0),
    ] {
        assert!(offered.contains(&free), "{free:?}");
    }
    assert_eq!(published(&g, P1, "Sol Ring", P1), [None]);
    assert_recoverable((&g).into());
}

/// CR 605.3a, 608.2h: Wooden Sphere's trigger asks seat 1 to pay {1} while
/// it resolves, in seat 0's turn. The trigger itself is not an activation
/// (CR 603.2), so it triggers; its payment offers seat 1's Forest, never
/// Sol Ring or Llanowar Elves, and the planner plans from the Forest alone.
/// Live payment advice reads only a spell's own cast (CR 601.2g), which seat
/// 1 cannot begin in this turn.
#[test]
fn a_resolution_payment_in_your_turn_offers_no_banned_source() {
    let mut g = game(&[
        ("Grand Abolisher", 0, Battlefield),
        ("Grizzly Bears", 0, Hand),
        ("Forest", 0, Battlefield),
        ("Forest", 0, Battlefield),
        ("Wooden Sphere", 1, Battlefield),
        ("Sol Ring", 1, Battlefield),
        ("Llanowar Elves", 1, Battlefield),
        ("Forest", 1, Battlefield),
    ]);
    let forest = Driver::object(&g, 7);
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[2, 3]);
    let d = loop {
        let d = Driver::request(&mut g, u64::MAX);
        if d.reason != Reason::Priority {
            break d;
        }
        Driver::pass(&mut g);
    };
    assert_eq!(
        (d.player, &d.reason),
        (P1, &Reason::OptionalEffect),
        "{d:?}"
    );
    let accept = d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap();
    g.respond(d.player, d.id, accept).unwrap();
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!(d.player, P1);
    assert_eq!(payment_sources(&d), [forest]);
    checked(&g);
    assert_eq!(planned(&g, P1, 1), Some(vec!["Forest".into()]));
    Driver::pay(&mut g, &[7]);
    settle(&mut g);
    assert_eq!(g.state.rules.players[1].life, Quantity::from(41));
    assert_recoverable((&g).into());
}

/// The planner skips a source either rule forbids: Sol Ring under Collector
/// Ouphe's object rule and under Grand Abolisher's player rule, read from
/// seat 1's view in seat 0's turn.
#[test]
fn the_planner_skips_a_source_either_rule_forbids() {
    for rule in [None, Some("Collector Ouphe"), Some("Grand Abolisher")] {
        let mut cards = vec![("Sol Ring", 1, Battlefield), ("Forest", 1, Battlefield)];
        if let Some(rule) = rule {
            cards.push((rule, 0, Battlefield));
        }
        let g = game(&cards);
        let ban = rule.map(|_| ActivationBan::All);
        assert_eq!(published(&g, P1, "Sol Ring", P1), [ban]);
        let plan = planned(&g, P1, 3);
        match rule {
            None => assert_eq!(plan, Some(vec!["Forest".into(), "Sol Ring".into()])),
            Some(rule) => {
                assert_eq!(plan, None, "{rule}");
                assert_eq!(planned(&g, P1, 1), Some(vec!["Forest".into()]));
            }
        }
    }
}

/// Abeyance cast at seat 1 in seat 1's upkeep. In seat 1's main phase seat
/// 1 is offered no non-mana ability: not Kamahl's, not Jace Beleren's
/// loyalty ability (CR 606.3), not cycling from hand nor unearth from the
/// graveyard; each forged activation is refused. Its mana abilities stay:
/// Sol Ring, Llanowar Elves and its lands, and Elves adds {G}. Only seat 1's
/// view carries the rule and only its permanents the ban. Seat 2 is still
/// offered its own Kamahl. In seat 2's turn seat 1 is free again.
#[test]
fn abeyance_stops_its_target_activating_until_end_of_turn() {
    for abeyance in [false, true] {
        let mut g = game(&[
            ("Abeyance", 0, Hand),
            ("Plains", 0, Battlefield),
            ("Plains", 0, Battlefield),
            ("Jace Beleren", 1, Battlefield),
            ("Indatha Crystal", 1, Hand),
            ("Dregscape Zombie", 1, Graveyard),
            ("Kamahl, Pit Fighter", 1, Battlefield),
            ("Sol Ring", 1, Battlefield),
            ("Llanowar Elves", 1, Battlefield),
            ("Swamp", 1, Battlefield),
            ("Forest", 1, Battlefield),
            ("Kamahl, Pit Fighter", 2, Battlefield),
        ]);
        let [
            jace,
            crystal,
            zombie,
            kamahl,
            ring,
            elves,
            swamp,
            forest,
            theirs,
        ] = [3, 4, 5, 6, 7, 8, 9, 10, 11].map(|i| Driver::object(&g, i));
        at(&mut g, P0, P1, TurnStep::Upkeep);
        if abeyance {
            Driver::cast(&mut g, CardId(0));
            pay_to_priority(&mut g, u64::MAX, vec![player(P1)]);
            settle(&mut g);
            assert_eq!(
                g.zone(Driver::object(&g, 0)),
                Some(Zone::Graveyard { owner: P0 })
            );
        }
        at(&mut g, P1, P1, TurnStep::PrecombatMain);
        let rules = restrictions(&g);
        assert_eq!(rules[1].contains(&ABEYANCE_BAN), abeyance);
        for seat in [0, 2, 3] {
            assert_eq!(rules[seat], [], "seat {seat}");
        }
        for name in ["Kamahl, Pit Fighter", "Sol Ring", "Forest"] {
            assert_eq!(
                published(&g, P2, name, P1),
                [abeyance.then_some(ActivationBan::NonMana)],
                "{name}"
            );
        }
        assert_eq!(published(&g, P2, "Kamahl, Pit Fighter", P2), [None]);

        let offered = actions(&mut g, P1);
        for banned in [
            ability(jace, 0),
            cycling(crystal),
            ability(zombie, 0),
            ability(kamahl, 0),
        ] {
            assert_eq!(offered.contains(&banned), !abeyance, "{banned:?}");
        }
        for free in [mana(ring), mana(elves), mana(swamp), mana(forest)] {
            assert!(offered.contains(&free), "{free:?}");
        }
        for (source, index) in [(jace, 0), (crystal, 0), (zombie, 0), (kamahl, 0)] {
            assert_eq!(
                g.validate_activation(P1, source, printed(index)).is_err(),
                abeyance,
                "{source:?}"
            );
        }
        let plan = planned(&g, P1, 5).unwrap();
        assert!(plan.iter().any(|name| name == "Sol Ring"), "{plan:?}");
        assert!(plan.iter().any(|name| name == "Llanowar Elves"), "{plan:?}");
        if !abeyance {
            continue;
        }
        Driver::action(&mut g, mana(elves));
        let d = priority(&mut g, P1);
        assert_eq!(
            g.state.rules.players[1]
                .mana
                .get(&Color::G)
                .cloned()
                .unwrap_or_default(),
            Quantity::from(1)
        );
        checked(&g);
        g.respond(d.player, d.id, mtg_witness::temporary::pass(&d))
            .unwrap();
        assert!(actions(&mut g, P2).contains(&ability(theirs, 0)));
        Driver::pass(&mut g);

        at(&mut g, P1, P2, TurnStep::Upkeep);
        assert_eq!(restrictions(&g), vec![vec![]; 4]);
        let offered = actions(&mut g, P1);
        assert!(offered.contains(&ability(kamahl, 0)));
        assert!(offered.contains(&cycling(crystal)));
        assert_eq!(published(&g, P1, "Sol Ring", P1), [None]);
        assert_recoverable((&g).into());
    }
}

/// CR 602.5, 611.2c: seat 1 activates Kamahl at seat 0 in its own main
/// phase, and seat 0 answers with Abeyance. Abeyance resolves first, and the
/// ability already on the stack still resolves: seat 0 loses 3 life.
#[test]
fn an_ability_activated_before_abeyance_resolves_still_resolves() {
    let mut g = game(&[
        ("Abeyance", 0, Hand),
        ("Plains", 0, Battlefield),
        ("Plains", 0, Battlefield),
        ("Kamahl, Pit Fighter", 1, Battlefield),
    ]);
    let kamahl = Driver::object(&g, 3);
    at(&mut g, P1, P1, TurnStep::PrecombatMain);
    let life = g.state.rules.players[0].life.clone();
    Driver::action(&mut g, ability(kamahl, 0));
    pay_to_priority(&mut g, u64::MAX, vec![player(P0)]);
    for seat in [P1, PlayerId(2), PlayerId(3)] {
        priority(&mut g, seat);
        Driver::pass(&mut g);
    }
    priority(&mut g, P0);
    Driver::cast(&mut g, CardId(0));
    pay_to_priority(&mut g, u64::MAX, vec![player(P1)]);
    assert_eq!(g.state.rules.stack.len(), 2);
    for seat in [P0, P1, PlayerId(2), PlayerId(3)] {
        priority(&mut g, seat);
        Driver::pass(&mut g);
    }
    priority(&mut g, P1);
    assert_eq!(g.state.rules.stack.len(), 1, "Kamahl's ability is left");
    assert!(restrictions(&g)[1].contains(&ABEYANCE_BAN));
    checked(&g);
    settle(&mut g);
    let mut expected = life;
    expected.subtract(&3.into());
    assert_eq!(g.state.rules.players[0].life, expected);
    assert_recoverable((&g).into());
}

/// CR 116.2b: turning a face-down permanent face up is a special action,
/// not an activated ability, so Abeyance leaves it. Seat 1 casts Thelonite
/// Hermit face down, seat 0 answers with Abeyance in seat 1's main phase,
/// and seat 1 is still offered turning the Hermit face up.
#[test]
fn abeyance_leaves_turning_a_card_face_up() {
    let mut cards = vec![
        ("Abeyance", 0, Hand),
        ("Plains", 0, Battlefield),
        ("Plains", 0, Battlefield),
        ("Thelonite Hermit", 1, Hand),
    ];
    cards.extend([("Forest", 1, Battlefield); 8]);
    let mut g = game(&cards);
    at(&mut g, P1, P1, TurnStep::PrecombatMain);
    let card = Driver::object(&g, 3);
    Driver::action(&mut g, Action::CastFaceDown { card });
    Driver::pay(&mut g, &[4, 5, 6]);
    settle(&mut g);
    let hermit = Driver::object(&g, 3);
    assert!(g.current(hermit).unwrap().face_down);
    for seat in [P1, P2, PlayerId(3)] {
        priority(&mut g, seat);
        Driver::pass(&mut g);
    }
    priority(&mut g, P0);
    Driver::cast(&mut g, CardId(0));
    pay_to_priority(&mut g, u64::MAX, vec![player(P1)]);
    settle(&mut g);
    assert!(restrictions(&g)[1].contains(&ABEYANCE_BAN));
    let face_up = Action::TurnFaceUp { object: hermit };
    assert!(actions(&mut g, P1).contains(&face_up));
    Driver::action(&mut g, face_up);
    assert!(g.state.rules.stack.is_empty(), "no stack object");
    Driver::pay(&mut g, &[7, 8, 9, 10, 11]);
    assert!(!g.current(hermit).unwrap().face_down);
    assert_recoverable((&g).into());
}

/// CR 602.2: "Any player may activate this ability" stays refused, so a
/// published ban never has to say which player it binds. Admitting the
/// permission must first make the published ban per activator.
#[test]
fn any_player_may_activate_stays_refused() {
    assert_eq!(
        mtg_witness::compile_pinned(record!("0a73b4da-9b5c-480e-b58b-6a82a52ea71e")),
        mtg_compiler::CompileResult::Unsupported {
            path: "compose.block".into(),
            reason: "unread ability field permission".into(),
        }
    );
}

/// The neighbours this rule does not take keep their named refusals: a
/// loyalty qualifier (The Immortal Sun), an enchanted player (Overwhelming
/// Splendor), the window "during combat" (Hand to Hand), cards in a
/// graveyard as the source (Ashes of the Abhorrent, refused at its cast
/// half first) and a resolving ban on one permanent's abilities, which is
/// the object rule (Trickbind).
#[test]
fn neighbouring_bans_stay_refused_by_name() {
    for (raw, path, reason) in [
        (
            record!("52232aad-e4ca-4551-8c8d-c69a3b6b49c7"), // The Immortal Sun
            "static",
            "static:prohibit:activate:loyalty",
        ),
        (
            record!("1099588c-cc26-4523-8bd2-90e1e1433f53"), // Overwhelming Splendor
            "account",
            "account:player:enchanted-player",
        ),
        (
            record!("bf45f579-539c-4ffe-89df-4896a394158f"), // Hand to Hand
            "account",
            "account:relation:during=combat",
        ),
        (
            record!("a75d5b54-5cc9-49c4-8e8c-3bef22d4c01c"), // Ashes of the Abhorrent
            "static",
            "static:prohibit:cast:from",
        ),
        (
            record!("0c2abd2a-ca98-45d2-8dd1-984d2c0c266a"), // Trickbind
            "effects.steps",
            "verb:prohibit:activate",
        ),
    ] {
        assert_eq!(
            mtg_witness::compile_pinned(raw),
            mtg_compiler::CompileResult::Unsupported {
                path: path.into(),
                reason: reason.into(),
            }
        );
    }
}
