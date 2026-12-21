//! Temporary combat prohibitions, fixed-color protection, static keyword grants, and continuous layers.
//! CR 107.3, 302.6, 508.1c, 509.1b, 514.2, 611.2a-d, 611.3a, 613.1d-f, 613.2/4b-c/7b/11, 702.12b/16, 800.4a.
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;
use mtg_witness::{exec, record, run_cases, setup};

const DRAGON_TEMPEST: &str = record!("b9bacb46-fd1d-459b-81c2-d7d08fe73848");
const STONEHOOF_CHIEFTAIN: &str = record!("241d00bf-3301-4385-b559-d50565603dcc");
const FALTER: &str = record!("d4b50749-a016-4aff-8d70-a1707cabf57b");
const COSMOTRONIC_WAVE: &str = record!("079ac521-9414-46c1-acd9-2ff2ff047d22");
const HERO_OF_OXID_RIDGE: &str = record!("f18799c4-ec54-4435-be51-03ea25809289");
const AKROMA: &str = record!("107f204c-9fd3-490d-8887-be63d14fc6a4");
const IRIDESCENT_ANGEL: &str = record!("28fa9211-96bb-4fef-81bf-8f58114a8df7");
const AVACYN: &str = record!("216cb26e-8da9-478b-bfbc-8030f7adee72");
const ACT_OF_TREASON: &str = record!("9d08af23-9f4a-4097-9abc-3b17475ab744");
const INVOKE_THE_WINDS: &str = record!("721c3255-953c-49cd-a5dd-852c3d09eae4");
const DEATH_WIND: &str = record!("a636b62a-340b-444d-9161-f6d3367b745c");
const NATURAL_AFFINITY: &str = record!("09a1ab1b-d9f0-4a2a-a448-3190f85006e4");
const HYDROFORM: &str = record!("d8b6ea82-da4e-4763-84b1-4caa214ed945");
const DARKEST_HOUR: &str = record!("5667376e-e59c-4b17-b096-5d92cdfe3db1");
const EXPLORE: &str = record!("b8f566ea-8283-4afa-9ac8-737e26419283");
pub(super) const MIRROR_ENTITY: &str = record!("17e905ca-c0bd-473d-95a7-e180ba5fea43");
const VEDALKEN_HUMILIATOR: &str = record!("17c3a888-84d2-4c21-8fa3-d2d825dd7601");
const GLORIOUS_CHARGE: &str = record!("754d5009-7887-4293-b554-b3decddb33f7");
const LEAP: &str = record!("e89a3ce0-6b38-4326-a7af-8575af371baa");
const SYLVAN_AWAKENING: &str = record!("66b46257-b64c-4672-bf47-12bf0bcd6f8f");
const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
const THUNDERFOOT_BALOTH: &str = record!("f55334d9-1ec2-4667-bf28-5a0384d6f053");
const ANGELIC_FIELD_MARSHAL: &str = record!("502575f4-7c56-44bc-a77f-ae28d66c8e1f");

mod affected_set;
mod attached_statics;
mod durations;
mod recipient;
mod record;
mod static_control;
mod zoned_statics;

fn attackers(g: &mut Game) -> Decision<Rules> {
    let d = g.next_choice();
    assert_eq!(d.reason, Reason::Attackers, "{d:?}");
    d
}
fn may_block(r: &Decision<Rules>, blocker: ObjectId, attacker: ObjectId) -> bool {
    let Shape::Pick { slots, .. } = &r.shape else {
        panic!("block shape")
    };
    let (Some(s), Some(row)) = (
        r.index(&Candidate::Object { object: blocker }),
        r.index(&Candidate::Object { object: attacker }),
    ) else {
        return false;
    };
    slots
        .iter()
        .any(|sl| sl.subject == Some(s) && sl.allowed.contains(&row))
}

