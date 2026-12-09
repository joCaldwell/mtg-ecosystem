//! Alternative-cost and graveyard keywords from exact current-cut source on
//! private boards: evoke (CR 702.74a, 118.9, 601.2b/f-h), unearth (CR
//! 702.84a, 603.7, 614.1a), retired Encore (CR 702.141a), retrace (CR
//! 702.81a, 601.2h), dash (CR 702.109a) and escape (CR 702.138a). Every choice is checked for state validity and
//! an exact snapshot round trip; finished resolutions replay from their
//! journal.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

const MULLDRIFTER: &str = record!("24d0f5e7-0d9e-4b76-900e-a7274e80312d");
const DREGSCAPE_ZOMBIE: &str = record!("be9d1346-4416-4ade-ae84-7a4121e0bd12");
const GRIPTIDE: &str = record!("5a6bbc45-6cb8-40ff-9f7c-7b2c5713dd78");
const GOD_PHARAOHS_STATUE: &str = record!("183954d2-7b40-4c7e-adfa-d80191ab5ad6");
const FLAME_JAB: &str = record!("05eccdee-84f8-42d5-b79c-36d081656915");
const KOLAGHAN_STORMS_FURY: &str = record!("f6e160c1-b29f-4f3d-ab55-43ffe3ab4acf");
const MARDU_SCOUT: &str = record!("c18ab011-c5e0-4174-b623-d89e4d745ce6");
const TUNNEL_RATS: &str = record!("0a8e5c48-885d-4ea8-9c68-a3e9213d4289");
const FIREWING_PHOENIX: &str = record!("326d9b5c-ac04-45b5-9a8c-a9be7d8cca1b");
const SQUEE: &str = record!("0ef760f4-bbec-4735-8d60-fc24d973452a");
const BLOODGHAST: &str = record!("e97f9c2b-b41e-4f36-9245-77c0ac125647");

fn evoke_candidate(d: &Decision<Rules>) -> bool {
    matches!(
        d.candidates.as_slice(),
        [Candidate::AdditionalCost { id, mana }]
            if id == mtg_contracts::EVOKE_COST && mana.generic == Quantity::from(2)
    )
}

fn resolve_all(g: &mut Game) {
    g.resolve_with(|_, d| {
        assert_eq!(d.reason, Reason::OrderTriggers, "{d:?}");
        Answer::Order {
            order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
        }
    });
    g.checked_recoverable();
}

/// Mulldrifter: "When this creature enters, draw two cards. Evoke {2}{U}."
/// Announcing evoke replaces the mana cost (CR 118.9) but not the mana
/// value; on entry both the draw and the evoke sacrifice trigger, and the
/// creature ends in its owner's graveyard after its controller draws two.
/// Declining pays {4}{U}: only the draw triggers, the evoke check fails at
/// match (CR 603.4), and the creature stays. Declining without the mana
/// for the full cost reverses the cast (CR 601.2h).
#[test]
fn mulldrifter_evoke_replaces_its_cost_and_sacrifices_it_on_entry() {
    for (evoke, lands) in [(true, 3), (false, 5), (false, 3)] {
        let fixture = board(&[(MULLDRIFTER, Some(Tiers::EXECUTES))])
            .hand(0, "Mulldrifter")
            .battlefield_n(0, "Island", lands as usize);
        let mut g = fixture.libraries("Island", 4).game(TraceMode::Detailed);
        let definition = g.definition(CardId(0)).unwrap();
        assert_eq!(
            definition.characteristics.mana_cost.generic,
            Quantity::from(4)
        );
        Driver::cast(&mut g, CardId(0));
        let d = g.expect_decision(0, Reason::AdditionalCosts);
        assert!(evoke_candidate(&d), "{d:?}");
        let picks = if evoke { vec![0] } else { vec![] };
        g.reply(&d, Answer::Pick { picks: vec![picks] });
        g.req();
        assert_restorable(&g);
        let cost = g.state.rules.stack.last().unwrap().total_cost.clone();
        assert_eq!(
            cost.generic,
            Quantity::from(if evoke { 2 } else { 4 }),
            "evoke replaces the mana cost"
        );
        let paid: Vec<u32> = (1..=lands).collect();
        Driver::pay(&mut g, &paid);
        if !evoke && lands < 5 {
            g.expect_decision(0, Reason::Priority);
            assert!(g.state.rules.stack.is_empty());
            assert_eq!(g.card_zone(0), Some(Zone::Hand { owner: PlayerId(0) }));
            continue;
        }
        let drifter = g.state.rules.stack.last().unwrap().source;
        resolve_all(&mut g);
        let owner = PlayerId(0);
        assert_eq!(g.hand_cards(0).len(), 2, "the draw resolves either way");
        let card = g.state.rules.objects[&CardId(0)].clone();
        assert_eq!(
            card.zone,
            if evoke {
                Zone::Graveyard { owner }
            } else {
                Zone::Battlefield
            }
        );
        // CR 603.4: the evoke clause is checked at match and, when it
        // passed, again on resolution.
        let checks: Vec<(bool, bool)> = g
            .trace()
            .diagnostics()
            .filter_map(|e| match e {
                Event::TriggerConditionChecked {
                    source,
                    stage,
                    check,
                    ..
                } if source.card == drifter.unwrap().card => Some((
                    matches!(stage, InterveningStage::Match { .. }),
                    check.passed,
                )),
                _ => None,
            })
            .collect();
        assert_eq!(
            checks,
            if evoke {
                vec![(true, true), (false, true)]
            } else {
                vec![(true, false)]
            }
        );
    }
}

