//! CR 205.1b, 301.5, 303.4, 608.2b, 613.1d, 613.4c, 613.6, 613.7e, 701.3,
//! 702.6/11/18, 704.5m/n and 800.4a.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::Tiers;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const SKULLCLAMP: &str = record!("65986c1b-8e51-4604-b685-d82fa7d1263a");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const BOOTS: &str = record!("c8b143ad-43ec-4e0d-a440-e348daa31391");
const GREAVES: &str = record!("ca204b66-8d0c-431a-8d34-282f7c2d17da");

#[test]
fn equipment_timestamps_and_targeting() {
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
        let definition = mtg_witness::lower_tiers(raw, Tiers::EXECUTES);
        definition.validate().unwrap();
        assert!(definition.capabilities.contains(&Capability::AttachmentsV1));
    }
    let mut g = setup(
        &[GREAVES, BOOTS],
        "profile=attachment-witness; 0B Lightning Greaves; 0B Swiftfoot Boots; \
         0B Grizzly Bears*2; 0B Forest*2; libs Forest*4",
    );
    let [greaves, boots, a] = [0, 1, 2].map(|i| g.obj(i));
    exec(&mut g, "use 1 t=2 check");
    assert!(g.targetable_by(a, PlayerId(0)));
    assert!(!g.targetable_by(a, PlayerId(1)));
    let timestamp = g.current(boots).unwrap().attachment_timestamp.unwrap();
    exec(&mut g, "use 1 t=2 check");
    assert_eq!(
        g.current(boots).unwrap().attachment_timestamp,
        Some(timestamp)
    );
    exec(&mut g, "use 0 t=2 check");
    check(&g, "attach 0=2");
    let old_timestamp = g.current(greaves).unwrap().attachment_timestamp;
    assert!(!g.targetable_by(a, PlayerId(0)));
    assert!(!g.targetable_by(a, PlayerId(1)));
    exec(&mut g, "act 0");
    assert!(g.req().index(&Candidate::Object { object: a }).is_none());
    exec(&mut g, "t 3; pay; settle");
    check(&g, "attach 0=3");
    assert!(g.current(greaves).unwrap().attachment_timestamp > old_timestamp);
}

#[test]
fn dying_host_triggers_skullclamp_before_equipment_detaches() {
    let mut g = setup(
        &[SKULLCLAMP],
        "profile=attachment-witness; 0B Skullclamp; 0B Typhoid Rats; 0B Forest; libs Forest*4",
    );
    exec(&mut g, "use 0 t=1 check");
    check(&g, "attach 0=-; zone 0=B; hand 0=2");
}

// Controlled variant: protection is granted by a resolved Equipment static.
// Pacifism and the Equip activations are the current-cut programs.
#[test]
fn gaining_protection_removes_aura_and_detaches_equipment() {
    let mut catalog = mtg_witness::catalog_executes(&[PACIFISM, BOOTS, GREAVES]);
    let boots = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Swiftfoot Boots")
        .unwrap();
    boots.characteristics.colors = vec![Color::W];
    let grants = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Lightning Greaves")
        .unwrap();
    let StaticEffect::Continuous { changes, .. } = &mut grants.static_abilities[0].effect else {
        panic!("static grants");
    };
    *changes = vec![kir::Change::AddKeywords {
        keywords: vec![KeywordAbility::ProtectionFromWhite],
    }];
    grants.capabilities = grants.requirements();
    let mut g = Board::from_catalog(catalog, "attachment-witness")
        .hand(0, "Pacifism")
        .battlefield(0, "Grizzly Bears")
        .battlefield(0, "Swiftfoot Boots")
        .battlefield(0, "Lightning Greaves")
        .battlefield_n(0, "Plains", 3)
        .libraries("Forest", 4)
        .start();
    exec(&mut g, "play 0 t=1 prio");
    let greaves = g.obj(3);
    assert!(
        g.validate_activation(
            PlayerId(0),
            greaves,
            ActivatedAbilityIdentity::Printed { index: 0 }
        )
        .is_err()
    );
    exec(&mut g, "settle_stack; use 2 t=1 check; use 3 t=1 check");
    check(&g, "attach 2=-; zone 2=B; zone 0=G0; attach 3=1");
}

// Inject control changes between the paid activation and its CR 608.2b recheck.
#[test]
fn equip_rechecks_control_and_keeps_its_previous_host() {
    let mut g = setup(
        &[BOOTS],
        "profile=attachment-witness; 0B Swiftfoot Boots; 0B Grizzly Bears*2; 0B Forest*2; libs Forest*4",
    );
    let [boots, first, next] = [0, 1, 2].map(|i| g.obj(i));
    exec(&mut g, "use 0 t=1 check");
    let timestamp = g.current(boots).unwrap().attachment_timestamp;
    exec(&mut g, "use 0 t=2 prio");
    let grants = [first, next].map(|host| g.force_control_grant(host, PlayerId(1)));
    g.reconcile_controllers().unwrap();
    g.finish_pay().resolve();
    check(&g, "attach 0=1; ctrl 1=1");
    assert_eq!(g.current(boots).unwrap().attachment_timestamp, timestamp);
    // The forged grants have no program behind them; without them the
    // Boots stay on their previous host.
    g.state.rules.effects.retain(|e| !grants.contains(&e.id));
    g.reconcile_controllers().unwrap();
    check(&g, "attach 0=1");
    g.validate_state().unwrap();
}
