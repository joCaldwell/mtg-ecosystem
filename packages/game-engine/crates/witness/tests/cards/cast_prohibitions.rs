//! CR 101.2, 601.3: "Your opponents can't cast spells during your turn."
//! Dragonlord Dromoka and Tidal Barracuda forbid every opponent of their
//! controller to begin a cast while that player is the active player (CR
//! 500.1, 604.1), by any permission: priority, a face-down cast (CR 708.4)
//! and a cast an instruction permits while it resolves (CR 608.2g,
//! 702.85a). A departure that returns the permanent to its owner rechecks a
//! begun proposal (CR 800.4a). Lands, activations and the controller's own
//! casts are untouched; the rule ends as the permanent leaves.
//!
//! "[Players] can't cast spells this turn" (Silence, Xantid Swarm, Render
//! Silent) is the same rule installed by a resolving instruction: its
//! players are fixed as it resolves (CR 608.2h, 611.2c) and it lasts until
//! the turn ends (CR 514.2), whoever's turn that is.
//!
//! A rule may forbid only some spells (Steel Golem's "creature spells",
//! Llawan's "blue creature spells", Permission Denied's "noncreature
//! spells"). It reads the characteristics of the face being cast: an
//! Adventure (CR 715.3b), a modal double-faced card's chosen face (CR
//! 712.11c) or a face-down spell's (CR 708.4); a land face is played, not
//! cast (CR 305.1).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Atom, PlayerAction, Pred, Tiers, definition_tiers};
use mtg_contracts::{CardKind, Color};
use mtg_core::testkit::*;
use mtg_witness::equipped::pay_to_priority;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// The rule sources, each executable.
const RULES: [&str; 8] = [
    record!("82cdd612-3322-4372-810f-1ff106ea8e6a"), // Dragonlord Dromoka
    record!("edfc0a46-414e-467d-9f27-e42d08ec127a"), // Tidal Barracuda
    record!("8aed54cb-d1bb-45ad-adbe-38e55d84ff31"), // Silence
    record!("13ba9ef8-2010-4d3f-8c62-85b7c5620031"), // Xantid Swarm
    record!("3966bd03-a98e-43b6-a0c0-10d4d81c173c"), // Render Silent
    record!("b5cd9c55-34ad-4e1f-92b2-527c9babc4d4"), // Steel Golem
    record!("55f9a9a2-2842-4555-8b54-03aebc8d6fb8"), // Llawan, Cephalid Empress
    record!("95aae5ba-7634-4cad-a0be-496c3398fa3c"), // Permission Denied
];

/// Neighbours outside the witness catalog.
const OTHERS: [&str; 7] = [
    record!("b1544f21-7e98-461b-aed5-e748b0168c52"), // Swords to Plowshares
    record!("8d877ee9-1751-48a1-9f2f-02897dae153b"), // Sagu Mauler
    record!("d291d8f7-bb67-470c-8794-cd553c91e5cc"), // Bituminous Blast
    record!("721c3255-953c-49cd-a5dd-852c3d09eae4"), // Invoke the Winds
    record!("105aea98-8eb9-4fb2-a0cb-7c7513317c5b"), // Twining Twins
    record!("53542c79-a62a-4d6a-97db-5296e9c68302"), // Tangled Florahedron
    record!("c7b044c3-3cfa-407e-bf20-2875e8e04b7b"), // Brazen Borrower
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

/// Whether each seat's view, read by seat 0, shows "can't cast spells".
fn restricted(g: &Game) -> Vec<bool> {
    restricted_to(g, Pred(vec![]))
}

/// Whether each seat's view, read by seat 0, shows one rule: "can't cast
/// `spells`".
fn restricted_to(g: &Game, spells: Pred) -> Vec<bool> {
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
                    spells: spells.clone(),
                }]
        })
        .collect()
}

/// Pass priority, declaring no attackers or blockers, until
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

