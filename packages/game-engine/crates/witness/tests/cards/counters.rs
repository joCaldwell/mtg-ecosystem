//! Counter kinds beyond +1/+1: -1/-1 SBA & annihilation, keyword counters, stun counters,
//! named counters, and entry-with-counters replacements.
//! CR 107.3, 122.1a-d, 122.3, 122.6, 502.3, 602.2b, 608.2h, 613.1f/7a/7c, 614.1a/c, 704.5f/q.
use mtg_contracts::kir::CounterKind;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, reject_forged, run, run_cases, setup};

const BLACK_SUNS_ZENITH: &str = record!("038c0165-32b6-4e81-8180-604b49905207");
const SCAR: &str = record!("4eafe158-abff-43e9-aeae-596430c5ce21");
const DEEPGLOW_SKATE: &str = record!("debce64a-18bd-42f5-9e85-158c2242e9e9");
const SPIKE_FEEDER: &str = record!("5b147eab-39dd-4c2a-8f59-d778037788aa");
const SPONTANEOUS_FLIGHT: &str = record!("04da8c46-9703-47f2-974b-c144464ec380");
const DARING_FIENDBONDER: &str = record!("0a746c49-cc44-467a-85b7-3c498559aea7");
const TRANQUILIZE: &str = record!("1133633a-b717-42cb-b477-4e18584d876f");
const ASSEMBLE_THE_LEGION: &str = record!("6f81bef3-6ca0-4cf4-aa99-7b2813eeef04");
const HUMILITY: &str = record!("ed7bdb3e-5c51-4547-9266-76a791e0b2b0");
const EVIL_REAWAKENED: &str = record!("264f944b-386b-4378-9764-4a8bde246809");
const UNBREAKABLE_BOND: &str = record!("36cfdbd6-f971-4ee5-aa1b-fa3ddad5b4b1");
const DIREGRAF_COLOSSUS: &str = record!("fd62ad01-601f-4250-bc2a-8ef3982e45c4");
const DARK_DEPTHS: &str = record!("c9b82110-7dfd-4617-9399-9510be449043");
const CAPSIZE: &str = record!("77637eff-2963-4402-88f3-ca346f762fc8");
const AETHER_SNAP: &str = record!("1a1a16e5-ce4f-42b8-a1c6-05dd635d83cc");
const FOUR_KNOCKS: &str = record!("64fe83b1-5aae-4433-82c3-a11c8c83137e");
const VASTWOOD_HYDRA: &str = record!("7f10540f-eaba-4e06-a79e-101f7409ac6c");
const FORGOTTEN_ANCIENT: &str = record!("2ef75cf3-30dc-4852-a6d1-1d6391fad022");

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
                kind: "-1/-1".into(),
                count: 2.into(),
            }]
    }));
    reject_forged(
        &g,
        |s| s["objects"]["6"]["counters"][0]["count"] = "0".into(),
        "counter invariant",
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
            "play 0 pay=1,2,3 check; pass; cast 4; hyb B; t 0; pay 5; settle; chk ctr 0:+1=1; chk ctr 0:-1=0; chk pt 0=1/1; act 0.1; settle",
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
            "play 0 t=3 pay=4,5,6 check; play 1 pay=7,8,9,10 check; chk no_kw 3=flying; play 2 t=3 pay=11,12,13 check",
            "has_kw 3=flying; ctr 3:kw:flying=2",
        ),
        (
            "evil reawakened sums with Diregraf Colossus self-zombie count",
            &[EVIL_REAWAKENED, DIREGRAF_COLOSSUS],
            "any; 0G Diregraf Colossus; 0H Evil Reawakened; 0B Swamp*5",
            "play 1 t=0 pay=2,3,4,5,6 check",
            "zone 0=B; ctr 0:+1=3",
        ),
        (
            "Dark Depths bounced in response cannot pay, then a fresh incarnation sacrifices itself (CR 118.12, 400.7)",
            &[DARK_DEPTHS, AETHER_SNAP, CAPSIZE],
            "any; 0H Dark Depths; 0H Aether Snap*2; 0H Capsize; 0B Swamp*5; 0B Island*3; libs Island*6",
            "land 0; settle; chk ctr 0:ice=10; cast 1; pay 4..=8; pass 4; req; chk stack=1; \
             cast 3; add_cost -; t 0; pay 9..=11; settle; chk zone 0=H0; chk tok 0=0; \
             next_turn; to_main 0; land 0; settle; play 2 pay=4..=8 check",
            "zone 0=G0; tok 0:Marit Lage=1; pt T0=20/20",
        ),
        (
            // CR 702.63a: the trigger that removed the last counter is not the one that sacrifices.
            "vanishing loses a counter each upkeep of yours and is sacrificed after the last",
            &[FOUR_KNOCKS],
            "0H Four Knocks; 0B Plains*3; libs Island*12",
            "play 0 pay=1,2,3 check; chk ctr 0:time=4; to_turn 1; chk ctr 0:time=4; to_turn 0; restore; chk ctr 0:time=3; to_turn 0; to_turn 0; chk ctr 0:time=1; \
             to_turn 3; to Draw; to Upkeep; chk stack=1; restore; pass 4; req; chk ctr 0:time=0; chk zone 0=B; chk stack=1; restore; settle",
            "zone 0=G0",
        ),
        (
            "vanishing is sacrificed when a spell removes its last counter",
            &[FOUR_KNOCKS, AETHER_SNAP],
            "0H Four Knocks; 0H Aether Snap; 0B Plains*3; 0B Swamp*5",
            "play 0 pay=2,3,4 check; play 1 pay=5..=9 check",
            "zone 0=G0; step=Main",
        ),
        (
            "aether snap removes every counter from both feeders at once",
            &[AETHER_SNAP, SPIKE_FEEDER],
            "any; 0H Spike Feeder*2; 0H Aether Snap; 0B Forest*6; 0B Swamp*5; libs Island*2",
            "play 0 pay=3,4,5 check; play 1 pay=6,7,8 check; chk ctr 0:+1=2; chk ctr 1:+1=2; play 2 pay=9,10,11,12,13 check",
            "zone 0=G0; zone 1=G0; zone 2=G0",
        ),
        (
            "Deepglow Skate doubles every kind on the Bond return and Jace together",
            &[
                UNBREAKABLE_BOND,
                SPIKE_FEEDER,
                DEEPGLOW_SKATE,
                super::planeswalker::JACE,
            ],
            "0G Spike Feeder; 0H Unbreakable Bond; 0B Swamp*5; 0H Deepglow Skate; 0B Island*5; 1B Jace Beleren",
            "play 1 t=0 pay=2..=6 check; chk ctr 0:kw:lifelink=1; chk ctr 0:+1=2; cast 7; pay 8..=12; to_choice; t 0,13; settle; recover",
            "zone 0=B; ctr 0:kw:lifelink=2; ctr 0:+1=4; has_kw 0=lifelink; ctr 13:loyalty=6",
        ),
    ]);
}

