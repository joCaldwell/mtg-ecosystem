//! Private source-backed configurations. No pool or consumer admission.
//! CR 702.12a-c,701.8a-b,704.5f-h,701.21a,120.3,514.2,614.17c:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_witness::{check, exec, run, setup};

const RECORDS: &[&str] = &[
    mtg_witness::record!("f90fe86c-5cca-483b-93c2-6e856fa01c88"),
    mtg_witness::record!("2bda1fb1-528c-4e66-89f1-bb1a85e9181e"),
    mtg_witness::record!("6ad8011d-3471-4369-9d68-b264cc027487"),
];

#[test]
fn indestructible_survives_damage_and_cleanup_but_dies_at_zero_toughness() {
    let catalog = FixtureCatalog::Witness.get();
    for raw in RECORDS {
        let def = mtg_witness::lower(raw);
        if let Some(existing) = catalog.definition_by_oracle_id(&def.oracle_id) {
            assert_eq!(existing, &def);
        }
    }
    let mut g = setup(
        RECORDS,
        "any; 0H Darksteel Myr; 0H Darksteel Relic; 0H Lightning Bolt; 0B Mountain*4; libs Forest*6",
    );
    let d = g.req();
    let before = g.snapshot().unwrap();
    assert!(g.respond(d.player, d.id, d.cast(CardId(999))).is_err());
    assert_eq!(before, g.snapshot().unwrap());
    exec(&mut g, "play 0; play 1");
    check(&g, "zone 0=B; zone 1=B; tap 3=y; tap 4=y; tap 5=y; tap 6=n");
    for id in [0, 1] {
        assert_eq!(
            g.visible_object(PlayerId(0), g.current(g.obj(id)).unwrap())
                .unwrap()
                .unwrap()
                .keywords,
            [KeywordAbility::Indestructible]
        );
    }
    exec(&mut g, "play 2 t=0");
    check(&g, "dmg 0=3");
    exec(&mut g, "next_turn");
    check(&g, "zone 0=B; dmg 0=0");

    run(
        RECORDS,
        "any; 0B Darksteel Myr; 0H Disfigure; 0B Swamp",
        "play 1 t=0 pay=2 check",
        "zone 0=G0",
    );
}
