//! Source & attachment-host mentions: last-known host/source LKI, combat restrictions, regeneration,
//! equipment self-sacrifice, and Mark of Eviction (destroyed, moved, flickered).
//! CR 113.7a, 301.5f, 303.4m, 400.7, 608.2h, 611.2c, 700.7, 701.19a, 704.5m.
use mtg_contracts::kir::{CombatProhibitionScope, CombatRequirement};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const CROWN_OF_FLAMES: &str = record!("f14fb965-5ebc-427a-a5b8-149f54c64171");
const HEARTFIRE_IMMOLATOR: &str = record!("1e414a4f-6e76-4cbe-9c69-d52852cd5bc0");
const MANACLES_OF_DECAY: &str = record!("69095c25-6ae6-42f5-9c3d-1d8f86f03fae");
const KELDON_MANTLE: &str = record!("170cc0c4-0fba-4751-8613-e934b0438364");
const NATURALIZE: &str = record!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728");
const LIGHTNING_SPEAR: &str = record!("2202faf1-5638-46bf-8bf4-91870b669717");
const MARK_OF_EVICTION: &str = record!("d9193641-a7f4-40d3-ac62-15015acece4e");
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
const RING_OF_VALKAS: &str = record!("412f57e8-76af-4636-bab0-e0940300ee2e");

/// CR 113.7a, 608.2h, 611.2c, 700.7, 701.19a: Crown of Flames LKI host pump, Heartfire Immolator
/// LKI power damage, Keldon Mantle host regeneration, Lightning Spear self-sacrifice, and Manacles
/// of Decay host cant-block effect.
#[test]
fn source_and_host_lki_regeneration_sacrifice_and_combat_restriction() {
    run_cases(&[
        (
            "Crown of Flames pumps last-known host after returning to hand",
            &[CROWN_OF_FLAMES],
            "0H Crown of Flames; 0B Grizzly Bears; 0B Mountain*3",
            "play 0 t=1 pay=2 check; use 0.0 pay=3 prio; use 0.1 pay=4 prio; recover; settle",
            "zone 0=H0; pt 1=3/2",
        ),
        (
            "Heartfire Immolator deals last-known power when sacrificed",
            &[HEARTFIRE_IMMOLATOR],
            "0B Heartfire Immolator; 1B Grizzly Bears; 0B Mountain",
            "use 0 t=1 pay=2 prio; recover; settle",
            "zone 0=G0; zone 1=G1",
        ),
        (
            "Keldon Mantle regenerates host through Lightning Bolt",
            &[KELDON_MANTLE],
            "0H Keldon Mantle; 0B Grizzly Bears; 0H Lightning Bolt; 0B Mountain*2; 0B Swamp; 0B Mountain",
            "play 0 t=1 pay=3,4 check; use 0.0 pay=5 check; play 2 t=1 pay=6 check",
            "zone 1=B; tap 1=y; attach 0=1",
        ),
        (
            "each Ring of Valkas reads its own host's colour at upkeep (CR 608.2h)",
            &[RING_OF_VALKAS],
            "0B Ring of Valkas*2; 0B Kamahl, Pit Fighter; 0B Grizzly Bears; 0B Mountain*2",
            "use 0.0 t=2 pay=4 check; use 1.0 t=3 pay=5 check; to_turn 0",
            "pt 2=7/2; pt 3=2/2",
        ),
    ]);

    // Manacles of Decay installs CombatProhibition::CantBlock on enchanted creature.
    let mut g = setup(
        &[MANACLES_OF_DECAY],
        "0H Manacles of Decay; 1B Grizzly Bears; 0B Plains*2; 0B Mountain",
    );
    let bears = g.obj(1);
    exec(&mut g, "play 0 t=1 pay=2,3 check");
    let last_abil = g.definition(CardId(0)).unwrap().activated.len() as u32 - 1;
    exec(&mut g, &format!("use 0.{last_abil} pay=4 check"));
    assert!(g.state.rules.effects.iter().any(|e| matches!(
        &e.kind,
        ResolvedEffectKind::CombatProhibition {
            affects: CombatProhibitionScope::Target { target },
            restriction: CombatRequirement::CantBlock,
        } if *target == bears
    )));

    // Two Lightning Spears: activating the second sacrifices only the second.
    let mut g = setup(
        &[LIGHTNING_SPEAR],
        "0B Lightning Spear*2; 1B Grizzly Bears; 0B Mountain*3",
    );
    // Printed ability 0 is "{3}, Sacrifice Lightning Spear".
    exec(&mut g, "use 1.0 t=2 pay=3,4,5 prio; recover; settle");
    check(&g, "zone 0=B; zone 1=G0; zone 2=G1");
}

/// CR 113.7a, 400.7, 608.2h: Mark of Eviction upkeep trigger reads last-known host & its Auras
/// when destroyed, moved then destroyed, or when its host is flickered into a new incarnation.
#[test]
fn mark_of_eviction_reads_last_known_host_and_its_auras() {
    for case in ["destroyed", "moved", "flickered"] {
        let mut g = setup(
            &[MARK_OF_EVICTION, CROWN_OF_FLAMES, NATURALIZE, CLOUDSHIFT],
            "0H Mark of Eviction; 0H Crown of Flames; 0B Grizzly Bears*2; 0H Naturalize; \
             0H Cloudshift; 0B Island; 0B Mountain; 0B Forest*2; 0B Plains",
        );
        let (bears, other) = (g.obj(2), g.obj(3));
        exec(&mut g, "play 0 t=2 pay=6 check; play 1 t=2 pay=7 check");
        check(&g, "attach 0=2; attach 1=2");
        g.pass_until(|game, d| {
            d.reason == Reason::Priority
                && game.state.rules.turn.step == TurnStep::Upkeep
                && game.state.rules.active == Some(PlayerId(0))
                && !game.state.rules.stack.is_empty()
        });
        check(&g, "stack=1");
        g.checked_recoverable();
        match case {
            "destroyed" => exec(&mut g, "play 4 t=0 pay=8,9 prio"),
            "moved" => {
                let mut forged = g.fork();
                forged
                    .state
                    .rules
                    .objects
                    .get_mut(&CardId(0))
                    .unwrap()
                    .attached_to = Some(AttachmentHost::Object(other));
                g = forged;
                exec(&mut g, "play 4 t=0 pay=8,9 prio");
            }
            _ => exec(&mut g, "play 5 t=2 pay=10 prio"),
        }
        g.pass_until(|game, _| game.state.rules.stack.is_empty());
        match case {
            "destroyed" => {
                check(&g, "zone 0=G0; zone 1=H0; zone 2=H0; zone 3=B");
                assert_restorable(&g);
            }
            "moved" => check(&g, "zone 0=G0; zone 1=B; zone 2=B; zone 3=H0; attach 1=2"),
            _ => {
                assert_ne!(g.obj(2), bears);
                check(&g, "zone 0=G0; zone 1=G0; zone 2=B; zone 3=B");
                assert_restorable(&g);
            }
        }
    }
}
