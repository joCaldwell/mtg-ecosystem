//! CR 110.2a, 303.4f, 400.2–3, 400.7, 406.2, 603.2, 608.2h: evaluated zone moves, flicker, reanimate, exile reads, and privacy.
use mtg_core::testkit::*;
use mtg_witness::{exec, record, setup};

const SWORDS: &str = record!("b1544f21-7e98-461b-aed5-e748b0168c52");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");
const EXCLUSION_MAGE: &str = record!("fd28fe55-36cd-4242-8dd4-edb58fbb9895");
const RUN_AGROUND: &str = record!("6ef9bf18-6b09-4398-a502-6867d999ab0c");
const MALANTHROPE: &str = record!("0f99e921-61e7-4fc8-8115-4162712b4737");
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
const FLICKER: &str = record!("19ea326f-45ff-4bc0-a957-7d3f22dd8c6f");
const RESTORATION_ANGEL: &str = record!("dfbd3afc-9905-4cff-a4f4-df08a4d0a7fa");
const HOARD_SMELTER: &str = record!("cf9db2be-3c95-45a2-ab85-694e3bd3bf1d");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const SILHANA_LEDGEWALKER: &str = record!("5b15dcac-38dc-4957-bc01-40153ea07559");
const SYPHON_FLESH: &str = record!("bc7c3151-ad07-429a-8af8-e4f24b7d9f6b");
const KAYAS_WRATH: &str = record!("bc8de6c7-c69d-4add-8f25-825d945874f9");
const REST_IN_PEACE: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");

#[test]
fn flicker_reanimate_and_optional_blink_obey_controller_and_attachment_rules() {
    // Cloudshift (under your control) vs Flicker (under owner's control): both bump incarnation by 2.
    for (rec, spell, ctrl, pay) in [
        (CLOUDSHIFT, "Cloudshift", 0, "2"),
        (FLICKER, "Flicker", 1, "2..=3"),
    ] {
        let mut g = setup(
            &[rec],
            &format!(
                "any; profile=r5-evaluated-moves; seed=41; 0H {spell}; 1>0B Grizzly Bears; 0B Plains*2; empty"
            ),
        );
        let prior = g.obj(1).incarnation;
        exec(
            &mut g,
            &format!(
                "play 0 t=1 pay={pay} check; chk zone 1=B; chk ctrl 1={ctrl}; chk inc 1={}",
                prior + 2
            ),
        );
    }

    // Flickered Pacifism re-enters choosing hexproof Silhana Ledgewalker without targeting.
    let mut g = setup(
        &[FLICKER, PACIFISM, SILHANA_LEDGEWALKER],
        "any; profile=r5-evaluated-moves; seed=41; 0H Flicker; 0H Pacifism; 0B Grizzly Bears; 1B Silhana Ledgewalker; 0B Plains*4; empty",
    );
    assert!(!g.targetable_by(g.obj(3), PlayerId(0)));
    exec(&mut g, "play 1 t=2 pay=4..=5 check; chk attach 1=2");
    let aura_inc = g.obj(1).incarnation;
    exec(
        &mut g,
        &format!(
            "play 0 t=1 pay=6..=7 prio; to_choice; restore; recover; chk reason=0:EntryAttachment; chk zone 1=E; pickc 3; settle; recover; chk zone 1=B; chk attach 1=3; chk inc 1={}",
            aura_inc + 2
        ),
    );

    // Restoration Angel: decline keeps prior incarnation, accept blinks (+2).
    let mut g = setup(
        &[RESTORATION_ANGEL],
        "any; profile=r5-evaluated-moves; seed=41; 0H Restoration Angel; 0B Grizzly Bears; 0B Plains*4; empty",
    );
    let prior = g.obj(1).incarnation;
    exec(
        &mut g,
        "cast 0; pay 2..=5; to_choice; chk reason=Targets; t 1; to_choice; restore; recover; chk reason=OptionalEffect",
    );
    let mut accepted = restore_snapshot(&g, &g.snapshot().unwrap());
    exec(&mut g, &format!("flag n; settle; chk inc 1={prior}"));
    exec(
        &mut accepted,
        &format!("flag y; settle; chk inc 1={}", prior + 2),
    );

    // Reanimate opponent's Exclusion Mage: P0 gets entry trigger, loses 3 life, Unsummon returns to owner P1's hand.
    let mut g = setup(
        &[REANIMATE, EXCLUSION_MAGE],
        "any; profile=r5-evaluated-moves; seed=41; 0H Reanimate; 1G Exclusion Mage; 1B Grizzly Bears; 0B Swamp; 0H Unsummon; 0B Island; empty",
    );
    exec(
        &mut g,
        "play 0 t=1 pay=3 prio; to_choice; restore; chk reason=0:Targets; t 2; settle; chk zone 1=B; chk ctrl 1=0; chk zone 2=H1; chk life 0=37; play 4 t=1 pay=5 check; chk zone 1=H1",
    );
}