/// Seat `seat` is offered casting object `id`, then passes.
fn offered_then_pass(g: &mut Game, seat: PlayerId, id: u32, expected: bool) {
    assert_eq!(offered(g, seat, id), expected, "{seat:?} offered {id}");
    Driver::pass(g);
}

/// Silence (CR 101.2, 611.2c): seat 1's Lightning Bolt is on the stack
/// when seat 0 casts Silence in response. Silence resolves first, and the
/// Bolt still resolves, because it was cast before the rule existed. For
/// the rest of the turn no opponent of seat 0 is offered a cast, while
/// seat 0 is; one restore keeps the installed rule. In seat 1's turn every
/// seat is offered its cast again (CR 514.2).
#[test]
fn silence_stops_every_opponent_for_the_rest_of_the_turn() {
    const SILENCE: u32 = 0;
    const BOLT: u32 = 2;
    const THEIR_BOLT: u32 = 4;
    const THEIR_SECOND_BOLT: u32 = 5;
    const SEAT_2_BOLT: u32 = 8;
    const SEAT_3_BOLT: u32 = 10;
    let mut g = game(
        &[
            ("Silence", 0, false),
            ("Plains", 0, true),
            ("Lightning Bolt", 0, false),
            ("Mountain", 0, true),
            ("Lightning Bolt", 1, false),
            ("Lightning Bolt", 1, false),
            ("Mountain", 1, true),
            ("Mountain", 1, true),
            ("Lightning Bolt", 2, false),
            ("Mountain", 2, true),
            ("Lightning Bolt", 3, false),
            ("Mountain", 3, true),
        ],
        None,
    );
    assert_eq!(g.state.rules.players[0].life, Quantity::from(40));
    Driver::pass(&mut g);
    priority(&mut g, P1);
    Driver::cast(&mut g, CardId(THEIR_BOLT));
    pay_to_priority(&mut g, u64::MAX, vec![player(P0)]);
    for seat in [P1, P2, P3] {
        priority(&mut g, seat);
        Driver::pass(&mut g);
    }
    priority(&mut g, P0);
    Driver::cast(&mut g, CardId(SILENCE));
    pay_to_priority(&mut g, u64::MAX, vec![]);
    for seat in [P0, P1, P2, P3] {
        priority(&mut g, seat);
        Driver::pass(&mut g);
    }
    priority(&mut g, P0);
    assert_eq!(zone(&g, SILENCE), Zone::Graveyard { owner: P0 });
    assert_eq!(g.state.rules.stack.len(), 1, "seat 1's Bolt is still there");
    assert_eq!(restricted(&g), [false, true, true, true]);
    checked(&g);

    offered_then_pass(&mut g, P0, BOLT, true);
    offered_then_pass(&mut g, P1, THEIR_SECOND_BOLT, false);
    offered_then_pass(&mut g, P2, SEAT_2_BOLT, false);
    offered_then_pass(&mut g, P3, SEAT_3_BOLT, false);
    priority(&mut g, P0);
    assert!(g.state.rules.stack.is_empty());
    assert_eq!(g.state.rules.players[0].life, Quantity::from(37));
    assert_eq!(zone(&g, THEIR_BOLT), Zone::Graveyard { owner: P1 });

    at(&mut g, P1, P1, TurnStep::Upkeep);
    assert_eq!(restricted(&g), [false; 4]);
    offered_then_pass(&mut g, P1, THEIR_SECOND_BOLT, true);
    offered_then_pass(&mut g, P2, SEAT_2_BOLT, true);
    offered_then_pass(&mut g, P3, SEAT_3_BOLT, true);
    assert!(offered(&mut g, P0, BOLT));
}

