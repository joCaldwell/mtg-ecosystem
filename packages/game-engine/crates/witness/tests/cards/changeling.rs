//! Changeling and "is every creature type" (CR 205.3d/m, 613.1d, 702.73a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_witness::{check, exec, record, run, setup};

const MUSCLE_SLIVER: &str = record!("06e0459f-d691-4470-884a-27c09b6612d2");
const RUNED_STALACTITE: &str = record!("1c169307-71f5-4679-8b5a-d60c1109b9db");
const WOODLAND_CHANGELING: &str = record!("338f0ab6-f744-4e5a-a358-05e71b93758d");
const DARU_WARCHIEF: &str = record!("3fce53fb-6914-4f43-b46b-18ca32ab21b2");
const ELVISH_VANGUARD: &str = record!("4163aa30-7e3d-424f-b003-f4a300f0071e");
const IRREGULAR_COHORT: &str = record!("c0636d16-671c-4e80-af8c-67d80d2cd979");

#[test]
fn changeling_applies_to_tribal_statics_entries_and_equipment() {
    run(
        &[MUSCLE_SLIVER, DARU_WARCHIEF, WOODLAND_CHANGELING],
        "any; 0B Muscle Sliver; 0B Daru Warchief; 0B Woodland Changeling; 0B Grizzly Bears",
        "",
        "pt 2=4/5; pt 3=2/2",
    );

    let g = run(
        &[ELVISH_VANGUARD, IRREGULAR_COHORT],
        "any; 0B Elvish Vanguard; 0H Irregular Cohort; 0B Plains*4",
        "cast 1; pay 2,3,4,5; settle_order",
        "tok 0=1; pt 0=3/3",
    );
    let [token] = g.tokens(0, None)[..] else {
        unreachable!()
    };
    assert!(g.characteristics(token).unwrap().has_subtype("Elf"));

    let mut g = setup(
        &[RUNED_STALACTITE, MUSCLE_SLIVER],
        "any; 0B Runed Stalactite; 0B Muscle Sliver; 0B Grizzly Bears; 0B Forest*2",
    );
    check(&g, "pt 2=2/2");
    assert!(!g.characteristics(g.obj(2)).unwrap().has_subtype("Sliver"));
    exec(&mut g, "use 0 t=2 check");
    check(&g, "pt 2=4/4");
    let c = g.characteristics(g.obj(2)).unwrap();
    assert!(c.all_creature_types && c.has_subtype("Sliver") && c.has_subtype("Bear"));
}