/// Pass priority (attacking with `attackers`) until `stop`, ordering
/// triggers as offered; other decisions fail the test.
fn advance(
    g: &mut Game,
    attackers: &[ObjectId],
    stop: impl Fn(&Game, &Decision<Rules>) -> bool,
) -> Decision<Rules> {
    let d = advance_unchecked(g, attackers, stop);
    assert_restorable(g);
    d
}

/// [`advance`] without the snapshot round trip, for boards changed by a
/// private fixture action that replay cannot reproduce.
fn advance_unchecked(
    g: &mut Game,
    attackers: &[ObjectId],
    stop: impl Fn(&Game, &Decision<Rules>) -> bool,
) -> Decision<Rules> {
    for _ in 0..256 {
        let d = g.req();
        if stop(g, &d) {
            return d;
        }
        let answer = match &d.reason {
            Reason::Priority => d
                .pick_one(&Candidate::Action {
                    action: Action::Pass,
                })
                .unwrap(),
            Reason::Attackers => d.attack(attackers.iter().map(|a| (*a, PlayerId(1))).collect()),
            Reason::Blockers => d.block(vec![]),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            other => panic!("unexpected decision {other:?}"),
        };
        g.reply(&d, answer);
    }
    panic!("the board never reached its stop");
}

/// Dregscape Zombie: "Unearth {B}." The graveyard card returns at sorcery
/// speed with haste, so it can attack the turn it returns, and the delayed
/// trigger exiles it at the next end step (CR 702.84a, 603.7). A card in
/// hand offers no unearth. With `bolted`, Lightning Bolt destroys the
/// returned creature: the replacement exiles it instead of putting it into
/// the graveyard (CR 614.1a), and the end-step trigger then finds nothing.
#[test]
fn dregscape_zombie_unearths_with_haste_and_is_exiled() {
    for bolted in [false, true] {
        let mut fixture = board(&[(DREGSCAPE_ZOMBIE, Some(Tiers::EXECUTES))])
            .graveyard(0, "Dregscape Zombie")
            .battlefield(0, "Swamp")
            .hand(0, "Dregscape Zombie");
        if bolted {
            fixture = fixture.hand(0, "Lightning Bolt").battlefield(0, "Mountain");
        }
        let mut g = fixture.libraries("Island", 4).game(TraceMode::Detailed);
        let unearth = |g: &Game, card| Action::ActivateAbility {
            object: g.obj(card),
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        };
        let (from_graveyard, from_hand) = (unearth(&g, 0), unearth(&g, 2));
        let offered = g.priority_actions();
        assert!(offered.contains(&from_graveyard));
        assert!(
            !offered.contains(&from_hand),
            "a hand card offers no unearth"
        );
        Driver::action(&mut g, from_graveyard);
        assert_restorable(&g);
        Driver::pay(&mut g, &[1]);
        assert_eq!(
            g.card_zone(0),
            Some(Zone::Graveyard { owner: PlayerId(0) }),
            "the card stays until the ability resolves"
        );
        resolve_all(&mut g);
        let zombie = g.obj(0);
        assert_eq!(g.zone(zombie), Some(Zone::Battlefield));
        let exile = Zone::Exile;
        if bolted {
            g.actual_journal = Some(Box::default());
            Driver::cast(&mut g, CardId(3));
            Driver::pick_object(&mut g, zombie);
            Driver::pay(&mut g, &[4]);
            resolve_all(&mut g);
            assert_eq!(g.card_zone(0), Some(exile), "exiled instead of dying");
            assert_redirect(
                &mut g,
                zombie,
                Zone::Graveyard { owner: PlayerId(0) },
                MoveReplacementKey::ExileOnLeave,
            );
        } else {
            // CR 702.10b: haste lets it attack the turn it returned.
            let d = advance(&mut g, &[], |_, d| d.reason == Reason::Attackers);
            assert!(
                d.candidates
                    .iter()
                    .any(|c| matches!(c, Candidate::Object { object } if *object == zombie)),
                "{d:?}"
            );
            g.reply(&d, d.attack(vec![(zombie, PlayerId(1))]));
        }
        // The delayed trigger resolves at the next end step.
        advance(&mut g, &[], |g, d| {
            d.reason == Reason::Priority
                && g.state.rules.turn.step == TurnStep::End
                && g.state.rules.stack.is_empty()
                && g.state.rules.turn.number == 1
                && g.card_zone(0) == Some(Zone::Exile)
        });
        assert_restorable(&g);
        assert_recoverable((&g).into());
        assert_eq!(g.card_zone(0), Some(exile));
        if !bolted {
            assert_eq!(g.life(1), plus(&Quantity::from(40), -2), "it attacked");
        }
    }
}

