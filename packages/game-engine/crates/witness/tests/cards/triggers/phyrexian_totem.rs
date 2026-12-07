//! CR 603.4, 608.2h, 609.3, 704.5g: Phyrexian Totem checks its type when
//! damaged and again before requiring its controller to sacrifice permanents.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_core::ActivatedAbilityIdentity;

const TOTEM: &str = record!("65afedc9-9446-4417-8576-807279061342");
const COMMAND: &str = record!("1dc816b5-8918-4a0c-bb10-74abe579a98c");

const CONTROLLER: PlayerId = PlayerId(0);
const OPPONENT: PlayerId = PlayerId(1);

fn totem_takes_damage(lethal: bool, swamps: u32, sacrifices: usize) {
    let (spell, records, payment): (_, &[_], &[_]) = if lethal {
        ("Command the Storm", &[TOTEM, COMMAND], &[2, 3, 4, 5, 6])
    } else {
        ("Lightning Bolt", &[TOTEM], &[2])
    };
    let mut setup = board_with(compiled(records, false), TurnStep::PrecombatMain)
        .permanent_or_hand("Phyrexian Totem", 0, 0, false)
        .permanent_or_hand(spell, 1, 1, true);
    for _ in 0..5 {
        setup = setup.permanent_or_hand("Mountain", 1, 1, false);
    }
    for _ in 0..swamps {
        setup = setup.permanent_or_hand("Swamp", 0, 0, false);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    let totem = Driver::object(&g, 0);
    let mountain = Driver::object(&g, 2);
    assert!(
        !g.characteristics(totem)
            .unwrap()
            .has_type(CardKind::Creature)
    );

    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: totem,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[7, 8, 9]);
    settle(&mut g);
    let animated = g.characteristics(totem).unwrap();
    assert!(animated.has_type(CardKind::Creature));
    assert_eq!(animated.toughness, Some(5.into()));

    Driver::pass(&mut g);
    assert_eq!(Driver::request(&mut g, u64::MAX).player, OPPONENT);
    Driver::cast(&mut g, CardId(1));
    Driver::pick_object(&mut g, totem);
    Driver::pay(&mut g, payment);
    drive(&mut g, &[], triggered);

    let trigger = g.top().unwrap();
    assert_eq!(trigger.source, Some(totem));
    assert_eq!(trigger.controller, CONTROLLER);
    assert_eq!(intervening(&g, totem), [(true, true)]);
    let graveyard = Zone::Graveyard { owner: CONTROLLER };
    if lethal {
        assert!(g.current(totem).is_err());
        assert_eq!(g.zone(Driver::object(&g, 0)), Some(graveyard));
    } else {
        assert_eq!(g.zone(totem), Some(Zone::Battlefield));
    }
    assert_recoverable((&g).into());

    drive(&mut g, &[], |g| {
        g.next_test_decision().reason == Reason::Sacrifice
    });
    let choice = Driver::request(&mut g, u64::MAX);
    assert_eq!(
        (choice.player, choice.required_count()),
        (CONTROLLER, sacrifices)
    );
    let lands: Vec<_> = (7..7 + swamps).map(|id| Driver::object(&g, id)).collect();
    let mut offered = lands.clone();
    if !lethal {
        offered.push(totem);
    }
    offered.sort_unstable();
    let mut candidates = choice.objects_offered();
    candidates.sort_unstable();
    assert_eq!(candidates, offered);
    assert_eq!(intervening(&g, totem), [(true, true), (false, true)]);
    let answer = choice.pick_objects(lands[..sacrifices].to_vec());
    Driver::answer(&mut g, u64::MAX, answer);
    settle(&mut g);

    let first_turn = g.turn().number;
    for offset in 0u8..=4 {
        if offset != 0 {
            drive(&mut g, &[], |g| {
                g.turn().number == first_turn + u64::from(offset)
                    && g.turn().step == TurnStep::PrecombatMain
            });
        }
        assert_eq!(g.active_player(), Some(PlayerId(offset % 4)));
        assert!(g.state.rules.stack.is_empty());
        assert_eq!(intervening(&g, totem), [(true, true), (false, true)]);
        for (index, land) in lands.iter().enumerate() {
            if index < sacrifices {
                assert_eq!(g.zone(Driver::object(&g, land.card.0)), Some(graveyard));
            } else {
                assert_eq!(g.zone(*land), Some(Zone::Battlefield));
            }
        }
        assert_eq!(g.zone(mountain), Some(Zone::Battlefield));
    }
    assert_recoverable((&g).into());
}

#[test]
fn phyrexian_totem_reads_its_live_creature_type_after_damage() {
    totem_takes_damage(false, 3, 3);
}

#[test]
fn phyrexian_totem_reads_its_last_creature_type_after_lethal_damage() {
    totem_takes_damage(true, 6, 5);
}

#[test]
fn phyrexian_totem_sacrifices_all_when_damage_exceeds_permanents() {
    totem_takes_damage(true, 3, 3);
}
