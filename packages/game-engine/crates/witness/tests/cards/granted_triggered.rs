//! Quoted triggered abilities and costed keywords granted by statics.
//! CR 113.2c, 113.7a, 113.10a, 503.1a, 603.2/3a/6a/10a, 613.1f, 702.21a, 702.130a.
use crate::granted_activated::grant_of;
use mtg_core::{GrantedAbilityId, testkit::*};
use mtg_witness::{exec, record, run_cases, setup};

const INFERNAL_SCARRING: &str = record!("3fc640dd-6292-4d36-82fb-bd366bc00bd3");
const DORMANT_SLIVER: &str = record!("2bc3d5b2-076f-4e01-87be-28d7eb70a2db");
const KATAKI: &str = record!("27ffa6e9-c161-4f53-8b41-7fae5f199f41");
const WINGED_BOOTS: &str = record!("a178a789-1f5f-46ca-a90b-574bd236a671");
const BRONZE_GUARDIAN: &str = record!("922a030c-857b-4c61-93df-b70ebb32abd3");
const CYBERMAN_PATROL: &str = record!("1e51fab7-3ca5-4fbb-a1e9-b39c842895e8");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
const RAGING_RAVINE: &str = record!("8d38194e-b607-4ff4-9c19-0e8636d463bf");
const EXALTED_ANGEL: &str = record!("2f6e9ab8-6951-4c5f-bcde-0e96e0fe87f2");
const ASHNODS_INTERVENTION: &str = record!("c1a7d108-8073-42a5-ade0-a0643d078268");
const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");

fn granted(
    a: EffectiveTriggerAbility,
) -> Option<GrantedAbilityId<ObjectId, mtg_core::GrantEffect>> {
    match a {
        EffectiveTriggerAbility::Granted { grant, .. } => Some(grant),
        _ => None,
    }
}

fn stacked(g: &Game) -> Vec<(GrantedAbilityId<ObjectId, mtg_core::GrantEffect>, PlayerId)> {
    g.state
        .rules
        .stack
        .iter()
        .filter_map(|e| match &e.kind {
            StackKind::Triggered { ability, .. } => granted(*ability).map(|gr| (gr, e.controller)),
            _ => None,
        })
        .collect()
}

#[test]
fn granted_triggers_independence_stacking_kataki_and_wards() {
    run_cases(&[
        (
            "cyberman patrol grants afflict 3 when blocked",
            &[CYBERMAN_PATROL],
            "any; 0B Cyberman Patrol; 1B Grizzly Bears; libs Forest*6",
            "atk 0->1; blk 1->0; settle",
            "life 1=37",
        ),
        (
            "face-down exalted angel's granted trigger returns it to hand after murder",
            &[EXALTED_ANGEL, ASHNODS_INTERVENTION, MURDER],
            "any; 0H Exalted Angel; 0B Plains*3; 0H Murder; 0H Ashnod's Intervention; 0B Swamp*4; libs Island*8",
            "cast_down 0; pay 1,2,3; settle; cast 5; t 0; pay 6; settle; cast 4; t 0; pay 7..=9; settle",
            "zone 0=H0",
        ),
        (
            "raging ravine's animated attack trigger fires and animation ends at cleanup",
            &[RAGING_RAVINE],
            "0B Raging Ravine; 0B Mountain*2; 0B Forest*2; libs Forest*6",
            "act 0; pay 1..=4; settle; atk 0->1; blk -; settle; chk pt 0=4/4; next_turn",
            "kind 0=Land; no_pt 0=y; ctr 0:+1=1",
        ),
        (
            "infernal scarring LTB trigger draws after Aura leaves battlefield",
            &[INFERNAL_SCARRING],
            "any; 0H Infernal Scarring; 0B Swamp*2; 0B Grizzly Bears; 0H Murder; 0B Swamp*3; libs Forest*6",
            "play 0 t=3 pay=1,2; play 4 t=3 pay=5..=7; settle_order",
            "zone 0=G0; hand 0=1",
        ),
        (
            "two dormant slivers stack separate granted triggers even after first grantor dies",
            &[DORMANT_SLIVER],
            "any; 0B Dormant Sliver; 0H Dormant Sliver; 0B Forest*2; 0B Island*2; 0H Lightning Bolt; 0B Mountain; libs Forest*6",
            "cast 1; pay 2..=5; choice; order 0,1; play 6 t=0 pay=7 prio; recover; settle_order",
            "zone 0=G0; hand 0=2",
        ),
    ]);

    // Kataki taxes each artifact on its controller's upkeep: P1 declines Sol Ring, P0 pays for Ornithopter.
    let mut g = setup(
        &[KATAKI, ORNITHOPTER],
        "any; 0B Kataki, War's Wage; 0B Ornithopter; 0B Plains; 1B Sol Ring; libs Forest*6",
    );
    exec(
        &mut g,
        "to_choice; chk reason=1:OptionalEffect; opt n; to_choice; chk zone 3=G1; chk reason=0:OptionalEffect; opt y; pay 2; settle_order; chk zone 1=B",
    );

    // Bronze Guardian (ward {2}) + equipped Winged Boots (ward {4}) trigger and are paid separately.
    let mut g = setup(
        &[BRONZE_GUARDIAN, WINGED_BOOTS, ORNITHOPTER],
        "any; 0B Bronze Guardian; 0B Winged Boots; 0B Ornithopter; 0B Island; 1H Lightning Bolt; 1B Mountain*7; libs Forest*6",
    );
    exec(&mut g, "act 1; t 2; pay 3; settle_order");
    let (guardian, boots) = (grant_of(&g, 0), grant_of(&g, 1));
    exec(&mut g, "pass; play 4 t=2 pay=5 prio");
    let mut lands = vec![6u32, 7, 8, 9, 10, 11];
    let mut paid = vec![];
    for _ in 0..2 {
        exec(
            &mut g,
            "to_choice; chk reason=1:OptionalEffect; chk priced 1=y",
        );
        let (gr, _) = *stacked(&g).last().unwrap();
        exec(&mut g, "opt y");
        let pay: Vec<u32> = lands.drain(..if gr == guardian { 2 } else { 4 }).collect();
        Driver::pay(&mut g, &pay);
        paid.push(gr);
    }
    paid.sort();
    let mut both = vec![guardian, boots];
    both.sort();
    assert_eq!(paid, both);
    exec(&mut g, "settle_order; chk zone 2=G0");
}
