//! CR 400.7j, 508.1m, 601.2i, 603.12, 608.2h and 903.8.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const INSIGNIA: &str = r7!("979a5d92-1c67-4fa4-b932-638b0cc1adcd");
const FONT: &str = r7!("755230c3-0b89-4123-bed4-2f7729daa859");
const RESERVOIR: &str = r7!("5f15125e-ae89-471e-b055-226a783bc7c1");
const INSTINCT: &str = r7!("9ba89c25-5302-414f-a2ec-436b8981999d");
const INTELLIGENCE: &str = r7!("464bfcdb-a82b-4573-92a4-c5e463724fbe");
const BUTLER: &str = r7!("426fa8e8-b0f9-4b6c-b22b-04ec2073187a");
const TY_LEE: &str = r7!("3726b9a0-67cb-4f45-ab50-62db50f93568");
const CLAW: &str = r7!("031cfc7d-8bda-454b-b88a-15d3f5fe47e2");
const REAVER: &str = r7!("85643f9b-49ea-434b-9f27-c1431064345e");
const CREBAIN: &str = r7!("9dd755a5-0bef-4bde-92fa-14ef2a1a1410");
const LIVES: &str = record!("84dc94b2-95fb-4d53-aaa2-191cb645639f");
const TRIBUNAL: &str = r7!("e938ee4c-d5df-4d93-bd61-9e518fb1dc30");
const BANISHING_LIGHT: &str = r7!("f28b21a6-f7ce-437a-8c5b-0423cb55cefb");
const NATURALIZE: &str = record!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728");
const THORN: &str = r7!("a7894a81-8c0a-4015-8bc1-2698cf5306d1");
const SENTINELS: &str = r7!("d29d3b44-06dd-45dd-bbb2-506a6fce6a8d");

pub(super) fn until_reason(game: &mut Game, reason: Reason<Rules>) -> Decision<Rules> {
    for _ in 0..24 {
        let decision = Driver::request(game, 1);
        if decision.reason == reason {
            return decision;
        }
        assert_eq!(decision.reason, Reason::Priority);
        Driver::pass(game);
    }
    panic!("missing {reason:?}");
}

#[test]
fn counted_attacks_trigger_once_for_a_declaration_across_defenders() {
    for (raw, name, threshold) in [
        (INTELLIGENCE, "Military Intelligence", 2),
        (INSTINCT, "Overwhelming Instinct", 3),
    ] {
        for count in [threshold - 1, threshold] {
            let mut setup = board(&[raw], TurnStep::BeginningCombat)
                .seats(4)
                .permanent_or_hand(name, 0, 0, false);
            for _ in 0..3 {
                setup = setup.permanent_or_hand("Grizzly Bears", 0, 0, false);
            }
            let mut game = Game::new(prepare(setup));
            let attack = until_reason(&mut game, Reason::Attackers);
            let attackers = (1..=count)
                .map(|card| (Driver::object(&game, card), PlayerId(card as u8)))
                .collect();
            game.respond(attack.player, attack.id, attack.attack(attackers))
                .unwrap();
            let _ = Driver::request(&mut game, 1);
            if count == threshold {
                assert_eq!(game.state.rules.stack.len(), 1);
                assert!(matches!(&game.top().unwrap().kind,
                    StackKind::Triggered { witness: TriggerEventWitness::AttackDeclared { player, attackers, per_defender: false, .. }, .. }
                        if *player == PlayerId(0) && attackers.len() == count as usize));
                checked(&game);
                assert_recoverable((&game).into());
                settle(&mut game);
                assert_eq!(hand(&game, 0), 1);
            } else {
                assert!(!triggered(&game));
                assert_eq!(hand(&game, 0), 0);
            }
        }
    }
}

