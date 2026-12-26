//! Pending death watches (CR 400.7, 514.3a, 603.7b-e, 608.2b, 700.4): lethal damage + forged
//! successor, controller at death, damage prevention, illegal target, replaced death, separate
//! incarnations, end in cleanup + forged watched, and token controller.
use super::*;
use mtg_witness::{check, exec, record, setup};

const SEARING_BLOOD: &str = record!("902b82fd-bb18-4833-b427-af8c9751f870");
const GOOD_DAY: &str = record!("4c4559a5-a7a4-4a40-8a8f-e7375c741748");
const ANGER: &str = record!("97913c3c-eec0-4510-921a-d70c022f7961");
const MOON: &str = record!("339a7418-9a29-4eae-a3c2-ea590d175936");
const BEAST_WITHIN: &str = record!("7735eeba-693b-47e2-bd51-414379cf1016");
const GRIMOIRE: &str = record!("ef809e99-34a2-4471-8269-f56bf8037686");
const BLACKSMITH: &str = record!("80240b6b-d20d-4dfb-a2c5-c272c3b43a70");
const JUGGERNAUT: &str = record!("4ac9116f-36bc-4d71-b696-d6ee064e1d58");
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
const REST_IN_PEACE: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");
const OTHERWORLDLY_OUTBURST: &str = record!("43feb61f-5de0-41b6-b678-9785c476dc08");

fn announce(g: &mut Game, seat: u8, card: u32, target: ObjectId) {
    while g.req().player != PlayerId(seat) {
        Driver::pass(g);
    }
    Driver::cast(g, CardId(card));
    g.finish_pay()
        .targets(vec![TargetEntity::Object { object: target }])
        .to_priority();
}

fn death_firing(g: &Game, source: u32, subject: ObjectId) {
    let e = g.state.rules.stack.last().unwrap();
    assert!(
        e.source.unwrap().card == CardId(source)
            && e.controller == PlayerId(0)
            && matches!(&e.kind, StackKind::Triggered {
        ability: EffectiveTriggerAbility::Followup { .. },
        witness: TriggerEventWitness::ZoneChange { change, .. }, ..
    } if change.previous == subject && change.from == Zone::Battlefield && matches!(change.destination, Zone::Graveyard { .. }))
    );
    g.checked_recoverable();
}

fn assert_forged_watch_rejected(g: &Game, edit: impl FnOnce(&mut serde_json::Value)) {
    let mut f: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    edit(&mut f["state"]);
    f["state_sha256"] = digest(&f["state"]).unwrap().into();
    assert!(Game::restore(g.prepared.as_ref().clone(), &f.to_string()).is_err());
}

