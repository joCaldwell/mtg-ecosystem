//! Private source-backed configurations. No pool or consumer admission.
//! CR 702.12a-c,701.8a-b,704.5f-h,701.21a,120.3,514.2,614.17c:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

fn prepared(rows: &[(&str, bool)]) -> Prepared {
    let mut c = FixtureCatalog::Witness.get().clone();
    for raw in [
        mtg_witness::record!("f90fe86c-5cca-483b-93c2-6e856fa01c88"),
        mtg_witness::record!("2bda1fb1-528c-4e66-89f1-bb1a85e9181e"),
        mtg_witness::record!("6ad8011d-3471-4369-9d68-b264cc027487"),
    ] {
        let mtg_compiler::CompileResult::Lowered { definition } =
            mtg_witness::compile(mtg_witness::CURRENT_MANIFEST, raw)
        else {
            panic!("source")
        };
        if let Some(existing) = c.definition_by_oracle_id(&definition.oracle_id) {
            assert_eq!(existing, definition.as_ref());
        } else {
            c.definitions.push(*definition);
        }
    }
    c.definitions.sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    c.validate().unwrap();
    let mut board = Board::from_catalog(c, "intrinsic-indestructible-private");
    for &(name, hand) in rows {
        board = board.permanent_or_hand(name, 0, 0, hand);
    }
    board.libraries("Forest", 6).prepare()
}

#[test]
fn indestructible_paid_myr_and_zero_relic_survive_damage_cleanup() {
    let mut g = Game::with_trace(
        prepared(&[
            ("Darksteel Myr", true),
            ("Darksteel Relic", true),
            ("Lightning Bolt", true),
            ("Mountain", false),
            ("Mountain", false),
            ("Mountain", false),
            ("Mountain", false),
        ]),
        TraceMode::Detailed,
    );
    let r = g.req();
    let before = g.snapshot().unwrap();
    assert!(
        g.respond(r.player, r.id, g.next_test_decision().cast(CardId(999)))
            .is_err()
    );
    assert_eq!(before, g.snapshot().unwrap());
    g.play_spell(0).resolve();
    g.play_spell(1).resolve();
    let (myr, relic) = (g.obj(0), g.obj(1));
    assert_eq!(g.current(myr).unwrap().zone, Zone::Battlefield);
    assert_eq!(g.current(relic).unwrap().zone, Zone::Battlefield);
    assert_eq!(
        g.state.rules.objects.values().filter(|o| o.tapped).count(),
        3
    );
    let view = serde_json::to_value(g.observe_seat(0)).unwrap();
    assert!(view.to_string().matches("indestructible").count() >= 2);
    for permanent in [myr, relic] {
        assert_eq!(
            g.visible_object(PlayerId(0), g.current(permanent).unwrap())
                .unwrap()
                .unwrap()
                .keywords,
            [KeywordAbility::Indestructible]
        );
    }
    g.play_spell(2).target_obj(myr).resolve();
    assert_eq!(g.current(myr).unwrap().marked_damage, 3.into());
    g.pass_until(|g, d| {
        g.current(myr).unwrap().marked_damage == Quantity::zero()
            || !matches!(
                d.reason,
                Reason::Priority | Reason::Attackers | Reason::Blockers
            )
    });
    assert_eq!(g.current(myr).unwrap().marked_damage, Quantity::zero());
}

#[test]
fn indestructible_zero_toughness_dies() {
    let mut g = Game::with_trace(
        prepared(&[
            ("Darksteel Myr", false),
            ("Disfigure", true),
            ("Swamp", false),
        ]),
        TraceMode::Detailed,
    );
    g.req();
    let myr = g.obj(0);
    g.play_spell(1).target_obj(myr).resolve();
    assert!(matches!(g.card_zone(0), Some(Zone::Graveyard { .. })));
}
