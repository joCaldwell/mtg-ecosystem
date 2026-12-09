//! Reads of an object an instruction or a cost moved (CR 608.2h), from exact
//! current-cut source on private boards:
//! - "the sacrificed creature's power" in a spell reads the one permanent its
//!   additional cost sacrificed (CR 601.2b, 601.2h, 118.8).
//! - "that creature's power" after one player's sacrifice of one permanent
//!   reads the permanent the sacrifice took (CR 701.21a).
//! - "that creature's mana value" after a bounce reads the target as it last
//!   existed on the battlefield: the move took it to a hidden zone.
//!
//! Each read is of last-known information: under Glorious Anthem, the
//! sacrificed creature measures as it last existed on the battlefield, not
//! as the card in the graveyard. Every resolving board is replayed in all
//! trace modes at quanta 1 and u64::MAX. An action on a moved object, a
//! read shared by more than one instruction, and a cost of more than one
//! term keep their located rejection.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

use mtg_witness::record;

/// "As an additional cost to cast this spell, sacrifice a creature. Fling
/// deals damage equal to the sacrificed creature's power to any target."
const FLING: &str = record!("24227761-b50e-4b9e-93a2-e82d053b3e3d");
/// "Return target creature to its owner's hand. Create X 1/1 green Saproling
/// creature tokens, where X is that creature's mana value."
const AETHER_MUTATION: &str = record!("6697fe5b-90ac-4321-aa2f-cdc6ec283cb4");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn board(records: &[&str]) -> Board {
    let catalog = mtg_witness::catalog(records);
    Board::from_catalog(catalog, "e1-moved-reads").seed([11; 32])
}

/// Resolve to an empty stack at `quantum`, answering each resolution
/// sacrifice with `sacrifice`.
fn resolve(g: &mut Game, quantum: u64, sacrifice: &[ObjectId]) {
    for _ in 0..32 {
        let d = Driver::request(g, quantum);
        let answer = match &d.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => {
                g.checked_recoverable();
                return;
            }
            Reason::Priority => default_answer(&d),
            Reason::Sacrifice => d.pick_objects(sacrifice.to_vec()),
            reason => panic!("unexpected decision {reason:?}"),
        };
        g.reply(&d, answer);
    }
    panic!("no empty-stack priority");
}

/// Cast `card` at `target`, pay with `lands`, and sacrifice `cost` as the
/// spell's additional cost, checking the state with the cost paid.
fn cast_sacrificing(
    g: &mut Game,
    card: u32,
    target: Candidate<Rules>,
    lands: &[u32],
    cost: ObjectId,
) {
    Driver::cast(g, CardId(card));
    let d = g.req();
    let answer = d.pick_one(&target).unwrap();
    g.reply(&d, answer);
    Driver::pay(g, lands);
    let d = g.req();
    assert_eq!(d.reason, Reason::SacrificeCost, "{d:?}");
    let answer = d.pick_objects(vec![cost]);
    g.reply(&d, answer);
    paid(g);
}

/// The spell is on the stack with its cost paid: check the state there.
fn paid(g: &mut Game) {
    let d = g.req();
    assert_eq!(d.reason, Reason::Priority, "{d:?}");
    assert_eq!(g.state.rules.stack.len(), 1);
    g.checked_recoverable();
}

/// Cast `card` at `target` and pay with `lands`.
fn cast(g: &mut Game, card: u32, target: Candidate<Rules>, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    let d = g.req();
    let answer = d.pick_one(&target).unwrap();
    g.reply(&d, answer);
    Driver::pay(g, lands);
}

