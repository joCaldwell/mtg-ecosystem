//! Pronouns resolved to prior step results (created tokens, target groups, returned permanents).
//! CR 111.1, 115.1d, 122.1d, 122.6, 400.7j, 608.2b-c, 608.2f, 614.1.
use mtg_contracts::kir::CounterKind;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, setup};

const FRACTAL_SUMMONING: &str = record!("ce690421-db1d-4177-a2db-338f29aab623");
const INVOLUNTARY_COOLDOWN: &str = record!("4640ce0e-f82f-4bfd-93fc-2d865863fc2e");
const BURST_OF_ENERGY: &str = record!("b795ecfd-31ac-4a2a-9679-97b088932d93");
const SMILE_AT_DEATH: &str = record!("9228f04c-506f-4453-a335-e66876b8ce8d");
const DOUBLING_SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");

/// CR 111.1, 122.6, 608.2c, 614.1: "it" counters every Fractal created by Doubling Season;
/// "them" counters an already-tapped noncreature artifact; "those creatures" counters returned Bears.
#[test]
fn step_result_pronouns_name_created_targeted_and_returned_objects() {
    // Fractal Summoning X=2 + Doubling Season -> 2 Fractal Tokens, 4 +1/+1 counters each.
    let g = run(
        &[FRACTAL_SUMMONING, DOUBLING_SEASON],
        "any; 0H Fractal Summoning; 0B Doubling Season; 0B Forest*4; libs Island*4",
        "cast 0; hyb G,G; x 2; pay 2,3,4,5; settle",
        "tok 0:Fractal Token=2",
    );
    for id in g.tokens(0, Some("Fractal Token")) {
        assert_eq!(g.counters(id, CounterKind::PlusOnePlusOne), 4.into());
    }

    // Involuntary Cooldown: tapped noncreature Sol Ring + untapped Bears both get 2 stun counters;
    // Burst of Energy replaces untap by removing 1 stun counter.
    let mut g = setup(
        &[INVOLUNTARY_COOLDOWN, BURST_OF_ENERGY],
        "any; 0H Involuntary Cooldown; 0B Sol Ring; 1B Grizzly Bears; 0B Island*2; \
         0H Burst of Energy; 0B Plains; libs Island*4",
    );
    let ring_ch = g.characteristics(g.obj(1)).unwrap();
    assert!(ring_ch.has_type(CardKind::Artifact) && !ring_ch.has_type(CardKind::Creature));
    exec(&mut g, "mana 1; cast 0");
    check(&g, "tap 1=y; tap 2=n");
    let mut offered = g.req().objects_offered();
    offered.sort_unstable();
    assert_eq!(offered, [g.obj(1), g.obj(2)]);
    exec(&mut g, "t 1,2; pay 3,4; settle");
    g = restore_snapshot(&g, &g.snapshot().unwrap());
    check(&g, "tap 1=y; tap 2=y; ctr 1:stun=2; ctr 2:stun=2");
    exec(&mut g, "play 5 t=1 pay=6 check");
    check(&g, "tap 1=y; ctr 1:stun=1");
    g.checked_recoverable();

    // Smile at Death upkeep trigger returns 2 of 3 GY Bears with +1/+1 counters; 3rd stays in GY.
    let mut g = setup(
        &[SMILE_AT_DEATH],
        "any; 0B Smile at Death; 0G Grizzly Bears*3; libs Island*8",
    );
    let turn0 = g.state.rules.turn.number;
    let d = g.pass_until(|_, d| matches!(d.reason, Reason::Targets { .. }));
    assert!(g.state.rules.turn.number > turn0 && g.state.rules.active == Some(PlayerId(0)));
    assert_eq!(d.player, PlayerId(0));
    exec(&mut g, "t 1,2; settle");
    check(&g, "zone 1=B; zone 2=B; zone 3=G0; ctr 1:+1=1; ctr 2:+1=1");
    g.checked_recoverable();
}