/// CR 122.5, 608.2d, 800.4a: a resolving division places each chosen creature's share, and a
/// share whose recipient left during the move's replacement choice stays on the source.
#[test]
fn resolution_divisions_place_and_move_counter_shares() {
    run_cases(&[
        (
            "vastwood hydra divides its last counters among creatures you control",
            &[VASTWOOD_HYDRA],
            "0H Vastwood Hydra; 0H Murder; 0B Forest*5; 0B Swamp*3; 0B Grizzly Bears*2; 0B Llanowar Elves; 1B Grizzly Bears",
            "play 0 x=3 pay=2..=6 check; play 1 t=0 pay=7,8,9 prio; choice; flag accept; choice; chk title 0=Vastwood Hydra; div 10,10,11; settle",
            "zone 0=G0; ctr 10:+1=2; ctr 11:+1=1; ctr 12:+1=0; ctr 13:+1=0",
        ),
        (
            "forgotten ancient keeps the share of a creature whose owner conceded",
            &[
                FORGOTTEN_ANCIENT,
                record!("a1f3da21-af6d-450e-bf0b-985d158418e6"),
                counter_placements::DOUBLING_SEASON,
            ],
            "0B Forgotten Ancient; 0H Llanowar Elves*2; 0B Forest*2; 0B Grizzly Bears; 1B Grizzly Bears; 1B Hardened Scales; 1B Doubling Season; libs Forest*8",
            "play 1 pay=3 prio; choice; flag accept; settle; play 2 pay=4 prio; choice; flag accept; settle; chk ctr 0:+1=2; \
             to_choice; flag accept; num 2; div 5,6; choice; chk reason=1:Replacement; concede 1; req; recover; settle",
            "ctr 0:+1=1; ctr 5:+1=1; stack=0",
        ),
    ]);
}

/// CR 122.1d, 502.3, 614.1a: stun counters replace both untap effects and untap steps.
#[test]
fn tranquilize_stun_counters_replace_each_untap() {
    let mut g = setup(
        &[TRANQUILIZE],
        "0H Tranquilize; 0B Island*2; 0B Seeker of Skybreak; 1B Grizzly Bears; libs Island*8",
    );
    exec(&mut g, "play 0 t=4 pay=1,2 check");
    check(&g, "tap 4=y; ctr 4:stun=3");
    exec(&mut g, "use 3 t=4 check");
    check(&g, "tap 4=y; ctr 4:stun=2");
    for left in [1, 0] {
        exec(&mut g, "to_turn 1; restore");
        check(&g, &format!("tap 4=y; ctr 4:stun={left}"));
    }
    exec(&mut g, "to_turn 1");
    check(&g, "tap 4=n; ctr 4:stun=0");
    g.checked_recoverable();
}

/// CR 122.1, 608.2h: Assemble the Legion reads muster counters after placing this upkeep's counter.
#[test]
fn assemble_the_legion_counts_its_own_muster_counters() {
    let mut g = setup(
        &[ASSEMBLE_THE_LEGION],
        "0B Assemble the Legion; libs Island*12",
    );
    exec(
        &mut g,
        "to_turn 0; restore; chk ctr 0:muster=1; chk tok 0=1; \
         to_turn 0; restore; chk ctr 0:muster=2; chk tok 0=3; recover",
    );
}