/// Silence cast in seat 1's upkeep binds seat 1, the active player, for
/// all of seat 1's turn, its main phase included. It ends with that turn,
/// not with seat 0's: in seat 2's turn seat 2 casts.
#[test]
fn silence_in_another_seats_turn_lasts_that_turn() {
    const SILENCE: u32 = 0;
    const BEARS: u32 = 2;
    const SEAT_2_BOLT: u32 = 5;
    let mut g = game(
        &[
            ("Silence", 0, false),
            ("Plains", 0, true),
            ("Grizzly Bears", 1, false),
            ("Forest", 1, true),
            ("Forest", 1, true),
            ("Lightning Bolt", 2, false),
            ("Mountain", 2, true),
        ],
        None,
    );
    at(&mut g, P0, P1, TurnStep::Upkeep);
    mtg_witness::equipped::cast(&mut g, u64::MAX, SILENCE, vec![]);
    checked(&g);
    assert_eq!(zone(&g, SILENCE), Zone::Graveyard { owner: P0 });
    assert_eq!(restricted(&g), [false, true, true, true]);
    at(&mut g, P1, P1, TurnStep::PrecombatMain);
    assert!(!offered(&mut g, P1, BEARS));
    at(&mut g, P2, P1, TurnStep::End);
    assert!(!offered(&mut g, P2, SEAT_2_BOLT));
    at(&mut g, P2, P2, TurnStep::Upkeep);
    assert_eq!(restricted(&g), [false; 4]);
    assert!(offered(&mut g, P2, SEAT_2_BOLT));
}

