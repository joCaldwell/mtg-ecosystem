//! "Named" and "not named" filters across zones and nameless face-down permanents.
//! CR 201.2, 201.3, 608.2n, 708.2a.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, setup};

const CONJURER: &str = record!("628e59e2-3665-40dd-ba4f-11ab5824de22");
const KNOWLEDGE: &str = record!("1ca25379-d194-4670-a7bf-525ad11cf436");
const HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");

/// CR 201.2, 201.3, 608.2n, 708.2a: Clever Conjurer excludes all Clever Conjurers (incl. self)
/// while allowing nameless face-down permanents; Accumulated Knowledge counts both graveyards
/// excluding the resolving copy on the stack.
#[test]
fn name_filters_exclude_same_name_allow_face_down_and_count_graveyards() {
    let mut g = setup(
        &[CONJURER, HERMIT],
        "any; 0B Clever Conjurer*2; 0H Thelonite Hermit; 0B Forest*3; 1B Grizzly Bears; libs Island*6",
    );
    exec(&mut g, "cast_down 2; pay 3,4,5; settle_stack");
    check(&g, "face_down 2=y; tap 3=y");
    exec(&mut g, "act 0");
    let targets = g.req();
    assert!(matches!(targets.reason, Reason::Targets { .. }));
    let allowed = targets.allowed_objects();
    assert!(!allowed.contains(&g.obj(0)) && !allowed.contains(&g.obj(1)));
    for id in [2, 3, 6] {
        assert!(allowed.contains(&g.obj(id)), "missing {id}");
    }
    exec(&mut g, "t 3; recover; settle_stack; recover");
    check(&g, "tap 3=n; tap 0=y");

    run(
        &[KNOWLEDGE],
        "any; 0H Accumulated Knowledge; 0B Island*2; 0G Accumulated Knowledge; 1G Accumulated Knowledge; libs Island*6",
        "play 0 pay=1,2 check",
        "hand 0=3",
    );
}
