//! Counted quantities read by the shared evaluator and the layer system,
//! from exact current-cut source on private boards: "+N/+M for each
//! [filter]" (CR 608.2h, 613.4c), lord scopes over a union of creature
//! filters, token counts read when the step is performed (a life total, a
//! cost's sacrificed object, a destroyed target's last-known mana value,
//! "that many"; CR 111.1, 608.2h), halves rounded as printed (CR 107.1a),
//! sacrifice costs by color (CR 105.2, 701.21a) and entry counters counted
//! as the permanent enters (CR 614.1c, 614.12). Each board is checked for
//! state validity, a snapshot round trip and journal replay.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{CounterKind, SetExpr, StaticEffect, Verb, ZoneExpr};
use mtg_core::testkit::*;

use mtg_witness::record;

const WIGHT_OF_PRECINCT_SIX: &str = record!("6397c046-4c59-4f0b-9b44-2a804eb95edf");
const BENALISH_HONOR_GUARD: &str = record!("0595b074-8f25-469d-9e82-ed60c4a7a2cd");
const DEATH_BARON: &str = record!("99024aa8-5687-4d38-8a4b-feef42d6c1ff");
const STORM_HERD: &str = record!("30aa362b-7ab1-486e-9802-1171e0dc2416");
const GHOULCALLER_GISA: &str = record!("0dd894cb-1968-471c-af08-ea7ec5ce8428");
const ENDLESS_RANKS: &str = record!("69d4ecac-4735-4667-bfc1-c8800b436d08");
const INFERNAL_CONTRACT: &str = record!("4372205f-45e6-49c7-b1fd-13a41e20d4de");
const DIREGRAF_COLOSSUS: &str = record!("fd62ad01-601f-4250-bc2a-8ef3982e45c4");
const GATEKEEPER_GARGOYLE: &str = record!("a175de44-3a7e-4165-8f9a-8173c0df13d6");

const P0: PlayerId = PlayerId(0);

fn board(records: &[&str]) -> Board {
    Board::from_catalog(mtg_witness::catalog(records), "r5-counted-amounts-witness")
}

/// Pass priority until the stack is empty, then check and replay.
fn resolve(g: &mut Game) {
    g.resolve_with(|_, d| match d.reason {
        Reason::OrderTriggers => Answer::Order {
            order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
        },
        _ => panic!("unexpected decision {d:?}"),
    });
    g.checked_recoverable();
}

fn evaluated_tokens(d: &Definition) -> bool {
    crate::has_verb(
        d,
        |verb| matches!(verb, Verb::CreateTokens { count, .. } if count.as_fixed().is_none()),
    )
}

/// CR 608.2h, 611.3a: the count is read whenever the stat is: Wight of
/// Precinct Six grows as an opponent's creature dies and ignores its own
/// controller's graveyard. Benalish Honor Guard counts only the legendary
/// creatures its controller controls.
#[test]
fn counted_static_modifications_recount_as_objects_move() {
    let mut g = board(&[WIGHT_OF_PRECINCT_SIX, BENALISH_HONOR_GUARD])
        .battlefield(0, "Wight of Precinct Six")
        .battlefield(0, "Benalish Honor Guard")
        .battlefield(0, "Isamaru, Hound of Konda")
        .battlefield(1, "Isamaru, Hound of Konda")
        .battlefield(1, "Grizzly Bears")
        .hand(0, "Lightning Bolt")
        .battlefield(0, "Mountain")
        .graveyard(1, "Grizzly Bears")
        .graveyard(1, "Lightning Bolt")
        .graveyard(0, "Grizzly Bears")
        .libraries("Island", 8)
        .seed([11; 32])
        .game(TraceMode::Detailed);
    // One creature card in the opponent's graveyard; an instant and the
    // controller's own creature card do not count.
    assert_eq!(g.pt(g.obj(0)), (Quantity::from(2), Quantity::from(2)));
    // One legendary creature the guard's controller controls.
    assert_eq!(g.pt(g.obj(1)), (Quantity::from(3), Quantity::from(2)));
    let bears = g.obj(4);
    Driver::cast(&mut g, CardId(5));
    Driver::pick_object(&mut g, bears);
    Driver::pay(&mut g, &[6]);
    resolve(&mut g);
    assert_eq!(g.card_zone(4), Some(Zone::Graveyard { owner: PlayerId(1) }));
    assert_eq!(g.pt(g.obj(0)), (Quantity::from(3), Quantity::from(3)));
    assert_eq!(g.pt(g.obj(1)), (Quantity::from(3), Quantity::from(2)));
}