#[test]
fn command_zone_casts_change_both_power_and_spell_cost() {
    let mut game = Game::new(prepare(
        board(&[INSIGNIA, FONT], TurnStep::PrecombatMain)
            .card(
                "Isamaru, Hound of Konda",
                0,
                0,
                Zone::Command { owner: PlayerId(0) },
            )
            .commander(CardId(0))
            .permanent_or_hand("Commander's Insignia", 0, 0, false)
            .permanent_or_hand("Font of Magic", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Murder", 0, 0, true)
            .permanent_or_hand("Plains", 0, 0, false),
    ));
    let power = |game: &Game| {
        game.characteristics(Driver::object(game, 3))
            .unwrap()
            .power
            .unwrap()
    };
    let cost = |game: &Game| {
        let QueryResult::Complete(QueryValue::Observation(view)) =
            game.observe(PlayerId(0), Budget::unlimited())
        else {
            panic!("no observation");
        };
        let card = view
            .view
            .objects
            .iter()
            .find(|card| card.oracle_id == "938b4e2c-88d9-4637-bc00-e228920c9a78")
            .unwrap();
        game.quote_cast_cost(PlayerId(0), &card.handle, None)
            .unwrap()
            .generic
    };
    assert_eq!((power(&game), cost(&game)), (2.into(), 1.into()));
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[5]);
    settle(&mut game);
    assert_eq!((power(&game), cost(&game)), (3.into(), 0.into()));
    assert_recoverable((&game).into());
}

#[test]
fn cast_amount_reads_turn_history_when_each_trigger_resolves() {
    let mut game = Game::new(prepare(
        board(&[RESERVOIR], TurnStep::PrecombatMain)
            .life(PlayerId(0), 60.into())
            .permanent_or_hand("Aetherflux Reservoir", 0, 0, false)
            .permanent_or_hand("Giant Growth", 0, 0, true)
            .permanent_or_hand("Giant Growth", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false),
    ));
    let creature = Driver::object(&game, 3);
    for (spell, land) in [(1, 4), (2, 5)] {
        Driver::cast(&mut game, CardId(spell));
        let d = Driver::request(&mut game, 1);
        Driver::answer(&mut game, 1, d.pick_object(creature));
        Driver::pay(&mut game, &[land]);
    }
    settle(&mut game);
    assert_eq!(game.state.rules.players[0].life, 64.into());
    let reservoir = Driver::object(&game, 0);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: reservoir,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let target = Driver::request(&mut game, 1);
    assert_eq!(game.state.rules.players[0].life, 64.into());
    let answer = target.entity_targets(vec![TargetEntity::Player {
        player: PlayerId(1),
    }]);
    game.respond(target.player, target.id, answer).unwrap();
    let _ = Driver::request(&mut game, 1);
    assert_eq!(game.state.rules.players[0].life, 14.into());
    assert_recoverable((&game).into());
}

#[test]
fn reflexive_exile_only_creates_the_child_on_acceptance() {
    for accept in [true, false] {
        let mut game = Game::new(prepare(
            board_with(compiled(&[BUTLER], false), TurnStep::PrecombatMain)
                .permanent_or_hand("Undead Butler", 0, 0, false)
                .permanent_or_hand("Murder", 0, 0, true)
                .card(
                    "Grizzly Bears",
                    0,
                    0,
                    Zone::Graveyard { owner: PlayerId(0) },
                )
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false),
        ));
        let butler = Driver::object(&game, 0);
        let bears = Driver::object(&game, 2);
        Driver::cast(&mut game, CardId(1));
        let d = Driver::request(&mut game, 1);
        Driver::answer(&mut game, 1, d.pick_object(butler));
        Driver::pay(&mut game, &[3, 4, 5]);
        let choice = until_reason(&mut game, Reason::OptionalEffect);
        assert!(game.top().unwrap().targets.is_empty());
        assert_recoverable((&game).into());
        let flag = if accept { Flag::Accept } else { Flag::Decline };
        let answer = choice.pick_one(&Candidate::Flag { flag }).unwrap();
        game.respond(choice.player, choice.id, answer).unwrap();
        if accept {
            let target = Driver::request(&mut game, 1);
            assert_eq!(target.objects_offered(), [bears]);
            assert_recoverable((&game).into());
            Driver::answer(&mut game, 1, target.pick_object(bears));
        }
        settle(&mut game);
        let current = Driver::object(&game, 0);
        assert_eq!(
            game.current(current).unwrap().zone,
            if accept {
                Zone::Exile
            } else {
                Zone::Graveyard { owner: PlayerId(0) }
            }
        );
        assert_eq!(hand(&game, 0), usize::from(accept));
        assert_recoverable((&game).into());
    }
}

