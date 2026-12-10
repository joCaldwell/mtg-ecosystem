//! CR 601.2b–c/g, 700.2g, 702.16, 903.3: conditional extra modes, copies, and protection locked set.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, reject_forged, setup};

const DROWN: &str = record!("d3cec4b5-bc93-44a2-a29d-3478f0a5dac6");
const WILL: &str = record!("fd949f82-fc10-4e37-8aa9-6c7569fe3c55");
const KLAUTH: &str = record!("639926c1-c4b4-4a49-b125-0e1b584c5bb8");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
const PROPAGANDA: &str = record!("ea9709b6-4c37-4d5a-b04d-cd4c42e4f9dd");
const EREBOS: &str = record!("1cfc7b12-a595-492d-81ee-bd100ba7de6a");
const FIREBREATHING: &str = record!("8603bf74-faab-4910-8e45-0f2e3b318efb");
const STORMS_WRATH: &str = record!("eeb6f5eb-0e16-468e-9dfe-6ec8d8172f86");
const SKYBOX_FERRY: &str = record!("09726c3d-f700-4bf4-a9e7-326fe41b0a4a");

fn choose_mode(g: &mut Game, mask: u8, commander: bool, restore: bool) {
    let d = Driver::request(g, 1);
    assert_eq!(d.reason, Reason::ChooseModes);
    if restore {
        assert_restorable(g);
    } else {
        g.validate_state().unwrap();
    }
    let masks: Vec<u8> = d
        .candidates
        .iter()
        .map(|c| match c {
            Candidate::Modes { mask, .. } => *mask,
            o => panic!("{o:?}"),
        })
        .collect();
    assert_eq!(masks, if commander { &[1, 2, 3][..] } else { &[1, 2] });
    let cand = d
        .candidates
        .iter()
        .find(|c| matches!(c, Candidate::Modes { mask: m, .. } if *m == mask))
        .unwrap()
        .clone();
    let ans = d.pick_one(&cand).unwrap();
    g.reply(&d, ans);
}

