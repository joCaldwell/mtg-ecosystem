//! CR 601.2b–c/g, 700.2g, 702.16, and 903.3: mode choice reads the
//! battlefield at announcement and carries the chosen modes to resolution.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_witness::{check, exec, setup};

const DROWN: &str = record!("d3cec4b5-bc93-44a2-a29d-3478f0a5dac6");
const WILL: &str = record!("fd949f82-fc10-4e37-8aa9-6c7569fe3c55");
const KLAUTH: &str = record!("639926c1-c4b4-4a49-b125-0e1b584c5bb8");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");

fn mode_offer(game: &mut Game) -> Decision<Rules> {
    let decision = Driver::request(game, 1);
    assert_eq!(decision.reason, Reason::ChooseModes);
    assert_restorable(game);
    decision
}

fn choose(game: &mut Game, mask: u8, commander: bool) {
    let decision = mode_offer(game);
    choose_from(game, &decision, mask, commander);
}

fn choose_from(game: &mut Game, decision: &Decision<Rules>, mask: u8, commander: bool) {
    let offered: Vec<_> = decision
        .candidates
        .iter()
        .map(|candidate| match candidate {
            Candidate::Modes { mask, .. } => *mask,
            other => panic!("expected modes, got {other:?}"),
        })
        .collect();
    assert_eq!(offered, if commander { &[1, 2, 3][..] } else { &[1, 2] });
    let candidate = decision
        .candidates
        .iter()
        .find(|candidate| matches!(candidate, Candidate::Modes { mask: offered, .. } if *offered == mask))
        .unwrap();
    answer_candidate(game, decision, candidate.clone());
}

fn drown_targets(game: &mut Game, targets: &str) {
    game.expect_decision(0, Reason::AnnounceX);
    exec(game, &format!("x 2; t {targets}; req; restore"));
}

#[test]
fn drown_resolves_one_or_both_modes_with_independent_player_targets() {
    for (mask, players, expected) in [
        (1, "p0", "hand 0=2; gy 0=1; gy 1=0"),
        (2, "p1", "hand 0=0; gy 0=1; gy 1=4"),
        (3, "p0,p0", "hand 0=2; gy 0=5; gy 1=0"),
        (3, "p0,p1", "hand 0=2; gy 0=1; gy 1=4"),
    ] {
        let mut game = setup(
            &[DROWN],
            "any; 0H Drown in Dreams; 0B! Isamaru, Hound of Konda; 0B Island*5; libs Island*12",
        );
        exec(&mut game, "cast 0");
        choose(&mut game, mask, true);
        drown_targets(&mut game, players);
        exec(&mut game, "pay 2,3,4,5,6; settle");
        check(&game, expected);
    }
}

#[test]
fn klauths_will_uses_announced_x_for_both_modes() {
    let ornithopter = mtg_witness::record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
    let propaganda = mtg_witness::record!("ea9709b6-4c37-4d5a-b04d-cd4c42e4f9dd");
    let mut game = setup(
        &[KLAUTH, ornithopter, propaganda],
        "any; 0H Klauth's Will; 0B! Isamaru, Hound of Konda; 0B Glorious Anthem; 1B Grizzly Bears; \
         1B Ornithopter; 1B Sol Ring; 1B Propaganda; 0B Mountain*4; 0B Forest; libs Forest*6",
    );
    exec(&mut game, "cast 0");
    choose(&mut game, 3, true);
    game.expect_decision(0, Reason::AnnounceX);
    exec(&mut game, "x 2");

    let targets = Driver::request(&mut game, 1);
    assert!(
        matches!(targets.reason, Reason::Targets { .. }),
        "{targets:?}"
    );
    assert!(
        matches!(&targets.shape, Shape::Pick { slots, .. } if slots.len() == 1 && slots[0].min == 0 && slots[0].max == 2),
        "{targets:?}"
    );
    let candidate = |card| Candidate::Object {
        object: game.obj(card),
    };
    assert!(targets.index(&candidate(4)).is_some());
    assert!(targets.index(&candidate(3)).is_none());
    assert_recoverable((&game).into());
    exec(&mut game, "t 5,6; pay 7,8,9,10,11; settle");
    check(
        &game,
        "dmg 1=2; dmg 4=0; zone 4=B; zone 3=G1; zone 5=G1; zone 6=G1",
    );
}

#[test]
fn drown_mode_offer_reads_present_commanders_by_current_controller() {
    let erebos = mtg_witness::record!("1cfc7b12-a595-492d-81ee-bd100ba7de6a");
    for (permanent, phased, expected) in [
        ("0B Isamaru, Hound of Konda", false, false),
        ("0>1B! Isamaru, Hound of Konda", false, false),
        ("1>0B! Isamaru, Hound of Konda", false, true),
        ("0B! Isamaru, Hound of Konda", true, false),
        ("0B! Erebos, God of the Dead", false, true),
    ] {
        let mut game = setup(
            &[DROWN, erebos],
            &format!("any; 0H Drown in Dreams; {permanent}; 0B Island*5; libs Island*8"),
        );
        if permanent.contains("Erebos") {
            let characteristics = game.characteristics(game.obj(1)).unwrap();
            assert!(characteristics.has_type(CardKind::Enchantment));
            assert!(!characteristics.has_type(CardKind::Creature));
        }
        if phased {
            let object = game.obj(1);
            game.phase_out_permanents(&[object]).unwrap();
        }
        exec(&mut game, "cast 0");
        if phased {
            // This private fixture action has no replay input.
            let decision = Driver::request(&mut game, 1);
            assert_eq!(decision.reason, Reason::ChooseModes);
            game.validate_state().unwrap();
            choose_from(&mut game, &decision, 1, false);
        } else {
            choose(&mut game, 1, expected);
        }
    }
}

