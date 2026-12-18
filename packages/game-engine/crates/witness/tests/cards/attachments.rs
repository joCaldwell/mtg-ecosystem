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
    *changes = vec![kir::Change::ColorProtection {
        colors: kir::ColorsValue::Listed {
            colors: vec![Color::W],
        },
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
    exec(&mut g, "play 0 t=1 prio; chk can_act 3=n");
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

/// CR 301.5c–d, 400.7, 603.3a/d, 603.5, 608.2b–d, 701.3, 702.16b–d.
#[test]
fn attach_on_resolution() {
    const PLATING: &str = record!("75564721-e4e9-463a-b49e-f0c7cd6f53a7");
    const CELL: &str = record!("8b2ba6f8-1060-4167-9941-3ab7bd4e0ca8");
    const FINESSE: &str = record!("445c46d1-b571-4fe9-92cc-2873242d748f");
    const FIST: &str = record!("93c2b91d-7d4e-483c-a11f-4a525f881503");
    const SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
    const AKROMA: &str = record!("107f204c-9fd3-490d-8887-be63d14fc6a4");
    const NEXUS: &str = record!("9b2cdbed-c733-409b-b0e4-2c8960c25111");
    const BLINK: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
    mtg_witness::run_cases(&[
        (
            "activation and Equip have distinct timing",
            &[PLATING],
            "any; step=End; 0B Cranial Plating; 0B Grizzly Bears; 0B Swamp*2",
            "req; chk can_act 0.1=n; use 0.0 t=1 pay=2,3",
            "attach 0=1; pt 1=3/2",
        ),
        (
            "Aura activation can change sides",
            &[CELL],
            "any; 0H Stasis Cell; 0B Grizzly Bears; 1B Grizzly Bears; 0B Island*9",
            "play 0 t=1 pay=3..=7; use 0 t=2 pay=8..=11",
            "attach 0=2; ctrl 0=0",
        ),
        (
            "two targets keep their controllers",
            &[record!("9b22cc97-003f-4227-acdc-7a0857674b67"), GREAVES],
            "any; 0H Magnetic Theft; 1B Lightning Greaves; 0B Grizzly Bears; 0B Mountain",
            "play 0 t=1,2 pay=3",
            "attach 1=2; ctrl 1=1; ctrl 2=0",
        ),
        (
            "one illegal slot skips the move only",
            &[FINESSE, PACIFISM, BLINK],
            "any; 0H Pacifism; 0B Grizzly Bears*2; 0H Aura Finesse; 0H Cloudshift; 0B Plains*3; 0B Island",
            "play 0 t=1 pay=5,6; play 3 t=0,2 pay=8 prio; play 4 t=2 pay=7",
            "attach 0=1; hand 0=1",
        ),
        (
            "all targets illegal prevents the draw",
            &[FINESSE, PACIFISM],
            "any; 0H Pacifism; 0B Grizzly Bears; 0H Aura Finesse; 0H Lightning Bolt; 0B Plains*2; 0B Island; 0B Mountain",
            "play 0 t=1 pay=4,5; play 2 t=0,1 pay=6 prio; play 3 t=1 pay=7",
            "zone 0=G0; hand 0=0",
        ),
        (
            "blinked entrant is a different object",
            &[
                record!("e6bcd25d-39b6-4619-8a27-9f3d87f4a17b"),
                AKROMA,
                BLINK,
            ],
            "any; 0B Hero's Blade; 0H Akroma, Angel of Wrath; 0H Cloudshift; 0B Plains*9",
            "play 1 pay=3..=10 prio; pass 4; req; play 2 t=1 pay=11 prio; choice; opt n; settle_stack",
            "attach 0=-",
        ),
        (
            "untargeted shrouded entrant",
            &[
                record!("79085dea-8daa-41c0-a975-61e3e6da2e26"),
                record!("3a105959-dfce-4202-b37f-ae635dfcb30b"),
            ],
            "any; 0H Shielded by Faith; 0B Grizzly Bears; 0H Empyrial Archangel; 0B Plains*9; 0B Forest; 0B Island",
            "play 0 t=1 pay=3..=5; play 2 pay=6..=13 prio; choice; opt y; settle_stack",
            "attach 0=2; has_kw 2=indestructible",
        ),
        (
            "target before may, entering Equipment distinct from trigger source",
            &[record!("e3955573-3db5-490e-903e-65e0172a9202"), GREAVES],
            "any; 0B Hammer of Nazahn; 0H Lightning Greaves; 0B Grizzly Bears; 0B Plains*2",
            "play 1 pay=3,4 prio; choice; t 2; choice; opt y; settle_stack",
            "attach 0=-; attach 1=2",
        ),
        (
            "protection prevents the move but both targets are legal",
            &[
                record!("8ae3562f-28b7-4462-96ed-be0cf7052ccc"),
                FIST,
                AKROMA,
            ],
            "any; 0H Kor Outfitter; 0B Barbed Batterfist; 0B Akroma, Angel of Wrath; 0B Plains*2; 0B Grizzly Bears; 0B Forest",
            "use 1 t=5 pay=6; play 0 pay=3,4 prio; choice; t 1,2; settle_stack",
            "attach 1=5",
        ),
        (
            "choose legal Equipment at resolution",
            &[
                record!("563e9574-3f60-4558-88cb-aaf97caa7515"),
                NEXUS,
                AKROMA,
                FIST,
                GREAVES,
                BOOTS,
            ],
            "any; 0H Resolute Strike; 0B Akroma, Angel of Wrath; 0B Lightning Greaves; 1B Swiftfoot Boots; 0B Plains; 0B Maskwood Nexus; 0B Barbed Batterfist",
            "play 0 t=1 pay=4 prio; choice; opt y; recover; settle_stack",
            "attach 2=1; pt 1=8/8",
        ),
        (
            "untap and pump before subtype test",
            &[record!("f8961618-ae68-4d13-84eb-8b5464ce4971"), GREAVES],
            "any; 0H Vow to Erebor; 0B! Grizzly Bears; 0B Lightning Greaves; 0B Plains*2",
            "play 0 t=1 pay=3,4",
            "tap 1=n; pt 1=4/4; attach 2=-",
        ),
        (
            "die result attaches the source to the Goblin created in that row",
            &[record!("61ff247e-a119-4f35-af62-2645d6762bba"), SEASON],
            "any; seed=7; 0H Goblin Morningstar; 0B Doubling Season; 0B Mountain*2",
            "play 0 pay=2,3 prio; choice; chk reason=0:ResolveObjectChoice; pickc T1; settle_stack",
            "tok 0=2; attach 0=T1; pt T1=2/1",
        ),
        (
            "current Equipment controller chooses among multiplied tokens",
            &[
                FIST,
                SEASON,
                record!("b80d2841-03b0-42d3-ac9b-51e793b1dc24"),
            ],
            "any; 0H Barbed Batterfist; 0B Doubling Season; 0B Mountain*2; 1H Word of Seizing; 1B Mountain*5",
            "play 0 pay=2,3 prio; pass 5; play 4 t=0 pay=5..=9 prio; choice; chk reason=1:ResolveObjectChoice; chk offer_count=2; recover; pickc T0; settle_stack",
            "tok 0=2; ctrl 0=1; attach 0=T0; pt T0=3/1",
        ),
        (
            "departed Equipment leaves tokens and no choice",
            &[
                FIST,
                SEASON,
                record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a"),
            ],
            "any; 0H Barbed Batterfist; 0B Doubling Season; 0B Mountain*2; 0H Disenchant; 0B Plains*2",
            "play 0 pay=2,3 prio; pass 4; req; play 4 t=0 pay=5,6",
            "tok 0=2; zone 0=G0",
        ),
    ]);
}

/// CR 702.16a-g, 707.2, 613.7: printed, static and resolving protection.
#[test]
fn protection_from_characteristics() {
    mtg_witness::run_cases(&[
        (
            "Dragon fight prevented, token copy and attack",
            &[
                record!("0e11792b-7fe5-4208-aa0b-e5d09b2b65fe"),
                record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe"),
                record!("b3c12848-528d-4005-878f-4f950a07240a"),
                record!("9e2adca5-f39c-4a09-bcce-8238ebac2c4a"),
                record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67"),
                record!("feb244f8-bcb1-44cf-9940-2719221a7309"),
            ],
            "any; 0B Baneslayer Angel; 1B Rapacious Dragon*2; 1B Vampire Nighthawk; 0H Prey Upon; 0H Cackling Counterpart; 0B Forest; 0B Island*5; 0H Turn to Frog; libs Forest*6",
            "cast 4; t 0 | 1; pay 6; settle_stack; chk zone 1=G1; chk dmg 0=0; recover; play 5 t=0 pay=7,8,9; chk qualities T0=Demons,Dragons; play 12 t=T0 pay=10,11; chk qualities T0=-/Demons,Dragons; atk 0->1",
            "blocks 2=!0; blocks 3=0",
        ),
        (
            "Aura grant excludes creature abilities but permits an instant",
            &[
                record!("7ed8f5bc-022b-4b1b-8592-57694bf59a0b"),
                record!("29b3cb3e-aeb1-43eb-8095-9f7881aa34bd"),
                record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a"),
                record!("5748ebf1-24e3-499d-ab7c-c2cebd462a24"),
                record!("feb244f8-bcb1-44cf-9940-2719221a7309"),
            ],
            "any; 0B Vampire Nighthawk; 0H Holy Mantle; 0B Prodigal Pyromancer; 0H Giant Growth; 0H Disenchant; 0B Plains*6; 0B Forest; libs Forest*6",
            "chk qualities 0=-; play 1 t=0 pay=5..=8; chk qualities 0=creatures; act 2; req; chk no_offer=0; t p1; pay; settle_stack; play 3 t=0 pay=11; chk pt 0=7/8; play 4 t=1 pay=9,10",
            "zone 1=G0; qualities 0=-",
        ),
        (
            "Equipment detaches and the grant lasts to cleanup",
            &[record!("ac08fae8-208c-4602-8d39-9bfd29b53a5e"), BOOTS],
            "any; 0B Grizzly Bears; 0B Swiftfoot Boots; 0B Tower of the Magistrate; 0B Forest*2; libs Forest*6",
            "use 1 t=0 pay=3; chk attach 1=0; use 2 t=0 pay=4; chk attach 1=-; restore; chk qualities 0=artifacts; next_turn",
            "zone 1=B; attach 1=-; qualities 0=-",
        ),
    ]);
}
