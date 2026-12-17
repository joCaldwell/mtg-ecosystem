//! Quoted triggered abilities and costed keywords granted by statics.
//! CR 113.2c, 113.7a, 113.10a, 503.1a, 603.2/3a/6a/10a, 608.2h, 613.1f, 701.21a, 702.21a, 702.130a.
use crate::granted_activated::grant_of;
use crate::token_controllers::{ACT_OF_AGGRESSION, aggression};
use mtg_contracts::kir::{Change, GrantedAbility, StaticEffect, Tiers, definition_tiers};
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

fn granted(a: EffectiveTriggerAbility) -> Option<GrantedAbilityId<ObjectId, mtg_core::EffectKey>> {
    match a {
        EffectiveTriggerAbility::Granted { grant, .. } => Some(grant),
        _ => None,
    }
}

fn stacked(g: &Game) -> Vec<(GrantedAbilityId<ObjectId, mtg_core::EffectKey>, PlayerId)> {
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

/// Answer default decisions until `stop` holds; returns that decision.
pub(crate) fn drive_until(
    g: &mut Game,
    mut stop: impl FnMut(&Game, &Decision<Rules>) -> bool,
) -> Decision<Rules> {
    for _ in 0..400 {
        let d = g.req();
        if stop(g, &d) {
            return d;
        }
        let ans = match &d.reason {
            Reason::OrderTriggers => Answer::Order {
                order: (0..d.candidates.len() as u32).collect(),
            },
            Reason::OptionalEffect => d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
            _ => default_answer(&d),
        };
        g.reply(&d, ans);
    }
    panic!("stop never held")
}

#[test]
fn granted_triggers_independence_stacking_and_kataki_upkeep() {
    run_cases(&[
        (
            "cyberman patrol grants afflict 3 when blocked",
            &[CYBERMAN_PATROL],
            "any; 0B Cyberman Patrol; 1B Grizzly Bears; libs Forest*6",
            "atk 0->1; blk 1->0; settle",
            "life 1=37",
        ),
        (
            // CR 708.2, 708.9, 113.7a: a face-down creature's granted trigger runs its grantor's program.
            "face-down exalted angel returns to hand after murder",
            &[EXALTED_ANGEL, ASHNODS_INTERVENTION, MURDER],
            "any; 0H Exalted Angel; 0B Plains*3; 0H Murder; 0H Ashnod's Intervention; 0B Swamp*4; libs Island*8",
            "cast_down 0; pay 1,2,3; settle; cast 5; t 0; pay 6; settle; cast 4; t 0; pay 7..=9; settle",
            "zone 0=H0",
        ),
    ]);

    // CR 613.1f: Raging Ravine's quoted trigger fires once; type and P/T end with the setter.
    // CR 113.7: Ravine granted the trigger to itself, so its stacked line is its own.
    let mut g = setup(
        &[RAGING_RAVINE],
        "0B Raging Ravine; 0B Mountain*2; 0B Forest*2; libs Forest*6",
    );
    exec(&mut g, "act 0; pay 1..=4; settle; atk 0->1");
    drive_until(&mut g, |g, _| !g.state.rules.stack.is_empty());
    let line = g.observe_seat(1).view.stack[0]
        .triggered
        .clone()
        .unwrap()
        .text;
    assert_eq!(
        line.as_deref(),
        Some("Whenever this creature attacks, put a +1/+1 counter on it.")
    );
    exec(
        &mut g,
        "blk -; settle; chk pt 0=4/4; next_turn; chk kind 0=Land; chk no_pt 0=y; chk ctr 0:+1=1",
    );

    // Infernal Scarring LTB trigger draws after Aura has left the battlefield.
    let mut g = setup(
        &[INFERNAL_SCARRING],
        "any; 0H Infernal Scarring; 0B Swamp*2; 0B Grizzly Bears; 0H Murder; 0B Swamp*3; libs Forest*6",
    );
    exec(&mut g, "play 0 t=3 pay=1,2");
    let grant = grant_of(&g, 0);
    exec(&mut g, "play 4 t=3 pay=5..=7 prio");
    drive_until(&mut g, |g, _| {
        g.state
            .rules
            .stack
            .last()
            .is_some_and(|e| matches!(e.kind, StackKind::Triggered { .. }))
    });
    assert!(stacked(&g) == [(grant, PlayerId(0))] && g.current(*grant.grantor().unwrap()).is_err());
    exec(&mut g, "chk zone 0=G0; recover; settle_order; chk hand 0=1");

    // CR 603.10a: order the departed token's granted trigger beside a live source.
    let mut g = setup(
        &[
            INFERNAL_SCARRING,
            record!("5b2364d7-a811-4595-a1b4-224c70555ffa"),
            record!("76b003e0-15af-4f22-bdf2-1ade5430964a"),
        ],
        "any; 0H Raise the Alarm; 0H Infernal Scarring; 0H Murder; 0B Plains*2; 0B Swamp*5; 0B Zulaport Cutthroat",
    );
    exec(
        &mut g,
        "play 0 pay=3,4; play 1 t=T0 pay=5,6; play 2 t=T0 pay=7,8,9 prio; choice; chk reason=0:OrderTriggers",
    );
    let labels = g.observe_seat(0).decision_context.unwrap().candidates;
    assert_eq!(labels[0].text, "Soldier Token");
    assert_eq!(labels[1].text, "Zulaport Cutthroat");
    assert_eq!(
        labels[0].source.as_ref().unwrap().text,
        "Granted by Infernal Scarring: When this creature dies, draw a card."
    );

    // Two Dormant Slivers grant separate triggers; Bolt kills first grantor while both are stacked -> draw 2.
    let mut g = setup(
        &[DORMANT_SLIVER],
        "any; 0B Dormant Sliver; 0H Dormant Sliver; 0B Forest*2; 0B Island*2; 0H Lightning Bolt; 0B Mountain; libs Forest*6",
    );
    let first = grant_of(&g, 0);
    exec(&mut g, "cast 1; pay 2..=5");
    drive_until(&mut g, |_, d| d.reason == Reason::OrderTriggers);
    let (entered, own) = (g.obj(1), grant_of(&g, 1));
    let mut got: Vec<_> = g
        .state
        .rules
        .pending_triggers
        .iter()
        .filter_map(|p| granted(p.ability).map(|gr| (gr, p.source)))
        .collect();
    let mut want = vec![(first, Some(entered)), (own, Some(entered))];
    got.sort();
    want.sort();
    assert_eq!(got, want);
    assert_recoverable_pending(&g);
    drive_until(&mut g, |g, d| {
        d.reason == Reason::Priority && stacked(g).len() == 2
    });
    exec(&mut g, "play 6 t=0 pay=7 prio");
    drive_until(&mut g, |g, d| {
        d.reason == Reason::Priority && g.state.rules.stack.len() == 2
    });
    assert!(g.current(*first.grantor().unwrap()).is_err() && stacked(&g).len() == 2);
    exec(&mut g, "recover; settle_order; chk hand 0=2");

    // Kataki taxes each artifact on its controller's upkeep: P1 declines Sol Ring, P0 pays for Ornithopter.
    let mut g = setup(
        &[KATAKI, ORNITHOPTER],
        "any; 0B Kataki, War's Wage; 0B Ornithopter; 0B Plains; 1B Sol Ring; libs Forest*6",
    );
    let (grant, ring) = (grant_of(&g, 0), g.obj(3));
    drive_until(&mut g, |g, _| {
        g.state
            .rules
            .stack
            .last()
            .is_some_and(|e| matches!(e.kind, StackKind::Triggered { .. }))
    });
    assert_eq!(
        (g.state.rules.active, g.state.rules.turn.step, stacked(&g)),
        (
            Some(PlayerId(1)),
            TurnStep::Upkeep,
            vec![(grant, PlayerId(1))]
        )
    );
    exec(
        &mut g,
        "recover; to_choice; chk reason=1:OptionalEffect; chk instr 1=At the beginning of your upkeep, sacrifice this artifact unless you pay {1}.; chk detail 1=At the beginning of your upkeep, sacrifice this artifact unless you pay {1}.",
    );
    // CR 113.7: the taxed artifact, not Kataki, is the prompt's source.
    let source = g
        .observe_seat(1)
        .decision_context
        .unwrap()
        .source
        .unwrap()
        .object;
    assert_eq!(source, g.handle_for(PlayerId(1), ring).ok());
    exec(&mut g, "opt n");
    drive_until(&mut g, |g, _| {
        g.state
            .rules
            .stack
            .last()
            .is_some_and(|e| matches!(e.kind, StackKind::Triggered { .. }))
    });
    assert!(
        g.current(ring).is_err()
            && g.state.rules.active == Some(PlayerId(0))
            && stacked(&g) == [(grant, PlayerId(0))]
    );
    exec(
        &mut g,
        "chk zone 3=G1; to_choice; chk reason=0:OptionalEffect; opt y; pay 2; settle_order; chk zone 1=B",
    );
}

#[test]
fn granted_trigger_reads_departed_grantor_last_known_and_costed_wards() {
    // Dormant Sliver edited so granted draw reads grantor's controller (CR 608.2h).
    let mut val = serde_json::to_value(mtg_witness::lower(DORMANT_SLIVER)).unwrap();
    let player = &mut val["static_abilities"][1]["effect"]["continuous"]["changes"][0]["ability"]["ability"]
        ["program"]["instructions"][0]["node"]["do"]["player"];
    assert_eq!(
        *player,
        serde_json::json!({"player": "is", "who": {"ref": "controller", "role": "ability_controller"}})
    );
    *player = serde_json::json!({"player": "controller_of", "object": {"ref": "grantor"}});
    let mut def: Definition = serde_json::from_value(val).unwrap();
    def.capabilities = def.requirements();
    def.validate().unwrap();
    assert_eq!(definition_tiers(&def).unwrap(), Tiers::EXECUTES);
    let cat = mtg_witness::catalog_defs([mtg_witness::lower(ACT_OF_AGGRESSION), def]);
    let mut g = Board::from_catalog(cat, "granted-triggered-witness")
        .battlefield(0, "Dormant Sliver")
        .hand(0, "Dormant Sliver")
        .battlefield_n(0, "Forest", 2)
        .battlefield_n(0, "Island", 2)
        .hand(1, "Act of Aggression")
        .battlefield_n(1, "Mountain", 5)
        .hand(1, "Lightning Bolt")
        .battlefield(1, "Mountain")
        .libraries("Forest", 6)
        .game(TraceMode::Detailed);
    exec(&mut g, "req");
    let stolen = grant_of(&g, 0);
    let grantor = *stolen.grantor().unwrap();
    exec(&mut g, "cast 1; pay 2..=5");
    drive_until(&mut g, |g, d| {
        d.reason == Reason::Priority && d.player == PlayerId(1) && stacked(g).len() == 2
    });
    let own = grant_of(&g, 1);
    aggression(&mut g, 6, grantor, &[7, 8, 9, 10, 11]);
    drive_until(&mut g, |g, d| {
        d.reason == Reason::Priority
            && d.player == PlayerId(1)
            && stacked(g).len() == 2
            && g.current(grantor).unwrap().controller == PlayerId(1)
    });
    exec(&mut g, "play 12 t=0 pay=13 prio");
    drive_until(&mut g, |g, d| {
        d.reason == Reason::Priority && g.current(grantor).is_err() && stacked(g).len() == 2
    });
    let rec: Vec<_> = g
        .state
        .rules
        .stack
        .iter()
        .filter_map(|e| match &e.kind {
            StackKind::Triggered {
                ability,
                grantor: Some(r),
                ..
            } => granted(*ability).map(|gr| (gr, e.controller, r.facts().unwrap().controller)),
            _ => None,
        })
        .collect();
    assert!(
        rec.contains(&(stolen, PlayerId(0), PlayerId(1)))
            && rec.contains(&(own, PlayerId(0), PlayerId(0)))
    );
    exec(&mut g, "recover; settle_order; chk hand 0=1; chk hand 1=1");

    // Bronze Guardian (ward {2}) + equipped Winged Boots (ward {4}) both visible and paid separately.
    let mut g = setup(
        &[BRONZE_GUARDIAN, WINGED_BOOTS, ORNITHOPTER],
        "any; 0B Bronze Guardian; 0B Winged Boots; 0B Ornithopter; 0B Island; 1H Lightning Bolt; 1B Mountain*7; libs Forest*6",
    );
    exec(&mut g, "act 1; t 2; pay 3; settle_order");
    let (guardian, boots) = (grant_of(&g, 0), grant_of(&g, 1));
    let granted_abil = |grantor: u32| -> GrantedAbility {
        let GrantedAbilityId::Static {
            static_ability: s,
            change: c,
            ..
        } = grant_of(&g, grantor)
        else {
            unreachable!()
        };
        let StaticEffect::Continuous { changes, .. } =
            &g.definition(CardId(grantor)).unwrap().static_abilities[s as usize].effect
        else {
            unreachable!()
        };
        let Change::GrantAbility { ability } = &changes[c as usize] else {
            unreachable!()
        };
        ability.clone()
    };
    let wards = [granted_abil(0), granted_abil(1)];
    assert_ne!(wards[0], wards[1]);
    let thopter = g.obj(2);
    for seat in [0u8, 1] {
        let h = g
            .visible_object(PlayerId(seat), g.current(thopter).unwrap())
            .unwrap()
            .unwrap()
            .handle;
        let mut seen: Vec<_> = g
            .observe_seat(seat)
            .view
            .objects
            .iter()
            .find(|o| o.handle == h)
            .unwrap()
            .granted_abilities
            .iter()
            .map(|a| a.ability.clone())
            .collect();
        seen.sort_by_key(|a| a != &wards[0]);
        assert_eq!(seen, wards.to_vec());
    }
    exec(&mut g, "pass; play 4 t=2 pay=5 prio");
    let mut lands = vec![6u32, 7, 8, 9, 10, 11];
    let mut paid = vec![];
    for _ in 0..2 {
        exec(&mut g, "to_choice; chk reason=1:OptionalEffect");
        let (gr, ctrl) = *stacked(&g).last().unwrap();
        assert_eq!(ctrl, PlayerId(0));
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

/// CR 603.3d, 601.2c: the commander announces zero or one tapped creature.
#[test]
fn develop_answers_granted_end_step_targets() {
    use mtg_sim::policy::{Policy, Strategy};
    const TRAVELER: &str = record!("b9432430-df01-497d-b025-7576dce830e4");
    for (actions, result) in [("to_choice", "inc 2=0"), ("mana 2; to_choice", "inc 2=2")] {
        let board = "0B Far Traveler; 0B! Isamaru, Hound of Konda; 0B Llanowar Elves";
        let mut g = setup(&[TRAVELER], board);
        exec(&mut g, actions);
        let d = g.req();
        let observation = &g.observe_seat(0);
        let answer = Strategy::new(&g.prepared.catalog, Policy::Develop, [0; 4])
            .choose_with_game(observation, &g)
            .unwrap();
        g.reply(&d, answer);
        exec(&mut g, "settle; chk stack=0; chk zone 2=B");
        mtg_witness::check(&g, result);
    }
}
