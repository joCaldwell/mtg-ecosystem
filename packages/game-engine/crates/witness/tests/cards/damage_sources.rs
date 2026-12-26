//! CR 120.1–2b, 608.2b/h: damage source object operands (target, pronoun, last-known destroyed artifact).
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record as r7, run_cases, setup};

const RABID_BITE: &str = r7!("6d5dc34b-3eea-4b77-8db7-94bc30b14c4c");
const BACKLASH: &str = r7!("3db9bf7b-da4e-428f-aa5d-a0cd1afeb16c");
const GOBLIN_TINKERER: &str = r7!("0afc2d2f-4fdb-440f-9c35-45bf103c0437");
const VAULT_SKIRGE: &str = r7!("64cf5d59-7bcd-4b0b-a160-c8468d4c0f60");
const WAVE_OF_RECKONING: &str = r7!("24f7143c-d43a-4120-baa0-0235b15d8186");
const ORNITHOPTER: &str = r7!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
const RAKDOS_CHARM: &str = r7!("5e62b51d-faec-4aa0-9504-cf2c282d08ea");

#[test]
fn damage_source_operands_and_goblin_tinkerer_last_known_or_gone_target() {
    // Activates Goblin Tinkerer at `target`; `drain` resolves the stack in `q`-sized steps.
    let activate = |g: &mut Game, target: ObjectId, q: u64| {
        exec(g, "act 0");
        g.finish_pay()
            .quantum(q)
            .targets(vec![TargetEntity::Object { object: target }])
            .to_priority();
    };
    let drain = |g: &mut Game, q: u64| {
        while !g.state.rules.stack.is_empty() {
            assert_eq!(Driver::request(g, q).reason, Reason::Priority);
            exec(g, "pass");
        }
    };
    for q in [1, u64::MAX] {
        // Destroyed Sol Ring deals its last-known mana value (1) to Goblin Tinkerer.
        let mut g = setup(
            &[GOBLIN_TINKERER],
            "any; profile=damage-sources; seed=5; empty; 0B Goblin Tinkerer; 1B Sol Ring; 0B Mountain",
        );
        let ring = g.obj(1);
        activate(&mut g, ring, q);
        drain(&mut g, q);
        assert!(g.zone(ring).is_none());
        check(&g, "dmg 0=1");
        g.validate_state().unwrap();
        exec(&mut g, "recover");

        // Vault Skirge bounced in response -> illegal target, 0 damage, no lifelink gain.
        let mut g = setup(
            &[GOBLIN_TINKERER, VAULT_SKIRGE],
            "any; profile=damage-sources; seed=5; empty; 0B Goblin Tinkerer; 1B Vault Skirge; 0B Mountain; 0H Unsummon; 0B Island",
        );
        let skirge = g.obj(1);
        activate(&mut g, skirge, q);
        exec(&mut g, "play 3 t=1 pay=4 prio");
        drain(&mut g, q);
        assert!(g.zone(skirge).is_none());
        check(&g, "dmg 0=0; life 1=40");
        g.validate_state().unwrap();
        exec(&mut g, "recover");
    }
}

#[test]
fn each_creature_deals_its_own_damage_in_one_event() {
    run_cases(&[
        (
            "CR 509.3d: the attacker deals damage to its lifelink blocker",
            &[
                r7!(witness_only "35bf67e0-8141-4664-b762-2c613353e1eb"),
                VAULT_SKIRGE,
            ],
            "any; 0B Acolyte of the Inferno; 1B Vault Skirge; libs Forest*8",
            "atk 0->1; blk 1->0; settle_stack",
            "zone 1=G1; life 1=40",
        ),
        (
            // CR 120.3, 608.2h: each member is a source with its own power,
            // deathtouch and lifelink; a 0-power member deals nothing.
            "wave of reckoning",
            &[WAVE_OF_RECKONING, ORNITHOPTER],
            "any; 0H Wave of Reckoning; 0B Plains*5; 0B Vampire Nighthawk; 1B Grizzly Bears; \
             1B Ornithopter; life 0=20; libs Plains*4",
            "cast 0; pay 1,2,3,4,5; settle",
            "zone 6=G0; zone 7=G1; zone 8=B; life 0=22",
        ),
        (
            // CR 608.2h: each member's recipient is its own controller.
            "rakdos charm",
            &[RAKDOS_CHARM],
            "any; 0H Rakdos Charm; 0B Swamp; 0B Mountain; 0B Grizzly Bears*2; \
             1B Vampire Nighthawk; life 0=20; life 1=20; libs Plains*4",
            "cast 0; mode 2; pay 1,2; settle",
            "life 0=18; life 1=20",
        ),
        (
            // CR 700.2, 608.2c: the chosen mode reads its damage source's power.
            "it's clobberin' time",
            &[
                r7!("4a75ef46-c5ae-4b1a-a681-d439b01f6731"),
                r7!("2f5bf099-2e01-4e1c-9ebf-0ce0ac66939e"),
            ],
            "any; empty; 0H It's Clobberin' Time!; 0B Centaur Courser; 1B Vampire Nighthawk; 0B Forest*3; 1B Sol Ring",
            "cast 0; mode 0; t 1,2; pay 3,4,5; settle",
            "zone 2=G1; dmg 1=0",
        ),
        (
            // CR 120.3: the first target is the source, so its deathtouch and lifelink apply.
            "rabid bite",
            &[RABID_BITE],
            "any; 0H Rabid Bite; 0B Forest*2; 0B Vampire Nighthawk; 1B Colossal Dreadmaw; \
             life 0=20; libs Plains*4",
            "cast 0; t 3,4; pay 1,2; settle",
            "zone 4=G1; dmg 3=0; life 0=22",
        ),
        (
            // The tapped creature deals damage equal to its power to its controller.
            "backlash",
            &[BACKLASH],
            "any; 0H Backlash; 0B Swamp; 0B Mountain*2; 1B Grizzly Bears; libs Plains*4",
            "cast 0; t 4; pay 1,2,3; settle",
            "tap 4=y; life 1=38",
        ),
        (
            "CR 120.3f, 608.2f: one creature deals its damage to both targets at once",
            &[
                r7!(witness_only "f1dce3f0-30c8-488f-bbeb-b0533886c655"),
                r7!("95e94dea-5ac0-4d6f-adec-ca147aee861f"),
            ],
            "any; 0H Betrayal at the Vault; 0B Forest*6; 0B Vampire Nighthawk; 1B Grizzly Bears*2; \
             0B Ajani's Pridemate; libs Plains*4",
            "cast 0; t 7|8,9; pay 1..=6; settle",
            "zone 8=G1; zone 9=G1; life 0=44; ctr 10:+1=1",
        ),
        (
            "CR 608.2b: a dealer that is no longer a legal target deals nothing",
            &[r7!(witness_only "f1dce3f0-30c8-488f-bbeb-b0533886c655")],
            "any; 0H Betrayal at the Vault; 0B Forest*6; 0B Vampire Nighthawk; 1B Grizzly Bears*2; \
             0H Unsummon; 0B Island; libs Plains*4",
            "cast 0; t 7|8,9; pay 1..=6; play 10 t=7 pay=11 prio; settle",
            "zone 7=H0; dmg 8=0; dmg 9=0; life 0=40",
        ),
    ]);
}
