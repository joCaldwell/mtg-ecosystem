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
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "As an additional cost to cast this spell, sacrifice a creature. Fling
/// deals damage equal to the sacrificed creature's power to any target."
const FLING: &str = record!("24227761-b50e-4b9e-93a2-e82d053b3e3d");
/// "As an additional cost to cast this spell, sacrifice a creature. Draw
/// cards equal to the sacrificed creature's power."
const LIFES_LEGACY: &str = record!("cb7baa46-7963-4d45-9a6e-e3c34db3c0e6");
/// "Target player sacrifices a creature of their choice. You draw cards
/// equal to that creature's power."
const TWISTED_JUSTICE: &str = record!("89c5dec1-cefe-4ce3-a9df-b5cb9fa73b35");
/// "Return target creature to its owner's hand. Create X 1/1 green Saproling
/// creature tokens, where X is that creature's mana value."
const AETHER_MUTATION: &str = record!("6697fe5b-90ac-4321-aa2f-cdc6ec283cb4");
/// "When this creature enters, sacrifice another creature. You gain X life
/// and draw X cards, where X is that creature's power."
const DISCIPLE_OF_BOLAS: &str = record!("8f2c8498-5b10-4ec7-8678-598c90987556");
/// "Kicker {R} ... Destroy target artifact or enchantment. If this spell
/// was kicked, it deals damage equal to that permanent's mana value to
/// target creature."
const ORIMS_THUNDER: &str = record!("380429d5-82db-449c-b9b9-3e82ab987972");
/// "As an additional cost to cast this spell, discard a card and sacrifice a
/// creature. Two target creatures each get -13/-13 until end of turn."
const RUTHLESS_DISPOSAL: &str = record!("dcd12cb6-6920-4bff-af73-104ad32f7d59");

/// "When another creature enters, sacrifice this creature and it deals 3
/// damage to target player or planeswalker."
const MOGG_BOMBERS: &str = record!("69812cd2-9885-45ed-9d79-658597bfeb8b");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn board(records: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("moved-read witness failed to lower: {result:?}");
        };
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "e1-moved-reads")
        .step(TurnStep::PrecombatMain)
        .seats(2)
        .seed([11; 32])
}

/// State validation, an exact snapshot round trip, and replay from the
/// journal in every trace mode.
fn checked(g: &Game) {
    g.validate_state().unwrap();
    let snapshot = g.snapshot().unwrap();
    let restored = Game::restore(g.prepared.as_ref().clone(), &snapshot).unwrap();
    assert_eq!(restored.snapshot().unwrap(), snapshot);
    assert_recoverable(g.into());
}

/// Resolve to an empty stack at `quantum`, answering each resolution
/// sacrifice with `sacrifice`.
fn resolve(g: &mut Game, quantum: u64, sacrifice: &[ObjectId]) {
    for _ in 0..32 {
        let d = Driver::request(g, quantum);
        let answer = match &d.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => {
                checked(g);
                return;
            }
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Sacrifice => d.pick_objects(sacrifice.to_vec()),
            reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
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
    let d = Driver::request(g, u64::MAX);
    let answer = d.pick_one(&target).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    Driver::pay(g, lands);
    let d = Driver::request(g, u64::MAX);
    assert_eq!(d.reason, Reason::SacrificeCost, "{d:?}");
    let answer = d.pick_objects(vec![cost]);
    g.respond(d.player, d.id, answer).unwrap();
    paid(g);
}

/// The spell is on the stack with its cost paid: check the state there.
fn paid(g: &mut Game) {
    let d = Driver::request(g, u64::MAX);
    assert_eq!(d.reason, Reason::Priority, "{d:?}");
    assert_eq!(g.state.rules.stack.len(), 1);
    checked(g);
}

/// Cast `card` at `target` and pay with `lands`.
fn cast(g: &mut Game, card: u32, target: Candidate<Rules>, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    let d = Driver::request(g, u64::MAX);
    let answer = d.pick_one(&target).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    Driver::pay(g, lands);
}

fn zone(g: &Game, card: u32) -> Option<Zone> {
    g.zone(Driver::object(g, card))
}

fn life(g: &Game, seat: PlayerId) -> Quantity {
    g.state.rules.players[seat.0 as usize].life.clone()
}

fn hand(g: &Game, seat: PlayerId) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Hand { owner: seat })
        .count()
}

fn rejection(raw: &str) -> String {
    match mtg_witness::compile_pinned(raw) {
        mtg_compiler::CompileResult::Unsupported { reason, .. } => reason,
        other => panic!("expected a located rejection: {other:?}"),
    }
}

