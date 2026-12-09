//! CR 400.7j, 508.1m, 601.2i, 603.12, 608.2h and 903.8.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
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
const INSTINCT: &str = r7!("9ba89c25-5302-414f-a2ec-436b8981999d");
const INTELLIGENCE: &str = r7!("464bfcdb-a82b-4573-92a4-c5e463724fbe");
const TY_LEE: &str = r7!("3726b9a0-67cb-4f45-ab50-62db50f93568");
const REAVER: &str = r7!("85643f9b-49ea-434b-9f27-c1431064345e");
const CREBAIN: &str = r7!("9dd755a5-0bef-4bde-92fa-14ef2a1a1410");
const LIVES: &str = record!("84dc94b2-95fb-4d53-aaa2-191cb645639f");
const TRIBUNAL: &str = r7!("e938ee4c-d5df-4d93-bd61-9e518fb1dc30");
const BANISHING_LIGHT: &str = r7!("f28b21a6-f7ce-437a-8c5b-0423cb55cefb");
const NATURALIZE: &str = record!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728");
const THORN: &str = r7!("a7894a81-8c0a-4015-8bc1-2698cf5306d1");
const SENTINELS: &str = r7!("d29d3b44-06dd-45dd-bbb2-506a6fce6a8d");
const LABYRINTH: &str = r7!("d565cd3d-68d4-4039-9e45-7e69e31d0ffb");
const SANCTUM: &str = r7!("643ddf81-bbd3-4398-b5a7-1169c6e2b081");
const CRUSHER: &str = r7!("597bce51-af89-4d13-9a97-667b4f4f4694");
const GHOSTLY_FLICKER: &str = r7!("ad0070db-6454-41cb-861f-8f5b8fc2a3b8");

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
            let mut setup =
                board(&[raw], TurnStep::BeginningCombat).permanent_or_hand(name, 0, 0, false);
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

