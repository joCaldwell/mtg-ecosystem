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

/// CR 109.2, 205.2a, 308, 608.2h, 613.1d: kindred cards use their
/// other type's rules but share creature types in every zone.
#[test]
fn kindred_subtypes_and_card_types() {
    run(
        &[
            record!("997d2f38-5a50-451e-bd48-e36dcb24d967"),
            record!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728"),
        ],
        "any; 0B Boggart Shenanigans*2; 0H Naturalize; 0B Forest*2",
        "play 2 t=1 pay=3,4 prio; choice; t p1; choice; opt y; settle",
        "zone 1=G0; life 1=39",
    );

    // A land in another graveyard, then Kindred and Instant in response.
    // Bolt adds only Creature afterwards. The CDA changes, the +3/+3 stays.
    run(
        &[
            record!("51d7bd70-0874-41d4-94bc-c3e14c968668"),
            record!("45900b2f-f6a9-4c42-9642-008f3c1cf6dd"),
            record!("f07b821c-bbc1-4def-b009-6c03689478d0"),
        ],
        "any; 0B Altar of the Goyf; 0B Tarmogoyf; 1G Forest; 0H Tarfire; 0H Lightning Bolt; 0B Mountain*2; 1B Grizzly Bears",
        "chk no_kw 0=Trample; chk has_kw 1=Trample; atk 1->1; req; chk stack=1; cast 3; t p1; pay 5; settle_stack; chk pt 1=6/7; play 4 t=7 pay=6",
        "life 1=38; zone 3=G0; pt 1=7/8",
    );

    let mut g = run(
        &[
            WOODLAND_CHANGELING,
            record!("d6911456-42cb-4b23-a560-dc98784530f5"),
        ],
        "any; 0B Woodland Changeling; 0B Glorious Anthem*2; 0H Nameless Inversion; 0B Swamp*2; libs Forest*4",
        "play 3 t=0 pay=4,5",
        "pt 0=7/1; subtypes 0=-",
    );
    assert!(g.characteristics(g.obj(3)).unwrap().has_subtype("Elf"));
    assert!(!g.characteristics(g.obj(0)).unwrap().has_subtype("Elf"));
    exec(&mut g, "next_turn");
    check(&g, "pt 0=4/4; subtypes 0=Shapeshifter");
    assert!(g.characteristics(g.obj(0)).unwrap().has_subtype("Elf"));
}
