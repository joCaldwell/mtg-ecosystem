//! CR 101.2, 601.3: "Your opponents can't cast spells during your turn."
//! Dragonlord Dromoka and Tidal Barracuda forbid every opponent of their
//! controller to begin a cast while that player is the active player (CR
//! 500.1, 604.1), by any permission: priority, a face-down cast (CR 708.4)
//! and a cast an instruction permits while it resolves (CR 608.2g,
//! 702.85a). A departure that returns the permanent to its owner rechecks a
//! begun proposal (CR 800.4a). Lands, activations and the controller's own
//! casts are untouched; the rule ends as the permanent leaves.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{PlayerAction, Pred, Tiers, definition_tiers};
use mtg_core::testkit::*;
use mtg_witness::equipped::pay_to_priority;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// The rule sources, each executable.
const RULES: [&str; 2] = [
    record!("82cdd612-3322-4372-810f-1ff106ea8e6a"), // Dragonlord Dromoka
    record!("edfc0a46-414e-467d-9f27-e42d08ec127a"), // Tidal Barracuda
];

/// Neighbours outside the witness catalog.
const OTHERS: [&str; 4] = [
    record!("b1544f21-7e98-461b-aed5-e748b0168c52"), // Swords to Plowshares
    record!("8d877ee9-1751-48a1-9f2f-02897dae153b"), // Sagu Mauler
    record!("d291d8f7-bb67-470c-8794-cd553c91e5cc"), // Bituminous Blast
    record!("721c3255-953c-49cd-a5dd-852c3d09eae4"), // Invoke the Winds
];

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for (raw, rule) in RULES
        .iter()
        .map(|raw| (raw, true))
        .chain(OTHERS.iter().map(|raw| (raw, false)))
    {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("cast-prohibition witness did not lower: {result:?}")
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
    // A test-only "{T}: this deals 1 damage to any target".
    let nighthawk = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Vampire Nighthawk")
        .unwrap();
    Driver::add_damage_activation(nighthawk, 1.into());
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

/// Seat 0's main phase in a four-seat game. Each entry is (name, owner,
/// on the battlefield); object ids follow the order. Seat 1's library has
/// `top` above eight Islands, as every other seat's has.
fn game(cards: &[(&str, u8, bool)], top: Option<&str>) -> Game {
    let mut board = Board::new(catalog(), "cast-prohibitions")
        .step(TurnStep::PrecombatMain)
        .seed([49; 32]);
    for &(name, seat, battlefield) in cards {
        board = board.permanent_or_hand(name, seat, seat, !battlefield);
    }
    if let Some(top) = top {
        board = board.library_card(top, 1);
    }
    let mut g = Game::new(board.libraries("Island", 8).prepare());
    Driver::request(&mut g, u64::MAX);
    checked(&g);
    g
}

/// Every step leaves a restorable, recoverable state.
fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

fn player(player: PlayerId) -> TargetEntity {
    TargetEntity::Player { player }
}

fn object(g: &Game, id: u32) -> TargetEntity {
    TargetEntity::Object {
        object: Driver::object(g, id),
    }
}

fn cast_of(g: &Game, id: u32) -> Candidate<Rules> {
    Candidate::Action {
        action: Action::Cast {
            card: Driver::object(g, id),
        },
    }
}

/// The next priority decision, which belongs to `seat`.
fn priority(g: &mut Game, seat: PlayerId) -> Decision<Rules> {
    let d = Driver::request(g, u64::MAX);
    assert_eq!((d.reason.clone(), d.player), (Reason::Priority, seat));
    d
}

/// Whether `seat`'s priority offers casting object `id`. A cast it does
/// not offer can't be answered either.
fn offered(g: &mut Game, seat: PlayerId, id: u32) -> bool {
    let d = priority(g, seat);
    let cast = cast_of(g, id);
    let offered = d.candidates.contains(&cast);
    assert_eq!(d.pick_one(&cast).is_ok(), offered);
    offered
}

/// The cast rules each seat's view shows, read by seat 0.
fn restricted(g: &Game) -> Vec<bool> {
    let QueryResult::Complete(QueryValue::Observation(o)) = g.observe(P0, Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    o.view
        .players
        .iter()
        .map(|p| {
            p.restrictions
                == [PlayerAction::Cast {
                    spells: Pred(vec![]),
                }]
        })
        .collect()
}

/// Pass priority, answering no decision but priority and attacks, until
/// `holder` holds priority on an empty stack in `owner`'s `step`.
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

fn zone(g: &Game, id: u32) -> Zone {
    g.zone(Driver::object(g, id)).unwrap()
}

/// Dromoka: in seat 0's turn no opponent is offered a cast, even with
/// seat 0's spell on the stack, while seat 1 may still activate an
/// ability; seat 0 casts. Once Dromoka is exiled, seat 1 is offered the
/// cast again in the same turn.
#[test]
fn dromoka_stops_opponents_casting_in_your_turn_until_it_leaves() {
    const DROMOKA: u32 = 0;
    const BOLT: u32 = 1;
    const SWORDS: u32 = 3;
    const THEIR_BOLT: u32 = 5;
    const NIGHTHAWK: u32 = 7;
    let mut g = game(
        &[
            ("Dragonlord Dromoka", 0, true),
            ("Lightning Bolt", 0, false),
            ("Mountain", 0, true),
            ("Swords to Plowshares", 0, false),
            ("Plains", 0, true),
            ("Lightning Bolt", 1, false),
            ("Mountain", 1, true),
            ("Vampire Nighthawk", 1, true),
        ],
        None,
    );
    assert_eq!(restricted(&g), [false, true, true, true]);
    assert!(offered(&mut g, P0, BOLT));
    Driver::cast(&mut g, CardId(BOLT));
    pay_to_priority(&mut g, u64::MAX, vec![player(P1)]);
    checked(&g);
    Driver::pass(&mut g);
    assert!(!offered(&mut g, P1, THEIR_BOLT));
    let nighthawk = Driver::object(&g, NIGHTHAWK);
    let activate = Candidate::Action {
        action: Action::ActivateAbility {
            object: nighthawk,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    };
    assert!(priority(&mut g, P1).candidates.contains(&activate));
    settle(&mut g);

    let target = object(&g, DROMOKA);
    mtg_witness::equipped::cast(&mut g, u64::MAX, SWORDS, vec![target]);
    checked(&g);
    assert_eq!(zone(&g, DROMOKA), Zone::Exile);
    assert_eq!(restricted(&g), [false; 4]);
    Driver::pass(&mut g);
    assert!(offered(&mut g, P1, THEIR_BOLT));
}

/// Dromoka restricts only its controller's turn: in seat 1's turn seat 1
/// casts, and no seat's view shows the rule.
#[test]
fn dromoka_lets_opponents_cast_in_their_own_turn() {
    const THEIR_BOLT: u32 = 1;
    let mut g = game(
        &[
            ("Dragonlord Dromoka", 0, true),
            ("Lightning Bolt", 1, false),
            ("Mountain", 1, true),
        ],
        None,
    );
    at(&mut g, P1, P1, TurnStep::PrecombatMain);
    assert_eq!(restricted(&g), [false; 4]);
    mtg_witness::equipped::cast(&mut g, u64::MAX, THEIR_BOLT, vec![player(P0)]);
    checked(&g);
    assert_eq!(zone(&g, THEIR_BOLT), Zone::Graveyard { owner: P1 });
}

/// Tidal Barracuda: any player may cast spells as though they had flash,
/// but in seat 0's turn seat 1 may not cast, face up or face down (CR
/// 708.4), though the flash permission would allow both. In seat 1's
/// upkeep seat 1 casts Grizzly Bears with that flash, and seat 0 is
/// offered its own.
#[test]
fn barracuda_grants_flash_but_not_in_your_turn() {
    const BEARS: u32 = 1;
    const THEIR_BEARS: u32 = 3;
    const MAULER: u32 = 4;
    let mut g = game(
        &[
            ("Tidal Barracuda", 0, true),
            ("Grizzly Bears", 0, false),
            ("Forest", 0, true),
            ("Grizzly Bears", 1, false),
            ("Sagu Mauler", 1, false),
            ("Forest", 1, true),
            ("Forest", 1, true),
            ("Forest", 1, true),
        ],
        None,
    );
    assert_eq!(restricted(&g), [false, true, true, true]);
    Driver::pass(&mut g);
    let d = priority(&mut g, P1);
    let face_down = Candidate::Action {
        action: Action::CastFaceDown {
            card: Driver::object(&g, MAULER),
        },
    };
    assert!(!d.candidates.contains(&cast_of(&g, THEIR_BEARS)));
    assert!(!d.candidates.contains(&face_down));
    assert!(d.pick_one(&face_down).is_err());

    at(&mut g, P1, P1, TurnStep::Upkeep);
    assert_eq!(restricted(&g), [false; 4]);
    assert!(offered(&mut g, P1, THEIR_BEARS));
    mtg_witness::equipped::cast(&mut g, u64::MAX, THEIR_BEARS, vec![]);
    checked(&g);
    assert_eq!(zone(&g, THEIR_BEARS), Zone::Battlefield);
    at(&mut g, P0, P1, TurnStep::Upkeep);
    assert!(offered(&mut g, P0, BEARS));
}

/// CR 608.2g, 702.85a: seat 1 casts Bituminous Blast in seat 0's turn
/// before any rule applies. With its cascade trigger on the stack, seat 0
/// casts Dromoka with seat 2's Barracuda's flash. The cascade exiles
/// Grizzly Bears, which seat 1 now can't cast, and puts it on the bottom of
/// seat 1's library.
#[test]
fn a_cascade_in_your_turn_cannot_cast_what_it_finds() {
    const DROMOKA: u32 = 0;
    const BLAST: u32 = 7;
    const TARGET: u32 = 13;
    let mut g = game(
        &[
            ("Dragonlord Dromoka", 0, false),
            ("Forest", 0, true),
            ("Plains", 0, true),
            ("Forest", 0, true),
            ("Forest", 0, true),
            ("Forest", 0, true),
            ("Forest", 0, true),
            ("Bituminous Blast", 1, false),
            ("Swamp", 1, true),
            ("Mountain", 1, true),
            ("Swamp", 1, true),
            ("Swamp", 1, true),
            ("Swamp", 1, true),
            ("Tidal Barracuda", 2, true),
        ],
        Some("Grizzly Bears"),
    );
    let bears = CardId(14);
    assert_eq!(g.state.rules.libraries[&P1].first(), Some(&bears));
    Driver::pass(&mut g);
    priority(&mut g, P1);
    let target = object(&g, TARGET);
    Driver::cast(&mut g, CardId(BLAST));
    pay_to_priority(&mut g, u64::MAX, vec![target]);
    assert_eq!(g.state.rules.stack.len(), 2, "the Blast and its cascade");
    for seat in [P1, P2, P3] {
        priority(&mut g, seat);
        Driver::pass(&mut g);
    }
    assert!(offered(&mut g, P0, DROMOKA));
    Driver::cast(&mut g, CardId(DROMOKA));
    pay_to_priority(&mut g, u64::MAX, vec![]);
    while g.state.rules.stack.len() > 2 {
        Driver::pass(&mut g);
    }
    assert_eq!(zone(&g, DROMOKA), Zone::Battlefield);
    assert_eq!(restricted(&g), [false, true, true, true]);
    settle(&mut g);
    assert_eq!(
        g.state.rules.libraries[&P1].last(),
        Some(&bears),
        "the uncast card is on the bottom"
    );
    assert_eq!(zone(&g, 14), Zone::Library { owner: P1 });
}

/// CR 800.4a: seat 0 takes seat 1's Dromoka with Invoke the Winds. In seat
/// 1's turn nothing stops seat 2, who begins a Lightning Bolt. Seat 0
/// leaves before the Bolt's target is chosen; its control ends, Dromoka is
/// seat 1's again in seat 1's turn, and seat 2's begun cast is undone.
#[test]
fn a_departure_that_returns_dromoka_undoes_a_begun_cast() {
    const DROMOKA: u32 = 0;
    const INVOKE: u32 = 1;
    const BOLT: u32 = 7;
    let mut g = game(
        &[
            ("Dragonlord Dromoka", 1, true),
            ("Invoke the Winds", 0, false),
            ("Island", 0, true),
            ("Island", 0, true),
            ("Island", 0, true),
            ("Island", 0, true),
            ("Island", 0, true),
            ("Lightning Bolt", 2, false),
            ("Mountain", 2, true),
        ],
        None,
    );
    let target = object(&g, DROMOKA);
    mtg_witness::equipped::cast(&mut g, u64::MAX, INVOKE, vec![target]);
    checked(&g);
    let controller = |g: &Game| g.state.rules.objects[&CardId(DROMOKA)].controller;
    assert_eq!(controller(&g), P0);
    assert_eq!(restricted(&g), [false, true, true, true]);

    at(&mut g, P2, P1, TurnStep::PrecombatMain);
    assert_eq!(restricted(&g), [false; 4]);
    assert!(offered(&mut g, P2, BOLT));
    Driver::cast(&mut g, CardId(BOLT));
    let d = Driver::request(&mut g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    g.concede(P0).unwrap();
    let _ = Driver::settle(&mut g, u64::MAX);
    assert_eq!(controller(&g), P1);
    assert!(g.state.rules.stack.is_empty());
    assert_eq!(zone(&g, BOLT), Zone::Hand { owner: P2 });
    assert_eq!(restricted(&g), [false, false, true, true]);
    checked(&g);
}