#[test]
fn continuous_layers_expiry_land_allowance_protection_and_lieutenants() {
    run_cases(&[
        (
            "only the entering flyer gains haste until cleanup",
            &[DRAGON_TEMPEST],
            "0B Dragon Tempest; 0H Storm Crow; 0B Storm Crow; 0B Island*2",
            "play 1 pay=3,4 check; chk has_kw 1=haste; chk no_kw 2=haste; next_turn",
            "no_kw 1=haste",
        ),
        (
            "only the attacking Bear gains both keywords until cleanup",
            &[STONEHOOF_CHIEFTAIN],
            "0B Stonehoof Chieftain; 0B Grizzly Bears*2",
            "atk 1->1; to Blockers; chk kw 1=trample,indestructible; chk kw 2=-; blk -; next_turn",
            "kw 1=-",
        ),
        (
            "sylvan awakening expires at creator next turn",
            &[SYLVAN_AWAKENING],
            "0H Sylvan Awakening; 0B Forest*3; 0H Forest; libs Forest*6",
            "play 0 pay=1..=3 check; chk pt 1=2/2; chk has_kw 1=reach; land 4; settle; chk kind 4=Land; next_turn; chk pt 1=2/2; recover; next_turn; chk pt 1=2/2; next_turn; chk pt 1=2/2; next_turn",
            "kind 1=Land; no_pt 1=y; no_kw 1=reach",
        ),
        (
            "Treasure Nabber keeps the artifact through its controller's next end step",
            &[record!("20a6d576-a5b2-43b4-8be9-75be001e567d")],
            "0B Treasure Nabber; 1B Sol Ring; libs Forest*3",
            "pass; mana 1; settle; chk ctrl 1=0; next_turn; chk ctrl 1=0; next_turn; chk ctrl 1=0; \
             next_turn; chk ctrl 1=0; next_turn; to End; chk ctrl 1=0; recover; next_turn",
            "ctrl 1=1",
        ),
        (
            "explore grants one extra land play and expires next turn",
            &[EXPLORE],
            "0H Explore; 0H Forest*3; 0B Forest*2; libs Forest*6",
            "land 1; settle; chk can_land 2=n; play 0 pay=4,5 check; chk can_land 2=y; land 2; settle; chk can_land 3=n; next_turn",
            "stack=0",
        ),
        (
            "natural affinity hydroform and giant growth layer and expire",
            &[NATURAL_AFFINITY, HYDROFORM],
            "0H Natural Affinity; 0H Hydroform; 0H Giant Growth; 1B Forest; 0H Forest; 0B Forest*5; 0B Island; libs Forest*6",
            "play 0 pay=5..=7 check; chk pt 3=2/2; play 2 t=3 pay=8 check; play 1 t=3 pay=9,10 check; chk has_type 3=Creature; chk has_type 3=Land; chk pt 3=6/6; chk subtypes 3=Forest,Elemental; chk has_kw 3=flying; land 4; settle; chk kind 4=Land; next_turn",
            "kind 3=Land; no_pt 3=y",
        ),
        (
            "avacyn grants indestructible to other own permanents including lands",
            &[AVACYN],
            "0B Avacyn, Angel of Hope; 0H Murder; 0B Grizzly Bears; 1B Grizzly Bears; 0B Swamp*3; libs Forest*6",
            "chk kw_changes 0=-; chk kw_changes 2=indestructible/-; chk kw 4=indestructible; chk no_kw 3=indestructible; play 1 t=2 pay=4..=6 check",
            "zone 2=B",
        ),
        (
            "lieutenants follow control of commander across steal and return",
            &[THUNDERFOOT_BALOTH, ANGELIC_FIELD_MARSHAL, ACT_OF_TREASON],
            "profile=lieutenants; 0B Thunderfoot Baloth; 0B Angelic Field Marshal; 0B Grizzly Bears; 0B! Isamaru, Hound of Konda; 1H Act of Treason; 1B Mountain*3; libs Forest*6",
            "chk pt 0=7/7; chk pt 1=7/7; chk pt 2=4/4; chk pt 3=4/4; chk has_kw 2=trample; chk has_kw 2=vigilance; to_main 1; play 4 t=3 pay=5..=7 check; chk ctrl 3=1; chk pt 0=5/5; chk pt 1=3/3; chk pt 2=2/2; chk pt 3=2/2; chk no_kw 2=trample; chk no_kw 2=vigilance; next_turn",
            "ctrl 3=0; pt 0=7/7; pt 1=7/7; pt 2=4/4; pt 3=4/4; has_kw 2=trample; has_kw 2=vigilance",
        ),
    ]);

    // Later base-setter (Mirror Entity) keeps locked Glorious Charge pump; Leap flying stops Bears blocking.
    let mut g = setup(
        &[GLORIOUS_CHARGE, MIRROR_ENTITY, LEAP],
        "0H Glorious Charge; 0B Mirror Entity; 0B Grizzly Bears; 0H Grizzly Bears; 0H Leap; 1B Grizzly Bears; 0B Plains; 0B Forest*6; 0B Island; libs Forest*6",
    );
    exec(
        &mut g,
        "play 0 pay=6,7 check; chk pt 2=3/3; play 3 pay=8,9 check; chk pt 3=2/2; use 1 x=3 pay=10..=12 check; chk pt 2=4/4; chk pt 3=3/3",
    );
    exec(
        &mut g,
        "play 4 t=2 pay=13 check; atk 2->1; to Blockers; chk has_kw 2=flying",
    );
    assert!(!may_block(&g.req(), g.obj(5), g.obj(2)));
    exec(
        &mut g,
        "blk -; next_turn; chk pt 2=2/2; chk no_kw 2=flying; recover",
    );

    // Fixed-color protections (Akroma, Iridescent Angel) block Bolt targeting.
    let akroma = mtg_witness::lower_tiers(AKROMA, Tiers::EXECUTES);
    assert!(
        akroma
            .keywords
            .contains(&KeywordAbility::ProtectionFromBlack)
            && akroma.keywords.contains(&KeywordAbility::ProtectionFromRed)
            && !akroma
                .keywords
                .contains(&KeywordAbility::ProtectionFromWhite)
    );
    let angel = mtg_witness::lower_tiers(IRIDESCENT_ANGEL, Tiers::EXECUTES);
    assert!(
        [
            KeywordAbility::ProtectionFromWhite,
            KeywordAbility::ProtectionFromBlue,
            KeywordAbility::ProtectionFromBlack,
            KeywordAbility::ProtectionFromRed,
            KeywordAbility::ProtectionFromGreen
        ]
        .iter()
        .all(|k| angel.keywords.contains(k))
    );
    let mut g = setup(
        &[AKROMA, IRIDESCENT_ANGEL],
        "0H Lightning Bolt; 1B Akroma, Angel of Wrath; 1B Iridescent Angel; 1B Grizzly Bears; 0B Mountain; libs Forest*6",
    );
    exec(
        &mut g,
        "cast 0; req; chk reason=Targets; chk no_offer=1; chk no_offer=2; chk has_offer=3",
    );
}