#[test]
fn reflexive_payment_targets_a_blocker_only_after_payment() {
    for pay in [true, false] {
        let mut game = Game::new(prepare(
            board(&[TY_LEE], TurnStep::BeginningCombat)
                .permanent_or_hand("Ty Lee, Artful Acrobat", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Mountain", 0, 0, false),
        ));
        let attacker = Driver::object(&game, 0);
        let blocker = Driver::object(&game, 1);
        let attack = until_reason(&mut game, Reason::Attackers);
        let answer = attack.attack(vec![(attacker, PlayerId(1))]);
        game.respond(attack.player, attack.id, answer).unwrap();
        let payment = until_reason(&mut game, Reason::OptionalEffect);
        assert!(game.top().unwrap().targets.is_empty());
        let flag = if pay { Flag::Accept } else { Flag::Decline };
        let answer = payment.pick_one(&Candidate::Flag { flag }).unwrap();
        game.respond(payment.player, payment.id, answer).unwrap();
        if pay {
            Driver::pay(&mut game, &[2]);
            let target = Driver::request(&mut game, 1);
            let offered = target.objects_offered();
            assert!(
                offered.len() == 2 && offered.contains(&attacker) && offered.contains(&blocker)
            );
            assert_recoverable((&game).into());
            Driver::answer(&mut game, 1, target.pick_object(blocker));
        }
        let blocks = until_reason(&mut game, Reason::Blockers);
        assert_eq!(
            crate::evasion::offered(&game, &blocks)
                .get(&1)
                .is_some_and(|allowed| allowed.contains(&0)),
            !pay
        );
        assert_recoverable((&game).into());
    }
}

#[test]
fn qualified_attack_card_retains_its_unread_activation_boundary() {
    assert!(matches!(mtg_witness::compile_pinned(CLAW),
        mtg_compiler::CompileResult::Unsupported { path, reason }
            if path == "restriction" && reason == "unsupported activation restriction"));
}

#[test]
fn monarch_draws_and_transfers_through_source_independent_triggers() {
    for (raw, name, basic) in [
        (THORN, "Thorn of the Black Rose", "Swamp"),
        (SENTINELS, "Palace Sentinels", "Plains"),
    ] {
        let mut setup = board_with(compiled(&[raw], false), TurnStep::PostcombatMain)
            .permanent_or_hand(name, 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false);
        for _ in 0..4 {
            setup = setup.permanent_or_hand(basic, 0, 0, false);
        }
        let mut g = Game::new(prepare(setup));
        assert_eq!(g.state.rules.monarch, None);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[2, 3, 4, 5]);
        settle(&mut g);
        assert_eq!(g.state.rules.monarch, Some(PlayerId(0)));
        drive(&mut g, &[], |g| {
            g.top().is_ok_and(|entry| entry.source.is_none())
        });
        assert!(matches!(
            g.top().unwrap().kind,
            StackKind::Triggered {
                ability: EffectiveTriggerAbility::Rule { .. },
                ..
            }
        ));
        assert_eq!(g.top().unwrap().controller, PlayerId(0));
        assert_recoverable((&g).into());
        settle(&mut g);
        assert_eq!(hand(&g, 0), 1);
        drive(&mut g, &[], |g| {
            g.state.rules.active == Some(PlayerId(1))
                && g.state.rules.turn.step == TurnStep::BeginningCombat
        });
        let bearer = Driver::object(&g, 1);
        let attack = until_reason(&mut g, Reason::Attackers);
        g.respond(
            attack.player,
            attack.id,
            attack.attack(vec![(bearer, PlayerId(0))]),
        )
        .unwrap();
        drive(&mut g, &[], |g| {
            g.top().is_ok_and(|entry| entry.source.is_none())
        });
        assert_eq!(g.top().unwrap().controller, PlayerId(0));
        assert_eq!(g.state.rules.monarch, Some(PlayerId(0)));
        assert_recoverable((&g).into());
        settle(&mut g);
        assert_eq!(g.state.rules.monarch, Some(PlayerId(1)));
    }
}