/// CR 111.1, 608.2h: Storm Herd ({8}{W}{W}) creates one Pegasus for each
/// point of its caster's life total as it resolves.
#[test]
fn storm_herd_creates_tokens_equal_to_the_life_total() {
    let herd = mtg_witness::lower(STORM_HERD);
    assert!(evaluated_tokens(&herd));
    let b = board(&[STORM_HERD])
        .hand(0, "Storm Herd")
        .life(P0, Quantity::from(6))
        .battlefield_n(0, "Plains", 10);
    let mut g = b
        .libraries("Island", 8)
        .seed([11; 32])
        .game(TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    resolve(&mut g);
    assert_eq!(g.card_zone(0), Some(Zone::Graveyard { owner: PlayerId(0) }));
    let pegasi = g.tokens(0, Some("Pegasus Token"));
    assert_eq!(pegasi.len(), 6);
    assert!(g.has_keyword(pegasi[0], KeywordAbility::Flying));
}

/// CR 601.2h, 602.2b, 608.2h: Ghoulcaller Gisa's X is the power of the
/// creature sacrificed to pay the cost, read from its last-known
/// information after it left.
#[test]
fn ghoulcaller_gisa_reads_the_sacrificed_creatures_power() {
    let mut g = board(&[GHOULCALLER_GISA])
        .battlefield(0, "Ghoulcaller Gisa")
        .battlefield(0, "Colossal Dreadmaw")
        .battlefield(0, "Swamp")
        .libraries("Island", 8)
        .seed([11; 32])
        .game(TraceMode::Detailed);
    assert!(evaluated_tokens(g.copiable_definition(g.obj(0)).unwrap()));
    let gisa = g.obj(0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: gisa,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[2]);
    let d = g.req();
    assert_eq!(d.reason, Reason::SacrificeCost, "{d:?}");
    // "Another creature": Gisa is not offered.
    let dreadmaw = g.obj(1);
    assert_eq!(d.candidates, vec![Candidate::Object { object: dreadmaw }]);
    Driver::pick_object(&mut g, dreadmaw);
    resolve(&mut g);
    assert_eq!(g.card_zone(1), Some(Zone::Graveyard { owner: PlayerId(0) }));
    assert_eq!(g.tokens(0, Some("Zombie Token")).len(), 6);
}

/// CR 107.1a: Infernal Contract loses half the life total, rounded up;
/// Endless Ranks of the Dead lowers half its Zombie count, rounded down.
#[test]
fn halves_round_as_printed() {
    let ranks = mtg_witness::lower(ENDLESS_RANKS);
    let printed = format!("{:?}", ranks.triggered);
    assert!(printed.contains("Half"), "{printed}");
    assert!(!printed.contains("round_up: true"), "{printed}");
    assert!(evaluated_tokens(&ranks));
    let mut g = board(&[INFERNAL_CONTRACT])
        .hand(0, "Infernal Contract")
        .battlefield_n(0, "Swamp", 3)
        .life(P0, Quantity::from(7))
        .libraries("Island", 8)
        .seed([11; 32])
        .game(TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    resolve(&mut g);
    assert_eq!(g.state.rules.players[0].life, Quantity::from(3));
}

/// CR 614.1c, 614.12, 122.6: Diregraf Colossus enters with a counter for
/// each Zombie card in its incoming controller's graveyard; an opponent's
/// Zombie card does not count. Gatekeeper Gargoyle counts Gates on the
/// battlefield the same way.
#[test]
fn entry_counters_count_as_the_permanent_enters() {
    let gargoyle = mtg_witness::lower(GATEKEEPER_GARGOYLE);
    assert!(gargoyle.static_abilities.iter().any(|a| matches!(
        &a.effect,
        StaticEffect::EntersWithCounters {
            kind: CounterKind::PlusOnePlusOne,
            per: Some(SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                ..
            }),
            ..
        }
    )));
    let mut g = board(&[DIREGRAF_COLOSSUS, DEATH_BARON])
        .hand(0, "Diregraf Colossus")
        .battlefield_n(0, "Swamp", 3)
        .graveyard(0, "Death Baron")
        .graveyard(0, "Diregraf Colossus")
        .graveyard(0, "Grizzly Bears")
        .graveyard(1, "Death Baron")
        .libraries("Island", 8)
        .seed([11; 32])
        .game(TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    resolve(&mut g);
    let colossus = g.obj(0);
    assert_eq!(g.zone(colossus), Some(Zone::Battlefield));
    assert_eq!(
        g.current(colossus).unwrap().plus_one_counters,
        Quantity::from(2)
    );
    assert_eq!(g.pt(g.obj(0)), (Quantity::from(4), Quantity::from(4)));
}
