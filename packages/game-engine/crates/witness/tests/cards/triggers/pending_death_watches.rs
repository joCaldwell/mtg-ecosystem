//! CR 400.7, 514.3a, 603.7b–e, 608.2b, 700.4: a committed death in
//! the stated turn belongs to the registered incarnation and controller.
use super::*;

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

fn announce(g: &mut Game, seat: u8, card: u32, target: ObjectId) {
    let mut d = Driver::request(g, u64::MAX);
    for _ in 0..3 {
        if d.player == PlayerId(seat) {
            break;
        }
        assert_eq!(d.reason, Reason::Priority);
        Driver::pass(g);
        d = Driver::request(g, u64::MAX);
    }
    assert_eq!(d.reason, Reason::Priority);
    assert_eq!(d.player, PlayerId(seat));
    let object = Driver::object(g, card);
    g.respond(d.player, d.id, d.cast(object.card)).unwrap();
    let d = Driver::request(g, u64::MAX);
    if d.reason == Reason::ManaCostChoices {
        let red = d
            .pick_one(&Candidate::HybridPayment {
                payment: mtg_contracts::HybridPayment::Mana(Color::R),
            })
            .unwrap();
        g.respond(d.player, d.id, red).unwrap();
    }
    mtg_witness::equipped::pay_to_priority(
        g,
        u64::MAX,
        vec![TargetEntity::Object { object: target }],
    );
}

fn source_death_firing(g: &Game, source: u32, subject: ObjectId, controller: PlayerId) {
    let entry = g.state.rules.stack.last().unwrap();
    assert_eq!(entry.source.unwrap().card, CardId(source));
    assert_eq!(entry.controller, controller);
    assert!(matches!(
        &entry.kind,
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Followup { .. },
            witness: TriggerEventWitness::ZoneChange { change, .. },
            ..
        } if change.previous == subject
            && change.from == Zone::Battlefield
            && matches!(change.destination, Zone::Graveyard { .. })
    ));
    assert_recoverable(g.into());
}

#[test]
fn pending_death_watches_see_lethal_damage_from_the_registering_spell() {
    let mut g = Game::new(prepare(
        board(&[SEARING_BLOOD], TurnStep::End)
            .permanent_or_hand("Searing Blood", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false),
    ));
    let bears = Driver::object(&g, 1);
    announce(&mut g, 0, 0, bears);
    drive(&mut g, &[], triggered);
    source_death_firing(&g, 0, bears, PlayerId(0));
    let snapshot = g.snapshot().unwrap();
    let mut forged: serde_json::Value = serde_json::from_str(&snapshot).unwrap();
    let row = forged["state"]["resolution_triggers"]
        .as_object_mut()
        .unwrap()
        .values_mut()
        .next()
        .unwrap();
    let successor = &mut row["firing"]["witness"]["change"]["successor"];
    assert!(successor.is_object());
    *successor = serde_json::to_value(bears).unwrap();
    forged["state_sha256"] = mtg_contracts::digest(&forged["state"]).unwrap().into();
    assert!(
        Game::restore(g.prepared.as_ref().clone(), &forged.to_string()).is_err(),
        "restore accepted a death receipt with the wrong successor"
    );
    let mut g = restore_snapshot(&g, &snapshot);
    settle(&mut g);
    assert_eq!(g.state.rules.players[1].life, 37.into());
}

