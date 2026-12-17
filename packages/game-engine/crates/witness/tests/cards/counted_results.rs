//! CR 101.4, 115.1, 608.2b-c, 701.21a: counted results ("that many"), "if you do", APNAP discard/sacrifice groups.
use crate::granted_triggered::drive_until;
use mtg_contracts::{
    FunctioningZone, StaticAbility,
    kir::{Destination, ReplacementRule, Scope, StaticEffect, StaticRule, Tiers, ZoneExpr},
};
use mtg_core::testkit::*;
use mtg_witness::{exec, record as r7, reject_forged, run_cases, setup};

const TOLARIAN_WINDS: &str = r7!("686cce6e-18ec-45b0-8d2e-74fa353a905e");
const POWER_FIST: &str = r7!("bdfcf7df-8c06-4abe-af41-eccabb9fc2c8");
const HEARTWARMING_REDEMPTION: &str = r7!("011af4c1-e8ed-44bf-b7b5-dfdc18524cd0");
const VICTIMIZE: &str = r7!("240e85d3-e495-4877-8609-4b4056c402f7");
const DARK_DEAL: &str = r7!("c527eb80-ccac-40b8-8377-c31121613128");
const VITO: &str = r7!("7336a541-3ae9-4ab2-acb8-f574c0a5b3a9");
const AWAKEN: &str = r7!("06fa6719-aa4f-4857-8029-e42d01232645");
const DOUBLING_SEASON: &str = r7!("01546b7d-a233-4176-8843-d732074dc5b6");
const PLAGUECRAFTER: &str = r7!("2e3ee458-fa3f-4452-ab95-5a7fb5a0483b");
const WINDFALL: &str = r7!("08becc07-28bc-4a2f-a6b0-28a2998d2f50");
const DEADLY_TEMPEST: &str = r7!("b5516bc9-ec8d-4323-8748-96c49d7d0622");
const HELLION_ERUPTION: &str = r7!("e1894a57-0faa-4e0d-8ab9-e4785f0457a4");
const FAR_WANDERINGS: &str = r7!("2ef797ef-c05f-4309-85c7-1bd151dac3fa");
const STITCH_TOGETHER: &str = r7!("bc3d5911-3580-4132-9daf-2826495b5739");

#[test]
fn tolarian_winds_and_victimize_counted_and_conditional_results() {
    run_cases(&[
        (
            "tolarian winds draws count discarded",
            &[TOLARIAN_WINDS],
            "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Tolarian Winds; 0B Island*2; 0H Grizzly Bears*3; libs Swamp*6",
            "cast 0; pay 1,2; settle",
            "hand 0=3; zone 3=G0; zone 4=G0; zone 5=G0",
        ),
        (
            // CR 608.2h, 108.4a: each draws the most any one player discarded.
            "windfall draws the greatest count discarded",
            &[WINDFALL],
            "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Windfall; 0B Island*3; 0H Grizzly Bears; 1H Grizzly Bears*3; libs Swamp*6",
            "cast 0; pay 1..=3; settle",
            "hand 0=3; hand 1=3; zone 4=G0; zone 7=G1",
        ),
        (
            // CR 608.2c, 608.2h: each player counts the destroyed creatures they last controlled.
            "deadly tempest charges a stolen creature to its controller",
            &[DEADLY_TEMPEST],
            "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Deadly Tempest; 0B Swamp*6; 0B Grizzly Bears; 0>1B Grizzly Bears; 1B Grizzly Bears*2; libs Swamp*4",
            "cast 0; pay 1..=6; settle",
            "life 0=19; life 1=17; zone 8=G0",
        ),
        (
            "hellion eruption creates one token per creature sacrificed",
            &[HELLION_ERUPTION],
            "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Hellion Eruption; 0B Mountain*6; 0B Grizzly Bears*2; 1B Grizzly Bears; libs Swamp*4",
            "cast 0; pay 1..=6; settle",
            "tok 0=2; zone 7=G0; zone 8=G0; zone 9=B",
        ),
        (
            // CR 207.2c, 614.1a: a "Threshold — ... instead" line replaces the return.
            "stitch together at threshold returns the creature to the battlefield",
            &[STITCH_TOGETHER],
            "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Stitch Together; 0B Swamp*2; 0G Grizzly Bears; 0G Swamp*6; libs Swamp*3",
            "cast 0; t 3; pay 1,2; settle",
            "zone 3=B; hand 0=0",
        ),
        (
            // CR 614.15: only the "instead" half's search happens.
            "far wanderings at threshold puts three searched lands in tapped",
            &[FAR_WANDERINGS],
            "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Far Wanderings; 0B Forest*3; 0G Swamp*7; libs Swamp*5",
            "cast 0; pay 1..=3; choice; pickc 11,12,13; settle",
            "zone 11=B; tap 11=y; zone 12=B; tap 12=y; zone 13=B; tap 13=y; zone 14=L0; stack=0",
        ),
        (
            "victimize returns targets when creature sacrificed",
            &[VICTIMIZE],
            "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Victimize; 0B Swamp*3; 0G Grizzly Bears*3; 0B Grizzly Bears; libs Swamp*3",
            "cast 0; t 4,5; pay 1..=3; choice; pickc 7; settle",
            "zone 4=B; tap 4=y; zone 5=B; tap 5=y; zone 6=G0; zone 7=G0",
        ),
        (
            "victimize returns nothing without sacrifice fodder",
            &[VICTIMIZE],
            "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Victimize; 0B Swamp*3; 0G Grizzly Bears*3; libs Swamp*3",
            "cast 0; t 4,5; pay 1..=3; settle",
            "zone 4=G0; zone 5=G0; zone 6=G0",
        ),
    ]);

    // CR 113.10, 603.2c, 603.3: the granted trigger counts the holder's combat damage;
    // its stacked line is the quoted ability alone, not the keyword beside it.
    let board = "any; 0B Power Fist; 0B Grizzly Bears; 0B Forest*2; libs Forest*6";
    let mut g = setup(&[POWER_FIST], board);
    exec(&mut g, "use 0 t=1 pay=2,3; atk 1->1; blk -");
    drive_until(&mut g, |g, _| !g.state.rules.stack.is_empty());
    let v = g.observe_seat(1).view;
    assert_eq!(v.stack[0].bound.as_ref().unwrap().amount, Some(2.into()));
    let fist = "Granted by Power Fist: Whenever this creature deals combat damage to a player, put that many +1/+1 counters on it.";
    assert_eq!(
        v.stack[0].triggered.as_ref().unwrap().text.as_deref(),
        Some(fist)
    );
    exec(&mut g, "settle; chk life 1=38; chk ctr 1:+1=2");
}

