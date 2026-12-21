//! Delayed triggers capturing event objects in both block orientations + phased-out skip.
//! CR 400.7, 511.2, 603.7a-c, 702.26b.
use super::*;
use mtg_witness::{check, exec, record, setup};

const MEDUSA: &str = record!("2cf5ce1f-d5f6-44cd-96e5-87d990d7e770");
const OX: &str = record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");

#[test]
fn delayed_event_object_captures_and_phased_out_skip() {
    for (board, script, gy) in [
        (
            "any; 0B Infernal Medusa; 1B Yoked Ox; libs Island*6",
            "atk 0->1; blk 1->0",
            "G1",
        ),
        (
            "any; 1B Infernal Medusa; 0B Yoked Ox; libs Island*6",
            "atk 1->1; blk 0->1",
            "G0",
        ),
    ] {
        let mut g = setup(&[MEDUSA, OX], board);
        exec(&mut g, script);
        drive(&mut g, &[], triggered);
        exec(&mut g, "settle");
        drive(&mut g, &[], triggered);
        exec(&mut g, "settle");
        check(&g, &format!("zone 0=B; zone 1={gy}"));
    }
    let mut g = setup(
        &[MEDUSA],
        "1B Infernal Medusa; 0B Colossal Dreadmaw; libs Island*6",
    );
    let atk = g.obj(1);
    exec(&mut g, "atk 1->1; blk 0->1");
    drive(&mut g, &[], triggered);
    exec(&mut g, "settle");
    g.phase_out_permanents(&[atk]).unwrap();
    drive(&mut g, &[], triggered);
    drive(&mut g, &[], |g| g.state.rules.stack.is_empty());
    check(&g, "phased 1=y; zone 1=B");
    g.validate_trigger_state().unwrap();
}