#[test]
fn pending_death_watches_read_the_controller_at_death() {
    let mut setup = board_with(compiled(&[SEARING_BLOOD, ANGER], false), TurnStep::End)
        .permanent_or_hand("Searing Blood", 0, 0, true)
        .permanent_or_hand("Blind with Anger", 0, 0, true)
        .permanent_or_hand("Murder", 0, 0, true)
        .permanent_or_hand("Colossal Dreadmaw", 1, 1, false);
    for _ in 0..6 {
        setup = setup.permanent_or_hand("Mountain", 0, 0, false);
    }
    for _ in 0..3 {
        setup = setup.permanent_or_hand("Swamp", 0, 0, false);
    }
    let mut g = Game::new(prepare(setup));
    let dreadmaw = Driver::object(&g, 3);
    announce(&mut g, 0, 0, dreadmaw);
    settle(&mut g);
    assert_eq!(g.state.rules.resolution_triggers.len(), 1);
    assert_recoverable((&g).into());
    let mut g = restore_snapshot(&g, &g.snapshot().unwrap());
    announce(&mut g, 0, 1, dreadmaw);
    settle(&mut g);
    assert_eq!(g.current(dreadmaw).unwrap().controller, PlayerId(0));
    announce(&mut g, 0, 2, dreadmaw);
    drive(&mut g, &[], triggered);
    source_death_firing(&g, 0, dreadmaw, PlayerId(0));
    settle(&mut g);
    assert_eq!(g.state.rules.players[0].life, 37.into());
    assert_eq!(g.state.rules.players[1].life, 40.into());
}

#[test]
fn pending_death_watches_register_through_complete_prevention() {
    let mut g = Game::new(prepare(
        board_with(
            compiled(&[SEARING_BLOOD, BLACKSMITH, JUGGERNAUT], false),
            TurnStep::End,
        )
        .permanent_or_hand("Argivian Blacksmith", 0, 0, false)
        .permanent_or_hand("Juggernaut", 1, 1, false)
        .permanent_or_hand("Searing Blood", 0, 0, true)
        .permanent_or_hand("Murder", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false),
    ));
    let juggernaut = Driver::object(&g, 1);
    let blacksmith = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: blacksmith,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let d = Driver::request(&mut g, u64::MAX);
    g.respond(
        d.player,
        d.id,
        d.entity_targets(vec![TargetEntity::Object { object: juggernaut }]),
    )
    .unwrap();
    settle(&mut g);
    announce(&mut g, 0, 2, juggernaut);
    settle(&mut g);
    assert_eq!(g.current(juggernaut).unwrap().marked_damage, 0.into());
    assert_eq!(g.state.rules.resolution_triggers.len(), 1);
    announce(&mut g, 0, 3, juggernaut);
    drive(&mut g, &[], triggered);
    source_death_firing(&g, 2, juggernaut, PlayerId(0));
    settle(&mut g);
    assert_eq!(g.state.rules.players[1].life, 37.into());
}