#[test]
fn continuous_control_signed_x_invariants_and_class_block_prohibitions() {
    // Control layering, forged duplicate target, and concede departure.
    let mut g = setup(
        &[ACT_OF_TREASON, INVOKE_THE_WINDS],
        "0H Invoke the Winds; 1H Act of Treason; 2B Grizzly Bears; 0B Island*5; 1B Mountain*3; libs Forest*6",
    );
    let bears = g.obj(2);
    exec(
        &mut g,
        "play 0 t=2 pay=3..=7 check; chk ctrl 2=0; to_main 1; play 1 t=2 pay=8..=10 check; chk ctrl 2=1; chk has_kw 2=haste",
    );
    exec(&mut g, "next_turn; chk ctrl 2=0; chk no_kw 2=haste");
    let mut f = g.fork();
    let ResolvedEffectKind::Continuous { targets, .. } = &mut f.state.rules.effects[0].kind else {
        panic!("grant")
    };
    targets.push(bears);
    assert!(f.validate_state().is_err());
    exec(&mut g, "concede 0; req; chk ctrl 2=2; recover");

    // Signed announced X is frozen and validated.
    let mut g = setup(
        &[DEATH_WIND],
        "0H Death Wind; 1B Grizzly Bears; 0B Swamp*2; libs Forest*6",
    );
    exec(
        &mut g,
        "cast 0; req; chk reason=AnnounceX; x 1; t 1; pay 2,3; settle; chk pt 1=1/1",
    );
    let mut f = g.fork();
    let ResolvedEffectKind::Continuous { announced_x, .. } = &mut f.state.rules.effects[0].kind
    else {
        panic!("X")
    };
    *announced_x = Some(2.into());
    assert!(f.validate_state().is_err());
    exec(&mut g, "next_turn; chk pt 1=2/2; recover");

    // Class can't block this turn (Falter, Cosmotronic Wave, Hero of Oxid Ridge).
    for (raw, board, cast, atk, banned, free) in [
        (
            FALTER,
            "0H Falter; 0B Grizzly Bears; 1B Grizzly Bears; 1B Vampire Nighthawk; 0B Mountain*2",
            "play 0 pay=4,5 check",
            1,
            2,
            Some(3),
        ),
        (
            COSMOTRONIC_WAVE,
            "0H Cosmotronic Wave; 0B Grizzly Bears; 1B Grizzly Bears; 0B Mountain*4",
            "play 0 pay=3..=6 check",
            1,
            2,
            None,
        ),
        (
            HERO_OF_OXID_RIDGE,
            "0B Hero of Oxid Ridge; 1B Llanowar Elves; 1B Grizzly Bears",
            "",
            0,
            1,
            Some(2),
        ),
    ] {
        let mut g = setup(&[raw], &format!("{board}; libs Forest*6"));
        let attack = if cast.is_empty() {
            "atk 0->1; order 0,1; to Blockers".into()
        } else {
            format!("atk {atk}->1; to Blockers")
        };
        let [a, b] = [atk, banned].map(|i| g.obj(i));
        if !cast.is_empty() {
            let mut before = g.fork();
            exec(&mut before, &attack);
            assert!(may_block(&before.req(), b, a));
            exec(&mut g, cast);
        }
        exec(&mut g, &format!("{attack}; recover"));
        let mut g = restore_snapshot(&g, &g.snapshot().unwrap());
        let r = g.req();
        assert!(
            r.reason == Reason::Blockers
                && !may_block(&r, b, a)
                && free.is_none_or(|f| may_block(&r, g.obj(f), a))
        );
        assert!(g.respond(r.player, r.id, r.block(vec![(b, a)])).is_err());
        exec(&mut g, "blk -; next_turn; recover");
    }
}

