//! Resolved P/T changes on captured permanents (CR 208.3a, 611.2c, 613.4c).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::ChosenCostAction;

const IMPRISONED_IN_THE_MOON: &str =
    include_str!("../../../../../tests/fixtures/cards/339a7418-9a29-4eae-a3c2-ea590d175936.json");

fn entry_targets(g: &mut Game, card: CardId, lands: &[u32]) -> Decision<Rules> {
    Driver::cast(g, card);
    Driver::pay(g, lands);
    for _ in 0..20 {
        let d = Driver::request(g, 1);
        if matches!(d.reason, Reason::Targets { .. }) {
            return d;
        }
        assert_eq!(d.reason, Reason::Priority);
        Driver::pass(g);
    }
    panic!("entry trigger did not ask for its target");
}

fn stats(g: &Game, id: ObjectId) -> (Option<Quantity>, Option<Quantity>) {
    let c = g.characteristics(id).unwrap();
    (c.power, c.toughness)
}

/// CR 208.3a, 702.122a: a Vehicle can capture the delta before crew makes it
/// a creature. The entry trigger can target the Vehicle that created it.
#[test]
fn motorcycle_pump_is_captured_before_crew() {
    let mut g = with(
        board(&[MOTORCYCLE]).seats(2),
        &[
            ("Captain America's Motorcycle", 0, true),
            ("Grizzly Bears", 0, false),
            ("Sol Ring", 0, false),
            ("Mountain", 0, false),
            ("Forest", 0, false),
        ],
    );
    let choose = entry_targets(&mut g, CardId(0), &[3, 4]);
    let [vehicle, crew] = [0, 1].map(|id| object(&g, id));
    let mut offered = choose.objects_offered();
    offered.sort_unstable();
    assert_eq!(offered, [vehicle, crew]);
    g.respond(
        choose.player,
        choose.id,
        choose.entity_targets(vec![target(vehicle)]),
    )
    .unwrap();
    settle(&mut g, &[]);
    assert_eq!(stats(&g, vehicle), (None, None));

    let mut restored = restore_snapshot(&g, &g.snapshot().unwrap());
    assert_eq!(stats(&restored, vehicle), (None, None));
    Driver::action(
        &mut restored,
        Action::ActivateAbility {
            object: vehicle,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let cost = Driver::request(&mut restored, 1);
    assert_eq!(
        cost.reason,
        Reason::ChosenObjectCost {
            action: ChosenCostAction::Tap
        }
    );
    Driver::pick_object(&mut restored, crew);
    Driver::answer(
        &mut restored,
        1,
        Answer::Pick {
            picks: vec![vec![]],
        },
    );
    settle(&mut restored, &[]);
    assert_eq!(object(&restored, 0), vehicle);
    assert_eq!(stats(&restored, vehicle), (Some(5.into()), Some(1.into())));
    next_turn(&mut restored);
    assert_eq!(stats(&restored, vehicle), (None, None));
    assert!(restored.state.rules.effects.is_empty());
    checked(&restored);
}

/// CR 208.3a, 400.7, 611.2c: becoming a land leaves the capture intact.
/// When the Aura leaves, the same incarnation has its temporarily raised
/// power and toughness again.
#[test]
fn fang_guardian_pump_recovers_through_type_loss() {
    let mut g = with(
        board(&[
            FANG_GUARDIAN,
            MOTORCYCLE,
            IMPRISONED_IN_THE_MOON,
            DISENCHANT,
        ])
        .seats(2),
        &[
            ("Fang Guardian", 0, true),
            ("Grizzly Bears", 0, false),
            ("Captain America's Motorcycle", 0, false),
            ("Grizzly Bears", 1, false),
            ("Imprisoned in the Moon", 0, true),
            ("Disenchant", 0, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
        ],
    );
    let choose = entry_targets(&mut g, CardId(0), &[6, 7, 8, 9]);
    let [bears, vehicle] = [1, 2].map(|id| object(&g, id));
    let mut offered = choose.objects_offered();
    offered.sort_unstable();
    assert_eq!(offered, [bears, vehicle]);
    g.respond(
        choose.player,
        choose.id,
        choose.entity_targets(vec![target(bears)]),
    )
    .unwrap();
    settle(&mut g, &[]);
    assert_eq!(stats(&g, bears), (Some(4.into()), Some(4.into())));

    cast_on(&mut g, 4, &[target(bears)], &[10, 11, 12]);
    assert_eq!(stats(&g, bears), (None, None));
    assert!(g.characteristics(bears).unwrap().has_type(CardKind::Land));
    let mut restored = restore_snapshot(&g, &g.snapshot().unwrap());
    let aura = object(&restored, 4);
    cast_on(&mut restored, 5, &[target(aura)], &[13, 14]);
    assert_eq!(object(&restored, 1), bears);
    assert_eq!(stats(&restored, bears), (Some(4.into()), Some(4.into())));
    next_turn(&mut restored);
    assert_eq!(stats(&restored, bears), (Some(2.into()), Some(2.into())));
    checked(&restored);
}