/// Fling sacrifices Grizzly Bears under Glorious Anthem and deals 3 damage
/// to the opponent: the bears' power as they last existed on the
/// battlefield, not the 2 of the card in the graveyard (CR 601.2h, 608.2h).
#[test]
fn fling_deals_the_sacrificed_creatures_last_known_power() {
    for quantum in [1, u64::MAX] {
        let mut g = Game::new(
            board(&[FLING])
                .permanent_or_hand("Fling", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Glorious Anthem", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .libraries("Island", 10)
                .prepare(),
        );
        assert_eq!(life(&g, P1), Quantity::from(40));
        let bears = Driver::object(&g, 1);
        cast_sacrificing(&mut g, 0, Candidate::Player { player: P1 }, &[3, 4], bears);
        assert_eq!(zone(&g, 1), Some(Zone::Graveyard { owner: P0 }));
        resolve(&mut g, quantum, &[]);
        assert_eq!(life(&g, P1), Quantity::from(37));
    }
}

/// CR 707.10: Twincast inherits the original Fling's paid fact. Its copy
/// deals 3 damage despite the creature's departure.
#[test]
fn copied_fling_keeps_its_original_paid_object() {
    let twincast = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
    let mut g = Game::new(
        board(&[FLING, twincast])
            .permanent_or_hand("Fling", 0, 0, true)
            .permanent_or_hand("Twincast", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Glorious Anthem", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .prepare(),
    );
    let bears = Driver::object(&g, 2);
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
    g.respond(retarget.player, retarget.id, answer).unwrap();
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    let copy = g.state.rules.stack.last().unwrap();
    assert_ne!(copy.id, original_id);
    assert!(copy.paid.is_none());
    assert_eq!(copy.sacrificed.as_ref(), Some(&original_fact));
    checked(&g);
    resolve(&mut g, 1, &[]);
    assert_eq!(life(&g, P0), 37.into());
    assert_eq!(life(&g, P1), 37.into());
}

/// Life's Legacy sacrifices Colossal Dreadmaw and draws six cards: the same
/// cost read in a second, unrelated consumer (CR 601.2h, 608.2h, 121.2).
#[test]
fn lifes_legacy_draws_the_sacrificed_creatures_power() {
    for quantum in [1, u64::MAX] {
        let mut g = Game::new(
            board(&[LIFES_LEGACY])
                .permanent_or_hand("Life's Legacy", 0, 0, true)
                .permanent_or_hand("Colossal Dreadmaw", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .libraries("Island", 10)
                .prepare(),
        );
        let dreadmaw = Driver::object(&g, 1);
        let bears = Driver::object(&g, 2);
        // Only a creature the caster controls pays the cost; a target is
        // not chosen, so the cast goes straight to mana.
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[3, 4]);
        let d = Driver::request(&mut g, u64::MAX);
        assert_eq!(d.reason, Reason::SacrificeCost, "{d:?}");
        assert!(d.index(&Candidate::Object { object: bears }).is_none());
        let answer = d.pick_objects(vec![dreadmaw]);
        g.respond(d.player, d.id, answer).unwrap();
        paid(&mut g);
        assert_eq!(zone(&g, 1), Some(Zone::Graveyard { owner: P0 }));
        let before = hand(&g, P0);
        resolve(&mut g, quantum, &[]);
        assert_eq!(hand(&g, P0), before + 6);
    }
}

/// Twisted Justice: the opponent sacrifices the Dreadmaw they control
/// under their Glorious Anthem, and its caster draws seven, the power the
/// Dreadmaw last had on the battlefield. The sacrificed creature is owned
/// by the caster, so it goes to the caster's graveyard (CR 701.21a, 608.2h).
/// With no creature to sacrifice, nothing is read and no card is drawn.
#[test]
fn twisted_justice_draws_the_sacrificed_creatures_last_known_power() {
    for quantum in [1, u64::MAX] {
        for opposed in [true, false] {
            let mut b = board(&[TWISTED_JUSTICE])
                .permanent_or_hand("Twisted Justice", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false);
            for _ in 0..4 {
                b = b.permanent_or_hand("Swamp", 0, 0, false);
            }
            b = b.permanent_or_hand("Glorious Anthem", 1, 1, false);
            if opposed {
                b = b
                    .permanent_or_hand("Colossal Dreadmaw", 0, 1, false)
                    .permanent_or_hand("Grizzly Bears", 1, 1, false);
            }
            let mut g = Game::new(b.libraries("Island", 10).prepare());
            let before = hand(&g, P0);
            cast(
                &mut g,
                0,
                Candidate::Player { player: P1 },
                &[1, 2, 3, 4, 5, 6],
            );
            if !opposed {
                resolve(&mut g, quantum, &[]);
                assert_eq!(hand(&g, P0), before - 1);
                continue;
            }
            let dreadmaw = Driver::object(&g, 8);
            resolve(&mut g, quantum, &[dreadmaw]);
            assert_eq!(zone(&g, 8), Some(Zone::Graveyard { owner: P0 }));
            assert_eq!(zone(&g, 9), Some(Zone::Battlefield));
            assert_eq!(hand(&g, P0), before - 1 + 7);
        }
    }
}

/// Aether Mutation returns Colossal Dreadmaw to its owner's hand and creates
/// six Saprolings: the read of a target a move took to a hidden zone uses
/// its last-known information (CR 608.2h, 400.2).
#[test]
fn aether_mutation_reads_the_returned_creatures_last_known_mana_value() {
    for quantum in [1, u64::MAX] {
        let mut b = board(&[AETHER_MUTATION])
            .permanent_or_hand("Aether Mutation", 0, 0, true)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false);
        for _ in 0..3 {
            b = b.permanent_or_hand("Forest", 0, 0, false);
        }
        let mut g = Game::new(b.libraries("Island", 10).prepare());
        let dreadmaw = Driver::object(&g, 1);
        cast(
            &mut g,
            0,
            Candidate::Object { object: dreadmaw },
            &[2, 3, 4, 5, 6],
        );
        resolve(&mut g, quantum, &[]);
        assert_eq!(zone(&g, 1), Some(Zone::Hand { owner: P1 }));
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

/// Mogg Bombers' trigger sacrifices Bombers, then "it" deals 3 damage: a
/// source that has left is read from its last-known information (CR 608.2h,
/// last sentence). After an Unsummon in response nothing is sacrificed, and
/// the damage, which does not depend on the sacrifice, is still dealt.
#[test]
fn mogg_bombers_deals_damage_after_it_leaves() {
    for quantum in [1, u64::MAX] {
        for respond in [false, true] {
            let mut g = Game::new(
                board(&[MOGG_BOMBERS])
                    .permanent_or_hand("Mogg Bombers", 0, 0, false)
                    .permanent_or_hand("Grizzly Bears", 0, 0, true)
                    .permanent_or_hand("Forest", 0, 0, false)
                    .permanent_or_hand("Forest", 0, 0, false)
                    .permanent_or_hand("Unsummon", 0, 0, true)
                    .permanent_or_hand("Island", 0, 0, false)
                    .libraries("Island", 10)
                    .prepare(),
            );
            let bombers = Driver::object(&g, 0);
            Driver::cast(&mut g, CardId(1));
            Driver::pay(&mut g, &[2, 3]);
            let d = loop {
                let d = Driver::request(&mut g, quantum);
                if d.reason != Reason::Priority {
                    break d;
                }
                let answer = mtg_witness::temporary::pass(&d);
                g.respond(d.player, d.id, answer).unwrap();
            };
            assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
            let answer = d.pick_one(&Candidate::Player { player: P1 }).unwrap();
            g.respond(d.player, d.id, answer).unwrap();
            paid(&mut g);
            if respond {
                Driver::cast(&mut g, CardId(4));
                Driver::pick_object(&mut g, bombers);
                Driver::pay(&mut g, &[5]);
            }
            resolve(&mut g, quantum, &[]);
            assert_eq!(life(&g, P1), Quantity::from(37));
            let left = if respond {
                Zone::Hand { owner: P0 }
            } else {
                Zone::Graveyard { owner: P0 }
            };
            assert_eq!(zone(&g, 0), Some(left));
        }
    }
}

/// Neighbours that keep their located rejection: a read shared by two
/// instructions (Disciple of Bolas's "X" outlives one step's result), a
/// target announced only when kicked (Orim's Thunder, whose "it" is the
/// spell and whose "that permanent's mana value" reads the destroyed
/// target), and an additional cost of two terms, which records no single object
/// (Ruthless Disposal).
#[test]
fn other_moved_object_reads_stay_located() {
    for (raw, reason) in [
        (DISCIPLE_OF_BOLAS, "operand:bindings:linked_result_lifetime"),
        (ORIMS_THUNDER, "cell:target:cost_conditional_announcement"),
        (RUTHLESS_DISPOSAL, "kind:additional-cost:terms"),
    ] {
        assert_eq!(rejection(raw), reason);
    }
}

/// A cast that sacrifices in place of its mana cost from a graveyard records
/// a different payment from the one "the sacrificed creature" names, so a
/// definition with both earns no execution tier (CR 601.2h, 118.8).
#[test]
fn a_graveyard_sacrifice_payment_records_no_single_cost_object() {
    let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile_pinned(FLING)
    else {
        panic!("Fling lowers");
    };
    let mut fling = *definition;
    assert_eq!(definition_tiers(&fling).unwrap(), Tiers::EXECUTES);
    fling.graveyard_costs = fling.spell.as_ref().unwrap().additional_costs.clone();
    fling.flashback = Some(fling.characteristics.mana_cost.clone());
    assert!(definition_tiers(&fling).is_err());
}
