//! Independent exact-admission and untrusted readback checks for the new pools.
use crate::support;
use mtg_contracts::{Catalog, Instruction, Quantity};
use mtg_core::*;

fn profiles() -> [(ScenarioConfig, Catalog); 3] {
    [
        (
            ScenarioConfig::commander_damage(),
            support::fixture_catalog(support::Fixture::Action).clone(),
        ),
        (
            ScenarioConfig::commander_damage_borrowed(),
            support::fixture_catalog(support::Fixture::Action).clone(),
        ),
        (
            ScenarioConfig::commander_library(),
            support::fixture_catalog(support::Fixture::Action).clone(),
        ),
    ]
}

#[test]
fn new_profiles_reject_structurally_valid_card_or_setup_widening() {
    for (config, catalog) in profiles() {
        for mutate in [
            (|c: &mut ScenarioConfig| c.mode = Mode::CommanderMatch) as fn(&mut ScenarioConfig),
            |c| c.commanders.clear(),
            |c| c.commanders = vec![CardId(999)],
            |c| c.commanders.push(CardId(1)),
            |c| c.cards[1].oracle_id = "b2c6aa39-2d2a-459c-a555-fb48ba993373".into(),
            |c| c.cards[1].oracle_id = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6".into(),
            |c| c.cards[0].owner = PlayerId(2),
            |c| c.cards[0].zone = Zone::Exile,
            |c| c.cards[0].id = CardId(999),
            |c| c.cards.push(c.cards[1].clone()),
            |c| c.cards.reverse(),
        ] {
            let mut bad = config.clone();
            mutate(&mut bad);
            if bad != config {
                assert!(Prepared::admit(catalog.clone(), bad).is_err());
            }
        }
        for mutate in [
            (|c: &mut Catalog| c.definitions.last_mut().unwrap().provenance.source_index += 1)
                as fn(&mut Catalog),
            |c| {
                c.definitions
                    .iter_mut()
                    .find(|d| d.characteristics.power.is_some())
                    .unwrap()
                    .characteristics
                    .power = Some(Quantity::from(7))
            },
            |c| {
                c.definitions
                    .iter_mut()
                    .find(|d| d.characteristics.power.is_some())
                    .unwrap()
                    .characteristics
                    .mana_cost
                    .generic = Quantity::zero()
            },
        ] {
            let mut bad = catalog.clone();
            mutate(&mut bad);
            bad.validate().unwrap();
            assert!(Prepared::admit(bad, config.clone()).is_err());
        }
    }
    let mut changed = support::fixture_catalog(support::Fixture::Action).clone();
    let ebb = changed
        .definitions
        .iter_mut()
        .find(|d| d.name == "Time Ebb")
        .unwrap();
    ebb.spell.as_mut().unwrap().instructions = vec![Instruction::move_target(
        0,
        mtg_contracts::kir::Destination::OwnerHand,
        0,
    )];
    ebb.capabilities = ebb.requirements();
    changed.validate().unwrap();
    assert!(Prepared::admit(changed, ScenarioConfig::commander_library()).is_err());
}
