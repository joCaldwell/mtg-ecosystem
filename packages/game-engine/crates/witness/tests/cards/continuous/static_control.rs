//! Control Auras in layer 2, dependencies, and timestamp loops (CR 613.1b, 613.7m, 613.8, 704.5m).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_witness::{check, exec, record, setup};

const MIND_CONTROL: &str = record!("5912546a-acc2-448c-b042-64bdac5ec129");
const CONFISCATE: &str = record!("d599a38c-7719-443e-bb59-55bd43a8fee6");
const MOON: &str = record!("339a7418-9a29-4eae-a3c2-ea590d175936");

#[test]
fn mind_control_lasts_until_departure_or_illegal_attachment() {
    for (raw, response, mana, ending) in [
        (
            DISENCHANT,
            "Disenchant",
            "0B Plains*2",
            "zone 0=G0; ctrl 1=1",
        ),
        (
            MOON,
            "Imprisoned in the Moon",
            "0B Island*3",
            "zone 0=G0; ctrl 1=1; kind 1=Land",
        ),
    ] {
        let mut g = setup(
            &[MIND_CONTROL, raw],
            &format!(
                "0H Mind Control; 1B Grizzly Bears; 0H {response}; 0B Island*5; {mana}; libs Forest*6"
            ),
        );
        exec(&mut g, "play 0 t=1 pay=3,4,5,6,7 check");
        check(&g, "ctrl 1=0");
        exec(
            &mut g,
            if raw == MOON {
                "play 2 t=1 pay=8,9,10 check"
            } else {
                "play 2 t=0 pay=8,9 check"
            },
        );
        check(&g, ending);
    }
}

#[test]
fn a_later_resolved_grant_overrides_mind_control_until_cleanup() {
    let mut g = setup(
        &[MIND_CONTROL, ACT_OF_TREASON],
        "0H Mind Control; 2B Grizzly Bears; 1H Act of Treason; 1B Mountain*3; 0B Island*5; libs Forest*6",
    );
    exec(&mut g, "play 0 t=1 pay=6,7,8,9,10 check");
    check(&g, "ctrl 1=0");
    exec(&mut g, "to_main 1; play 2 t=1 pay=3,4,5 check");
    check(&g, "ctrl 1=1");
    exec(&mut g, "next_turn; recover");
    check(&g, "ctrl 1=0");
}

#[test]
fn control_aura_dependencies_and_same_timestamp_loops() {
    for (board, links, expected) in [
        (
            "0B Mind Control; 2B Grizzly Bears; 1B Confiscate",
            [(0, 1), (2, 0)],
            "ctrl 0=1; ctrl 1=1",
        ),
        (
            "0B Confiscate; 1B Confiscate",
            [(0, 1), (1, 0)],
            "ctrl 0=0; ctrl 1=0",
        ),
        (
            "1B Confiscate; 0B Confiscate",
            [(0, 1), (1, 0)],
            "ctrl 0=0; ctrl 1=0",
        ),
    ] {
        let mut g = setup(
            &[MIND_CONTROL, CONFISCATE],
            &format!("unstarted; {board}; libs Forest*6"),
        );
        // These Auras start attached at the same timestamp, before the first rules step.
        for (aura, host) in links {
            let host = g.obj(host);
            let o = g.state.rules.objects.get_mut(&CardId(aura)).unwrap();
            o.attached_to = Some(AttachmentHost::Object(host));
            o.attachment_timestamp = Some(1);
        }
        g.reconcile_controllers().unwrap();
        g.req();
        g.validate_state().unwrap();
        check(&g, expected);
    }
}