/// Tunnel Rats: "{4}{B}: Return this card from your graveyard to the
/// battlefield tapped." Firewing Phoenix: "{1}{R}{R}{R}: Return this card
/// from your graveyard to your hand." Each ability functions only from its
/// card's graveyard (CR 113.6m), so the copy on the battlefield offers
/// none. Activated twice while holding priority, the first resolution moves
/// the card; the second finds a new object and moves nothing (CR 400.7).
#[test]
fn a_graveyard_ability_returns_its_own_card_once() {
    let hand = Zone::Hand { owner: PlayerId(0) };
    for (record, name, land, lands, to) in [
        (TUNNEL_RATS, "Tunnel Rats", "Swamp", 5, Zone::Battlefield),
        (FIREWING_PHOENIX, "Firewing Phoenix", "Mountain", 4, hand),
    ] {
        let mut fixture = board(&[(record, Some(Tiers::EXECUTES))])
            .graveyard(0, name)
            .battlefield(0, name);
        for _ in 0..2 * lands {
            fixture = fixture.battlefield(0, land);
        }
        let mut g = fixture.libraries("Island", 4).game(TraceMode::Detailed);
        let activate = |g: &Game, card| Action::ActivateAbility {
            object: g.obj(card),
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        };
        let (from_graveyard, on_battlefield) = (activate(&g, 0), activate(&g, 1));
        let before = g.obj(0);
        let offered = g.priority_actions();
        assert!(offered.contains(&from_graveyard), "{name}");
        assert!(
            !offered.contains(&on_battlefield),
            "{name} on the battlefield"
        );
        for paid in [2..2 + lands, 2 + lands..2 + 2 * lands] {
            Driver::action(&mut g, from_graveyard.clone());
            Driver::pay(&mut g, &paid.collect::<Vec<_>>());
            assert_restorable(&g);
        }
        assert_eq!(g.state.rules.stack.len(), 2, "{name}");
        resolve_all(&mut g);
        assert_eq!(g.card_zone(0), Some(to), "{name}");
        let card = g.obj(0);
        assert_eq!(
            card.incarnation,
            before.incarnation + 1,
            "{name} moved once"
        );
        if to == Zone::Battlefield {
            assert!(g.current(card).unwrap().tapped, "{name} enters tapped");
        }
    }
}

