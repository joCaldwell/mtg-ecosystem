//! Resolution-time counts from exact current-cut source on private boards:
//! "where X is [a number]" and "+N/+N for each [filter]" are read as the
//! printed instruction is performed (CR 107.3, 608.2h), after the earlier
//! instructions of the same spell and after anything that resolved in
//! between casting and resolution. A P/T change keeps the value it read
//! (CR 611.2c). Every resolution is checked for state validity, a snapshot
//! round trip and journal replay at every quantum.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{Change, Verb};

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const CHAIN_REACTION: &str = record!("086b2564-9114-4ba2-94fd-b490f98f38a7");
const OVERWHELMING_STAMPEDE: &str = record!("e1e96802-fd0c-41f1-aa21-3287d75a0e88");
const SANGUIMANCY: &str = record!("f0a85525-b174-41d9-8871-870af29d3480");

const P0: PlayerId = PlayerId(0);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen resolution-count witness failed: {result:?}");
    };
    *definition
}

/// Seat 0 holds `card` (card 0) and then `hand`; it controls `lands` basic
/// lands of `land` (cards 1..=lands after the hand) and `mine`; seat 1
/// controls `theirs`.
struct Setup<'a> {
    card: &'a str,
    hand: &'a [&'a str],
    land: &'a str,
    mine: &'a [&'a str],
    theirs: &'a [&'a str],
}

/// The game and the ids of the lands that pay for card 0.
fn game(setup: Setup<'_>) -> (Game, Vec<u32>) {
    game_with(lowered(setup.card), setup)
}

fn game_with(definition: Definition, setup: Setup<'_>) -> (Game, Vec<u32>) {
    let name = definition.name.clone();
    let cost = &definition.characteristics.mana_cost;
    let lands = cost.colored.len() + cost.generic.to_u32().unwrap() as usize;
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(definition);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut b = Board::new(catalog, "r5-resolution-count-witness")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand(&name, 0, 0, true);
    for card in setup.hand {
        b = b.permanent_or_hand(card, 0, 0, true);
    }
    for _ in 0..lands {
        b = b.permanent_or_hand(setup.land, 0, 0, false);
    }
    for card in setup.mine {
        b = b.permanent_or_hand(card, 0, 0, false);
    }
    for card in setup.theirs {
        b = b.permanent_or_hand(card, 1, 1, false);
    }
    let first = 1 + setup.hand.len() as u32;
    (
        Game::new(b.libraries("Island", 6).seed([5; 32]).prepare()),
        (first..first + lands as u32).collect(),
    )
}

fn checked(g: &Game) {
    assert_restorable(g);
}

/// Pass priority until the stack is empty, then check and replay.
fn resolve(g: &mut Game) {
    for _ in 0..16 {
        let d = Driver::request(g, u64::MAX);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if g.state.rules.stack.is_empty() {
            break;
        }
        Driver::pass(g);
    }
    assert!(g.state.rules.stack.is_empty());
    checked(g);
    assert_recoverable((&*g).into());
}

fn cast(g: &mut Game, lands: &[u32], target: Option<ObjectId>) {
    Driver::cast(g, CardId(0));
    if let Some(object) = target {
        Driver::pick_object(g, object);
    }
    Driver::pay(g, lands);
}

fn hand(g: &Game) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == (Zone::Hand { owner: P0 }))
        .count()
}

fn stats(g: &Game, card: u32) -> (Quantity, Quantity) {
    let c = g.characteristics(Driver::object(g, card)).unwrap();
    (c.power.unwrap(), c.toughness.unwrap())
}

fn pt(power: i64, toughness: i64) -> (Quantity, Quantity) {
    (power.into(), toughness.into())
}

/// Chain Reaction: "deals X damage to each creature, where X is the number
/// of creatures on the battlefield." Four creatures exist when it is cast;
/// a Lightning Bolt cast in response kills one, so X is three when Chain
/// Reaction resolves (CR 608.2h).
#[test]
fn chain_reaction_counts_creatures_as_it_resolves_not_as_it_is_cast() {
    let (mut g, lands) = game(Setup {
        card: CHAIN_REACTION,
        hand: &["Lightning Bolt"],
        land: "Mountain",
        mine: &["Mountain", "Colossal Dreadmaw"],
        theirs: &["Grizzly Bears", "Grizzly Bears", "Grizzly Bears"],
    });
    let (bolt_land, dreadmaw, bear) = (6, 7, 8);
    cast(&mut g, &lands, None);
    Driver::cast(&mut g, CardId(1));
    let bear = Driver::object(&g, bear);
    Driver::pick_object(&mut g, bear);
    Driver::pay(&mut g, &[bolt_land]);
    resolve(&mut g);
    let dreadmaw = g.current(Driver::object(&g, dreadmaw)).unwrap();
    assert_eq!(dreadmaw.zone, Zone::Battlefield);
    assert_eq!(dreadmaw.marked_damage, 3.into());
    for bear in 8..11 {
        let zone = g.current(Driver::object(&g, bear)).unwrap().zone;
        assert_eq!(zone, Zone::Graveyard { owner: PlayerId(1) });
    }
}

/// Overwhelming Stampede: "creatures you control gain trample and get
/// +X/+X, where X is the greatest power among creatures you control." X is
/// read once; the change does not grow as it raises that power (CR 611.2c).
#[test]
fn overwhelming_stampede_reads_the_greatest_power_once() {
    let (mut g, lands) = game(Setup {
        card: OVERWHELMING_STAMPEDE,
        hand: &[],
        land: "Forest",
        mine: &["Grizzly Bears", "Colossal Dreadmaw"],
        theirs: &["Colossal Dreadmaw", "Grizzly Bears"],
    });
    assert!(crate::has_verb(
        &lowered(OVERWHELMING_STAMPEDE),
        |verb| matches!(
            verb,
            Verb::Continuous { changes, .. }
                if changes.iter().any(|change| matches!(
                    change,
                    Change::PowerToughness { power, .. }
                        if !matches!(power, mtg_contracts::kir::Amount::Fixed { .. })
                ))
        )
    ));
    cast(&mut g, &lands, None);
    resolve(&mut g);
    assert_eq!(stats(&g, 6), pt(8, 8));
    assert_eq!(stats(&g, 7), pt(12, 12));
    assert_eq!(stats(&g, 8), pt(6, 6));
    assert_eq!(stats(&g, 9), pt(2, 2));
}

/// Sanguimancy: "You draw X cards and you lose X life, where X is your
/// devotion to black." Both instructions read the same devotion: the
/// counted draws change neither the battlefield nor a mana cost.
#[test]
fn sanguimancy_draws_and_loses_its_devotion() {
    let (mut g, lands) = game(Setup {
        card: SANGUIMANCY,
        hand: &[],
        land: "Swamp",
        mine: &["Vampire Nighthawk", "Typhoid Rats"],
        theirs: &["Vampire Nighthawk"],
    });
    let mut life = g.state.rules.players[0].life.clone();
    life.subtract(&Quantity::from(3));
    cast(&mut g, &lands, None);
    resolve(&mut g);
    assert_eq!(hand(&g), 3);
    assert_eq!(g.state.rules.players[0].life, life);
}
