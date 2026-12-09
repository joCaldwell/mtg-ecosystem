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
//! Adventure (CR 716.3b), a modal double-faced card's chosen face (CR
//! 712.8c) or a face-down spell's (CR 708.4); a land face is played, not
//! cast (CR 305.1).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{Atom, PlayerAction, Pred, Tiers};
use mtg_contracts::{CardKind, Color};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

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
    let defs = RULES
        .into_iter()
        .map(|raw| mtg_witness::lower_tiers(raw, Tiers::EXECUTES))
        .chain(OTHERS.into_iter().map(mtg_witness::lower));
    let mut catalog = mtg_witness::catalog_defs(defs);
    // A test-only "{T}: this deals 1 damage to any target".
    let nighthawk = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Vampire Nighthawk")
        .unwrap();
    Driver::add_damage_activation(nighthawk, 1.into());
    catalog
}

fn board_for_rules(spec: &str) -> Game {
    for raw in RULES {
        mtg_witness::lower_tiers(raw, Tiers::EXECUTES);
    }
    let records: Vec<_> = RULES.into_iter().chain(OTHERS).collect();
    let g = setup(&records, &format!("any; seed=49; {spec}; libs Island*8"));
    g.checked_recoverable();
    g
}

fn cast_of(g: &Game, id: u32) -> Candidate<Rules> {
    Candidate::Action {
        action: Action::Cast { card: g.obj(id) },
    }
}

/// The next priority decision, which belongs to `seat`.
fn priority(g: &mut Game, seat: PlayerId) -> Decision<Rules> {
    let d = g.req();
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
        let d = g.req();
        if d.reason == Reason::Priority
            && d.player == holder
            && g.state.rules.turn_owner == owner
            && g.state.rules.turn.step == step
            && g.state.rules.stack.is_empty()
        {
            g.checked_recoverable();
            return;
        }
        let answer = match d.reason {
            Reason::Priority => default_answer(&d),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.reply(&d, answer);
    }
    panic!("never reached {owner:?} {step:?}");
}