/// CR 406.6, 607.2a, 607.3, 400.7: an ability reads only the cards its own
/// object's linked ability exiled. A new incarnation, or another copy of the
/// card, reads none of them, and a link made after its source left is dropped.
#[test]
fn linked_abilities_read_only_their_own_object_exiles() {
    #[derive(Clone, Copy, PartialEq)]
    enum Row {
        Decline,
        ImprintMana,
        ImprintReturn,
        FlickerFirst,
    }
    for row in [
        Row::Decline,
        Row::ImprintMana,
        Row::ImprintReturn,
        Row::FlickerFirst,
    ] {
        let mut g = Game::new(prepare(
            board_with(
                compiled(&[LABYRINTH, CRUSHER, GHOSTLY_FLICKER], false),
                TurnStep::PrecombatMain,
            )
            .permanent_or_hand("Ugin's Labyrinth", 0, 0, true)
            .permanent_or_hand("Ulamog's Crusher", 0, 0, true)
            .permanent_or_hand("Ugin's Labyrinth", 0, 0, false)
            .permanent_or_hand("Ghostly Flicker", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false),
        ));
        let [played, crusher, other] = [0, 1, 2].map(|id| Driver::object(&g, id));
        Driver::action(&mut g, Action::PlayLand { object: played });
        if row == Row::FlickerFirst {
            Driver::cast(&mut g, CardId(3));
            let d = Driver::request(&mut g, u64::MAX);
            let [played, island] = [0, 4].map(|id| Driver::object(&g, id));
            let picks =
                [played, island].map(|object| d.index(&Candidate::Object { object }).unwrap());
            let answer = Answer::Pick {
                picks: vec![picks.to_vec()],
            };
            g.respond(d.player, d.id, answer).unwrap();
            Driver::pay(&mut g, &[4, 5, 6]);
        }
        // The newest imprint trigger (the flickered land's) asks first.
        let mut imprints = vec![false, row != Row::Decline];
        if row != Row::FlickerFirst {
            imprints.remove(0);
        }
        for imprint in imprints {
            let d = until_reason(&mut g, Reason::ResolveCardChoice);
            let picks = if imprint {
                vec![d.index(&Candidate::Object { object: crusher }).unwrap()]
            } else {
                vec![]
            };
            g.respond(d.player, d.id, Answer::Pick { picks: vec![picks] })
                .unwrap();
        }
        settle(&mut g);
        let labyrinth = Driver::object(&g, 0);
        let hand = Zone::Hand { owner: PlayerId(0) };
        let kept = if row == Row::Decline {
            hand
        } else {
            Zone::Exile
        };
        assert_eq!(g.zone(Driver::object(&g, 1)), Some(kept));
        assert_eq!(
            g.state.rules.linked_exile.len(),
            usize::from(matches!(row, Row::ImprintMana | Row::ImprintReturn))
        );
        if row == Row::ImprintReturn {
            Driver::action(
                &mut g,
                Action::ActivateAbility {
                    object: labyrinth,
                    ability: ActivatedAbilityIdentity::Printed { index: 0 },
                },
            );
            settle(&mut g);
            assert_eq!(g.zone(Driver::object(&g, 1)), Some(hand));
            assert!(g.state.rules.linked_exile.is_empty());
            continue;
        }
        // A second Labyrinth reads none of the first's cards (CR 607.3).
        let first = if row == Row::ImprintMana { 2 } else { 1 };
        for (source, total) in [(labyrinth, first), (other, first + 1)] {
            let d = Driver::request(&mut g, u64::MAX);
            let answer = d.activate_mana(source);
            g.respond(d.player, d.id, answer).unwrap();
            Driver::request(&mut g, u64::MAX);
            assert_eq!(g.mana(PlayerId(0), Color::C), Some(Quantity::from(total)));
        }
        checked(&g);
    }
    // The Sanctum exiles one permanent a turn; its sacrifice returns them all.
    for exiles in [0, 2] {
        let mut g = Game::new(prepare(
            (0..6).fold(
                board_with(compiled(&[SANCTUM], false), TurnStep::PrecombatMain)
                    .permanent_or_hand("Synod Sanctum", 0, 0, false)
                    .permanent_or_hand("Grizzly Bears", 0, 0, false)
                    .permanent_or_hand("Grizzly Bears", 0, 0, false),
                |board, _| board.permanent_or_hand("Island", 0, 0, false),
            ),
        ));
        let sanctum = Driver::object(&g, 0);
        let activate = |g: &mut Game, index, targets| {
            let ability = ActivatedAbilityIdentity::Printed { index };
            Driver::action(
                g,
                Action::ActivateAbility {
                    object: sanctum,
                    ability,
                },
            );
            mtg_witness::equipped::pay_to_priority(g, u64::MAX, targets);
            settle(g);
        };
        for id in 1..=exiles {
            if id == 2 {
                let turn = g.turn().number;
                drive(&mut g, &[], |g| {
                    g.turn().number == turn + 4 && g.turn().step == TurnStep::PrecombatMain
                });
            }
            let object = Driver::object(&g, id);
            activate(&mut g, 0, vec![TargetEntity::Object { object }]);
            assert_eq!(g.zone(Driver::object(&g, id)), Some(Zone::Exile));
        }
        activate(&mut g, 1, vec![]);
        for id in 1..=2 {
            let bear = Driver::object(&g, id);
            assert_eq!(g.zone(bear), Some(Zone::Battlefield));
            assert_eq!(g.current(bear).unwrap().controller, PlayerId(0));
            assert_eq!(bear.incarnation, if id <= exiles { 2 } else { 0 });
        }
        assert!(g.state.rules.linked_exile.is_empty());
        checked(&g);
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

const OBLIVION_RING: &str = r7!("bd9b9772-f5f9-4c6b-913e-7193bea5d0a7");
const GRAVECRAWLER: &str = r7!("09ff28b1-b6c9-48e6-b12e-2f0e644f709f");
const ZUL_ASHUR: &str = r7!("a7c6c9b3-91f2-4ecf-b2b0-b0edd96974d9");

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