#[test]
fn pending_death_watches_do_not_register_for_an_illegal_target() {
    let mut g = Game::new(prepare(
        board(&[SEARING_BLOOD, CLOUDSHIFT], TurnStep::End)
            .permanent_or_hand("Searing Blood", 0, 0, true)
            .permanent_or_hand("Cloudshift", 1, 1, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Plains", 1, 1, false),
    ));
    let bears = Driver::object(&g, 2);
    announce(&mut g, 0, 0, bears);
    announce(&mut g, 1, 1, bears);
    settle(&mut g);
    assert_ne!(Driver::object(&g, 2), bears);
    assert!(g.state.rules.resolution_triggers.is_empty());
    assert_eq!(g.state.rules.players[1].life, 40.into());
    assert_recoverable((&g).into());
}

#[test]
fn pending_death_watches_do_not_match_replaced_death() {
    let mut g = Game::new(prepare(
        board(&[SEARING_BLOOD, REST_IN_PEACE], TurnStep::End)
            .permanent_or_hand("Searing Blood", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Rest in Peace", 1, 1, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false),
    ));
    let bears = Driver::object(&g, 1);
    announce(&mut g, 0, 0, bears);
    settle(&mut g);
    assert_eq!(g.state.rules.resolution_triggers.len(), 1);
    assert_eq!(g.zone(Driver::object(&g, 1)), Some(Zone::Exile));
    assert_eq!(g.state.rules.players[1].life, 40.into());
    assert_recoverable((&g).into());
}

#[test]
fn pending_death_watches_keep_separate_incarnations() {
    let mut setup = board_with(
        compiled(&[SEARING_BLOOD, GOOD_DAY, CLOUDSHIFT], false),
        TurnStep::End,
    )
    .permanent_or_hand("Searing Blood", 0, 0, true)
    .permanent_or_hand("A Good Day to Die", 0, 0, true)
    .permanent_or_hand("Cloudshift", 1, 1, true)
    .permanent_or_hand("Murder", 0, 0, true)
    .permanent_or_hand("Murder", 0, 0, true)
    .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
    .permanent_or_hand("Grizzly Bears", 1, 1, false)
    .permanent_or_hand("Mountain", 0, 0, false)
    .permanent_or_hand("Mountain", 0, 0, false)
    .permanent_or_hand("Plains", 1, 1, false);
    for _ in 0..7 {
        setup = setup.permanent_or_hand("Swamp", 0, 0, false);
    }
    let mut g = Game::new(prepare(setup));
    let dreadmaw = Driver::object(&g, 5);
    let bears = Driver::object(&g, 6);
    announce(&mut g, 0, 0, dreadmaw);
    settle(&mut g);
    announce(&mut g, 0, 1, bears);
    settle(&mut g);
    assert_eq!(g.state.rules.resolution_triggers.len(), 2);
    let mut g = restore_snapshot(&g, &g.snapshot().unwrap());

    announce(&mut g, 1, 2, dreadmaw);
    settle(&mut g);
    let returned = Driver::object(&g, 5);
    assert_ne!(returned, dreadmaw);
    announce(&mut g, 0, 3, returned);
    settle(&mut g);
    assert_eq!(g.state.rules.players[1].life, 40.into());

    let before = hand(&g, 0);
    announce(&mut g, 0, 4, bears);
    drive(&mut g, &[], triggered);
    source_death_firing(&g, 1, bears, PlayerId(0));
    settle(&mut g);
    assert_eq!(hand(&g, 0), before);
    assert_eq!(g.state.rules.players[1].life, 40.into());
}

#[test]
fn pending_death_watches_cover_cleanup_and_expire_at_turn_change() {
    let mut setup = board(
        &[GOOD_DAY, MOON, BEAST_WITHIN, GRIMOIRE],
        TurnStep::PrecombatMain,
    )
    .permanent_or_hand("A Good Day to Die", 0, 0, true)
    .permanent_or_hand("Imprisoned in the Moon", 0, 0, true)
    .permanent_or_hand("Beast Within", 0, 0, true)
    .permanent_or_hand("Grizzly Bears", 1, 1, false)
    .permanent_or_hand("Geth's Grimoire", 1, 1, false)
    .permanent_or_hand("Swamp", 0, 0, false);
    for _ in 0..3 {
        setup = setup.permanent_or_hand("Island", 0, 0, false);
    }
    for _ in 0..3 {
        setup = setup.permanent_or_hand("Forest", 0, 0, false);
    }
    for _ in 0..7 {
        setup = setup.permanent_or_hand("Island", 0, 0, true);
    }
    let mut g = Game::new(prepare(setup));
    let bears = Driver::object(&g, 3);
    announce(&mut g, 0, 0, bears);
    settle(&mut g);
    assert_recoverable((&g).into());

    let mut forged: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    let row = forged["state"]["resolution_triggers"]
        .as_object_mut()
        .unwrap()
        .values_mut()
        .next()
        .unwrap();
    assert!(row["capture"]["watched"].is_object());
    row["capture"]["watched"] = serde_json::to_value(Driver::object(&g, 4)).unwrap();
    forged["state_sha256"] = mtg_contracts::digest(&forged["state"]).unwrap().into();
    assert!(
        Game::restore(g.prepared.as_ref().clone(), &forged.to_string()).is_err(),
        "restore accepted a substituted watched permanent"
    );

    announce(&mut g, 0, 1, bears);
    settle(&mut g);
    assert_eq!(Driver::object(&g, 3), bears);
    assert!(
        !g.characteristics(bears)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    drive(&mut g, &[], |g| {
        g.state.rules.turn.step == TurnStep::Cleanup
    });
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!(d.reason, Reason::Discard);
    assert_eq!(d.player, PlayerId(0));
    let discard = Driver::object(&g, 12);
    Driver::pick_object(&mut g, discard);
    drive(&mut g, &[], triggered);
    assert_eq!(g.state.rules.turn.step, TurnStep::Cleanup);
    assert_eq!(
        g.state.rules.stack.last().unwrap().source.unwrap().card,
        CardId(4)
    );
    let mut next_turn = restore_snapshot(&g, &g.snapshot().unwrap());

    let before = hand(&g, 0);
    announce(&mut g, 0, 2, bears);
    drive(&mut g, &[], |g| {
        g.state.rules.stack.len() == 2 && triggered(g)
    });
    source_death_firing(&g, 0, bears, PlayerId(0));
    settle(&mut g);
    assert_eq!(hand(&g, 0), before);

    drive(&mut next_turn, &[], |g| g.state.rules.turn.number == 2);
    assert_recoverable((&next_turn).into());
    let before = hand(&next_turn, 0);
    announce(&mut next_turn, 0, 2, bears);
    settle(&mut next_turn);
    assert_eq!(
        next_turn.zone(Driver::object(&next_turn, 3)),
        Some(Zone::Graveyard { owner: PlayerId(1) }),
    );
    assert_eq!(hand(&next_turn, 0), before - 1);
    assert_recoverable((&next_turn).into());
}

#[test]
fn pending_death_watches_create_tokens_for_the_registering_controller() {
    // CR 603.7d: a spell's controller controls the delayed trigger it creates.
    for (record, name) in [
        (
            record!("43feb61f-5de0-41b6-b678-9785c476dc08"),
            "Otherworldly Outburst",
        ),
        (
            record!("1c7ca399-7d85-452b-97c0-5d7f6c0eeb12"),
            "Make Your Mark",
        ),
        (
            record!("04e3d36f-5dec-422c-a371-15e135fdface"),
            "Blessed Defiance",
        ),
        (
            record!("66d57851-2844-4b9d-be78-e90fc620b750"),
            "Scarblade's Malice",
        ),
        (
            record!("e1905321-180b-41d2-b7ef-0974ab90f188"),
            "Felonious Rage",
        ),
    ] {
        let mut setup = board_with(compiled(&[record, ANGER], false), TurnStep::End)
            .permanent_or_hand(name, 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Blind with Anger", 1, 1, true)
            .permanent_or_hand("Murder", 1, 1, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false);
        for _ in 0..4 {
            setup = setup.permanent_or_hand("Mountain", 1, 1, false);
        }
        for _ in 0..3 {
            setup = setup.permanent_or_hand("Swamp", 1, 1, false);
        }
        let mut g = Game::new(prepare(setup));
        let bears = Driver::object(&g, 1);
        announce(&mut g, 0, 0, bears);
        settle(&mut g);
        announce(&mut g, 1, 2, bears);
        settle(&mut g);
        assert_eq!(g.current(bears).unwrap().controller, PlayerId(1), "{name}");
        announce(&mut g, 1, 3, bears);
        drive(&mut g, &[], triggered);
        source_death_firing(&g, 0, bears, PlayerId(0));
        let mut g = restore_snapshot(&g, &g.snapshot().unwrap());
        settle(&mut g);
        assert_eq!(g.state.rules.tokens.len(), 1, "{name}");
        let token = *g.state.rules.tokens.keys().next().unwrap();
        let token = g.current(g.object_id(token).unwrap()).unwrap();
        assert_eq!(token.zone, Zone::Battlefield, "{name}");
        assert_eq!(token.controller, PlayerId(0), "{name}");
        assert_recoverable((&g).into());
    }
}