fn pass_top(game: &mut Game) {
    for _ in 0..game.live_players().len() {
        Driver::pass(game);
    }
}

#[test]
fn copies_keep_the_cast_mask_without_the_casters_condition() {
    for (commander_seat, mask, players, copies, expected) in [
        (1, 1, "p0", 1, "hand 0=4; gy 1=1"),
        (0, 3, "p0,p1", 2, "hand 0=4; gy 1=9"),
    ] {
        let mut game = setup(
            &[DROWN, TWINCAST],
            &format!(
                "any; 0H Drown in Dreams; 1H Twincast; {commander_seat}B! Isamaru, Hound of Konda; \
                 0B Island*5; 1B Island*2; libs Island*20"
            ),
        );
        exec(&mut game, "cast 0");
        choose(&mut game, mask, commander_seat == 0);
        drown_targets(&mut game, players);
        exec(&mut game, "pay 3,4,5,6,7");
        let original = game.state.rules.stack.last().unwrap().id;
        exec(&mut game, "pass; cast 1");
        let target = Driver::request(&mut game, 1);
        answer_candidate(&mut game, &target, Candidate::Stack { stack: original });
        exec(&mut game, "pay 8,9");
        pass_top(&mut game);
        for _ in 0..copies {
            let decision = Driver::request(&mut game, 1);
            assert_eq!(decision.reason, Reason::ResolveEntityChoice);
            game.reply(
                &decision,
                Answer::Pick {
                    picks: vec![vec![]],
                },
            );
        }
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
        assert_restorable(&game);
        let [cast, copy] = game.state.rules.stack.as_slice() else {
            panic!("expected the original and copy");
        };
        assert_eq!((cast.mode_mask, copy.mode_mask), (Some(mask), Some(mask)));
        let saved: serde_json::Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
        assert!(saved["state"]["stack"][0]["mode_condition"].is_object());
        assert!(saved["state"]["stack"][1].get("mode_condition").is_none());
        let forged = forged_receipt(
            &game,
            1,
            Some(saved["state"]["stack"][0]["mode_condition"].clone()),
        );
        assert!(
            Game::restore(game.prepared.as_ref().clone(), &forged)
                .err()
                .is_some_and(|error| error.contains("mode condition receipt presence"))
        );
        game.settle_and_recover();
        check(&game, expected);
    }
}

fn forged_receipt(game: &Game, index: usize, receipt: Option<serde_json::Value>) -> String {
    let mut snapshot: serde_json::Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let entry = snapshot["state"]["stack"][index].as_object_mut().unwrap();
    if let Some(receipt) = receipt {
        entry.insert("mode_condition".into(), receipt);
    } else {
        entry.remove("mode_condition");
    }
    let mut typed: Snapshot = serde_json::from_value(snapshot).unwrap();
    typed.state_sha256 = mtg_contracts::digest(&typed.state).unwrap();
    mtg_contracts::canonical(&typed).unwrap()
}

#[test]
fn akromas_protection_changes_targets_damage_and_attachments_for_the_locked_set() {
    use mtg_contracts::KeywordAbility as K;
    let aura = mtg_witness::record!("8603bf74-faab-4910-8e45-0f2e3b318efb");
    let fury = mtg_witness::record!("eeb6f5eb-0e16-468e-9dfe-6ec8d8172f86");
    let ferry = mtg_witness::record!("09726c3d-f700-4bf4-a9e7-326fe41b0a4a");
    let mut game = setup(
        &[WILL, aura, fury, ferry],
        "any; 0H Akroma's Will; 0B Grizzly Bears; 1B Grizzly Bears; 0H Firebreathing; \
         0H Lightning Bolt; 0H Storm's Wrath; 0H Grizzly Bears; 0B Skybox Ferry; \
         0B Plains*4; 0B Mountain*5; 0B Forest*2; libs Island*6",
    );
    let ours = game.obj(1);
    let theirs = game.obj(2);
    exec(&mut game, "play 3 t=1 pay=12 check");
    let aura = game.obj(3);
    assert_eq!(game.current(aura).unwrap().zone, Zone::Battlefield);

    exec(&mut game, "cast 0");
    choose(&mut game, 2, false);
    exec(&mut game, "pay 8,9,10,11; settle");
    assert!(game.current(aura).is_err());
    check(&game, "zone 3=G0");

    let mut target_probe = restore_snapshot(&game, &game.snapshot().unwrap());
    exec(&mut target_probe, "cast 4");
    let target = Driver::request(&mut target_probe, 1);
    assert!(
        target
            .index(&Candidate::Object { object: theirs })
            .is_some()
    );
    assert!(target.index(&Candidate::Object { object: ours }).is_none());

    exec(&mut game, "play 5 pay=13,14,15,16 prio; settle");
    assert!(game.current(theirs).is_err());
    assert_eq!(game.current(ours).unwrap().marked_damage, 0.into());

    exec(&mut game, "play 6 pay=17,18 prio; settle");
    let late = game.obj(6);
    assert!(!game.current_keywords(late).contains(&K::ProtectionFromRed));
    exec(&mut game, "act 7; pickc 6; pick -; settle");
    check(&game, "has_type 7=Creature");
    assert!(
        !game
            .current_keywords(game.obj(7))
            .contains(&K::ProtectionFromRed)
    );
}