#[test]
fn vito_awaken_dark_deal_and_plaguecrafter_group_results() {
    // Vito reads Heartwarming Redemption's life-gain witness amount through recovery.
    let mut g = setup(
        &[VITO, HEARTWARMING_REDEMPTION],
        "seed=23; life 0=20; life 1=20; profile=counted-results; unstarted; 0B Vito, Thorn of the Dusk Rose; 0H Heartwarming Redemption; 0B Mountain*2; 0B Plains*2; libs Swamp*6",
    );
    exec(
        &mut g,
        "cast 1; pay 2..=5; pass 4; req; chk reason=Targets; recover; t p1; req; chk reason=Priority; recover",
    );
    assert!(
        matches!(&g.top().unwrap().kind, StackKind::Triggered { witness: TriggerEventWitness::LifeGained { amount, .. }, .. } if *amount == 1.into())
    );
    exec(&mut g, "settle; chk life 0=21; chk life 1=19");

    // Awaken the Erstwhile + Doubling Season: discard batch before create-tokens batch.
    let mut g = setup(
        &[AWAKEN, DOUBLING_SEASON],
        "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Awaken the Erstwhile; 0B Swamp*5; 0H Grizzly Bears*2; 1H Grizzly Bears*3; 3H Grizzly Bears; 1B Doubling Season; libs Swamp*8",
    );
    exec(
        &mut g,
        "cast 0; pay 1..=5; settle; chk hand 0=0; chk hand 1=0; chk hand 2=0; chk hand 3=0; chk tok 0=2; chk tok 1=6; chk tok 2=0; chk tok 3=1",
    );
    let batches: Vec<_> = g
        .trace()
        .batches()
        .filter_map(|b| {
            let d = b
                .occurrences
                .iter()
                .filter(|r| matches!(r.proposed, ProposedEvent::DiscardCard { .. }))
                .count();
            let c = b
                .occurrences
                .iter()
                .filter(|r| matches!(r.proposed, ProposedEvent::CreateTokens { .. }))
                .count();
            (d + c != 0).then_some((d, c))
        })
        .collect();
    assert_eq!(batches, [(6, 0), (0, 3)]);

    // Dark Deal: checkpoint after discard batch, forged member receipt rejections, concede branch, APNAP draw order.
    let mut g = setup(
        &[DARK_DEAL],
        "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Dark Deal; 0B Swamp*3; 0H Grizzly Bears*3; 1H Grizzly Bears*2; 3H Grizzly Bears*4; libs Swamp*8",
    );
    exec(&mut g, "cast 0; pay 1..=3; pass 4");
    for _ in 0..64 {
        assert!(matches!(
            g.advance(Budget::new(1)),
            Advance::Suspended { .. }
        ));
        if (0..4).all(|s| g.hand_cards(s).is_empty()) {
            let snap: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
            if snap["state"]["frames"][1]["task"]["stage"]["results"][0][1]["amount"].is_string() {
                break;
            }
        }
    }
    assert_recoverable((&g).into());
    reject_forged(
        &g,
        |s| {
            s["frames"][1]["task"]["stage"]["results"][0][1]["amount"] =
                serde_json::to_value(Quantity::from(4)).unwrap()
        },
        "invalid member discard receipts",
    );
    reject_forged(
        &g,
        |s| {
            s["frames"][1]["task"]["stage"]["results"]
                .as_array_mut()
                .unwrap()
                .remove(0);
        },
        "missing member discard result",
    );
    let mut dep = g.fork();
    exec(&mut dep, "concede 1; settle; chk hand 1=0; chk hand 3=3");
    exec(
        &mut g,
        "settle; chk hand 0=2; chk hand 1=1; chk hand 2=0; chk hand 3=3",
    );
    let draws: Vec<_> = g
        .trace()
        .batches()
        .filter_map(|b| match b.cause {
            BatchCause::InstructionDraw { player, .. }
                if b.occurrences
                    .iter()
                    .any(|r| matches!(r.proposed, ProposedEvent::DrawAttempt { .. })) =>
            {
                Some(player.0)
            }
            _ => None,
        })
        .collect();
    assert_eq!(draws, [0, 0, 1, 3, 3, 3]);

    // Plaguecrafter with exile-redirected Jace: P0 & P1 sacrifice, P2 & P3 discard, all unasked (one choice each).
    let mut jace = mtg_witness::lower_tiers(super::planeswalker::JACE, Tiers::EXECUTES);
    jace.source_labels = None;
    jace.static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Any,
        effect: StaticEffect::Rule {
            rule: StaticRule::Replacement {
                effect: ReplacementRule::Move {
                    affects: Scope::Source,
                    from: Some(ZoneExpr::Battlefield),
                    to: ZoneExpr::Graveyards,
                    instead: Destination::Exile { counters: vec![] },
                    cause: None,
                },
            },
            condition: None,
        },
    });
    jace.capabilities = jace.requirements();
    let mut b = Board::from_catalog(
        mtg_witness::catalog_defs([
            mtg_witness::lower_tiers(PLAGUECRAFTER, Tiers::EXECUTES),
            jace,
        ]),
        "counted-results",
    )
    .seed([23; 32])
    .life(PlayerId(0), 20.into())
    .life(PlayerId(1), 20.into())
    .hand(0, "Plaguecrafter")
    .battlefield_n(0, "Swamp", 3);
    for s in 0..4 {
        b = b.hand(s, "Grizzly Bears");
    }
    let mut g = Game::new(
        b.libraries("Swamp", 8)
            .card("Jace Beleren", 2, 1, Zone::Battlefield)
            .battlefield(2, "Sol Ring")
            .prepare(),
    );
    exec(
        &mut g,
        "cast 0; pay 1..=3; pass 8; settle; chk zone 0=G0; chk zone 40=E; chk zone 41=B; chk zone 6=G2; chk zone 7=G3; chk hand 0=1; chk hand 1=1; chk hand 2=0; chk hand 3=0",
    );
}