/// Xantid Swarm attacks seat 1: "defending player can't cast spells this
/// turn" binds seat 1 alone (CR 506.2, 508.5). Seat 2 is still offered its
/// cast, and seat 1 casts in its own turn.
#[test]
fn xantid_swarm_silences_the_player_it_attacks() {
    const SWARM: u32 = 0;
    const THEIR_BOLT: u32 = 1;
    const SEAT_2_BOLT: u32 = 3;
    let mut g = game(
        &[
            ("Xantid Swarm", 0, true),
            ("Lightning Bolt", 1, false),
            ("Mountain", 1, true),
            ("Lightning Bolt", 2, false),
            ("Mountain", 2, true),
        ],
        None,
    );
    let swarm = Driver::object(&g, SWARM);
    loop {
        let d = Driver::request(&mut g, u64::MAX);
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => {
                let answer = d.attack(vec![(swarm, P1)]);
                g.respond(d.player, d.id, answer).unwrap();
                break;
            }
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    assert_eq!(restricted(&g), [false; 4], "the trigger has not resolved");
    settle(&mut g);
    assert_eq!(restricted(&g), [false, true, false, false]);
    Driver::pass(&mut g);
    offered_then_pass(&mut g, P1, THEIR_BOLT, false);
    assert!(offered(&mut g, P2, SEAT_2_BOLT));
    at(&mut g, P1, P1, TurnStep::Upkeep);
    assert_eq!(restricted(&g), [false; 4]);
    assert!(offered(&mut g, P1, THEIR_BOLT));
}

/// Render Silent counters seat 1's Lightning Bolt, and "its controller"
/// is the countered spell's controller as it last existed on the stack
/// (CR 608.2h): seat 1 can't cast for the rest of the turn; seat 2 can.
#[test]
fn render_silent_silences_the_countered_spells_controller() {
    const RENDER: u32 = 0;
    const THEIR_BOLT: u32 = 4;
    const THEIR_SECOND_BOLT: u32 = 5;
    const SEAT_2_BOLT: u32 = 8;
    let mut g = game(
        &[
            ("Render Silent", 0, false),
            ("Plains", 0, true),
            ("Island", 0, true),
            ("Island", 0, true),
            ("Lightning Bolt", 1, false),
            ("Lightning Bolt", 1, false),
            ("Mountain", 1, true),
            ("Mountain", 1, true),
            ("Lightning Bolt", 2, false),
            ("Mountain", 2, true),
        ],
        None,
    );
    assert_eq!(g.state.rules.players[0].life, Quantity::from(40));
    Driver::pass(&mut g);
    priority(&mut g, P1);
    Driver::cast(&mut g, CardId(THEIR_BOLT));
    pay_to_priority(&mut g, u64::MAX, vec![player(P0)]);
    for seat in [P1, P2, P3] {
        priority(&mut g, seat);
        Driver::pass(&mut g);
    }
    priority(&mut g, P0);
    let stack = g.state.rules.stack[0].id;
    Driver::cast(&mut g, CardId(RENDER));
    let d = Driver::request(&mut g, u64::MAX);
    let pick = d.pick_one(&Candidate::Stack { stack }).unwrap();
    g.respond(d.player, d.id, pick).unwrap();
    pay_to_priority(&mut g, u64::MAX, vec![]);
    settle(&mut g);
    assert_eq!(zone(&g, THEIR_BOLT), Zone::Graveyard { owner: P1 });
    assert_eq!(g.state.rules.players[0].life, Quantity::from(40));
    assert_eq!(restricted(&g), [false, true, false, false]);
    Driver::pass(&mut g);
    offered_then_pass(&mut g, P1, THEIR_SECOND_BOLT, false);
    assert!(offered(&mut g, P2, SEAT_2_BOLT));
}

/// A neighbour of the installed rule that stays located: Orim's Chant's
/// kicked "creatures can't attack this turn" is a combat rule this item
/// does not lower.
#[test]
fn orims_chant_stays_located() {
    let raw = record!("26d3a818-7faf-443a-a6bd-9773edaedf17"); // Orim's Chant
    match mtg_witness::compile_pinned(raw) {
        mtg_compiler::CompileResult::Unsupported { path, reason } => assert_eq!(
            (path.as_str(), reason.as_str()),
            (
                "compose.control",
                "kir unsupported kernel operation: combat prohibition recipient or action at source block 1",
            )
        ),
        other => panic!("expected a located rejection: {other:?}"),
    }
}

fn creature_spells() -> Pred {
    Pred(vec![Atom::Type {
        kind: CardKind::Creature,
    }])
}

fn candidate(action: Action<Rules>) -> Candidate<Rules> {
    Candidate::Action { action }
}

/// Steel Golem: seat 0 can't cast a creature spell, by any face. Grizzly
/// Bears, Twining Twins' creature face, Tangled Florahedron's creature
/// face and Sagu Mauler face down (CR 708.4: a 2/2 creature) are refused;
/// Lightning Bolt and the Adventure Swift Spiral (CR 715.3b: an instant)
/// are offered, and Tangled Vale is played (CR 305.1). Only seat 0's view
/// shows the rule. Swift Spiral exiles Steel Golem, and Grizzly Bears is
/// offered again.
#[test]
fn steel_golem_stops_its_controller_casting_creature_spells() {
    const GOLEM: u32 = 0;
    const BEARS: u32 = 1;
    const TWINS: u32 = 2;
    const FLORAHEDRON: u32 = 3;
    const MAULER: u32 = 4;
    const BOLT: u32 = 5;
    let mut g = game(
        &[
            ("Steel Golem", 0, true),
            ("Grizzly Bears", 0, false),
            ("Twining Twins", 0, false),
            ("Tangled Florahedron", 0, false),
            ("Sagu Mauler", 0, false),
            ("Lightning Bolt", 0, false),
            ("Plains", 0, true),
            ("Island", 0, true),
            ("Island", 0, true),
            ("Forest", 0, true),
            ("Forest", 0, true),
            ("Mountain", 0, true),
        ],
        None,
    );
    assert_eq!(
        restricted_to(&g, creature_spells()),
        [true, false, false, false]
    );
    let d = priority(&mut g, P0);
    let twins = Driver::object(&g, TWINS);
    let florahedron = Driver::object(&g, FLORAHEDRON);
    for (action, expected) in [
        (
            Action::Cast {
                card: Driver::object(&g, BEARS),
            },
            false,
        ),
        (Action::Cast { card: twins }, false),
        (Action::Cast { card: florahedron }, false),
        (
            Action::CastFaceDown {
                card: Driver::object(&g, MAULER),
            },
            false,
        ),
        (
            Action::Cast {
                card: Driver::object(&g, BOLT),
            },
            true,
        ),
        (Action::CastBackFace { card: twins }, true),
        (
            Action::PlayLandBackFace {
                object: florahedron,
            },
            true,
        ),
    ] {
        let action = candidate(action);
        assert_eq!(d.candidates.contains(&action), expected, "{action:?}");
        assert_eq!(d.pick_one(&action).is_ok(), expected, "{action:?}");
    }
    Driver::action(
        &mut g,
        Action::PlayLandBackFace {
            object: florahedron,
        },
    );
    priority(&mut g, P0);
    checked(&g);
    assert_eq!(zone(&g, FLORAHEDRON), Zone::Battlefield);

    let target = object(&g, GOLEM);
    Driver::action(&mut g, Action::CastBackFace { card: twins });
    pay_to_priority(&mut g, u64::MAX, vec![target]);
    checked(&g);
    settle(&mut g);
    assert_eq!(zone(&g, GOLEM), Zone::Exile);
    assert_eq!(zone(&g, TWINS), Zone::Exile);
    assert_eq!(restricted(&g), [false; 4]);
    assert!(offered(&mut g, P0, BEARS));
}

/// CR 608.2g, 702.85a: seat 1 controls Steel Golem and casts Bituminous
/// Blast. Its cascade exiles Grizzly Bears, which seat 1 can't cast, and
/// puts it on the bottom of seat 1's library.
#[test]
fn steel_golem_stops_its_controllers_cascade_casting_a_creature() {
    const BLAST: u32 = 2;
    let mut g = game(
        &[
            ("Grizzly Bears", 0, true),
            ("Steel Golem", 1, true),
            ("Bituminous Blast", 1, false),
            ("Swamp", 1, true),
            ("Mountain", 1, true),
            ("Swamp", 1, true),
            ("Swamp", 1, true),
            ("Swamp", 1, true),
        ],
        Some("Grizzly Bears"),
    );
    let bears = CardId(8);
    assert_eq!(g.state.rules.libraries[&P1].first(), Some(&bears));
    Driver::pass(&mut g);
    priority(&mut g, P1);
    let target = object(&g, 0);
    Driver::cast(&mut g, CardId(BLAST));
    pay_to_priority(&mut g, u64::MAX, vec![target]);
    assert_eq!(g.state.rules.stack.len(), 2, "the Blast and its cascade");
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Graveyard { owner: P0 });
    assert_eq!(
        g.state.rules.libraries[&P1].last(),
        Some(&bears),
        "the uncast card is on the bottom"
    );
    assert_eq!(zone(&g, 8), Zone::Library { owner: P1 });
}

