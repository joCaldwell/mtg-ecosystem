//! Counter kinds beyond +1/+1: -1/-1 SBA & annihilation, keyword counters, stun counters,
//! named counters, and entry-with-counters replacements.
//! CR 107.3, 122.1a-d, 122.3, 122.6, 502.3, 602.2b, 608.2h, 613.1f/7a/7c, 614.1a/c, 704.5f/q.
use mtg_contracts::kir::{CounterKind, Tiers};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, run_cases, setup};

fn board(cards: &[(&str, Option<Tiers>)]) -> Board {
    let defs = cards.iter().map(|&(raw, expected)| match expected {
        Some(tiers) => mtg_witness::lower_tiers(raw, tiers),
        None => mtg_witness::lower(raw),
    });
    Board::from_catalog(mtg_witness::catalog_defs(defs), "counter-kinds").seed([7; 32])
}

fn expect(g: &mut Game, seat: u8, reason: &Reason<Rules>) -> Decision<Rules> {
    let d = g.pass_until(|_, d| d.reason == *reason);
    assert_eq!(d.player, PlayerId(seat), "{d:?}");
    assert_restorable(g);
    d
}

fn settle(g: &mut Game) {
    g.settle_and_recover();
}

const BLACK_SUNS_ZENITH: &str = record!("038c0165-32b6-4e81-8180-604b49905207");
const SCAR: &str = record!("4eafe158-abff-43e9-aeae-596430c5ce21");
const SPIKE_FEEDER: &str = record!("5b147eab-39dd-4c2a-8f59-d778037788aa");
const SPONTANEOUS_FLIGHT: &str = record!("04da8c46-9703-47f2-974b-c144464ec380");
const DARING_FIENDBONDER: &str = record!("0a746c49-cc44-467a-85b7-3c498559aea7");
const TRANQUILIZE: &str = record!("1133633a-b717-42cb-b477-4e18584d876f");
const ASSEMBLE_THE_LEGION: &str = record!("6f81bef3-6ca0-4cf4-aa99-7b2813eeef04");
const HUMILITY: &str = record!("ed7bdb3e-5c51-4547-9266-76a791e0b2b0");
const EVIL_REAWAKENED: &str = record!("264f944b-386b-4378-9764-4a8bde246809");
const UNBREAKABLE_BOND: &str = record!("36cfdbd6-f971-4ee5-aa1b-fa3ddad5b4b1");
const DIREGRAF_COLOSSUS: &str = record!("fd62ad01-601f-4250-bc2a-8ef3982e45c4");

/// CR 107.3, 122.1a, 704.5f: X -1/-1 counters kill 2/2, shrink 6/6 to 4/4 with visible counters,
/// shuffle Zenith into library, and reject forged zero-count counter rows.
#[test]
fn black_suns_zenith_puts_x_minus_one_counters_on_each_creature() {
    let g = run(
        &[BLACK_SUNS_ZENITH],
        "0H Black Sun's Zenith; 0B Swamp*4; 0B Grizzly Bears; 1B Colossal Dreadmaw; libs Island*2",
        "play 0 x=2 pay=1,2,3,4 check",
        "zone 5=G0; zone 6=B; ctr 6:-1=2; pt 6=4/4; zone 0=L0",
    );
    assert!(g.observe_seat(0).view.objects.iter().any(|v| {
        v.counters
            == vec![VisibleCounter {
                kind: CounterKind::MinusOneMinusOne,
                count: 2.into(),
            }]
    }));
    let mut forged = g.fork();
    forged
        .state
        .rules
        .objects
        .get_mut(&CardId(6))
        .unwrap()
        .counters[0]
        .count = 0.into();
    assert!(
        forged
            .validate_state()
            .unwrap_err()
            .contains("counter invariant")
    );
}

