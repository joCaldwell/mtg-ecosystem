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
    let mut d = g.req();
    for _ in 0..3 {
        if d.player == PlayerId(seat) {
            break;
        }
        assert_eq!(d.reason, Reason::Priority);
        Driver::pass(g);
        d = g.req();
    }
    assert_eq!(d.reason, Reason::Priority);
    assert_eq!(d.player, PlayerId(seat));
    let object = g.obj(card);
    g.respond(d.player, d.id, d.cast(object.card)).unwrap();
    let d = g.req();
    if d.reason == Reason::ManaCostChoices {
        let red = d
            .pick_one(&Candidate::HybridPayment {
                payment: mtg_contracts::HybridPayment::Mana(Color::R),
            })
            .unwrap();
        g.reply(&d, red);
    }
    g.finish_pay()
        .targets(vec![TargetEntity::Object { object: target }])
        .to_priority();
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
    let mut g = Game::new(
        mtg_witness::board_executes(&[SEARING_BLOOD])
            .step(TurnStep::End)
            .hand(0, "Searing Blood")
            .battlefield(1, "Grizzly Bears")
            .battlefield(0, "Mountain")
            .battlefield(0, "Mountain")
            .libraries("Island", 6)
            .prepare(),
    );
    let bears = g.obj(1);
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
    let mut setup = mtg_witness::board_defs(compiled(&[SEARING_BLOOD, ANGER], false))
        .step(TurnStep::End)
        .hand(0, "Searing Blood")
        .hand(0, "Blind with Anger")
        .hand(0, "Murder")
        .battlefield(1, "Colossal Dreadmaw")
        .battlefield_n(0, "Mountain", 6);
    setup = setup.battlefield_n(0, "Swamp", 3);
    let mut g = Game::new(setup.libraries("Island", 6).prepare());
    let dreadmaw = g.obj(3);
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
    let mut g = Game::new(
        mtg_witness::board_defs(compiled(&[SEARING_BLOOD, BLACKSMITH, JUGGERNAUT], false))
            .step(TurnStep::End)
            .battlefield(0, "Argivian Blacksmith")
            .battlefield(1, "Juggernaut")
            .hand(0, "Searing Blood")
            .hand(0, "Murder")
            .battlefield_n(0, "Mountain", 2)
            .battlefield_n(0, "Swamp", 2)
            .battlefield(0, "Swamp")
            .libraries("Island", 6)
            .prepare(),
    );
    let juggernaut = g.obj(1);
    g.activate(0, 0);
    let d = g.req();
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
    let mut g = Game::new(
        mtg_witness::board_executes(&[SEARING_BLOOD, CLOUDSHIFT])
            .step(TurnStep::End)
            .hand(0, "Searing Blood")
            .hand(1, "Cloudshift")
            .battlefield(1, "Grizzly Bears")
            .battlefield_n(0, "Mountain", 2)
            .battlefield(1, "Plains")
            .libraries("Island", 6)
            .prepare(),
    );
    let bears = g.obj(2);
    announce(&mut g, 0, 0, bears);
    announce(&mut g, 1, 1, bears);
    settle(&mut g);
    assert_ne!(g.obj(2), bears);
    assert!(g.state.rules.resolution_triggers.is_empty());
    assert_eq!(g.state.rules.players[1].life, 40.into());
    assert_recoverable((&g).into());
}

#[test]
fn pending_death_watches_do_not_match_replaced_death() {
    let mut g = Game::new(
        mtg_witness::board_executes(&[SEARING_BLOOD, REST_IN_PEACE])
            .step(TurnStep::End)
            .hand(0, "Searing Blood")
            .battlefield(1, "Grizzly Bears")
            .battlefield(1, "Rest in Peace")
            .battlefield(0, "Mountain")
            .battlefield(0, "Mountain")
            .libraries("Island", 6)
            .prepare(),
    );
    let bears = g.obj(1);
    announce(&mut g, 0, 0, bears);
    settle(&mut g);
    assert_eq!(g.state.rules.resolution_triggers.len(), 1);
    assert_eq!(g.zone(g.obj(1)), Some(Zone::Exile));
    assert_eq!(g.state.rules.players[1].life, 40.into());
    assert_recoverable((&g).into());
}

