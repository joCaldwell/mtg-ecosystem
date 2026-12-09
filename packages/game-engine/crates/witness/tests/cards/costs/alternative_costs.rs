//! Alternative-cost and graveyard keywords from exact current-cut source on
//! private boards: evoke (CR 702.74a, 118.9, 601.2b/f-h), unearth (CR
//! 702.84a, 603.7, 614.1a), retired Encore (CR 702.141a), retrace (CR
//! 702.81a, 601.2h), dash (CR 702.109a) and escape (CR 702.138a). Every choice is checked for state validity and
//! an exact snapshot round trip; finished resolutions replay from their
//! journal.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_witness::{check, exec, setup};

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

/// Mulldrifter: "When this creature enters, draw two cards. Evoke {2}{U}."
/// Announcing evoke replaces the mana cost (CR 118.9) but not the mana
/// value; on entry both the draw and the evoke sacrifice trigger, and the
/// creature ends in its owner's graveyard after its controller draws two.
/// Declining pays {4}{U}: only the draw triggers, the evoke check fails at
/// match (CR 603.4), and the creature stays. Declining without the mana
/// for the full cost reverses the cast (CR 601.2h).
#[test]
fn mulldrifter_evoke_replaces_its_cost_and_sacrifices_it_on_entry() {
    for (evoke, lands, payment) in [
        (true, 3, "add_cost 0; req; restore; pay 1,2,3"),
        (false, 5, "add_cost -; req; restore; pay 1,2,3,4,5"),
        (false, 3, "add_cost -; req; restore; pay 1,2,3"),
    ] {
        let mut g = setup(
            &[MULLDRIFTER],
            &format!("0H Mulldrifter; 0B Island*{lands}"),
        );
        let definition = g.definition(CardId(0)).unwrap();
        assert_eq!(
            definition.characteristics.mana_cost.generic,
            Quantity::from(4)
        );
        exec(&mut g, "cast 0");
        let d = g.expect_decision(0, Reason::AdditionalCosts);
        assert!(evoke_candidate(&d), "{d:?}");
        let (announce, pay) = payment.rsplit_once("; ").unwrap();
        exec(&mut g, announce);
        let cost = g.state.rules.stack.last().unwrap().total_cost.clone();
        assert_eq!(
            cost.generic,
            Quantity::from(if evoke { 2 } else { 4 }),
            "evoke replaces the mana cost"
        );
        exec(&mut g, pay);
        if !evoke && lands < 5 {
            g.expect_decision(0, Reason::Priority);
            check(&g, "stack=0; zone 0=H0");
            continue;
        }
        let drifter = g.state.rules.stack.last().unwrap().source;
        exec(&mut g, "settle_order");
        check(
            &g,
            if evoke {
                "hand 0=2; zone 0=G0"
            } else {
                "hand 0=2; zone 0=B"
            },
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
        let response = if bolted {
            "; 0H Lightning Bolt; 0B Mountain"
        } else {
            ""
        };
        let mut g = setup(
            &[DREGSCAPE_ZOMBIE],
            &format!("0G Dregscape Zombie; 0B Swamp; 0H Dregscape Zombie{response}"),
        );
        check(&g, "can_act 0=y; can_act 2=n");
        exec(&mut g, "act 0; restore; pay 1");
        check(&g, "zone 0=G0");
        exec(&mut g, "settle_order");
        check(&g, "zone 0=B");
        let zombie = g.obj(0);
        if bolted {
            g.actual_journal = Some(Box::default());
            exec(&mut g, "cast 3; t 0; pay 4; settle_order");
            check(&g, "zone 0=E");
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
        check(
            &g,
            if bolted {
                "zone 0=E"
            } else {
                "zone 0=E; life 1=38"
            },
        );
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
    for (raw, board, pay, ending) in [
        (
            TUNNEL_RATS,
            "0G Tunnel Rats; 0B Tunnel Rats; 0B Swamp*10",
            "act 0; pay 2,3,4,5,6; restore; act 0; pay 7,8,9,10,11; restore",
            "zone 0=B; tap 0=y",
        ),
        (
            FIREWING_PHOENIX,
            "0G Firewing Phoenix; 0B Firewing Phoenix; 0B Mountain*8",
            "act 0; pay 2,3,4,5; restore; act 0; pay 6,7,8,9; restore",
            "zone 0=H0",
        ),
    ] {
        let mut g = setup(&[raw], board);
        let before = g.obj(0);
        check(&g, "can_act 0=y; can_act 1=n");
        exec(&mut g, pay);
        check(&g, "stack=2");
        exec(&mut g, "settle_order");
        check(&g, ending);
        assert_eq!(g.obj(0).incarnation, before.incarnation + 1);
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
    for (raw, name, script, ending) in [
        (SQUEE, "Squee, Goblin Nabob", "", "zone 0=H0"),
        (BLOODGHAST, "Bloodghast", "land 2", "zone 0=B"),
    ] {
        let mut g = setup(
            &[raw],
            &format!("0G {name}; 0B {name}; 0H Swamp; libs Island*8"),
        );
        let before = g.obj(0);
        exec(&mut g, script);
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
        exec(&mut g, "settle_order");
        check(&g, ending);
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
    mtg_witness::lower_tiers(DREGSCAPE_ZOMBIE, Tiers::EXECUTES);
    let mut g = setup(
        &[DREGSCAPE_ZOMBIE, GRIPTIDE],
        "any; 0G Dregscape Zombie; 0B Swamp; 1H Griptide; 1B Island*4",
    );
    exec(&mut g, "act 0; pay 1; settle_order");
    let zombie = g.obj(0);
    check(&g, "zone 0=B");
    let library_before = g.state.rules.libraries[&PlayerId(0)].clone();
    g.actual_journal = Some(Box::default());
    g.expect_decision(0, Reason::Priority);
    exec(&mut g, "pass; cast 2; t 0; pay 3,4,5,6; settle_order");
    check(&g, "zone 0=E");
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
    let game = |fourth| {
        setup(
            &[FLAME_JAB],
            &format!("0G Flame Jab; 0B Mountain; 0H Lightning Bolt; 0H {fourth}"),
        )
    };
    check(&game("Lightning Bolt"), "can_cast 0=n");
    let mut g = game("Forest");
    check(&g, "can_cast 0=y");
    let forest = g.obj(3);
    exec(&mut g, "cast 0; t p1; pay 1");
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
    exec(&mut g, "pickc 3; settle_order");
    check(&g, "zone 0=G0; zone 2=H0; zone 3=G0; life 1=39");
}

/// Mardu Scout: "Dash {1}{R}." Announcing dash replaces {R}{R} with {1}{R}
/// (CR 118.9); the permanent it becomes has haste, attacks the turn it
/// arrives, and the delayed trigger returns it to its owner's hand at the
/// next end step (CR 702.109a, 603.7). Declining pays {R}{R}: the Scout has
/// no haste, is not offered as an attacker and stays on the battlefield.
#[test]
fn mardu_scout_dash_gives_haste_and_returns_it_at_end_step() {
    for dash in [true, false] {
        let land = if dash { "Forest" } else { "Mountain" };
        let mut g = setup(
            &[MARDU_SCOUT],
            &format!("0H Mardu Scout; 0B Mountain; 0B {land}"),
        );
        exec(&mut g, "cast 0");
        let d = g.expect_decision(0, Reason::AdditionalCosts);
        assert!(
            matches!(d.candidates.as_slice(), [Candidate::AdditionalCost { id, mana }]
                if id == mtg_contracts::DASH_COST && mana.generic == Quantity::from(1)),
            "{d:?}"
        );
        exec(&mut g, if dash { "add_cost 0" } else { "add_cost -" });
        exec(&mut g, "req; restore; pay 1,2; settle_order");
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
            check(&g, "zone 0=H0");
        } else {
            check(&g, "life 1=40");
            assert_eq!(g.zone(scout), Some(Zone::Battlefield), "it stays");
        }
    }
}

/// CR 903.9b: a dashed commander going to its owner's hand uses the
/// ordinary replacement choice, even though a delayed trigger moves it.
#[test]
fn dash_return_respects_the_commander_replacement_choice() {
    for choose_command_zone in [false, true] {
        let mut g = setup(
            &[KOLAGHAN_STORMS_FURY],
            "profile=r4-cost-witness; unstarted; 0H! Kolaghan, the Storm's Fury; 0B Swamp; 0B Mountain; \
     0B Forest*3; libs Island*4",
        );
        exec(&mut g, "cast 0");
        g.expect_decision(0, Reason::AdditionalCosts);
        exec(&mut g, "add_cost 0; req; pay 1,2,3,4,5; settle_order");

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
        let (flag, ending) = if choose_command_zone {
            ("flag cmd", "zone 0=C0")
        } else {
            ("flag dest", "zone 0=H0")
        };
        exec(&mut g, flag);
        exec(&mut g, "settle_order");
        check(&g, ending);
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
    for (raw, name, board, graveyard, generic) in [
        (
            FLAME_JAB,
            "Flame Jab",
            "0G Flame Jab; 0H Plains*2; 0B Mountain",
            true,
            0,
        ),
        (
            MARDU_SCOUT,
            "Mardu Scout",
            "0H Mardu Scout; 0H Plains*2; 0B Mountain; 0B Forest",
            false,
            1,
        ),
    ] {
        for statue in [false, true] {
            let tax = if statue {
                "; 1B God-Pharaoh's Statue"
            } else {
                ""
            };
            let mut g = setup(
                &[raw, GOD_PHARAOHS_STATUE],
                &format!("any; {board}; 0G Swamp*5{tax}"),
            );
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