/// Fling sacrifices Grizzly Bears under Glorious Anthem and deals 3 damage
/// to the opponent: the bears' power as they last existed on the
/// battlefield, not the 2 of the card in the graveyard (CR 601.2h, 608.2h).
#[test]
fn fling_deals_the_sacrificed_creatures_last_known_power() {
    for quantum in [1, u64::MAX] {
        let mut g = Game::new(
            board(&[FLING])
                .hand(0, "Fling")
                .battlefield(0, "Grizzly Bears")
                .battlefield(0, "Glorious Anthem")
                .battlefield_n(0, "Mountain", 2)
                .libraries("Island", 10)
                .prepare(),
        );
        assert_eq!(g.life(P1.0), Quantity::from(40));
        let bears = g.obj(1);
        cast_sacrificing(&mut g, 0, Candidate::Player { player: P1 }, &[3, 4], bears);
        assert_eq!(g.card_zone(1), Some(Zone::Graveyard { owner: P0 }));
        resolve(&mut g, quantum, &[]);
        assert_eq!(g.life(P1.0), Quantity::from(37));
    }
}

/// CR 707.10: Twincast inherits the original Fling's paid fact. Its copy
/// deals 3 damage despite the creature's departure.
#[test]
fn copied_fling_keeps_its_original_paid_object() {
    let twincast = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
    let mut g = Game::new(
        board(&[FLING, twincast])
            .hand(0, "Fling")
            .hand(0, "Twincast")
            .battlefield(0, "Grizzly Bears")
            .battlefield(0, "Glorious Anthem")
            .battlefield_n(0, "Mountain", 2)
            .battlefield_n(0, "Island", 2)
            .empty_libraries()
            .prepare(),
    );
    let bears = g.obj(2);
    cast_sacrificing(&mut g, 0, Candidate::Player { player: P1 }, &[4, 5], bears);
    let original = g.state.rules.stack.last().unwrap();
    let original_id = original.id;
    let original_fact = original.sacrificed.clone().unwrap();
    assert_eq!(original_fact.characteristics.power, Some(3.into()));

    cast(&mut g, 1, Candidate::Stack { stack: original_id }, &[6, 7]);
    for _ in 0..g.live_players().len() {
        Driver::pass(&mut g);
    }
    let retarget = Driver::request(&mut g, 1);
    assert_eq!(retarget.reason, Reason::ResolveEntityChoice);
    let answer = retarget
        .pick_one(&Candidate::Player { player: P0 })
        .unwrap();
    g.reply(&retarget, answer);
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    let copy = g.state.rules.stack.last().unwrap();
    assert_ne!(copy.id, original_id);
    assert!(copy.paid.is_none());
    assert_eq!(copy.sacrificed.as_ref(), Some(&original_fact));
    g.checked_recoverable();
    resolve(&mut g, 1, &[]);
    assert_eq!(g.life(P0.0), 37.into());
    assert_eq!(g.life(P1.0), 37.into());
}

/// Aether Mutation returns Colossal Dreadmaw to its owner's hand and creates
/// six Saprolings: the read of a target a move took to a hidden zone uses
/// its last-known information (CR 608.2h, 400.2).
#[test]
fn aether_mutation_reads_the_returned_creatures_last_known_mana_value() {
    for quantum in [1, u64::MAX] {
        let b = board(&[AETHER_MUTATION])
            .hand(0, "Aether Mutation")
            .battlefield(1, "Colossal Dreadmaw")
            .battlefield(0, "Island")
            .battlefield(0, "Forest")
            .battlefield_n(0, "Forest", 3);
        let mut g = Game::new(b.libraries("Island", 10).prepare());
        let dreadmaw = g.obj(1);
        cast(
            &mut g,
            0,
            Candidate::Object { object: dreadmaw },
            &[2, 3, 4, 5, 6],
        );
        resolve(&mut g, quantum, &[]);
        assert_eq!(g.card_zone(1), Some(Zone::Hand { owner: P1 }));
        let saprolings = g
            .state
            .rules
            .objects
            .values()
            .filter(|o| {
                o.zone == Zone::Battlefield
                    && o.controller == P0
                    && g.state.rules.tokens.contains_key(&o.id.card)
            })
            .count();
        assert_eq!(saprolings, 6);
    }
}