#[test]
fn conditional_modes_x_commander_control_and_copies() {
    // Drown in Dreams: 1, 2, or both modes with independent targets.
    for (mask, tgts, want) in [
        (1, "p0", "hand 0=2; gy 0=1; gy 1=0"),
        (2, "p1", "hand 0=0; gy 0=1; gy 1=4"),
        (3, "p0,p0", "hand 0=2; gy 0=5; gy 1=0"),
        (3, "p0,p1", "hand 0=2; gy 0=1; gy 1=4"),
    ] {
        let mut g = setup(
            &[DROWN],
            "any; 0H Drown in Dreams; 0B! Isamaru, Hound of Konda; 0B Island*5; libs Island*12",
        );
        exec(&mut g, "cast 0");
        choose_mode(&mut g, mask, true, true);
        exec(
            &mut g,
            &format!("req; chk reason=0:AnnounceX; x 2; t {tgts}; req; restore; pay 2..=6; settle"),
        );
        check(&g, want);
    }

    // Klauth's Will: X feeds both modes; up to X artifact/enchantment targets exclude creatures.
    let mut g = setup(
        &[KLAUTH, ORNITHOPTER, PROPAGANDA],
        "any; 0H Klauth's Will; 0B! Isamaru, Hound of Konda; 0B Glorious Anthem; 1B Grizzly Bears; 1B Ornithopter; 1B Sol Ring; 1B Propaganda; 0B Mountain*4; 0B Forest; libs Forest*6",
    );
    exec(&mut g, "cast 0");
    choose_mode(&mut g, 3, true, true);
    exec(
        &mut g,
        "req; chk reason=0:AnnounceX; x 2; req; chk reason=Targets; chk offer_slot 0=0..2; chk has_offer=4; chk no_offer=3; recover; t 5,6; pay 7..=11; settle; chk dmg 1=2; chk dmg 4=0; chk zone 4=B; chk zone 3=G1; chk zone 5=G1; chk zone 6=G1",
    );

    // Commander presence reads current controller, phasing, and noncreature God commanders.
    for (perm, phased, want) in [
        ("0B Isamaru, Hound of Konda", false, false),
        ("0>1B! Isamaru, Hound of Konda", false, false),
        ("1>0B! Isamaru, Hound of Konda", false, true),
        ("0B! Isamaru, Hound of Konda", true, false),
        ("0B! Erebos, God of the Dead", false, true),
    ] {
        let mut g = setup(
            &[DROWN, EREBOS],
            &format!("any; 0H Drown in Dreams; {perm}; 0B Island*5; libs Island*8"),
        );
        if perm.contains("Erebos") {
            check(&g, "kind 1=Enchantment");
        }
        if phased {
            let o = g.obj(1);
            g.phase_out_permanents(&[o]).unwrap();
        }
        exec(&mut g, "cast 0");
        choose_mode(&mut g, 1, want, !phased);
    }

    // Twincast copies keep cast mode_mask without mode_condition receipt; forged receipt on copy rejected.
    for (cmdr_seat, mask, tgts, copies, want) in [
        (1, 1, "p0", 1, "hand 0=4; gy 1=1"),
        (0, 3, "p0,p1", 2, "hand 0=4; gy 1=9"),
    ] {
        let mut g = setup(
            &[DROWN, TWINCAST],
            &format!(
                "any; 0H Drown in Dreams; 1H Twincast; {cmdr_seat}B! Isamaru, Hound of Konda; 0B Island*5; 1B Island*2; libs Island*20"
            ),
        );
        exec(&mut g, "cast 0");
        choose_mode(&mut g, mask, cmdr_seat == 0, true);
        exec(
            &mut g,
            &format!(
                "req; chk reason=0:AnnounceX; x 2; t {tgts}; req; restore; pay 3..=7; pass; cast 1; t s0; pay 8..=9; pass 4"
            ),
        );
        for _ in 0..copies {
            exec(&mut g, "req; chk reason=ResolveEntityChoice; pick -");
        }
        exec(&mut g, "req; chk reason=Priority; restore");
        let [cast, copy] = g.state.rules.stack.as_slice() else {
            panic!("two stack")
        };
        assert_eq!((cast.mode_mask, copy.mode_mask), (Some(mask), Some(mask)));
        let saved: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
        assert!(
            saved["state"]["stack"][0]["mode_condition"].is_object()
                && saved["state"]["stack"][1].get("mode_condition").is_none()
        );
        let receipt = saved["state"]["stack"][0]["mode_condition"].clone();
        reject_forged(
            &g,
            |s| {
                s["stack"][1]
                    .as_object_mut()
                    .unwrap()
                    .insert("mode_condition".into(), receipt);
            },
            "mode condition receipt presence",
        );
        exec(&mut g, "settle; recover");
        check(&g, want);
    }
}

#[test]
fn akromas_will_protection_affects_locked_set_only() {
    let mut g = setup(
        &[WILL, FIREBREATHING, STORMS_WRATH, SKYBOX_FERRY],
        "any; 0H Akroma's Will; 0B Grizzly Bears; 1B Grizzly Bears; 0H Firebreathing; 0H Lightning Bolt; 0H Storm's Wrath; 0H Grizzly Bears; 0B Skybox Ferry; 0B Plains*4; 0B Mountain*5; 0B Forest*2; libs Island*6",
    );
    exec(&mut g, "play 3 t=1 pay=12 check; chk zone 3=B; cast 0");
    choose_mode(&mut g, 2, false, true);
    exec(&mut g, "pay 8..=11; settle; chk zone 3=G0");
    let mut probe = restore_snapshot(&g, &g.snapshot().unwrap());
    exec(&mut probe, "cast 4; req; chk has_offer=2; chk no_offer=1");
    exec(
        &mut g,
        "play 5 pay=13..=16 prio; settle; chk zone 2=G1; chk dmg 1=0; play 6 pay=17..=18 prio; settle; act 7; pickc 6; pick -; settle; chk has_type 7=Creature",
    );
    assert!(
        !g.current_keywords(g.obj(6))
            .contains(&KeywordAbility::ProtectionFromRed)
            && !g
                .current_keywords(g.obj(7))
                .contains(&KeywordAbility::ProtectionFromRed)
    );
}