/// Squee, Goblin Nabob: "At the beginning of your upkeep, you may return
/// this card from your graveyard to your hand." Bloodghast: "Landfall —
/// Whenever a land you control enters, you may return this card from your
/// graveyard to the battlefield." Each triggers once from its owner's
/// graveyard and never from the battlefield (CR 113.6m, 603.3a), and
/// accepting at resolution moves the card (CR 603.5).
#[test]
fn a_graveyard_trigger_returns_its_own_card() {
    let hand = Zone::Hand { owner: PlayerId(0) };
    for (record, name, to) in [
        (SQUEE, "Squee, Goblin Nabob", hand),
        (BLOODGHAST, "Bloodghast", Zone::Battlefield),
    ] {
        let mut g = board(&[(record, Some(Tiers::EXECUTES))])
            .graveyard(0, name)
            .battlefield(0, name)
            .hand(0, "Swamp")
            .libraries("Island", 8)
            .game(TraceMode::Detailed);
        let before = g.obj(0);
        if to == Zone::Battlefield {
            let land = g.obj(2);
            Driver::action(&mut g, Action::PlayLand { object: land });
        }
        let mut stacked = 0;
        loop {
            let d = g.req();
            match d.reason {
                Reason::Priority => {
                    stacked = stacked.max(g.state.rules.stack.len());
                    Driver::pass(&mut g);
                }
                Reason::OptionalEffect => break,
                Reason::Attackers | Reason::Blockers => {
                    let none = if d.reason == Reason::Attackers {
                        d.attack(vec![])
                    } else {
                        d.block(vec![])
                    };
                    g.reply(&d, none);
                }
                other => panic!("{name}: unexpected decision {other:?}"),
            }
        }
        assert_eq!(stacked, 1, "{name} triggers once");
        pick(
            &mut g,
            0,
            Reason::OptionalEffect,
            &[Candidate::Flag { flag: Flag::Accept }],
        );
        resolve_all(&mut g);
        assert_eq!(g.card_zone(0), Some(to), "{name}");
        assert_eq!(
            g.obj(0).incarnation,
            before.incarnation + 1,
            "{name} moved once"
        );
    }
}

/// Griptide: "Put target creature on top of its owner's library." An
/// opponent's Griptide on an unearthed creature is replaced by unearth's
/// exile (CR 614.1a, 702.84a): the card ends only in exile, never also on
/// top of the library, and the state restores exactly.
#[test]
fn unearthed_creature_put_on_top_of_its_library_is_exiled_instead() {
    let mut g = board(&[(DREGSCAPE_ZOMBIE, Some(Tiers::EXECUTES)), (GRIPTIDE, None)])
        .graveyard(0, "Dregscape Zombie")
        .battlefield(0, "Swamp")
        .hand(1, "Griptide")
        .battlefield_n(1, "Island", 4)
        .libraries("Island", 4)
        .game(TraceMode::Detailed);
    let unearth = Action::ActivateAbility {
        object: g.obj(0),
        ability: ActivatedAbilityIdentity::Printed { index: 0 },
    };
    Driver::action(&mut g, unearth);
    Driver::pay(&mut g, &[1]);
    resolve_all(&mut g);
    let zombie = g.obj(0);
    assert_eq!(g.zone(zombie), Some(Zone::Battlefield));
    let library_before = g.state.rules.libraries[&PlayerId(0)].clone();
    g.actual_journal = Some(Box::default());
    // Seat 0 passes; seat 1 casts Griptide at the unearthed Zombie.
    let d = g.expect_decision(0, Reason::Priority);
    g.reply(
        &d,
        d.pick_one(&Candidate::Action {
            action: Action::Pass,
        })
        .unwrap(),
    );
    Driver::cast(&mut g, CardId(2));
    Driver::pick_object(&mut g, zombie);
    Driver::pay(&mut g, &[3, 4, 5, 6]);
    resolve_all(&mut g);
    assert_eq!(g.card_zone(0), Some(Zone::Exile));
    assert_redirect(
        &mut g,
        zombie,
        Zone::Library { owner: PlayerId(0) },
        MoveReplacementKey::ExileOnLeave,
    );
    assert_eq!(
        g.state.rules.libraries[&PlayerId(0)],
        library_before,
        "the exiled card is not also on top of the library"
    );
    assert_restorable(&g);
    assert_recoverable((&g).into());
}