/// Core counter behaviors: -1/-1 annihilation, graveyard indestructible counter, keyword counter
/// timestamps vs Humility, and graveyard returns entering with counters.
#[test]
fn counter_annihilation_keywords_and_entry_returns() {
    run_cases(&[
        (
            "scar annihilates +1/+1 and bounds removal cost",
            &[SCAR, SPIKE_FEEDER],
            "any; 0H Spike Feeder; 0B Forest*3; 1H Scar; 1B Swamp; libs Island*2",
            "play 0 pay=1,2,3 check; pass; cast 4; hyb B; t 0; pay 5; settle; act 0.1; settle",
            "zone 0=G0",
        ),
        (
            "daring fiendbonder exiles from gy to grant indestructible counter",
            &[DARING_FIENDBONDER],
            "0G Daring Fiendbonder; 0B Swamp*2; 0B Grizzly Bears; 1H Murder; 1B Swamp*3",
            "use 0 t=3 pay=1,2 check; pass; play 4 t=3 pay=5,6,7 check",
            "zone 0=E; has_kw 3=indestructible; zone 3=B; zone 4=G1",
        ),
        (
            "keyword counter timestamp refreshes past Humility",
            &[SPONTANEOUS_FLIGHT, HUMILITY],
            "any; 0H Spontaneous Flight; 0H Humility; 0H Spontaneous Flight; 0B Grizzly Bears; 0B Plains*10",
            "play 0 t=3 pay=4,5,6 check; play 1 pay=7,8,9,10 check; play 2 t=3 pay=11,12,13 check",
            "has_kw 3=flying; ctr 3:kw:flying=2",
        ),
        (
            "evil reawakened returns Bears with two +1/+1 counters",
            &[EVIL_REAWAKENED],
            "0G Grizzly Bears; 0H Evil Reawakened; 0B Swamp*5",
            "play 1 t=0 pay=2,3,4,5,6 check",
            "zone 0=B; ctr 0:+1=2",
        ),
        (
            "evil reawakened sums with Diregraf Colossus self-zombie count",
            &[EVIL_REAWAKENED, DIREGRAF_COLOSSUS],
            "any; 0G Diregraf Colossus; 0H Evil Reawakened; 0B Swamp*5",
            "play 1 t=0 pay=2,3,4,5,6 check",
            "zone 0=B; ctr 0:+1=3",
        ),
        (
            "unbreakable bond returns Bears with a lifelink counter",
            &[UNBREAKABLE_BOND],
            "0G Grizzly Bears; 0H Unbreakable Bond; 0B Swamp*5",
            "play 1 t=0 pay=2,3,4,5,6 check",
            "zone 0=B; ctr 0:kw:lifelink=1; has_kw 0=lifelink",
        ),
    ]);
    // Also check intermediate states: annihilation clears counters vec and Humility suppresses earlier flying.
    let g = run(
        &[SCAR, SPIKE_FEEDER],
        "any; 0H Spike Feeder; 0B Forest*3; 1H Scar; 1B Swamp; libs Island*2",
        "play 0 pay=1,2,3 check; pass; cast 4; hyb B; t 0; pay 5; settle",
        "ctr 0:+1=1; pt 0=1/1",
    );
    assert!(g.current(g.obj(0)).unwrap().counters.is_empty());
    run(
        &[SPONTANEOUS_FLIGHT, HUMILITY],
        "any; 0H Spontaneous Flight; 0H Humility; 0B Grizzly Bears; 0B Plains*7",
        "play 0 t=2 pay=3,4,5 check; play 1 pay=6,7,8,9 check",
        "no_kw 2=flying",
    );
}

/// CR 122.1d, 502.3, 614.1a: stun counters replace both untap effects and untap steps.
#[test]
fn tranquilize_stun_counters_replace_each_untap() {
    let mut g = setup(
        &[TRANQUILIZE],
        "0H Tranquilize; 0B Island*2; 0B Seeker of Skybreak; 1B Grizzly Bears; libs Island*8",
    );
    let bears = g.obj(4);
    exec(&mut g, "play 0 t=4 pay=1,2 check");
    check(&g, "tap 4=y; ctr 4:stun=3");
    g.actual_journal = Some(Box::default());
    exec(&mut g, "use 3 t=4 check");
    check(&g, "tap 4=y; ctr 4:stun=2");
    for left in [1, 0] {
        exec(&mut g, "to_turn 1; restore");
        check(&g, &format!("tap 4=y; ctr 4:stun={left}"));
    }
    exec(&mut g, "to_turn 1");
    check(&g, "tap 4=n");
    assert!(g.current(bears).unwrap().counters.is_empty());
    let untaps = g
        .actual_journal
        .take()
        .unwrap()
        .actuals
        .iter()
        .filter(|m| matches!(m.facet(FacetKind::TapStatus), Some(Facet::TapStatus { object, tapped: false, .. }) if *object == bears))
        .count();
    assert_eq!(untaps, 1);
    g.checked_recoverable();
}

/// CR 122.1, 608.2h: Assemble the Legion reads muster counters after placing this upkeep's counter.
#[test]
fn assemble_the_legion_counts_its_own_muster_counters() {
    let mut g = setup(
        &[ASSEMBLE_THE_LEGION],
        "0B Assemble the Legion; libs Island*12",
    );
    let next_own_main = |g: &mut Game| {
        let turn = g.state.rules.turn.number;
        g.pass_until(|g, r| {
            g.state.rules.turn.number > turn
                && g.state.rules.active == Some(PlayerId(0))
                && r.reason == Reason::Priority
                && g.state.rules.stack.is_empty()
                && !matches!(g.state.rules.turn.step, TurnStep::Untap | TurnStep::Upkeep)
        });
        assert_restorable(g);
    };
    next_own_main(&mut g);
    check(&g, "ctr 0:muster=1; tok 0=1");
    next_own_main(&mut g);
    check(&g, "ctr 0:muster=2; tok 0=3");
    g.checked_recoverable();
}

#[path = "counter_placements.rs"]
mod counter_placements;

#[path = "wither_infect.rs"]
mod wither_infect;