#[test]
fn stifle_counters_the_monarchs_source_independent_draw() {
    const STIFLE: &str = record!("b3b00911-ece7-4484-bc36-f211ce72b6cc");
    let mut setup = board_with(compiled(&[THORN, STIFLE], false), TurnStep::PostcombatMain)
        .permanent_or_hand("Thorn of the Black Rose", 0, 0, true)
        .permanent_or_hand("Stifle", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false);
    for _ in 0..4 {
        setup = setup.permanent_or_hand("Swamp", 0, 0, false);
    }
    let mut game = Game::new(prepare(setup));
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[3, 4, 5, 6]);
    settle(&mut game);
    drive(&mut game, &[], |g| {
        g.top().is_ok_and(|entry| entry.source.is_none())
    });
    let stack = game.top().unwrap().id;
    Driver::cast(&mut game, CardId(1));
    let choice = Driver::request(&mut game, 1);
    let answer = choice.pick_one(&Candidate::Stack { stack }).unwrap();
    game.respond(choice.player, choice.id, answer).unwrap();
    Driver::pay(&mut game, &[2]);
    settle(&mut game);
    assert_eq!(hand(&game, 0), 0);
    assert_eq!(game.state.rules.monarch, Some(PlayerId(0)));
    assert_recoverable((&game).into());
}

#[test]
fn linked_exile_returns_at_departure_and_skips_when_source_already_left() {
    for (raw, name, mana, separately_triggered) in [
        (BANISHING_LIGHT, "Banishing Light", &[4, 5, 6][..], false),
        (TRIBUNAL, "Conclave Tribunal", &[4, 5, 6, 7][..], false),
        (OBLIVION_RING, "Oblivion Ring", &[4, 5, 6][..], true),
    ] {
        for remove_before_exile in [false, true] {
            let mut g = Game::new(prepare(
                board_with(compiled(&[raw, NATURALIZE], false), TurnStep::PrecombatMain)
                    .permanent_or_hand(name, 0, 0, true)
                    .permanent_or_hand("Grizzly Bears", 1, 1, false)
                    .permanent_or_hand("Naturalize", 0, 0, true)
                    .permanent_or_hand("Forest", 0, 0, false)
                    .permanent_or_hand("Plains", 0, 0, false)
                    .permanent_or_hand("Plains", 0, 0, false)
                    .permanent_or_hand("Plains", 0, 0, false)
                    .permanent_or_hand("Plains", 0, 0, false)
                    .permanent_or_hand("Forest", 0, 0, false),
            ));
            let original = Driver::object(&g, 1);
            Driver::cast(&mut g, CardId(0));
            Driver::pay(&mut g, mana);
            loop {
                let d = Driver::request(&mut g, 1);
                if matches!(d.reason, Reason::Targets { .. }) {
                    break;
                }
                assert_eq!(d.reason, Reason::Priority);
                Driver::pass(&mut g);
            }
            Driver::pick_object(&mut g, original);
            if !remove_before_exile {
                settle(&mut g);
                assert_eq!(g.zone(Driver::object(&g, 1)), Some(Zone::Exile));
                assert_recoverable((&g).into());
            }
            let source = Driver::object(&g, 0);
            Driver::cast(&mut g, CardId(2));
            let d = Driver::request(&mut g, 1);
            let answer = d.entity_targets(vec![TargetEntity::Object { object: source }]);
            g.respond(d.player, d.id, answer).unwrap();
            Driver::pay(&mut g, &[3, 8]);
            settle(&mut g);
            let returned = Driver::object(&g, 1);
            if separately_triggered && remove_before_exile {
                assert_eq!(g.zone(returned), Some(Zone::Exile));
                assert_eq!(returned.incarnation, original.incarnation + 1);
            } else {
                assert_eq!(g.zone(returned), Some(Zone::Battlefield));
                assert_eq!(g.current(returned).unwrap().controller, PlayerId(1));
                assert_eq!(
                    returned.incarnation,
                    original.incarnation + if remove_before_exile { 0 } else { 2 }
                );
            }
            assert_recoverable((&g).into());
        }
    }
}