#[test]
fn exile_destroy_and_library_moves_preserve_last_known_facts_and_privacy() {
    // Hoard-Smelter Dragon reads destroyed artifact's MV (Sol Ring = 1 -> 5/5 becomes 6/5).
    let mut g = setup(
        &[HOARD_SMELTER],
        "any; profile=evaluated-moves; unstarted; empty; 0B Hoard-Smelter Dragon; 1B Sol Ring; 0B Mountain; 0B Plains*3",
    );
    exec(
        &mut g,
        "use 0 t=1 pay=2..=5 check; chk zone 1=G1; chk pt 0=6/5",
    );

    // Swords to Plowshares reads last-known controller (P0) and power (2) of opponent-owned Bears.
    let mut g = setup(
        &[SWORDS],
        "any; profile=r5-evaluated-moves; seed=41; 0H Swords to Plowshares; 1>0B Grizzly Bears; 0B Plains; empty",
    );
    exec(
        &mut g,
        "play 0 t=1 pay=2 check; chk zone 1=E; chk life 0=42; chk life 1=40",
    );

    // Malanthrope counts only creature cards exiled from target graveyard (ignores Forest).
    let mut g = setup(
        &[MALANTHROPE],
        "any; profile=r5-evaluated-moves; seed=41; 0H Malanthrope; 1G Grizzly Bears*2; 1G Forest; 0B Forest*2; 0B Island; empty",
    );
    exec(
        &mut g,
        "cast 0; pay 4..=6; to_choice; restore; chk reason=0:Targets; t p1; settle; chk zone 1=E; chk zone 2=E; chk zone 3=E; chk ctr 0:+1=2",
    );

    // CR 701.8a, 608.2h: Kaya's Wrath gains 1 per creature P0 controlled that it moved off
    // the battlefield: Rest in Peace exiling it instead still counts (ruling 2019-01-25), as
    // does the stolen Bears; P1's own Bears does not.
    let mut g = setup(
        &[KAYAS_WRATH, REST_IN_PEACE],
        "any; profile=r5-evaluated-moves; seed=41; 0H Kaya's Wrath; 0B Grizzly Bears; 1>0B Grizzly Bears; 1B Grizzly Bears; 1B Rest in Peace; 0B Plains*2; 0B Swamp*2; empty",
    );
    exec(
        &mut g,
        "play 0 pay=5..=8 check; chk zone 2=E; chk life 0=42",
    );

    // CR 701.21a: Syphon Flesh makes one Zombie per creature another player sacrificed.
    let mut g = setup(
        &[SYPHON_FLESH],
        "any; profile=r5-evaluated-moves; seed=41; 0H Syphon Flesh; 1B Grizzly Bears; 0B Grizzly Bears; 0B Swamp*5; empty",
    );
    exec(
        &mut g,
        "play 0 pay=3..=7 prio; to_choice; pick 0; settle; chk zone 1=G1; chk tok 0=1",
    );

    // Run Aground in 4-seat game: reveals nothing about seat 2's hidden hand to seats 0, 1, 3.
    let world = |hidden: &str| {
        let mut g = setup(
            &[RUN_AGROUND],
            &format!(
                "any; profile=r5-evaluated-moves; seed=41; 0H Run Aground; 1B Grizzly Bears; 0B Island*4; libs Forest*2; 2H {hidden}"
            ),
        );
        exec(&mut g, "play 0 t=1 pay=2..=5 check");
        assert_eq!(
            g.state.rules.libraries[&PlayerId(1)].first(),
            Some(&CardId(1))
        );
        g
    };
    let (isl, swp) = (world("Island"), world("Swamp"));
    for v in [0, 1, 3] {
        assert_eq!(isl.observe_seat(v), swp.observe_seat(v));
    }
    assert_ne!(isl.observe_seat(2), swp.observe_seat(2));
}
