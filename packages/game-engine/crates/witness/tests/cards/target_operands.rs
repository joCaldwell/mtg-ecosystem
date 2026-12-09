//! Wave C lane A: target and selection operands from exact current-cut source
//! on private boards. Controller-qualified targets, damage to a target
//! creature, +1/+1 counters on each creature you control, the source
//! permanent as an operand, and an up-to-one target that may be omitted.
//! Every decision is checked for state validity and an exact snapshot round
//! trip; every finished resolution replays from its journal.
//! Pinned CR 109.5, 115.1d, 122.6, 400.7, 601.2c, 608.2b/h, 701.26, 903.9b:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::Tiers;
use mtg_core::testkit::*;

use mtg_witness::record;

const BLOSSOMING_DEFENSE: &str = record!("5a851367-1c4a-4cc9-a9c3-3d2775986b4c");
const EXCLUSION_MAGE: &str = record!("fd28fe55-36cd-4242-8dd4-edb58fbb9895");
const BLINKING_SPIRIT: &str = record!("a26f6958-9bc8-46f8-8ca7-7f55098e1291");
const SELENIA: &str = record!("3db1ac09-e35a-4f50-97c4-f65dbc28daef");

/// A main-phase board whose catalog adds `cards`, each compiled
/// from frozen source and checked against its expected execution tiers.
fn board(cards: &[(&str, Tiers)]) -> Board {
    let catalog = mtg_witness::catalog_defs(
        cards
            .iter()
            .map(|&(raw, tiers)| mtg_witness::lower_tiers(raw, tiers)),
    );
    Board::from_catalog(catalog, "r4-target-operands")
}

/// The pending target decision for seat 0, after a check.
fn targets(g: &mut Game) -> Decision<Rules> {
    let d = g.req();
    assert_eq!(d.player, PlayerId(0), "{d:?}");
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    assert_restorable(g);
    d
}

fn offers(d: &Decision<Rules>, object: ObjectId) -> bool {
    d.candidates.contains(&Candidate::Object { object })
}

fn answer_targets(g: &mut Game, d: &Decision<Rules>, objects: &[ObjectId]) {
    let picks = objects
        .iter()
        .map(|object| d.index(&Candidate::Object { object: *object }).unwrap())
        .collect();
    g.reply(d, Answer::Pick { picks: vec![picks] });
}

/// Pass priority until a decision other than priority is pending.
fn pass_until_choice(g: &mut Game) -> Decision<Rules> {
    for _ in 0..24 {
        let d = g.req();
        if d.reason != Reason::Priority {
            return d;
        }
        Driver::pass(g);
    }
    panic!("no pending choice");
}

/// Blossoming Defense: "Target creature you control gets +2/+2 and gains
/// hexproof until end of turn." Only the caster's creature is offered
/// (CR 109.5, 601.2c).
#[test]
fn blossoming_defense_targets_only_a_creature_you_control() {
    let prepared = board(&[(BLOSSOMING_DEFENSE, Tiers::EXECUTES)])
        .hand(0, "Blossoming Defense")
        .battlefield(0, "Forest")
        .battlefield(0, "Grizzly Bears")
        .battlefield(1, "Grizzly Bears")
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let (mine, theirs) = (g.obj(2), g.obj(3));
    Driver::cast(&mut g, CardId(0));
    let d = targets(&mut g);
    assert!(offers(&d, mine));
    assert!(!offers(&d, theirs));
    answer_targets(&mut g, &d, &[mine]);
    Driver::pay(&mut g, &[1]);
    g.settle_and_recover();
    let pumped = g.characteristics(mine).unwrap();
    assert_eq!(
        (pumped.power, pumped.toughness),
        (Some(4.into()), Some(4.into()))
    );
    assert!(g.current_keywords(mine).contains(&KeywordAbility::Hexproof));
    assert!(
        !g.current_keywords(theirs)
            .contains(&KeywordAbility::Hexproof)
    );
}

/// Exclusion Mage: "When this creature enters, return target creature an
/// opponent controls to its owner's hand." The trigger offers only the
/// opponent's creature (CR 109.5, 603.3d).
#[test]
fn exclusion_mage_returns_only_an_opponents_creature() {
    let prepared = board(&[(EXCLUSION_MAGE, Tiers::EXECUTES)])
        .hand(0, "Exclusion Mage")
        .battlefield_n(0, "Island", 3)
        .battlefield(0, "Grizzly Bears")
        .battlefield(1, "Grizzly Bears")
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let (mine, theirs) = (g.obj(4), g.obj(5));
    g.play_spell(0).pay(&[1, 2, 3]).to_priority();
    pass_until_choice(&mut g);
    let d = targets(&mut g);
    assert!(offers(&d, theirs));
    assert!(!offers(&d, mine));
    assert!(!offers(&d, g.obj(0)));
    answer_targets(&mut g, &d, &[theirs]);
    g.settle_and_recover();
    assert_eq!(g.card_zone(5).unwrap(), Zone::Hand { owner: PlayerId(1) });
    assert_eq!(g.card_zone(4).unwrap(), Zone::Battlefield);
}