#[test]
fn amass_chooses_an_army_in_resolution_and_adds_a_second_subtype() {
    let mut game = Game::new(prepare(
        board(&[REAVER, CREBAIN, LIVES], TurnStep::PrecombatMain)
            .permanent_or_hand("Dunland Crebain", 0, 0, true)
            .permanent_or_hand("Lazotep Reaver", 0, 0, true)
            .permanent_or_hand("Parallel Lives", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false),
    ));
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[3, 4, 5]);
    let choice = until_reason(&mut game, Reason::ResolveObjectChoice);
    let armies = choice.objects_offered();
    assert_eq!(armies.len(), 2);
    assert!(game.top().unwrap().targets.is_empty());
    assert_recoverable((&game).into());
    let (army, unchosen) = (armies[0], armies[1]);
    Driver::answer(&mut game, 1, choice.pick_object(army));
    settle(&mut game);
    let orc = game.characteristics(army).unwrap();
    assert!(orc.has_subtype("Army") && orc.has_subtype("Orc"));
    assert_eq!(orc.power, Some(2.into()));
    assert!(game.current(unchosen).is_err());

    Driver::cast(&mut game, CardId(1));
    Driver::pay(&mut game, &[6, 7]);
    let choice = until_reason(&mut game, Reason::ResolveObjectChoice);
    assert_eq!(choice.objects_offered(), [army]);
    Driver::answer(&mut game, 1, choice.pick_object(army));
    settle(&mut game);
    let zombie_orc = game.characteristics(army).unwrap();
    assert!(
        zombie_orc.has_subtype("Army")
            && zombie_orc.has_subtype("Orc")
            && zombie_orc.has_subtype("Zombie")
    );
    assert_eq!(zombie_orc.power, Some(3.into()));
    assert_eq!(game.state.rules.tokens.len(), 2);
    assert_recoverable((&game).into());
}

const FIEND_HUNTER: &str = r7!("cb9d557a-fc06-428c-8be6-7d28add33028");
const OBLIVION_RING: &str = r7!("bd9b9772-f5f9-4c6b-913e-7193bea5d0a7");
const GRAVECRAWLER: &str = r7!("09ff28b1-b6c9-48e6-b12e-2f0e644f709f");
const ZUL_ASHUR: &str = r7!("a7c6c9b3-91f2-4ecf-b2b0-b0edd96974d9");
const GISA: &str = r7!("20e94d0f-6887-45f8-a137-877011d786c6");
const LILIANA: &str = r7!("4f66489c-5a19-40ad-9126-461fa8231f1b");
const BOUNTY: &str = r7!("b6689782-08d8-48e1-a05d-cd040dfe85bc");
const DISTURBANCE: &str = r7!("6cbd36d9-de47-41b0-9ef4-a72ca01adccd");
const OPULENCE: &str =
    include_str!("../../../../../tests/fixtures/cards/ba0d3df2-3acf-46d7-8d64-8d67d1579adc.json");