// CR 506.4, 608.2c/h, 701.26a.
#[test]
fn tap_results_and_attacked_recipients() {
    const HELLRIDER: &str = r7!(witness_only "f02557b0-f422-48cb-875e-2c814c39967d");
    run_cases(&[
        (
            "the tap result sets both power and damage",
            &[
                r7!(witness_only "c53ba31a-ba27-4e17-9a92-311acb1cab29"),
                r7!("d071e2fc-3be8-4168-afa9-ba34edad18b9"),
            ],
            "any; 0B Myr Battlesphere; 0B Myr Propagator*2; libs Forest*4",
            "atk 0->1; choice; recover; chk offer_slot 0=0..2; pickc 1,2; settle_stack",
            "pt 0=6/7; tap 1=y; tap 2=y; life 1=38",
        ),
        (
            "only tapped Vampires get counters",
            &[r7!(witness_only "c9f2f0ae-5869-43dc-a225-4dfe3d37c166")],
            "any; 0H Urge to Feed; 0B Swamp*2; 0B Vampire Nighthawk*3; 1B Colossal Dreadmaw",
            "cast 0; t 6; pay 1,2; choice; recover; pickc 3,5; settle_stack",
            "pt 6=3/3; tap 3=y; tap 4=n; tap 5=y; ctr 3:+1=1; ctr 4:+1=0; ctr 5:+1=1",
        ),
        (
            "Hellrider hits the attacked planeswalker",
            &[HELLRIDER, crate::planeswalker::JACE],
            "any; 0B Hellrider; 1B Jace Beleren; libs Island*4",
            "to Attackers; pickc 1; settle_stack",
            "ctr 1:loyalty=2; life 1=40",
        ),
        (
            "Hellrider uses departure facts after a bounce",
            &[HELLRIDER],
            "any; 0B Hellrider; 0B Grizzly Bears; 0H Unsummon; 0B Island; libs Forest*4",
            "atk 1->1; play 2 t=1 pay=3",
            "zone 1=H0; life 1=39",
        ),
        (
            "Hellrider sees no defender after a control change",
            &[HELLRIDER, r7!("9d7624ea-ffff-470b-928b-bbac66ddbd1c")],
            "any; 0B Hellrider; 0B Grizzly Bears; 1H Act of Aggression; 1B Mountain*5; libs Forest*4",
            "atk 1->1; pass; cast 2; hyb R,R; t 1; pay 3..=7; settle_stack",
            "ctrl 1=1; life 1=40",
        ),
    ]);
}
