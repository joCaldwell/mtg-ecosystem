//! CR 514.2, 611.2c, 613.2a, 707.2–3, 707.9a–b: resolved copy effects, copied statics/abilities, cleanup expiry, and copy exceptions.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, setup};

const MIRAGE_MIRROR: &str = record!("6a84eda1-7e72-4b5a-849f-b6e177565aeb");
const LEVITATION: &str = record!("94b703c4-5584-4913-8365-7e9f2f535c2d");
const PEGASUS_REFUGE: &str = record!("07462467-e4a3-409e-bcef-9cc92ca4c299");
const THESPIANS_STAGE: &str = record!("b01e698b-608a-4fc7-8073-b01d044743ec");
const RELMS_SKETCHING: &str = record!("dd6601c6-810d-4883-89d2-5d31419fb1cc");
const VOLRATH: &str = record!("a70d8e3d-a62d-4c4c-890b-e502e48c4475");
const SHORE_LEAVE_PLANET: &str = record!("b5f50ad0-a9b3-4bfc-aaf4-55199e489265");
const BEARS: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

fn game() -> Game {
    setup(
        &[
            MIRAGE_MIRROR,
            LEVITATION,
            PEGASUS_REFUGE,
            THESPIANS_STAGE,
            RELMS_SKETCHING,
        ],
        "any; unstarted; profile=copy-effects; 0B Mirage Mirror*2; 0B Grizzly Bears; 0B Mountain*7; 0H Forest; 1B Levitation; 1B Pegasus Refuge; 0B Thespian's Stage; 0B Island*4; 0H Relm's Sketching; libs Forest*20",
    )
}

fn row(g: &Game, oracle: &str, copied: Option<&str>) -> VisibleObject {
    g.observe_seat(0)
        .view
        .objects
        .into_iter()
        .find(|o| {
            o.controller == PlayerId(0)
                && o.zone == Zone::Battlefield
                && o.oracle_id == oracle
                && o.copied_oracle_id.as_deref() == copied
        })
        .unwrap_or_else(|| panic!("no row for {oracle} as {copied:?}"))
}

#[test]
fn mirage_mirror_and_thespians_stage_copy_effects_and_exceptions() {
    // Mirage Mirror copies Bears (attacks), copies Pegasus Refuge (activates -> token), expires at cleanup, then copies Levitation (grants Flying).
    let mut g = game();
    let mirror_id = "6a84eda1-7e72-4b5a-849f-b6e177565aeb";
    exec(
        &mut g,
        "req; act 0; t 2; pay 3..=4; settle; restore; chk pt 0=2/2",
    );
    row(&g, mirror_id, Some(BEARS));
    exec(
        &mut g,
        "act 1; t 12; pay 5..=6; settle; act 1; pay 7..=8; pickc 10; settle; restore; \
         chk tok 0:Pegasus Token=1",
    );
    exec(
        &mut g,
        "atk 0->1; to PostcombatMain; chk life 1=38; to_turn 1",
    );
    assert!(g.characteristics(g.obj(0)).unwrap().power.is_none());
    exec(&mut g, "to_main 0; restore");
    row(&g, mirror_id, None);
    check(&g, "kw 2=-");
    exec(&mut g, "act 0; t 11; pay 3..=4; settle; restore; recover");
    check(&g, "kw 2=flying");
    exec(&mut g, "next_turn");
    check(&g, "kw 2=-");

    // Thespian's Stage copies Mountain keeping gained ability; Mirror copies Stage then uses gained ability to copy Island; Relm's Sketching token copy keeps Mountain & taps for {R}.
    let mut g = game();
    let oid = |name: &str| oracle_id(&g.prepared.catalog, name).to_owned();
    let [stage_id, mtn_id, isl_id] = ["Thespian's Stage", "Mountain", "Island"].map(oid);
    let gained = vec![VisibleGainedAbility {
        oracle_id: stage_id.clone(),
        face: ViewCardFace::Front,
        location: GainedAbilityLocation::Activated { index: 0 },
        text: None,
    }];
    exec(&mut g, "req; act 13; t 3; pay 4..=5; settle; restore");
    assert_eq!(row(&g, &stage_id, Some(&mtn_id)).gained_abilities, gained);
    exec(&mut g, "act 0; t 13; pay 6..=7; settle; restore");
    assert_eq!(row(&g, mirror_id, Some(&mtn_id)).gained_abilities, gained);
    let mirror = g.obj(0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: mirror,
            ability: ActivatedAbilityIdentity::Gained { index: 0 },
        },
    );
    exec(&mut g, "t 14; pay 8..=9; settle; restore");
    assert_eq!(row(&g, mirror_id, Some(&isl_id)).gained_abilities, gained);
    exec(&mut g, "play 18 t=13 pay=14..=17; restore");
    let o = g.observe_seat(0);
    let tok_view = o.view.objects.iter().find(|o| o.token.is_some()).unwrap();
    assert_eq!(
        (
            tok_view.copied_oracle_id.as_deref(),
            &tok_view.gained_abilities
        ),
        (Some(mtn_id.as_str()), &gained)
    );
    exec(&mut g, "mana T0; req; recover");
    check(&g, "mana 0=R:1");
}

/// CR 707.9b: a resolved copy's exceptions are part of its copiable values, until the effect ends.
#[test]
fn resolved_copy_exceptions_change_the_copy() {
    // Shore Leave Planet copies Bears as a Robot artifact until end of turn, then is a land again.
    let mut g = setup(
        &[SHORE_LEAVE_PLANET],
        "any; 0B Shore Leave Planet; 0B Grizzly Bears; 0B Island*5; libs Forest*6",
    );
    let seats = g.capture_table_events(|g| exec(g, "act 0; t 1; pay 2..=6; settle; restore"));
    check(
        &g,
        "pt 0=2/2; has_type 0=Artifact; has_type 0=Creature; subtypes 0=Bear,Robot",
    );
    // CR 707.2, 113.7a: every seat sees what it became, and its effect names the printed card.
    for (seat, events) in seats.iter().enumerate() {
        let view = g.observe_seat(seat as u8).view;
        let [effect] = &view.effects[..] else {
            panic!("{:?}", view.effects);
        };
        assert_eq!(effect.kind, VisibleEffectKind::Other);
        assert_eq!(
            effect.origin.oracle_id,
            mtg_witness::lower(SHORE_LEAVE_PLANET).oracle_id
        );
        let became = VisibleTableEvent::BecameCopy {
            object: effect.cards[0].clone(),
            copied_oracle_id: Some(BEARS.into()),
        };
        assert_eq!(events.iter().filter(|e| **e == became).count(), 1);
    }
    exec(&mut g, "to_turn 1");
    check(&g, "kind 0=Land; no_pt 0=y");
    // Volrath copies Bears after its trigger gives Bears a -1/-1 counter, staying 7/5.
    run(
        &[VOLRATH],
        "any; 0B Volrath, the Shapestealer; 0B Grizzly Bears; 0B Island; libs Forest*6",
        "to_choice; t 1; settle; act 0; t 1; pay 2; settle",
        "pt 1=1/1; pt 0=7/5; subtypes 0=Bear",
    );
}