/// Llawan: seat 0's opponents can't cast blue creature spells. In seat
/// 1's turn seat 1 is not offered Storm Crow or Brazen Borrower, but is
/// offered Grizzly Bears and the blue instant Petty Theft, which returns
/// Llawan to seat 0's hand; Storm Crow is offered after it. Seat 0 casts
/// its own Storm Crow.
#[test]
fn llawan_stops_opponents_casting_blue_creature_spells() {
    const LLAWAN: u32 = 0;
    const CROW: u32 = 1;
    const THEIR_CROW: u32 = 4;
    const BORROWER: u32 = 5;
    const THEIR_BEARS: u32 = 6;
    let mut g = game(
        &[
            ("Llawan, Cephalid Empress", 0, true),
            ("Storm Crow", 0, false),
            ("Island", 0, true),
            ("Island", 0, true),
            ("Storm Crow", 1, false),
            ("Brazen Borrower", 1, false),
            ("Grizzly Bears", 1, false),
            ("Island", 1, true),
            ("Island", 1, true),
            ("Island", 1, true),
            ("Forest", 1, true),
            ("Forest", 1, true),
        ],
        None,
    );
    let blue_creature_spells = Pred(vec![
        Atom::Type {
            kind: CardKind::Creature,
        },
        Atom::Color { color: Color::U },
    ]);
    assert_eq!(
        restricted_to(&g, blue_creature_spells),
        [false, true, true, true]
    );
    assert!(offered(&mut g, P0, CROW));

    at(&mut g, P1, P1, TurnStep::PrecombatMain);
    let d = priority(&mut g, P1);
    let borrower = Driver::object(&g, BORROWER);
    for (action, expected) in [
        (
            Action::Cast {
                card: Driver::object(&g, THEIR_CROW),
            },
            false,
        ),
        (Action::Cast { card: borrower }, false),
        (
            Action::Cast {
                card: Driver::object(&g, THEIR_BEARS),
            },
            true,
        ),
        (Action::CastBackFace { card: borrower }, true),
    ] {
        let action = candidate(action);
        assert_eq!(d.candidates.contains(&action), expected, "{action:?}");
        assert_eq!(d.pick_one(&action).is_ok(), expected, "{action:?}");
    }
    let target = object(&g, LLAWAN);
    Driver::action(&mut g, Action::CastBackFace { card: borrower });
    pay_to_priority(&mut g, u64::MAX, vec![target]);
    checked(&g);
    settle(&mut g);
    assert_eq!(zone(&g, LLAWAN), Zone::Hand { owner: P0 });
    assert_eq!(restricted(&g), [false; 4]);
    assert!(offered(&mut g, P1, THEIR_CROW));
}