#[test]
fn linked_rules_compile_the_pinned_pairs_permissions_and_auras() {
    let failures = [
        OBLIVION_RING,
        FIEND_HUNTER,
        GRAVECRAWLER,
        ZUL_ASHUR,
        GISA,
        LILIANA,
        BOUNTY,
        DISTURBANCE,
        OPULENCE,
    ]
    .into_iter()
    .filter_map(|raw| {
        let result = mtg_witness::compile_pinned(raw);
        if matches!(result, mtg_compiler::CompileResult::Lowered { .. }) {
            return None;
        }
        let source: serde_json::Value = serde_json::from_str(raw).unwrap();
        Some(format!("{}: {result:?}", source["source"]["name"]))
    })
    .collect::<Vec<_>>();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn monarch_neighbours_stop_at_the_unimplemented_duration_and_static() {
    // Palace Jailer's return waits on the designation duration; Fall from
    // Favor's monarch read is admitted and its untap suppression is not.
    for (raw, expected) in [
        (
            r7!("180eda7c-fca2-403b-85cd-8ffebaf9f408"),
            "verb:exile-until:linked_return_on_designation",
        ),
        (
            r7!("e89e1fae-bac3-4cc0-a233-24b9e08a5290"),
            "account:vocabulary:static=untap-step-suppression",
        ),
    ] {
        let result = mtg_witness::compile_pinned(raw);
        assert!(
            matches!(&result, mtg_compiler::CompileResult::Unsupported { path, reason }
            if !path.is_empty() && reason == expected),
            "{result:?}"
        );
    }
}

#[test]
fn graveyard_permissions_cast_at_printed_cost_with_their_required_authority() {
    let graveyard = Zone::Graveyard { owner: PlayerId(0) };
    let mut g = Game::new(prepare(
        board(&[GRAVECRAWLER, ZUL_ASHUR, REAVER], TurnStep::PrecombatMain)
            .permanent_or_hand("Zul Ashur, Lich Lord", 0, 0, false)
            .card("Lazotep Reaver", 0, 0, graveyard)
            .card("Gravecrawler", 0, 0, graveyard)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false),
    ));
    let reaver = Driver::object(&g, 1);
    let crawler = Driver::object(&g, 2);
    let before = Driver::request(&mut g, 1);
    assert!(
        before
            .index(&Candidate::Action {
                action: Action::Cast { card: reaver }
            })
            .is_none()
    );
    assert!(
        before
            .index(&Candidate::Action {
                action: Action::Cast { card: crawler }
            })
            .is_some()
    );

    let zul = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: zul,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pick_object(&mut g, reaver);
    settle(&mut g);
    let _ = Driver::request(&mut g, 1);
    assert_recoverable((&g).into());

    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[3, 4]);
    assert_recoverable((&g).into());
    let choice = until_reason(&mut g, Reason::ResolveObjectChoice);
    let army = choice.objects_offered()[0];
    Driver::answer(&mut g, 1, choice.pick_object(army));
    settle(&mut g);
    assert_eq!(g.zone(Driver::object(&g, 1)), Some(Zone::Battlefield));

    Driver::cast(&mut g, CardId(2));
    Driver::pay(&mut g, &[5]);
    settle(&mut g);
    assert_eq!(g.zone(Driver::object(&g, 2)), Some(Zone::Battlefield));
    assert_recoverable((&g).into());
}

