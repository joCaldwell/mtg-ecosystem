//! CR 613.1b, 613.7m, 613.8, 704.5m: control Auras, later grant override, dependencies, and same-timestamp loops.
use super::*;
use mtg_witness::{check, exec, record, setup};

const MIND_CONTROL: &str = record!("5912546a-acc2-448c-b042-64bdac5ec129");
const CONFISCATE: &str = record!("d599a38c-7719-443e-bb59-55bd43a8fee6");
const MOON: &str = record!("339a7418-9a29-4eae-a3c2-ea590d175936");

#[test]
fn control_auras_overrides_dependencies_and_same_timestamp_loops() {
    for (rec, resp, mana, step, end) in [
        (
            DISENCHANT,
            "Disenchant",
            "0B Plains*2",
            "play 2 t=0 pay=8..=9 check",
            "zone 0=G0; ctrl 1=1",
        ),
        (
            MOON,
            "Imprisoned in the Moon",
            "0B Island*3",
            "play 2 t=1 pay=8..=10 check",
            "zone 0=G0; ctrl 1=1; kind 1=Land",
        ),
    ] {
        let mut g = setup(
            &[MIND_CONTROL, rec],
            &format!(
                "0H Mind Control; 1B Grizzly Bears; 0H {resp}; 0B Island*5; {mana}; libs Forest*6"
            ),
        );
        exec(
            &mut g,
            &format!("play 0 t=1 pay=3..=7 check; chk ctrl 1=0; {step}"),
        );
        check(&g, end);
    }

    let mut g = setup(
        &[MIND_CONTROL, ACT_OF_TREASON],
        "0H Mind Control; 2B Grizzly Bears; 1H Act of Treason; 1B Mountain*3; 0B Island*5; libs Forest*6",
    );
    exec(
        &mut g,
        "play 0 t=1 pay=6..=10 check; chk ctrl 1=0; to_main 1; play 2 t=1 pay=3..=5 check; chk ctrl 1=1; next_turn; recover; chk ctrl 1=0",
    );

    for (board, links, want) in [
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
        for (aura, host) in links {
            let h = g.obj(host);
            let o = g.state.rules.objects.get_mut(&CardId(aura)).unwrap();
            (o.attached_to, o.attachment_timestamp) = (Some(AttachmentHost::Object(h)), Some(1));
        }
        g.reconcile_controllers().unwrap();
        g.req();
        g.validate_state().unwrap();
        check(&g, want);
    }
}