/// Dromoka: in seat 0's turn no opponent is offered a cast, even with
/// seat 0's spell on the stack, while seat 1 may still activate an
/// ability; seat 0 casts. Once Dromoka is exiled, seat 1 is offered the
/// cast again in the same turn.
#[test]
fn dromoka_stops_opponents_casting_in_your_turn_until_it_leaves() {
    let mut g = Board::from_catalog(catalog(), "cast-prohibitions")
        .battlefield(0, "Dragonlord Dromoka")
        .hand(0, "Lightning Bolt")
        .battlefield(0, "Mountain")
        .hand(0, "Swords to Plowshares")
        .battlefield(0, "Plains")
        .hand(1, "Lightning Bolt")
        .battlefield(1, "Mountain")
        .battlefield(1, "Vampire Nighthawk")
        .libraries("Island", 8)
        .seed([49; 32])
        .start();
    g.checked_recoverable();
    assert_eq!(restricted(&g), [false, true, true, true]);
    assert!(offered(&mut g, P0, 1));
    exec(&mut g, "play 1 t=p1 prio; recover; pass");
    assert!(!offered(&mut g, P1, 5));
    check(&g, "can_act 7=y");
    exec(&mut g, "settle; play 3 t=0 check");
    check(&g, "zone 0=E");
    assert_eq!(restricted(&g), [false; 4]);
    exec(&mut g, "pass");
    assert!(offered(&mut g, P1, 5));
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
    let mut g = board_for_rules(
        "0B Tidal Barracuda; 0H Grizzly Bears; 0B Forest; 1H Grizzly Bears; 1H Sagu Mauler; 1B Forest*3",
    );
    assert_eq!(restricted(&g), [false, true, true, true]);
    Driver::pass(&mut g);
    let d = priority(&mut g, P1);
    let face_down = Candidate::Action {
        action: Action::CastFaceDown {
            card: g.obj(MAULER),
        },
    };
    assert!(!d.candidates.contains(&cast_of(&g, THEIR_BEARS)));
    assert!(!d.candidates.contains(&face_down));
    assert!(d.pick_one(&face_down).is_err());

    at(&mut g, P1, P1, TurnStep::Upkeep);
    assert_eq!(restricted(&g), [false; 4]);
    assert!(offered(&mut g, P1, THEIR_BEARS));
    g.play_spell(THEIR_BEARS).resolve();
    g.checked_recoverable();
    assert_eq!(g.card_zone(THEIR_BEARS).unwrap(), Zone::Battlefield);
    at(&mut g, P0, P1, TurnStep::Upkeep);
    assert!(offered(&mut g, P0, BEARS));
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
    let mut g = board_for_rules(
        "0H Silence; 0B Plains; 0H Lightning Bolt; 0B Mountain; 1H Lightning Bolt*2; \
         1B Mountain*2; 2H Lightning Bolt; 2B Mountain; 3H Lightning Bolt; 3B Mountain",
    );
    check(&g, "life 0=40");
    exec(&mut g, "pass");
    priority(&mut g, P1);
    exec(&mut g, "play 4 t=p0 prio");
    for seat in [P1, P2, P3] {
        priority(&mut g, seat);
        Driver::pass(&mut g);
    }
    priority(&mut g, P0);
    exec(&mut g, "play 0 prio");
    for seat in [P0, P1, P2, P3] {
        priority(&mut g, seat);
        Driver::pass(&mut g);
    }
    priority(&mut g, P0);
    check(&g, "zone 0=G0; stack=1");
    assert_eq!(restricted(&g), [false, true, true, true]);
    g.checked_recoverable();

    for (seat, card) in [(P0, 2), (P1, 5), (P2, 8), (P3, 10)] {
        offered_then_pass(&mut g, seat, card, seat == P0);
    }
    priority(&mut g, P0);
    check(&g, "stack=0; life 0=37; zone 4=G1");
    at(&mut g, P1, P1, TurnStep::Upkeep);
    assert_eq!(restricted(&g), [false; 4]);
    for (seat, card) in [(P1, 5), (P2, 8), (P3, 10)] {
        offered_then_pass(&mut g, seat, card, true);
    }
    assert!(offered(&mut g, P0, 2));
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
/// Lightning Bolt and the Adventure Swift Spiral (CR 716.3b: an instant)
/// are offered, and Tangled Vale is played (CR 305.1). Only seat 0's view
/// shows the rule. Swift Spiral exiles Steel Golem, and Grizzly Bears is
/// offered again.
#[test]
fn steel_golem_stops_its_controller_casting_creature_spells() {
    const BEARS: u32 = 1;
    const TWINS: u32 = 2;
    const FLORAHEDRON: u32 = 3;
    const MAULER: u32 = 4;
    const BOLT: u32 = 5;
    let mut g = board_for_rules(
        "0B Steel Golem; 0H Grizzly Bears; 0H Twining Twins; 0H Tangled Florahedron; \
         0H Sagu Mauler; 0H Lightning Bolt; 0B Plains; 0B Island*2; 0B Forest*2; 0B Mountain",
    );
    assert_eq!(
        restricted_to(&g, creature_spells()),
        [true, false, false, false]
    );
    let d = priority(&mut g, P0);
    let twins = g.obj(TWINS);
    let florahedron = g.obj(FLORAHEDRON);
    for (action, expected) in [
        (Action::Cast { card: g.obj(BEARS) }, false),
        (Action::Cast { card: twins }, false),
        (Action::Cast { card: florahedron }, false),
        (
            Action::CastFaceDown {
                card: g.obj(MAULER),
            },
            false,
        ),
        (Action::Cast { card: g.obj(BOLT) }, true),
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
    exec(&mut g, "land_back 3; req; recover");
    check(&g, "zone 3=B");
    exec(&mut g, "cast_back 2; t 0; pay; recover; settle");
    check(&g, "zone 0=E; zone 2=E");
    assert_eq!(restricted(&g), [false; 4]);
    assert!(offered(&mut g, P0, BEARS));
}

/// Llawan: seat 0's opponents can't cast blue creature spells. In seat
/// 1's turn seat 1 is not offered Storm Crow or Brazen Borrower, but is
/// offered Grizzly Bears and the blue instant Petty Theft, which returns
/// Llawan to seat 0's hand; Storm Crow is offered after it. Seat 0 casts
/// its own Storm Crow.
#[test]
fn llawan_stops_opponents_casting_blue_creature_spells() {
    const CROW: u32 = 1;
    const THEIR_CROW: u32 = 4;
    const BORROWER: u32 = 5;
    const THEIR_BEARS: u32 = 6;
    let mut g = board_for_rules(
        "0B Llawan, Cephalid Empress; 0H Storm Crow; 0B Island*2; 1H Storm Crow; \
         1H Brazen Borrower; 1H Grizzly Bears; 1B Island*3; 1B Forest*2",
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
    let borrower = g.obj(BORROWER);
    for (action, expected) in [
        (
            Action::Cast {
                card: g.obj(THEIR_CROW),
            },
            false,
        ),
        (Action::Cast { card: borrower }, false),
        (
            Action::Cast {
                card: g.obj(THEIR_BEARS),
            },
            true,
        ),
        (Action::CastBackFace { card: borrower }, true),
    ] {
        let action = candidate(action);
        assert_eq!(d.candidates.contains(&action), expected, "{action:?}");
        assert_eq!(d.pick_one(&action).is_ok(), expected, "{action:?}");
    }
    exec(&mut g, "cast_back 5; t 0; pay; recover; settle");
    check(&g, "zone 0=H0");
    assert_eq!(restricted(&g), [false; 4]);
    assert!(offered(&mut g, P1, THEIR_CROW));
}