#[test]
fn pending_death_watches_keep_separate_incarnations() {
    let mut setup =
        mtg_witness::board_defs(compiled(&[SEARING_BLOOD, GOOD_DAY, CLOUDSHIFT], false))
            .step(TurnStep::End)
            .hand(0, "Searing Blood")
            .hand(0, "A Good Day to Die")
            .hand(1, "Cloudshift")
            .hand(0, "Murder")
            .hand(0, "Murder")
            .battlefield(1, "Colossal Dreadmaw")
            .battlefield(1, "Grizzly Bears")
            .battlefield_n(0, "Mountain", 2)
            .battlefield(1, "Plains");
    setup = setup.battlefield_n(0, "Swamp", 7);
    let mut g = Game::new(setup.libraries("Island", 6).prepare());
    let dreadmaw = g.obj(5);
    let bears = g.obj(6);
    announce(&mut g, 0, 0, dreadmaw);
    settle(&mut g);
    announce(&mut g, 0, 1, bears);
    settle(&mut g);
    assert_eq!(g.state.rules.resolution_triggers.len(), 2);
    let mut g = restore_snapshot(&g, &g.snapshot().unwrap());

    announce(&mut g, 1, 2, dreadmaw);
    settle(&mut g);
    let returned = g.obj(5);
    assert_ne!(returned, dreadmaw);
    announce(&mut g, 0, 3, returned);
    settle(&mut g);
    assert_eq!(g.state.rules.players[1].life, 40.into());

    let before = g.hand_cards(0).len();
    announce(&mut g, 0, 4, bears);
    drive(&mut g, &[], triggered);
    source_death_firing(&g, 1, bears, PlayerId(0));
    settle(&mut g);
    assert_eq!(g.hand_cards(0).len(), before);
    assert_eq!(g.state.rules.players[1].life, 40.into());
}

#[test]
fn pending_death_watches_cover_cleanup_and_expire_at_turn_change() {
    let mut setup = mtg_witness::board_executes(&[GOOD_DAY, MOON, BEAST_WITHIN, GRIMOIRE])
        .hand(0, "A Good Day to Die")
        .hand(0, "Imprisoned in the Moon")
        .hand(0, "Beast Within")
        .battlefield(1, "Grizzly Bears")
        .battlefield(1, "Geth's Grimoire")
        .battlefield(0, "Swamp")
        .battlefield_n(0, "Island", 3);
    setup = setup.battlefield_n(0, "Forest", 3);
    for _ in 0..7 {
        setup = setup.hand(0, "Island");
    }
    let mut g = Game::new(setup.libraries("Island", 6).prepare());
    let bears = g.obj(3);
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
    row["capture"]["watched"] = serde_json::to_value(g.obj(4)).unwrap();
    forged["state_sha256"] = mtg_contracts::digest(&forged["state"]).unwrap().into();
    assert!(
        Game::restore(g.prepared.as_ref().clone(), &forged.to_string()).is_err(),
        "restore accepted a substituted watched permanent"
    );

    announce(&mut g, 0, 1, bears);
    settle(&mut g);
    assert_eq!(g.obj(3), bears);
    assert!(
        !g.characteristics(bears)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    drive(&mut g, &[], |g| {
        g.state.rules.turn.step == TurnStep::Cleanup
    });
    let d = g.req();
    assert_eq!(d.reason, Reason::Discard);
    assert_eq!(d.player, PlayerId(0));
    let discard = g.obj(12);
    Driver::pick_object(&mut g, discard);
    drive(&mut g, &[], triggered);
    assert_eq!(g.state.rules.turn.step, TurnStep::Cleanup);
    assert_eq!(
        g.state.rules.stack.last().unwrap().source.unwrap().card,
        CardId(4)
    );
    let mut next_turn = restore_snapshot(&g, &g.snapshot().unwrap());

    let before = g.hand_cards(0).len();
    announce(&mut g, 0, 2, bears);
    drive(&mut g, &[], |g| {
        g.state.rules.stack.len() == 2 && triggered(g)
    });
    source_death_firing(&g, 0, bears, PlayerId(0));
    settle(&mut g);
    assert_eq!(g.hand_cards(0).len(), before);

    drive(&mut next_turn, &[], |g| g.state.rules.turn.number == 2);
    assert_recoverable((&next_turn).into());
    let before = next_turn.hand_cards(0).len();
    announce(&mut next_turn, 0, 2, bears);
    settle(&mut next_turn);
    assert_eq!(
        next_turn.zone(next_turn.obj(3)),
        Some(Zone::Graveyard { owner: PlayerId(1) }),
    );
    assert_eq!(next_turn.hand_cards(0).len(), before - 1);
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
        let mut setup = mtg_witness::board_defs(compiled(&[record, ANGER], false))
            .step(TurnStep::End)
            .hand(0, name)
            .battlefield(0, "Grizzly Bears")
            .hand(1, "Blind with Anger")
            .hand(1, "Murder")
            .battlefield(0, "Mountain")
            .battlefield(0, "Plains")
            .battlefield(0, "Swamp")
            .battlefield_n(1, "Mountain", 4);
        setup = setup.battlefield_n(1, "Swamp", 3);
        let mut g = Game::new(setup.libraries("Island", 6).prepare());
        let bears = g.obj(1);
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