/// Permission Denied counters seat 1's Lightning Bolt, and seat 0's
/// opponents can't cast noncreature spells this turn: seat 1 is not
/// offered its second Bolt or Petty Theft (seat 0's Grizzly Bears is a
/// legal target), but is offered Brazen Borrower, a creature spell with
/// flash.
#[test]
fn permission_denied_stops_opponents_noncreature_spells_this_turn() {
    const DENIED: u32 = 0;
    const THEIR_BOLT: u32 = 3;
    const THEIR_SECOND_BOLT: u32 = 4;
    const BORROWER: u32 = 5;
    let mut g = game(
        &[
            ("Permission Denied", 0, false),
            ("Plains", 0, true),
            ("Island", 0, true),
            ("Lightning Bolt", 1, false),
            ("Lightning Bolt", 1, false),
            ("Brazen Borrower", 1, false),
            ("Mountain", 1, true),
            ("Mountain", 1, true),
            ("Island", 1, true),
            ("Island", 1, true),
            ("Island", 1, true),
            ("Grizzly Bears", 0, true),
        ],
        None,
    );
    Driver::pass(&mut g);
    priority(&mut g, P1);
    Driver::cast(&mut g, CardId(THEIR_BOLT));
    pay_to_priority(&mut g, u64::MAX, vec![player(P0)]);
    for seat in [P1, P2, P3] {
        priority(&mut g, seat);
        Driver::pass(&mut g);
    }
    priority(&mut g, P0);
    let stack = g.state.rules.stack[0].id;
    Driver::cast(&mut g, CardId(DENIED));
    let d = Driver::request(&mut g, u64::MAX);
    let pick = d.pick_one(&Candidate::Stack { stack }).unwrap();
    g.respond(d.player, d.id, pick).unwrap();
    pay_to_priority(&mut g, u64::MAX, vec![]);
    settle(&mut g);
    assert_eq!(zone(&g, THEIR_BOLT), Zone::Graveyard { owner: P1 });
    assert_eq!(g.state.rules.players[0].life, Quantity::from(40));
    let noncreature_spells = Pred(vec![Atom::NotType {
        kind: CardKind::Creature,
    }]);
    assert_eq!(
        restricted_to(&g, noncreature_spells),
        [false, true, true, true]
    );
    Driver::pass(&mut g);
    let d = priority(&mut g, P1);
    let borrower = Driver::object(&g, BORROWER);
    for (action, expected) in [
        (
            Action::Cast {
                card: Driver::object(&g, THEIR_SECOND_BOLT),
            },
            false,
        ),
        (Action::CastBackFace { card: borrower }, false),
        (Action::Cast { card: borrower }, true),
    ] {
        let action = candidate(action);
        assert_eq!(d.candidates.contains(&action), expected, "{action:?}");
        assert_eq!(d.pick_one(&action).is_ok(), expected, "{action:?}");
    }
}
