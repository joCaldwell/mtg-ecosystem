//! CR 401.1, 603.3d, 608.2d, 701.26a–b: resolution instruction choices, impossibility filtering, and candidate labels.
use mtg_contracts::kir::ValueKind;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record as r7, setup};

const TOILS: &str = r7!("a50be01d-821f-4fdc-b12a-4a1a76432a21");
const PESTERMITE: &str = r7!("83cf4235-eb4e-4c55-839a-f2740d41ed5e");
const NOT_FORGOTTEN: &str = r7!("e0fa6d08-1808-4a29-b1e4-5cec9d31d798");

fn next_choice(g: &mut Game, q: u64) -> Option<Decision<Rules>> {
    for _ in 0..16 {
        let d = Driver::request(g, q);
        if d.reason != Reason::Priority {
            return Some(d);
        }
        if g.state.rules.stack.is_empty() {
            g.checked_recoverable();
            return None;
        }
        g.reply(
            &d,
            d.pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap(),
        );
    }
    panic!("no boundary")
}

fn accept_may(g: &mut Game, q: u64) {
    let d = next_choice(g, q).unwrap();
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(0), &Reason::OptionalEffect)
    );
    g.checked_recoverable();
    g.reply(
        &d,
        d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
    );
}

fn choose_instr(g: &mut Game, q: u64, want_idx: &[u8], want_lbl: &[&str], pick: u8) {
    let d = next_choice(g, q).unwrap();
    assert_eq!(
        (d.player, &d.reason),
        (
            PlayerId(0),
            &Reason::ChooseValue {
                kind: ValueKind::Instruction
            }
        )
    );
    g.checked_recoverable();
    let idxs: Vec<_> = d
        .candidates
        .iter()
        .map(|c| match c {
            Candidate::Instruction { index } => *index,
            o => panic!("{o:?}"),
        })
        .collect();
    let lbls: Vec<_> = g
        .observe_seat(0)
        .decision_context
        .unwrap()
        .candidates
        .into_iter()
        .map(|l| l.text)
        .collect();
    assert_eq!(
        (
            idxs.as_slice(),
            lbls.iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .as_slice()
        ),
        (want_idx, want_lbl)
    );
    g.reply(
        &d,
        d.pick_one(&Candidate::Instruction { index: pick }).unwrap(),
    );
}

#[test]
fn instruction_choices_filter_impossible_options_and_label_candidates() {
    for q in [1, u64::MAX] {
        // Toils of Night and Day: untaps tapped Island (only Untap offered), taps untapped Sol Ring (only Tap offered).
        let mut g = setup(
            &[TOILS],
            "0H Toils of Night and Day; 0B Island*3; 0B Swamp*3; 0H Murder; 1B Sol Ring; 1B Grizzly Bears; 1B Forest",
        );
        exec(
            &mut g,
            "play 0 t=1,8 pay=1..=3 prio; chk tap 1=y; chk tap 8=n",
        );
        accept_may(&mut g, q);
        choose_instr(&mut g, q, &[1], &["Untap"], 1);
        accept_may(&mut g, q);
        choose_instr(&mut g, q, &[0], &["Tap"], 0);
        assert!(next_choice(&mut g, q).is_none());
        check(&g, "tap 1=n; tap 8=y");

        // Pestermite: checks target tapped state at resolution (Pressure Point in response flips Tap -> Untap).
        for tapped in [false, true] {
            let mut g = setup(
                &[PESTERMITE],
                "0H Pestermite; 0H Pressure Point; 0B Island*3; 0B Plains*2; 1B Grizzly Bears",
            );
            exec(&mut g, "cast 0; pay 2..=4");
            let d = next_choice(&mut g, q).unwrap();
            assert!(matches!(d.reason, Reason::Targets { .. }));
            g.reply(
                &d,
                d.entity_targets(vec![TargetEntity::Object { object: g.obj(7) }]),
            );
            g.checked_recoverable();
            if tapped {
                exec(&mut g, "play 1 t=7 pay=5..=6 prio");
                while g.state.rules.stack.len() > 1 {
                    Driver::pass(&mut g);
                }
                check(&g, "tap 7=y");
            }
            accept_may(&mut g, q);
            if tapped {
                choose_instr(&mut g, q, &[1], &["Untap"], 1);
            } else {
                choose_instr(&mut g, q, &[0], &["Tap"], 0);
            }
            assert!(next_choice(&mut g, q).is_none());
            check(&g, &format!("tap 7={}", if tapped { "n" } else { "y" }));
        }

        // Not Forgotten: offers both top and bottom with exact labels, places card at chosen end, creates token.
        for (idx, top) in [(0u8, true), (1, false)] {
            let mut g = setup(
                &[NOT_FORGOTTEN],
                "unstarted; 0H Not Forgotten; 0B Plains*2; 1G Grizzly Bears; libs Island*4",
            );
            exec(&mut g, "play 0 t=3 pay=1..=2 prio");
            choose_instr(
                &mut g,
                q,
                &[0, 1],
                &["Move: owner library top", "Move: owner library bottom"],
                idx,
            );
            assert!(next_choice(&mut g, q).is_none());
            let lib = &g.state.rules.libraries[&PlayerId(1)];
            assert!(
                (if top { lib.first() } else { lib.last() }) == Some(&CardId(3))
                    && g.state.rules.tokens.len() == 1
            );
        }
    }
}