/// Blinking Spirit: "{0}: Return this creature to its owner's hand." Two
/// activations: the first to resolve returns it; the second finds a new
/// object in the hand and does nothing (CR 400.7).
#[test]
fn blinking_spirit_returns_its_own_battlefield_incarnation_once() {
    let prepared = board(&[(BLINKING_SPIRIT, Tiers::EXECUTES)])
        .battlefield(0, "Blinking Spirit")
        .libraries("Plains", 2)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    for _ in 0..2 {
        g.activate(0, 0);
        // The {0} activation requires no mana payment (CR 601.2g, 602.2b).
        assert_eq!(g.req().reason, Reason::Priority);
    }
    assert_eq!(g.state.rules.stack.len(), 2);
    assert_restorable(&g);
    while g.state.rules.stack.len() == 2 {
        Driver::pass(&mut g);
    }
    let hand = Zone::Hand { owner: PlayerId(0) };
    assert_eq!(g.card_zone(0).unwrap(), hand);
    assert_eq!(g.state.rules.stack.len(), 1);
    assert_restorable(&g);
    g.settle_and_recover();
    assert_eq!(g.card_zone(0).unwrap(), hand);
}

/// Selenia, Dark Angel as a commander: "Pay 2 life: Return Selenia to its
/// owner's hand." The owner may put the commander into the command zone
/// instead (CR 903.9b); the pending choice validates and recovers.
#[test]
fn selenia_returning_itself_offers_the_command_zone() {
    for to_command in [true, false] {
        let prepared = board(&[(SELENIA, Tiers::EXECUTES)])
            .battlefield(0, "Selenia, Dark Angel")
            .commander(CardId(0))
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let before = g.state.rules.players[0].life.clone();
        g.activate(0, 0);
        let d = pass_until_choice(&mut g);
        assert!(
            matches!(&d.reason, Reason::CommanderReturn { destination, .. }
                if *destination == Zone::Hand { owner: PlayerId(0) }),
            "{d:?}"
        );
        g.checked_recoverable();
        let flag = if to_command {
            Flag::CommandZone
        } else {
            Flag::Destination
        };
        g.respond(
            d.player,
            d.id,
            d.pick_one(&Candidate::Flag { flag }).unwrap(),
        )
        .unwrap();
        g.settle_and_recover();
        let mut paid = before.clone();
        paid.add(&Quantity::from(-2));
        assert_eq!(g.state.rules.players[0].life, paid);
        assert_eq!(
            g.card_zone(0).unwrap(),
            if to_command {
                Zone::Command { owner: PlayerId(0) }
            } else {
                Zone::Hand { owner: PlayerId(0) }
            }
        );
    }
}

mod resolution_selections;
mod target_groups;

mod graveyard;

/// CR 115.3, 601.2b–c, 608.2b: choose X first, then announce X distinct
/// artifacts. Every legal member of the occurrence resolves together.
#[test]
fn by_force_announces_exactly_x_distinct_targets() {
    let prepared = board(&[(
        record!("7ce950fb-e065-45d3-aeff-f8c475460754"),
        Tiers::EXECUTES,
    )])
    .hand(0, "By Force")
    .battlefield_n(0, "Mountain", 3)
    .battlefield(1, "Sol Ring")
    .battlefield(0, "Sol Ring")
    .empty_libraries()
    .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    let x = g.req();
    assert_eq!(x.reason, Reason::AnnounceX);
    assert!(matches!(&x.shape, Shape::Number { max: Some(max), .. } if *max == 2.into()));
    g.respond(x.player, x.id, Answer::Number { value: 2.into() })
        .unwrap();
    let d = targets(&mut g);
    assert_recoverable((&g).into());
    let first = g.obj(4);
    let second = g.obj(5);
    let first_index = d.index(&Candidate::Object { object: first }).unwrap();
    assert!(
        g.respond(
            d.player,
            d.id,
            Answer::Pick {
                picks: vec![vec![first_index; 2]]
            }
        )
        .is_err()
    );
    answer_targets(&mut g, &d, &[first, second]);
    Driver::pay(&mut g, &[1, 2, 3]);
    g.settle_and_recover();
    assert_eq!(
        g.card_zone(4).unwrap(),
        Zone::Graveyard { owner: PlayerId(1) }
    );
    assert_eq!(
        g.card_zone(5).unwrap(),
        Zone::Graveyard { owner: PlayerId(0) }
    );
}
