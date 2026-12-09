//! CR 205.1b, 301.5, 303.4, 608.2b, 613.7e, 701.3, 702.6/11/18, 704.5m–n: attachments, timestamps, protection, control recheck.
use mtg_contracts::kir::Tiers;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const SKULLCLAMP: &str = record!("65986c1b-8e51-4604-b685-d82fa7d1263a");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const BOOTS: &str = record!("c8b143ad-43ec-4e0d-a440-e348daa31391");
const GREAVES: &str = record!("ca204b66-8d0c-431a-8d34-282f7c2d17da");

#[test]
fn equipment_timestamps_targeting_skullclamp_protection_and_control_recheck() {
    for raw in [
        record!("2a9054ce-7276-4030-901a-cf6aa18f2b62"), // Bequeathal
        record!("c6c2f370-fc33-4907-975c-a07af3dc664d"), // Shard of Broken Glass
        record!("c1624d10-8838-4af8-aea1-a96c0fe6fd6b"), // Goldvein Pick
        record!("4eb24ae3-da1a-4565-934f-e25f56036d71"), // Silverskin Armor
        SKULLCLAMP,
        PACIFISM,
        BOOTS,
        GREAVES,
    ] {
        let def = mtg_witness::lower_tiers(raw, Tiers::EXECUTES);
        assert!(def.validate().is_ok() && def.capabilities.contains(&Capability::AttachmentsV1));
    }

    // Boots (hexproof) & Greaves (shroud): re-equipping same host keeps timestamp; moving advances timestamp.
    let mut g = setup(
        &[GREAVES, BOOTS],
        "profile=attachment-witness; 0B Lightning Greaves; 0B Swiftfoot Boots; 0B Grizzly Bears*2; 0B Forest*2; libs Forest*4",
    );
    let [greaves, boots, a] = [0, 1, 2].map(|i| g.obj(i));
    exec(&mut g, "use 1 t=2 check");
    assert!(g.targetable_by(a, PlayerId(0)) && !g.targetable_by(a, PlayerId(1)));
    let ts = g.current(boots).unwrap().attachment_timestamp.unwrap();
    exec(&mut g, "use 1 t=2 check");
    assert_eq!(g.current(boots).unwrap().attachment_timestamp, Some(ts));
    exec(&mut g, "use 0 t=2 check; chk attach 0=2");
    let old_ts = g.current(greaves).unwrap().attachment_timestamp;
    assert!(!g.targetable_by(a, PlayerId(0)) && !g.targetable_by(a, PlayerId(1)));
    exec(
        &mut g,
        "act 0; req; chk no_offer=2; t 3; pay; settle; chk attach 0=3",
    );
    assert!(g.current(greaves).unwrap().attachment_timestamp > old_ts);

    // Dying host triggers Skullclamp before Equipment detaches.
    let mut g = setup(
        &[SKULLCLAMP],
        "profile=attachment-witness; 0B Skullclamp; 0B Typhoid Rats; 0B Forest; libs Forest*4",
    );
    exec(
        &mut g,
        "use 0 t=1 check; chk attach 0=-; chk zone 0=B; chk hand 0=2",
    );

    // Gaining protection from white removes white Aura & detaches white Equipment; sorcery-speed equip rejected on nonempty stack.
    let mut cat = mtg_witness::catalog_executes(&[PACIFISM, BOOTS, GREAVES]);
    cat.definitions
        .iter_mut()
        .find(|d| d.name == "Swiftfoot Boots")
        .unwrap()
        .characteristics
        .colors = vec![Color::W];
    let grants = cat
        .definitions
        .iter_mut()
        .find(|d| d.name == "Lightning Greaves")
        .unwrap();
    let StaticEffect::Continuous { changes, .. } = &mut grants.static_abilities[0].effect else {
        panic!("static")
    };
    *changes = vec![kir::Change::AddKeywords {
        keywords: vec![KeywordAbility::ProtectionFromWhite],
    }];
    grants.capabilities = grants.requirements();
    let mut g = Board::from_catalog(cat, "attachment-witness")
        .hand(0, "Pacifism")
        .battlefield(0, "Grizzly Bears")
        .battlefield(0, "Swiftfoot Boots")
        .battlefield(0, "Lightning Greaves")
        .battlefield_n(0, "Plains", 3)
        .libraries("Forest", 4)
        .start();
    exec(&mut g, "play 0 t=1 prio");
    assert!(
        g.validate_activation(
            PlayerId(0),
            g.obj(3),
            ActivatedAbilityIdentity::Printed { index: 0 }
        )
        .is_err()
    );
    exec(
        &mut g,
        "settle_stack; use 2 t=1 check; use 3 t=1 check; chk attach 2=-; chk zone 2=B; chk zone 0=G0; chk attach 3=1",
    );

    // CR 608.2b control recheck keeps previous host & timestamp when target becomes controlled by opponent.
    let mut g = setup(
        &[BOOTS],
        "profile=attachment-witness; 0B Swiftfoot Boots; 0B Grizzly Bears*2; 0B Forest*2; libs Forest*4",
    );
    let [boots, first, next] = [0, 1, 2].map(|i| g.obj(i));
    exec(&mut g, "use 0 t=1 check");
    let ts = g.current(boots).unwrap().attachment_timestamp;
    exec(&mut g, "use 0 t=2 prio");
    let grants = [first, next].map(|h| g.force_control_grant(h, PlayerId(1)));
    g.reconcile_controllers().unwrap();
    g.finish_pay().resolve();
    check(&g, "attach 0=1; ctrl 1=1");
    assert_eq!(g.current(boots).unwrap().attachment_timestamp, ts);
    g.state.rules.effects.retain(|e| !grants.contains(&e.id));
    g.reconcile_controllers().unwrap();
    check(&g, "attach 0=1");
    g.validate_state().unwrap();
}