#[test]
fn player_auras_trigger_once_for_an_attacked_player_and_only_reward_the_attacker() {
    for (raw, name, creates) in [
        (BOUNTY, "Curse of Bounty", false),
        (DISTURBANCE, "Curse of Disturbance", true),
    ] {
        let mut g = Game::new(prepare(
            board(&[raw], TurnStep::PrecombatMain)
                .seats(4)
                .permanent_or_hand(name, 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false),
        ));
        Driver::cast(&mut g, CardId(0));
        let target = Driver::request(&mut g, 1);
        let answer = target
            .pick_one(&Candidate::Player {
                player: PlayerId(2),
            })
            .unwrap();
        g.respond(target.player, target.id, answer).unwrap();
        Driver::pay(&mut g, if creates { &[3, 4, 5] } else { &[3, 5] });
        settle(&mut g);
        let aura = Driver::object(&g, 0);
        assert_eq!(
            g.current(aura).unwrap().attached_to,
            Some(AttachmentHost::Player {
                player: PlayerId(2)
            })
        );
        drive(&mut g, &[], |g| {
            g.state.rules.active == Some(PlayerId(1))
                && g.state.rules.turn.step == TurnStep::BeginningCombat
        });
        let attack = until_reason(&mut g, Reason::Attackers);
        let bears = [Driver::object(&g, 1), Driver::object(&g, 2)];
        let answer = attack.attack(bears.into_iter().map(|bear| (bear, PlayerId(2))).collect());
        g.respond(attack.player, attack.id, answer).unwrap();
        let _ = Driver::request(&mut g, 1);
        assert_eq!(g.state.rules.stack.len(), 1);
        assert_recoverable((&g).into());
        settle(&mut g);
        if creates {
            let counts = [0, 1, 2, 3].map(|seat| {
                g.state
                    .rules
                    .objects
                    .values()
                    .filter(|o| {
                        o.controller == PlayerId(seat)
                            && g.state.rules.tokens.contains_key(&o.id.card)
                    })
                    .count()
            });
            assert_eq!(counts, [1, 1, 0, 0]);
        } else {
            assert!(
                bears
                    .into_iter()
                    .all(|bear| !g.current(bear).unwrap().tapped)
            );
            assert!(g.current(Driver::object(&g, 3)).unwrap().tapped);
        }
        g.concede(PlayerId(2)).unwrap();
        settle(&mut g);
        assert_eq!(
            g.zone(Driver::object(&g, 0)),
            Some(Zone::Graveyard { owner: PlayerId(0) })
        );
        assert_recoverable((&g).into());
    }
}

#[test]
fn a_battlefield_permission_is_spent_only_by_a_successful_cast_using_it() {
    let graveyard = Zone::Graveyard { owner: PlayerId(0) };
    let mut game = Game::new(prepare(
        board(&[GISA, GRAVECRAWLER], TurnStep::PrecombatMain)
            .permanent_or_hand("Gisa and Geralf", 0, 0, false)
            .card("Gravecrawler", 0, 0, graveyard)
            .card("Gravecrawler", 0, 0, graveyard)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false),
    ));
    let grant = Driver::object(&game, 0);
    let candidate = |card| Candidate::Action {
        action: Action::CastGranted {
            card,
            face: CardFace::Front,
            source: Some(grant),
        },
    };
    let first = Driver::object(&game, 1);
    let second = Driver::object(&game, 2);
    let decision = Driver::request(&mut game, 1);
    assert!(decision.index(&candidate(first)).is_some());
    assert!(decision.index(&candidate(second)).is_some());
    assert!(
        decision
            .index(&Candidate::Action {
                action: Action::Cast { card: first }
            })
            .is_none()
    );
    Driver::answer(&mut game, 1, decision.pick_one(&candidate(first)).unwrap());
    assert_recoverable((&game).into());
    Driver::pay(&mut game, &[3]);
    assert_recoverable((&game).into());
    settle(&mut game);

    let used = Driver::request(&mut game, 1);
    assert!(used.index(&candidate(second)).is_none());
    assert!(
        used.index(&Candidate::Action {
            action: Action::Cast { card: second }
        })
        .is_some()
    );
    drive(&mut game, &[], |game| {
        game.state.rules.active == Some(PlayerId(0))
            && game.state.rules.turn.number > 1
            && game.state.rules.turn.step == TurnStep::PrecombatMain
    });
    let next = Driver::request(&mut game, 1);
    assert!(next.index(&candidate(second)).is_some());
    assert_recoverable((&game).into());
}