/// CR 106.1a, 601.2f, 611.3c, 702.6c, 702.16a, 903.4f.
#[test]
fn colors_among_permanents_and_outside_commander_identity() {
    const PLATE: &str = record!(witness_only "cae166de-e681-40a0-83a8-3c17cf40e2fc");
    run_cases(&[
        (
            "a lost enchantment removes red from both the bonus and the next bundle",
            &[
                record!(witness_only "70a6f08e-854d-4e2f-9d8c-c45ec3231157"),
                record!(witness_only "0c23fefe-9891-4dd8-9bb1-eebdb3274e31"),
                DRAGON_TEMPEST,
                DISENCHANT,
            ],
            "any; 0B Faeburrow Elder; 0B Bloom Tender; 0B Dragon Tempest; 0H Disenchant; 0B Plains*2; 1B Storm Crow",
            "chk pt 0=3/3; mana 1; req; chk mana 0=W:1,R:1,G:1; recover; play 3 t=2 pay=4,5; mana 0; req",
            "pt 0=2/2; mana 0=W:2,R:1,G:2",
        ),
        (
            "the cost sees the layer-five color of both creatures",
            &[
                record!(witness_only "6c34674f-856b-4062-87d5-6ed73d9a9855"),
                DARKEST_HOUR,
            ],
            "any; 0H Wildvine Pummeler; 0B Darkest Hour; 0B Grizzly Bears; 0B Storm Crow; 0B Forest*6",
            "cast 0; req; chk cost=5+G; pay 4..=9; settle_stack",
            "zone 0=B",
        ),
        (
            "no monocolored permanent still pays the activation cost",
            &[
                record!(witness_only "b0be3f25-edb1-4299-959c-9aad909730ca"),
                super::mana_production::MANA_FLARE,
            ],
            "any; 0B Tarnation Vista; 0B Sol Ring; 1B Mana Flare",
            "mana 0; pick 1; pay 1; req",
            "tap 0=y; tap 1=y; mana 0=C:1; reason=Priority; stack=0",
        ),
        (
            "the casting ban needs a creature host",
            &[record!(witness_only "9aace0d3-89e6-4254-b96f-ee3a878f2f91")],
            "any; 0B Conqueror's Flail; 0B Grizzly Bears; 0B Forest*2; 1H Lightning Bolt; 1B Mountain*2; 1H Lightning Bolt",
            "pass; chk can_cast 4=y; play 4 t=p0 pay=5; use 0 t=1 pay=2,3; chk pt 1=3/3; pass",
            "can_cast 7=n",
        ),
        (
            "no commander grants nothing, a colorless commander excludes all five colors",
            &[
                PLATE,
                INVOKE_THE_WINDS,
                record!("a3e10b9b-9349-4b44-a46c-c825293dbd05"),
            ],
            "any; 0B Commander's Plate; 0B Grizzly Bears; 0B Forest*5; 1C! The Dawning Archaic; 1H Invoke the Winds; 1B Island*5; libs Forest*6",
            "use 0.1 t=1 pay=2..=6; chk kw 1=-; chk pt 1=5/5; to_main 1; play 8 t=0 pay=9..=13",
            "kw 1=protection_from_white,protection_from_blue,protection_from_black,protection_from_red,protection_from_green",
        ),
        (
            "equip a controlled commander of another owner and change the Plate controller",
            &[
                PLATE,
                INVOKE_THE_WINDS,
                record!("6734497c-16f0-4c4b-ba24-337333511fc6"),
            ],
            "any; 0B Commander's Plate; 1>0B! Ezuri, Renegade Leader; 0B Grizzly Bears; 0C! Isamaru, Hound of Konda; 0B Plains*3; 1H Invoke the Winds; 1B Island*5; libs Forest*6",
            "act 0; req; chk no_offer=2; t 1; pay 4,5,6; settle_stack; chk has_kw 1=protection_from_green; chk no_kw 1=protection_from_white; recover; to_main 1; play 7 t=0 pay=8..=12; restore",
            "ctrl 0=1; attach 0=1; has_kw 1=protection_from_white; no_kw 1=protection_from_green",
        ),
    ]);
}