/// CR 122.1, 608.2d, 701.10e: one more counter of a kind already there, or as
/// many again; none of it is proliferating.
#[test]
fn another_counter_of_a_kind_already_there() {
    const BROKER: &str = record!("2b3d76e7-faaa-4e6f-9e21-a88dd719247e");
    const COURIER: &str = record!("a01746f3-8e6f-47ce-a95b-e44556d1f73e");
    run_cases(&[
        (
            "Powerful Broker gives a player one more of each kind",
            &[BROKER, record!("3f661b58-e8ca-412c-bdac-af151162de12")],
            "any; 0B Powerful Broker; 0H Prologue to Phyresis; 0B Island*2; libs Forest*9",
            "play 1 pay=2,3 check; use 0 t=p1 check",
            "poison 1=2; poison 2=1",
        ),
        (
            "Powerful Broker gives a permanent one more of each kind",
            &[BROKER, SPONTANEOUS_FLIGHT, SPIKE_FEEDER],
            "any; 0B Powerful Broker; 0H Spike Feeder; 0H Spontaneous Flight; 0B Forest*3; 0B Plains*3",
            "play 1 pay=3..=5 check; play 2 t=1 pay=6..=8 check; use 0 t=1 check",
            "ctr 1:+1=3; ctr 1:kw:flying=2; fate 0=-",
        ),
        (
            "Aven Courier puts the chosen kind where there is none",
            &[COURIER, SPONTANEOUS_FLIGHT, SPIKE_FEEDER],
            "any; 0B Aven Courier; 0B Grizzly Bears; 0H Spike Feeder; 0H Spontaneous Flight; 0B Forest*3; 0B Plains*3",
            "play 2 pay=4..=6 check; play 3 t=2 pay=7..=9 check; atk 0->1; t 1; to_choice; pick 0; settle_stack; restore",
            "ctr 1:+1=1; ctr 1:kw:flying=0",
        ),
        (
            "Aven Courier puts none where the target has that kind",
            &[COURIER, SPIKE_FEEDER],
            "any; 0B Aven Courier; 0H Spike Feeder; 0B Forest*3",
            "play 1 pay=2..=4 check; atk 0->1; t 1; to_choice; pick 0; settle_stack",
            "ctr 1:+1=2; stack=0",
        ),
        (
            "Aven Courier asks nothing when there is no counter",
            &[COURIER],
            "any; 0B Aven Courier; 0B Grizzly Bears",
            "atk 0->1; t 1; pass 4; req; chk reason=0:Priority",
            "stack=0; ctr 1:+1=0",
        ),
        (
            "Ichormoon Gauntlet's kind is left over when its permanent leaves with its owner",
            &[
                record!("9fc7aba7-eda2-4134-9c10-31ee35201b72"),
                record!("650bf82e-7f83-470c-bf4a-34281bfe9341"),
                record!("a1f3da21-af6d-450e-bf0b-985d158418e6"),
                counter_placements::DOUBLING_SEASON,
            ],
            "any; 0B Ichormoon Gauntlet; 0H Battlegrowth*2; 0B Forest*2; 2B Grizzly Bears; 2B Hardened Scales; 2B Doubling Season; libs Island*6",
            "cast 1; t 5; pay 3; t 5; to_choice; pick 0; settle_stack; cast 2; t 5; pay 4; t 5; to_choice; pick 0; to_choice; concede 2; restore; settle_stack",
            "stack=0; zone 2=G0",
        ),
        (
            "Contractual Safeguard leaves the chosen creature out",
            &[
                record!("8ac43884-9f03-4945-98ea-c744d0403f32"),
                SPIKE_FEEDER,
            ],
            "any; 0H Contractual Safeguard; 0H Spike Feeder; 0B Grizzly Bears*2; 1B Grizzly Bears; 0B Forest*3; 0B Plains*3",
            "play 1 pay=5..=7 check; cast 0; pay 8..=10; to_choice; pickc 1; to_choice; pick 0; settle_stack",
            "ctr 1:+1=2; ctr 2:+1=1; ctr 3:+1=1; ctr 4:+1=0",
        ),
        (
            "Aetheric Amplifier doubles its controller's counters alone",
            &[
                record!("295cd8e1-0830-46c1-9957-556afd4bcee6"),
                record!("4262a726-d1da-4bdc-ab14-73212aa83f9c"),
            ],
            "any; 0B Aetheric Amplifier; 0H Tune the Narrative; 0B Island*5; libs Forest*9",
            "play 1 pay=2 check; act 0; mode 1; pay 3..=6; settle_stack",
            "energy 0=4; energy 1=0",
        ),
    ]);
}

#[path = "counter_placements.rs"]
mod counter_placements;

#[path = "wither_infect.rs"]
mod wither_infect;