fn assert_redirect(
    g: &mut Game,
    object: ObjectId,
    proposed_destination: Zone,
    key: MoveReplacementKey,
) {
    let journal = g.actual_journal.take().unwrap();
    let (actual, movement) = journal
        .actuals
        .iter()
        .find_map(|a| {
            let movement = a.zone_change()?;
            (movement.previous == object).then_some((a, movement))
        })
        .expect("one published move for the replaced incarnation");
    assert_eq!(
        movement.redirect,
        Some(ZoneRedirect {
            proposed_destination,
            destination: Zone::Exile,
            applied: vec![key],
        })
    );
    assert_eq!(movement.destination, Zone::Exile);
    assert!(actual.lineage.is_some());
    assert!(actual.produced_by_effect());
}

/// Flame Jab: "Flame Jab deals 1 damage to any target. Retrace." Without a
/// land card in hand the graveyard card offers no cast. With one, the cast
/// pays {R} and then discards a land card (a nonland card is not offered),
/// and the resolved spell returns to its owner's graveyard rather than
/// exile, so it can be retraced again (CR 702.81a, 601.2h).
#[test]
fn flame_jab_retraces_from_the_graveyard_by_discarding_a_land() {
    let game = |land: bool| {
        board(&[(FLAME_JAB, Some(Tiers::EXECUTES))])
            .graveyard(0, "Flame Jab")
            .battlefield(0, "Mountain")
            .hand(0, "Lightning Bolt")
            .hand(0, if land { "Forest" } else { "Lightning Bolt" })
            .libraries("Island", 4)
            .game(TraceMode::Detailed)
    };
    let retrace = |g: &Game| Action::Cast { card: g.obj(0) };
    let mut g = game(false);
    let offered = g.priority_actions();
    assert!(!offered.contains(&retrace(&g)), "no land card to discard");
    let mut g = game(true);
    let offered = g.priority_actions();
    assert!(offered.contains(&retrace(&g)));
    let forest = g.obj(3);
    let cast = retrace(&g);
    Driver::action(&mut g, cast);
    let d = g.req();
    let target = d
        .pick_one(&Candidate::Player {
            player: PlayerId(1),
        })
        .unwrap();
    g.reply(&d, target);
    Driver::pay(&mut g, &[1]);
    let d = g.expect_decision(
        0,
        Reason::ChosenObjectCost {
            action: CostChoiceAction::Discard,
        },
    );
    assert_eq!(
        d.candidates,
        vec![Candidate::Object { object: forest }],
        "only the land card can pay retrace"
    );
    assert_restorable(&g);
    g.reply(&d, d.pick_one(&d.candidates[0]).unwrap());
    resolve_all(&mut g);
    assert_eq!(g.card_zone(3), Some(Zone::Graveyard { owner: PlayerId(0) }));
    assert_eq!(g.life(1), plus(&Quantity::from(40), -1));
    assert_eq!(
        g.card_zone(0),
        Some(Zone::Graveyard { owner: PlayerId(0) }),
        "a retraced spell is not exiled"
    );
    assert_eq!(g.card_zone(2), Some(Zone::Hand { owner: PlayerId(0) }));
}

