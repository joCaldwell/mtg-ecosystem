//! Resolved keyword grants on the printed recipient (CR 611.2c, 613.1f).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::LibraryPartitionDestination;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const SLOBAD: &str = record!("1f2d6cf4-b8f4-440f-ac08-ca47ada868ac");
const LORANS_ESCAPE: &str = record!("1a9048d6-f3fa-4f3b-9baa-35318177bc6e");
const DISK: &str = record!("96230edf-568a-47dd-b877-9d92aa58fac8");

#[test]
fn slobad_grants_indestructible_to_a_noncreature_artifact() {
    let mut g = with(
        board(&[SLOBAD, DISENCHANT]).seats(2),
        &[
            ("Slobad, Goblin Tinkerer", 0, false),
            ("Sol Ring", 0, false),
            ("Sol Ring", 0, false),
            ("Disenchant", 0, true),
            ("Plains", 0, false),
            ("Forest", 0, false),
        ],
    );
    let [slobad, recipient, sacrifice] = [0, 1, 2].map(|id| object(&g, id));
    assert!(
        !g.characteristics(recipient)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: slobad,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let choose = Driver::request(&mut g, 1);
    assert!(matches!(choose.reason, Reason::Targets { .. }));
    let mut offered = choose.objects_offered();
    offered.sort_unstable();
    assert_eq!(offered, [recipient, sacrifice]);
    g.respond(
        choose.player,
        choose.id,
        choose.entity_targets(vec![target(recipient)]),
    )
    .unwrap();
    Driver::pay(&mut g, &[]);
    let cost = Driver::request(&mut g, 1);
    assert_eq!(
        cost.reason,
        Reason::ChosenObjectCost {
            action: ChosenCostAction::Sacrifice,
        }
    );
    Driver::pick_object(&mut g, sacrifice);
    settle(&mut g, &[]);
    assert_eq!(
        g.zone(object(&g, 2)),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    assert_eq!(keywords(&g, recipient), [KeywordAbility::Indestructible]);

    // CR 702.12b: even a legal Disenchant cannot destroy this permanent.
    cast_on(&mut g, 3, &[target(recipient)], &[4, 5]);
    assert_eq!(g.zone(recipient), Some(Zone::Battlefield));
    next_turn(&mut g);
    assert!(keywords(&g, recipient).is_empty());
    checked(&g);
}

#[test]
fn lorans_escape_grants_both_keywords_and_scries_for_either_target() {
    for (recipient_id, starts_as_creature) in [(1, false), (2, true)] {
        let mut g = with(
            board(&[LORANS_ESCAPE, DISK, SKILLED_ANIMATOR]).seats(2),
            &[
                ("Loran's Escape", 0, true),
                ("Sol Ring", 0, false),
                ("Grizzly Bears", 0, false),
                ("Nevinyrral's Disk", 0, false),
                ("Skilled Animator", 0, true),
                ("Plains", 0, false),
                ("Forest", 0, false),
                ("Island", 0, false),
                ("Forest", 0, false),
                ("Forest", 0, false),
            ],
        );
        let recipient = object(&g, recipient_id);
        assert_eq!(
            g.characteristics(recipient)
                .unwrap()
                .has_type(CardKind::Creature),
            starts_as_creature
        );
        let saved_library = g.state.rules.libraries[&PlayerId(0)].clone();
        Driver::cast(&mut g, CardId(0));
        let choose = Driver::request(&mut g, 1);
        let mut offered = choose.objects_offered();
        offered.sort_unstable();
        assert_eq!(offered, [1, 2, 3].map(|id| object(&g, id)));
        g.respond(
            choose.player,
            choose.id,
            choose.entity_targets(vec![target(recipient)]),
        )
        .unwrap();
        Driver::pay(&mut g, &[5]);
        let scry = loop {
            let decision = Driver::request(&mut g, 1);
            if decision.reason != Reason::Priority {
                break decision;
            }
            Driver::pass(&mut g);
        };
        assert_eq!(
            scry.reason,
            Reason::LibraryPartition {
                destination: LibraryPartitionDestination::Bottom
            }
        );
        assert_eq!(scry.player, PlayerId(0));
        let [top] = scry.objects_offered().try_into().unwrap();
        assert_eq!(top.card, saved_library[0]);
        Driver::pick_object(&mut g, top);
        settle(&mut g, &[]);
        let mut expected = saved_library;
        expected.rotate_left(1);
        assert_eq!(g.state.rules.libraries[&PlayerId(0)], expected);
        assert!(!g.targetable_by(recipient, PlayerId(1)));
        assert!(g.targetable_by(recipient, PlayerId(0)));

        if !starts_as_creature {
            cast_on(&mut g, 4, &[target(recipient)], &[6, 7, 8]);
            assert!(
                g.characteristics(recipient)
                    .unwrap()
                    .has_type(CardKind::Creature)
            );
            assert!(keywords(&g, recipient).contains(&KeywordAbility::Indestructible));
        }
        let disk = object(&g, 3);
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: disk,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        Driver::pay(&mut g, &[9]);
        settle(&mut g, &[]);
        assert_eq!(g.zone(recipient), Some(Zone::Battlefield));
        let other = if starts_as_creature { 1 } else { 2 };
        assert_eq!(
            g.zone(object(&g, other)),
            Some(Zone::Graveyard { owner: PlayerId(0) })
        );
        assert_eq!(
            g.characteristics(recipient)
                .unwrap()
                .has_type(CardKind::Creature),
            starts_as_creature
        );
        let restored = restore_snapshot(&g, &g.snapshot().unwrap());
        let restored_keywords = keywords(&restored, recipient);
        assert!(restored_keywords.contains(&KeywordAbility::Hexproof));
        assert!(restored_keywords.contains(&KeywordAbility::Indestructible));
    }
}