#[test]
fn pending_death_watches_lifecycle_and_forgeries() {
    // Searing Blood lethal + forged successor.
    let mut g = setup(
        &[SEARING_BLOOD],
        "step=End; 0H Searing Blood; 1B Grizzly Bears; 0B Mountain*2; libs Island*6",
    );
    let bears = g.obj(1);
    announce(&mut g, 0, 0, bears);
    drive(&mut g, &[], triggered);
    death_firing(&g, 0, bears);
    assert_forged_watch_rejected(&g, |state| {
        let change = state["stack"][0]["kind"]["witness"]["change"].as_object_mut();
        *change.unwrap().get_mut("successor").unwrap() = serde_json::to_value(bears).unwrap()
    });
    g = restore_snapshot(&g, &g.snapshot().unwrap());
    exec(&mut g, "settle");
    check(&g, "life 1=37");

    // Controller at death (stolen by seat 0 -> seat 0 takes 3).
    let mut g = setup(
        &[SEARING_BLOOD, ANGER],
        "any; step=End; 0H Searing Blood; 0H Blind with Anger; 0H Murder; 1B Colossal Dreadmaw; 0B Mountain*6; 0B Swamp*3; libs Island*6",
    );
    let maw = g.obj(3);
    announce(&mut g, 0, 0, maw);
    exec(&mut g, "settle");
    assert_eq!(g.state.rules.resolution_triggers.len(), 1);
    g = restore_snapshot(&g, &g.snapshot().unwrap());
    announce(&mut g, 0, 1, maw);
    exec(&mut g, "settle");
    check(&g, "ctrl 3=0");
    announce(&mut g, 0, 2, maw);
    drive(&mut g, &[], triggered);
    death_firing(&g, 0, maw);
    exec(&mut g, "settle");
    check(&g, "life 0=37; life 1=40");

    // Registers through complete damage prevention; illegal target doesn't register; Rest in Peace skips death.
    let mut g = setup(
        &[SEARING_BLOOD, BLACKSMITH, JUGGERNAUT],
        "any; step=End; 0B Argivian Blacksmith; 1B Juggernaut; 0H Searing Blood; 0H Murder; 0B Mountain*2; 0B Swamp*3; libs Island*6",
    );
    let jugg = g.obj(1);
    exec(&mut g, "use 0 t=1 check");
    announce(&mut g, 0, 2, jugg);
    exec(&mut g, "settle");
    assert_eq!(g.state.rules.resolution_triggers.len(), 1);
    check(&g, "dmg 1=0");
    announce(&mut g, 0, 3, jugg);
    drive(&mut g, &[], triggered);
    death_firing(&g, 2, jugg);
    exec(&mut g, "settle");
    check(&g, "life 1=37");

    let mut g = setup(
        &[SEARING_BLOOD, CLOUDSHIFT],
        "step=End; 0H Searing Blood; 1H Cloudshift; 1B Grizzly Bears; 0B Mountain*2; 1B Plains; libs Island*6",
    );
    let bears = g.obj(2);
    announce(&mut g, 0, 0, bears);
    announce(&mut g, 1, 1, bears);
    exec(&mut g, "settle");
    assert!(g.obj(2) != bears && g.state.rules.resolution_triggers.is_empty());
    check(&g, "life 1=40");

    let mut g = setup(
        &[SEARING_BLOOD, REST_IN_PEACE],
        "step=End; 0H Searing Blood; 1B Grizzly Bears; 1B Rest in Peace; 0B Mountain*2; libs Island*6",
    );
    let bears = g.obj(1);
    announce(&mut g, 0, 0, bears);
    exec(&mut g, "settle");
    assert_eq!(g.state.rules.resolution_triggers.len(), 1);
    check(&g, "zone 1=E; life 1=40");

    // Separate incarnations: blinked Dreadmaw doesn't fire Searing Blood; Bears still fires Good Day.
    let mut g = setup(
        &[SEARING_BLOOD, GOOD_DAY, CLOUDSHIFT],
        "any; step=End; 0H Searing Blood; 0H A Good Day to Die; 1H Cloudshift; 0H Murder*2; 1B Colossal Dreadmaw; 1B Grizzly Bears; 0B Mountain*2; 1B Plains; 0B Swamp*7; libs Island*6",
    );
    let (maw, bears) = (g.obj(5), g.obj(6));
    announce(&mut g, 0, 0, maw);
    exec(&mut g, "settle");
    announce(&mut g, 0, 1, bears);
    exec(&mut g, "settle");
    assert_eq!(g.state.rules.resolution_triggers.len(), 2);
    g = restore_snapshot(&g, &g.snapshot().unwrap());
    announce(&mut g, 1, 2, maw);
    exec(&mut g, "settle");
    let ret = g.obj(5);
    assert_ne!(ret, maw);
    announce(&mut g, 0, 3, ret);
    exec(&mut g, "settle");
    check(&g, "life 1=40");
    let h0 = g.hand_cards(0).len();
    announce(&mut g, 0, 4, bears);
    drive(&mut g, &[], triggered);
    death_firing(&g, 1, bears);
    exec(&mut g, "settle");
    check(&g, &format!("hand 0={h0}; life 1=40"));

    // Forged watched + a death in cleanup, after the watch ended.
    let mut g = setup(
        &[GOOD_DAY, MOON, BEAST_WITHIN, GRIMOIRE],
        "0H A Good Day to Die; 0H Imprisoned in the Moon; 0H Beast Within; 1B Grizzly Bears; 1B Geth's Grimoire; 0B Swamp; 0B Island*3; 0B Forest*3; 0H Island*7; libs Island*6",
    );
    let (bears, grim) = (g.obj(3), g.obj(4));
    announce(&mut g, 0, 0, bears);
    exec(&mut g, "settle");
    assert_forged_watch_rejected(&g, |state| {
        let rows = state["resolution_triggers"].as_object_mut().unwrap();
        let row = &mut rows.values_mut().next().unwrap()[0];
        row["taken"][0]["result"]["objects"][0]["prior"] = serde_json::to_value(grim).unwrap()
    });
    announce(&mut g, 0, 1, bears);
    exec(&mut g, "settle");
    assert!(
        g.obj(3) == bears
            && !g
                .characteristics(bears)
                .unwrap()
                .has_type(CardKind::Creature)
    );
    drive(&mut g, &[], |g| g.turn().step == TurnStep::Cleanup);
    assert_eq!(g.expect_decision(0, Reason::Discard).player, PlayerId(0));
    exec(&mut g, "pickc 12");
    drive(&mut g, &[], triggered);
    assert!(
        g.turn().step == TurnStep::Cleanup
            && g.state.rules.stack.last().unwrap().source.unwrap().card == CardId(4)
    );
    // CR 514.2: "this turn" ended before anyone could cast in this step.
    let h0 = g.hand_cards(0).len();
    announce(&mut g, 0, 2, bears);
    exec(&mut g, "choice; opt y; settle");
    check(&g, &format!("zone 3=G1; hand 0={}", h0 - 1));

    // Registering controller controls delayed token trigger even after opponent steals & kills Bears.
    let mut g = setup(
        &[OTHERWORLDLY_OUTBURST, ANGER],
        "any; step=End; 0H Otherworldly Outburst; 0B Grizzly Bears; 1H Blind with Anger; 1H Murder; 0B Mountain; 1B Mountain*4; 1B Swamp*3; libs Island*6",
    );
    let bears = g.obj(1);
    announce(&mut g, 0, 0, bears);
    exec(&mut g, "settle");
    announce(&mut g, 1, 2, bears);
    exec(&mut g, "settle");
    check(&g, "ctrl 1=1");
    announce(&mut g, 1, 3, bears);
    drive(&mut g, &[], triggered);
    death_firing(&g, 0, bears);
    g = restore_snapshot(&g, &g.snapshot().unwrap());
    exec(&mut g, "settle");
    check(&g, "tok 0=1; tok 1=0");
}

#[test]
fn a_death_watch_reads_whose_graveyard_the_creature_reaches() {
    const SAFFI: &str = record!(witness_only "84ba3e2c-ea96-470b-92c6-b937dc87549b");
    // One is owned by each player, and the other player controls it.
    for (bears, after) in [("1>0B", "zone 1=G1"), ("0>1B", "zone 1=B; ctrl 1=0")] {
        mtg_witness::run_cases(&[(
            "CR 400.3, 603.7e: a graveyard is its owner's",
            &[SAFFI],
            &format!(
                "any; 0B Saffi Eriksdotter; {bears} Grizzly Bears; 0H Lightning Bolt; 0B Mountain; libs Forest*8"
            ),
            "act 0; t 1; settle; play 2 t=1 pay=3 prio; settle",
            after,
        )]);
    }
}