/// Mardu Scout: "Dash {1}{R}." Announcing dash replaces {R}{R} with {1}{R}
/// (CR 118.9); the permanent it becomes has haste, attacks the turn it
/// arrives, and the delayed trigger returns it to its owner's hand at the
/// next end step (CR 702.109a, 603.7). Declining pays {R}{R}: the Scout has
/// no haste, is not offered as an attacker and stays on the battlefield.
#[test]
fn mardu_scout_dash_gives_haste_and_returns_it_at_end_step() {
    for dash in [true, false] {
        let mut g = board(&[(MARDU_SCOUT, Some(Tiers::EXECUTES))])
            .hand(0, "Mardu Scout")
            .battlefield(0, "Mountain")
            .battlefield(0, if dash { "Forest" } else { "Mountain" })
            .libraries("Island", 4)
            .game(TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        let d = g.expect_decision(0, Reason::AdditionalCosts);
        assert!(
            matches!(d.candidates.as_slice(), [Candidate::AdditionalCost { id, mana }]
                if id == mtg_contracts::DASH_COST && mana.generic == Quantity::from(1)),
            "{d:?}"
        );
        let picks = if dash { vec![0] } else { vec![] };
        g.reply(&d, Answer::Pick { picks: vec![picks] });
        g.req();
        assert_restorable(&g);
        Driver::pay(&mut g, &[1, 2]);
        resolve_all(&mut g);
        let scout = g.obj(0);
        assert_eq!(g.zone(scout), Some(Zone::Battlefield));
        let d = advance(&mut g, &[], |_, d| d.reason == Reason::Attackers);
        let offered = d
            .candidates
            .iter()
            .any(|c| matches!(c, Candidate::Object { object } if *object == scout));
        assert_eq!(offered, dash, "only a dashed Scout has haste");
        let attack = if dash {
            vec![(scout, PlayerId(1))]
        } else {
            vec![]
        };
        g.reply(&d, d.attack(attack));
        advance(&mut g, &[], |g, d| {
            d.reason == Reason::Priority
                && g.state.rules.turn.step == TurnStep::End
                && g.state.rules.stack.is_empty()
                && (!dash || g.card_zone(0) == Some(Zone::Hand { owner: PlayerId(0) }))
        });
        assert_restorable(&g);
        assert_recoverable((&g).into());
        if dash {
            assert_eq!(g.life(1), plus(&Quantity::from(40), -3), "the 3/1 attacked");
            assert_eq!(g.card_zone(0), Some(Zone::Hand { owner: PlayerId(0) }));
        } else {
            assert_eq!(g.life(1), Quantity::from(40));
            assert_eq!(g.zone(scout), Some(Zone::Battlefield), "it stays");
        }
    }
}

/// CR 903.9b: a dashed commander going to its owner's hand uses the
/// ordinary replacement choice, even though a delayed trigger moves it.
#[test]
fn dash_return_respects_the_commander_replacement_choice() {
    for choose_command_zone in [false, true] {
        let mut g = board(&[(KOLAGHAN_STORMS_FURY, Some(Tiers::EXECUTES))])
            .hand(0, "Kolaghan, the Storm's Fury")
            .battlefield(0, "Swamp")
            .battlefield(0, "Mountain")
            .battlefield_n(0, "Forest", 3)
            .commander(CardId(0))
            .libraries("Island", 4)
            .game(TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        let d = g.expect_decision(0, Reason::AdditionalCosts);
        g.reply(
            &d,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
        g.req();
        Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
        resolve_all(&mut g);

        let d = advance(&mut g, &[], |_, request| {
            matches!(request.reason, Reason::CommanderReturn { .. })
        });
        let owner = PlayerId(0);
        assert_eq!(d.player, owner);
        assert!(matches!(
            d.reason,
            Reason::CommanderReturn {
                destination: Zone::Hand { owner: destination_owner },
                ..
            } if destination_owner == owner
        ));
        assert_recoverable((&g).into());
        let flag = if choose_command_zone {
            Flag::CommandZone
        } else {
            Flag::Destination
        };
        let answer = d.pick_one(&Candidate::Flag { flag }).unwrap();
        g.reply(&d, answer);
        resolve_all(&mut g);
        let expected = if choose_command_zone {
            Zone::Command { owner }
        } else {
            Zone::Hand { owner }
        };
        assert_eq!(g.card_zone(0), Some(expected));
    }
}

/// The Develop policy plans retrace and dash casts only from the
/// engine quote, which includes God-Pharaoh's Statue's increase for its
/// controller's opponents (CR 601.2f). With the Statue none is affordable
/// and the policy passes; without it each is cast (and dash announced). An
/// observation alone plans no graveyard cast and no dash.
#[test]
fn simulator_plans_graveyard_casts_and_dash_only_from_the_engine_quote() {
    use mtg_sim::policy::{Policy, Strategy};
    // (record, card, zone, lands on the battlefield, quoted generic without/with the Statue)
    let cases: [(&str, &str, bool, &[&str], i64); 2] = [
        (FLAME_JAB, "Flame Jab", true, &["Mountain"], 0),
        (
            MARDU_SCOUT,
            "Mardu Scout",
            false,
            &["Mountain", "Forest"],
            1,
        ),
    ];
    for (record, name, graveyard, lands, generic) in cases {
        for statue in [false, true] {
            let zone = if graveyard {
                Zone::Graveyard { owner: PlayerId(0) }
            } else {
                Zone::Hand { owner: PlayerId(0) }
            };
            let mut fixture = board(&[(record, None), (GOD_PHARAOHS_STATUE, None)])
                .card(name, 0, 0, zone)
                // A land card to discard; the policy may play another first.
                .hand(0, "Plains")
                .hand(0, "Plains");
            for land in lands {
                fixture = fixture.battlefield(0, land);
            }
            for _ in 0..5 {
                fixture = fixture.graveyard(0, "Swamp");
            }
            if statue {
                fixture = fixture.battlefield(1, "God-Pharaoh's Statue");
            }
            let mut g = Game::new(fixture.libraries("Island", 4).prepare());
            let catalog = g.prepared.catalog.clone();
            let mut strategy = Strategy::new(&catalog, Policy::Develop, [0; 4]);
            let pass = Candidate::Action {
                action: Action::Pass,
            };
            let (answer, d) = loop {
                let request = g.req();
                let o = g.observe_seat(0);
                let d = o.decision.clone().unwrap();
                assert_eq!(d.reason, Reason::Priority);
                let answer = strategy.choose_with_game(&o, &g).unwrap();
                let land = |a: &Answer| {
                    matches!(a, Answer::Pick { picks } if matches!(
                        d.candidate(picks[0][0]),
                        Ok(Candidate::Action { action: Action::PlayLand { .. } })
                    ))
                };
                if land(&answer) {
                    g.reply(&request, answer);
                    continue;
                }
                // An observation alone plans none of these casts.
                let mut blind = Strategy::new(&catalog, Policy::Develop, [0; 4]);
                let guess = blind.choose(&o).unwrap();
                assert!(
                    land(&guess) || guess == d.pick_one(&pass).unwrap(),
                    "{name}: {guess:?}"
                );
                break (answer, d);
            };
            let cast = d
                .candidates
                .iter()
                .find(|c| {
                    matches!(
                        c,
                        Candidate::Action {
                            action: Action::Cast { .. }
                        }
                    )
                })
                .unwrap()
                .clone();
            let Candidate::Action {
                action: Action::Cast { card },
            } = &cast
            else {
                unreachable!()
            };
            let quote = if graveyard {
                g.quote_cast_cost(PlayerId(0), card, None).unwrap()
            } else {
                g.quote_alternative_cast_cost(PlayerId(0), card)
                    .unwrap()
                    .unwrap()
                    .1
            };
            let increase = if statue { 2 } else { 0 };
            assert_eq!(quote.generic, Quantity::from(generic + increase), "{name}");
            if statue {
                assert_eq!(answer, d.pick_one(&pass).unwrap(), "{name} with the Statue");
                continue;
            }
            assert_eq!(answer, d.pick_one(&cast).unwrap(), "{name}");
        }
    }
}