#[test]
fn an_until_cleanup_graveyard_grant_applies_to_all_current_matching_cards() {
    let graveyard = Zone::Graveyard { owner: PlayerId(0) };
    let mut game = Game::new(prepare(
        board(&[LILIANA, GRAVECRAWLER], TurnStep::PrecombatMain)
            .permanent_or_hand("Liliana, Untouched by Death", 0, 0, false)
            .card("Gravecrawler", 0, 0, graveyard)
            .card("Gravecrawler", 0, 0, graveyard)
            .card("Grizzly Bears", 0, 0, graveyard)
            .permanent_or_hand("Swamp", 0, 0, false),
    ));
    let walker = Driver::object(&game, 0);
    let cast = |card| Candidate::Action {
        action: Action::Cast { card },
    };
    let crawler = Driver::object(&game, 1);
    let second = Driver::object(&game, 2);
    let bears = Driver::object(&game, 3);
    let before = Driver::request(&mut game, 1);
    assert!(before.index(&cast(crawler)).is_none());
    assert!(before.index(&cast(second)).is_none());
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: walker,
            ability: ActivatedAbilityIdentity::Printed { index: 2 },
        },
    );
    settle(&mut game);
    let after = Driver::request(&mut game, 1);
    assert!(after.index(&cast(crawler)).is_some());
    assert!(after.index(&cast(second)).is_some());
    assert!(after.index(&cast(bears)).is_none());
    assert_recoverable((&game).into());
    Driver::cast(&mut game, CardId(1));
    Driver::pay(&mut game, &[4]);
    assert_recoverable((&game).into());
    settle(&mut game);
    assert_eq!(game.zone(Driver::object(&game, 1)), Some(Zone::Battlefield));
}

#[test]
fn linked_return_asks_the_auras_owner_to_choose_a_player_before_entry() {
    let mut game = Game::new(prepare(
        board(
            &[BANISHING_LIGHT, BOUNTY, NATURALIZE],
            TurnStep::PrecombatMain,
        )
        .seats(4)
        .permanent_or_hand("Curse of Bounty", 0, 0, true)
        .permanent_or_hand("Banishing Light", 1, 1, true)
        .permanent_or_hand("Naturalize", 1, 1, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Plains", 1, 1, false)
        .permanent_or_hand("Plains", 1, 1, false)
        .permanent_or_hand("Plains", 1, 1, false)
        .permanent_or_hand("Forest", 1, 1, false)
        .permanent_or_hand("Forest", 1, 1, false),
    ));
    let pick_player = |game: &mut Game, target| {
        let choice = Driver::request(game, 1);
        let answer = choice
            .pick_one(&Candidate::Player { player: target })
            .unwrap();
        game.respond(choice.player, choice.id, answer).unwrap();
    };
    Driver::cast(&mut game, CardId(0));
    pick_player(&mut game, PlayerId(2));
    Driver::pay(&mut game, &[3, 4]);
    settle(&mut game);

    drive(&mut game, &[], |g| {
        g.state.rules.active == Some(PlayerId(1))
            && g.state.rules.turn.step == TurnStep::PrecombatMain
    });
    Driver::cast(&mut game, CardId(1));
    Driver::pay(&mut game, &[5, 6, 7]);
    let aura = Driver::object(&game, 0);
    loop {
        let decision = Driver::request(&mut game, 1);
        if matches!(decision.reason, Reason::Targets { .. }) {
            break;
        }
        assert_eq!(decision.reason, Reason::Priority);
        Driver::pass(&mut game);
    }
    Driver::pick_object(&mut game, aura);
    settle(&mut game);
    let exiled = Driver::object(&game, 0);
    assert_eq!(game.zone(exiled), Some(Zone::Exile));

    Driver::cast(&mut game, CardId(2));
    let source = Driver::object(&game, 1);
    let target = Driver::request(&mut game, 1);
    let answer = target.entity_targets(vec![TargetEntity::Object { object: source }]);
    game.respond(target.player, target.id, answer).unwrap();
    Driver::pay(&mut game, &[8, 9]);
    let choice = until_reason(&mut game, Reason::EntryAttachment);
    assert_eq!(choice.player, PlayerId(0));
    assert_eq!(game.zone(exiled), Some(Zone::Exile));
    assert_recoverable((&game).into());
    pick_player(&mut game, PlayerId(3));
    settle(&mut game);
    let returned = Driver::object(&game, 0);
    assert_eq!(returned.incarnation, aura.incarnation + 2);
    assert_eq!(
        game.current(returned).unwrap().attached_to,
        Some(AttachmentHost::Player {
            player: PlayerId(3)
        })
    );
    assert_recoverable((&game).into());
}
