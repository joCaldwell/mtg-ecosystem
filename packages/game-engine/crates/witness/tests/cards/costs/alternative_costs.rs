//! Alternative-cost and graveyard keywords from exact current-cut source on
//! private boards: evoke (CR 702.74a, 118.9, 601.2b/f-h), unearth (CR
//! 702.84a, 603.7, 614.1a), retired Encore (CR 702.141a), retrace (CR
//! 702.81a, 601.2h), dash (CR 702.109a) and escape (CR 702.138a). Every choice is checked for state validity and
//! an exact snapshot round trip; finished resolutions replay from their
//! journal.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const MULLDRIFTER: &str = record!("24d0f5e7-0d9e-4b76-900e-a7274e80312d");
const SHRIEKMAW: &str = record!("717bbb9d-0a5b-4979-a24b-9d54aac7657a");
const DREGSCAPE_ZOMBIE: &str = record!("be9d1346-4416-4ade-ae84-7a4121e0bd12");
const VITHIAN_STINGER: &str = record!("1c329131-bef2-41c6-823a-136c110ff0ad");
const GRIPTIDE: &str = record!("5a6bbc45-6cb8-40ff-9f7c-7b2c5713dd78");
const MENDING_TOUCH: &str = record!("e3172ac0-213c-4da4-8b7a-8f84bc237cde");
const GOD_PHARAOHS_STATUE: &str = record!("183954d2-7b40-4c7e-adfa-d80191ab5ad6");
const IMPULSIVE_PILFERER: &str = record!("7d9fc9e7-d80b-49c3-871c-ed25b3059ae8");
const FLAME_JAB: &str = record!("05eccdee-84f8-42d5-b79c-36d081656915");
const KOLAGHAN_STORMS_FURY: &str = record!("f6e160c1-b29f-4f3d-ab55-43ffe3ab4acf");
const KOLAGHAN_SKIRMISHER: &str = record!("ade4ffa5-6609-44eb-8f1a-45e7203d90e3");
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
const MARDU_SCOUT: &str = record!("c18ab011-c5e0-4174-b623-d89e4d745ce6");
const GLIMPSE_OF_FREEDOM: &str = record!("02d78e76-8151-4851-bb4e-e0a1fa98756f");

fn evoke_candidate(d: &Decision<Rules>) -> bool {
    matches!(
        d.candidates.as_slice(),
        [Candidate::AdditionalCost { id, mana }]
            if id == mtg_contracts::EVOKE_COST && mana.generic == Quantity::from(2)
    )
}

/// Pass priority and order triggers as offered until the stack is empty,
/// then check state and prove replay from the journal.
fn resolve_all(g: &mut Game) {
    for _ in 0..48 {
        let d = Driver::request(g, u64::MAX);
        if d.reason == Reason::Priority && g.state.rules.stack.is_empty() {
            checked(g);
            assert_recoverable((&*g).into());
            return;
        }
        let answer = match &d.reason {
            Reason::Priority => d
                .pick_one(&Candidate::Action {
                    action: Action::Pass,
                })
                .unwrap(),
            Reason::OrderTriggers => {
                checked(g);
                Answer::Order {
                    order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
                }
            }
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("the stack never emptied");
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
        let mut fixture = board(&[(MULLDRIFTER, Some(Tiers::EXECUTES))]).permanent_or_hand(
            "Mulldrifter",
            0,
            0,
            true,
        );
        for _ in 0..lands {
            fixture = fixture.permanent_or_hand("Island", 0, 0, false);
        }
        let mut g = Game::with_trace(
            fixture.libraries("Island", 4).prepare(),
            TraceMode::Detailed,
        );
        let definition = g.definition(CardId(0)).unwrap();
        assert_eq!(
            definition.characteristics.mana_cost.generic,
            Quantity::from(4)
        );
        Driver::cast(&mut g, CardId(0));
        let d = expect(&mut g, 0, Reason::AdditionalCosts);
        assert!(evoke_candidate(&d), "{d:?}");
        let picks = if evoke { vec![0] } else { vec![] };
        g.respond(d.player, d.id, Answer::Pick { picks: vec![picks] })
            .unwrap();
        Driver::request(&mut g, u64::MAX);
        checked(&g);
        let cost = g.state.rules.stack.last().unwrap().total_cost.clone();
        assert_eq!(
            cost.generic,
            Quantity::from(if evoke { 2 } else { 4 }),
            "evoke replaces the mana cost"
        );
        let paid: Vec<u32> = (1..=lands).collect();
        Driver::pay(&mut g, &paid);
        if !evoke && lands < 5 {
            expect(&mut g, 0, Reason::Priority);
            assert!(g.state.rules.stack.is_empty());
            assert_eq!(zone(&g, 0), Some(Zone::Hand { owner: PlayerId(0) }));
            continue;
        }
        let drifter = g.state.rules.stack.last().unwrap().source;
        resolve_all(&mut g);
        let owner = PlayerId(0);
        assert_eq!(hand_size(&g, 0), 2, "the draw resolves either way");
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

/// CR 603.4, 601.2, 702.74a: both trigger stages re-derive the
/// evidence from the exact movement and its committed payment.
fn rejects_forged_entry_history(game: &Game) {
    use mtg_core::{HistoryFact, HistoryId};

    game.validate_state().unwrap();
    let snapshot = game.snapshot().unwrap();
    for change in [
        "unknown cast",
        "other successor",
        "other source",
        "wrong caster",
        "unpaid",
        "missing link",
        "reanimation",
        "other actual",
    ] {
        let mut forged: Snapshot = strict_read(&snapshot).unwrap();
        let rules = &mut forged.state.rules;
        let next_stack_id = rules.next_stack_id;
        let rows = &mut rules.history.records;
        let (movement, stack_id) = rows
            .iter()
            .enumerate()
            .find_map(|(index, row)| match row.fact {
                HistoryFact::Moved {
                    completed_cast: Some(id),
                    ..
                } => Some((index, id)),
                _ => None,
            })
            .unwrap();
        let cast = rows
            .iter()
            .position(|row| row.id == HistoryId::Cast(stack_id))
            .unwrap();
        match change {
            "other source" | "wrong caster" | "unpaid" => {
                let HistoryFact::Cast { cast: facts } = &mut rows[cast].fact else {
                    unreachable!();
                };
                assert_eq!(facts.paid_costs, [mtg_contracts::EVOKE_COST]);
                match change {
                    "other source" => facts.spell.object.as_mut().unwrap().incarnation += 1,
                    "wrong caster" => facts.spell.controller = PlayerId(1),
                    "unpaid" => facts.paid_costs.clear(),
                    _ => unreachable!(),
                }
            }
            "other actual" => {
                let HistoryId::Actual(id) = &mut rows[movement].id else {
                    unreachable!();
                };
                id.member += 1;
            }
            _ => {
                let HistoryFact::Moved {
                    from,
                    appearance,
                    completed_cast,
                    ..
                } = &mut rows[movement].fact
                else {
                    unreachable!();
                };
                match change {
                    "unknown cast" => *completed_cast = Some(StackId(next_stack_id)),
                    "other successor" => appearance.object.as_mut().unwrap().incarnation += 1,
                    "missing link" => *completed_cast = None,
                    "reanimation" => *from = Some(Zone::Graveyard { owner: PlayerId(0) }),
                    _ => unreachable!(),
                }
            }
        }
        forged.state_sha256 = digest(&forged.state).unwrap();
        let invalid = canonical(&forged).unwrap();
        assert!(
            Game::read_snapshot(game.prepared.as_ref().clone(), &invalid).is_err(),
            "accepted {change}"
        );
    }
}

/// The sacrifice trigger reads the same completed movement while pending
/// and on the stack, across restore.
#[test]
fn mulldrifter_evoke_reads_its_completed_movement_across_restore() {
    let mut fixture =
        board(&[(MULLDRIFTER, Some(Tiers::EXECUTES))]).permanent_or_hand("Mulldrifter", 0, 0, true);
    for _ in 0..3 {
        fixture = fixture.permanent_or_hand("Island", 0, 0, false);
    }
    let mut g = Game::with_trace(
        fixture.libraries("Island", 4).prepare(),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(0));
    let d = expect(&mut g, 0, Reason::AdditionalCosts);
    assert!(evoke_candidate(&d), "{d:?}");
    g.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: vec![vec![0]],
        },
    )
    .unwrap();
    Driver::request(&mut g, u64::MAX);
    Driver::pay(&mut g, &[1, 2, 3]);
    let order = loop {
        let d = Driver::request(&mut g, u64::MAX);
        if d.reason == Reason::OrderTriggers {
            break d;
        }
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        let pass = d
            .pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap();
        g.respond(d.player, d.id, pass).unwrap();
    };
    rejects_forged_entry_history(&g);
    // CR 603.4: the draw trigger has no condition, so it carries no
    // evidence either.
    let mut f = g.fork();
    let pending = &mut f.state.rules.pending_triggers;
    let evidence = pending.iter().find_map(|t| t.match_condition.clone());
    let draw = pending
        .iter_mut()
        .find(|t| t.match_condition.is_none())
        .unwrap();
    draw.match_condition = evidence;
    assert!(f.validate_state().is_err());
    let n = u32::try_from(order.candidates.len()).unwrap();
    g.respond(
        order.player,
        order.id,
        Answer::Order {
            order: (0..n).collect(),
        },
    )
    .unwrap();
    expect(&mut g, 0, Reason::Priority);
    rejects_forged_entry_history(&g);
    assert_recoverable((&g).into());
}

/// Shriekmaw: "When this creature enters, destroy target nonartifact,
/// nonblack creature. Evoke {1}{B}." The two entry triggers are ordered by
/// their controller: with the sacrifice resolving first, the destroy
/// trigger still resolves from the stack after its source has left (CR
/// 113.7a, 603.4) and its target dies.
#[test]
fn shriekmaw_evoked_destroys_its_target_after_being_sacrificed() {
    let mut g = Game::with_trace(
        board(&[(SHRIEKMAW, Some(Tiers::EXECUTES))])
            .permanent_or_hand("Shriekmaw", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .libraries("Island", 2)
            .prepare(),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(0));
    let d = expect(&mut g, 0, Reason::AdditionalCosts);
    g.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: vec![vec![0]],
        },
    )
    .unwrap();
    Driver::pay(&mut g, &[1, 2]);
    // The spell resolves; both entry triggers wait for ordering and the
    // destroy trigger's target.
    let mut ordered = false;
    for _ in 0..32 {
        let d = Driver::request(&mut g, u64::MAX);
        if d.reason == Reason::Priority && g.state.rules.stack.is_empty() && ordered {
            break;
        }
        let answer = match &d.reason {
            Reason::Priority => d
                .pick_one(&Candidate::Action {
                    action: Action::Pass,
                })
                .unwrap(),
            Reason::OrderTriggers => {
                checked(&g);
                ordered = true;
                Answer::Order {
                    order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
                }
            }
            _ => {
                let bears = Driver::object(&g, 3);
                d.pick_one(&Candidate::Object { object: bears })
                    .unwrap_or_else(|_| panic!("unexpected decision {d:?}"))
            }
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    assert!(ordered, "both entry triggers were ordered");
    checked(&g);
    assert_recoverable((&g).into());
    assert_eq!(zone(&g, 0), Some(Zone::Graveyard { owner: PlayerId(0) }));
    assert_eq!(zone(&g, 3), Some(Zone::Graveyard { owner: PlayerId(1) }));
}

/// Pass priority (attacking with `attackers`) until `stop`, ordering
/// triggers as offered; other decisions fail the test.
fn advance(
    g: &mut Game,
    attackers: &[ObjectId],
    stop: impl Fn(&Game, &Decision<Rules>) -> bool,
) -> Decision<Rules> {
    let d = advance_unchecked(g, attackers, stop);
    checked(g);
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
        let d = Driver::request(g, u64::MAX);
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
        g.respond(d.player, d.id, answer).unwrap();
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
            .card(
                "Dregscape Zombie",
                0,
                0,
                Zone::Graveyard { owner: PlayerId(0) },
            )
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Dregscape Zombie", 0, 0, true);
        if bolted {
            fixture = fixture
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false);
        }
        let mut g = Game::with_trace(
            fixture.libraries("Island", 4).prepare(),
            TraceMode::Detailed,
        );
        let unearth = |g: &Game, card| Action::ActivateAbility {
            object: Driver::object(g, card),
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        };
        let (from_graveyard, from_hand) = (unearth(&g, 0), unearth(&g, 2));
        let offered = actions(&mut g);
        assert!(offered.contains(&from_graveyard));
        assert!(
            !offered.contains(&from_hand),
            "a hand card offers no unearth"
        );
        Driver::action(&mut g, from_graveyard);
        checked(&g);
        Driver::pay(&mut g, &[1]);
        assert_eq!(
            zone(&g, 0),
            Some(Zone::Graveyard { owner: PlayerId(0) }),
            "the card stays until the ability resolves"
        );
        resolve_all(&mut g);
        let zombie = Driver::object(&g, 0);
        assert_eq!(g.zone(zombie), Some(Zone::Battlefield));
        let exile = Zone::Exile;
        if bolted {
            g.actual_journal = Some(Box::default());
            Driver::cast(&mut g, CardId(3));
            Driver::pick_object(&mut g, zombie);
            Driver::pay(&mut g, &[4]);
            resolve_all(&mut g);
            assert_eq!(zone(&g, 0), Some(exile), "exiled instead of dying");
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
            g.respond(d.player, d.id, d.attack(vec![(zombie, PlayerId(1))]))
                .unwrap();
        }
        // The delayed trigger resolves at the next end step.
        advance(&mut g, &[], |g, d| {
            d.reason == Reason::Priority
                && g.state.rules.turn.step == TurnStep::End
                && g.state.rules.stack.is_empty()
                && g.state.rules.turn.number == 1
                && zone(g, 0) == Some(Zone::Exile)
        });
        checked(&g);
        assert_recoverable((&g).into());
        assert_eq!(zone(&g, 0), Some(exile));
        if !bolted {
            assert_eq!(life(&g, 1), plus(&Quantity::from(40), -2), "it attacked");
        }
    }
}

/// Vithian Stinger can pay its tap cost on the turn its graveyard
/// ability returns it (CR 302.6, 702.84a). Its captured end-step body
/// still exiles that same incarnation after the tap ability resolves.
#[test]
fn vithian_stinger_can_tap_immediately_after_its_graveyard_move() {
    let mut g = Game::with_trace(
        board(&[(VITHIAN_STINGER, Some(Tiers::EXECUTES))])
            .card(
                "Vithian Stinger",
                0,
                0,
                Zone::Graveyard { owner: PlayerId(0) },
            )
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .libraries("Island", 4)
            .prepare(),
        TraceMode::Detailed,
    );
    let previous = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: previous,
            ability: ActivatedAbilityIdentity::Printed { index: 1 },
        },
    );
    Driver::pay(&mut g, &[1, 2]);
    resolve_all(&mut g);
    let stinger = Driver::object(&g, 0);
    assert_ne!(stinger, previous);
    assert_eq!(g.zone(stinger), Some(Zone::Battlefield));
    checked(&g);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: stinger,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let decision = Driver::request(&mut g, u64::MAX);
    let target = decision
        .pick_one(&Candidate::Player {
            player: PlayerId(1),
        })
        .unwrap();
    g.respond(decision.player, decision.id, target).unwrap();
    resolve_all(&mut g);
    advance(&mut g, &[], |g, decision| {
        decision.reason == Reason::Priority
            && g.state.rules.turn.step == TurnStep::End
            && zone(g, 0) == Some(Zone::Exile)
    });
    checked(&g);
    assert_recoverable((&g).into());
}

/// Griptide: "Put target creature on top of its owner's library." An
/// opponent's Griptide on an unearthed creature is replaced by unearth's
/// exile (CR 614.1a, 702.84a): the card ends only in exile, never also on
/// top of the library, and the state restores exactly.
#[test]
fn unearthed_creature_put_on_top_of_its_library_is_exiled_instead() {
    let mut g = Game::with_trace(
        board(&[(DREGSCAPE_ZOMBIE, Some(Tiers::EXECUTES)), (GRIPTIDE, None)])
            .card(
                "Dregscape Zombie",
                0,
                0,
                Zone::Graveyard { owner: PlayerId(0) },
            )
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Griptide", 1, 1, true)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false)
            .libraries("Island", 4)
            .prepare(),
        TraceMode::Detailed,
    );
    let unearth = Action::ActivateAbility {
        object: Driver::object(&g, 0),
        ability: ActivatedAbilityIdentity::Printed { index: 0 },
    };
    Driver::action(&mut g, unearth);
    Driver::pay(&mut g, &[1]);
    resolve_all(&mut g);
    let zombie = Driver::object(&g, 0);
    assert_eq!(g.zone(zombie), Some(Zone::Battlefield));
    let library_before = g.state.rules.libraries[&PlayerId(0)].clone();
    g.actual_journal = Some(Box::default());
    // Seat 0 passes; seat 1 casts Griptide at the unearthed Zombie.
    let d = expect(&mut g, 0, Reason::Priority);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Action {
            action: Action::Pass,
        })
        .unwrap(),
    )
    .unwrap();
    Driver::cast(&mut g, CardId(2));
    Driver::pick_object(&mut g, zombie);
    Driver::pay(&mut g, &[3, 4, 5, 6]);
    resolve_all(&mut g);
    assert_eq!(zone(&g, 0), Some(Zone::Exile));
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
    checked(&g);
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

#[test]
fn regeneration_replaces_destruction_before_unearth_redirects_the_move() {
    let owner = PlayerId(0);
    for regenerate in [false, true] {
        let mut g = Game::with_trace(
            board(&[
                (DREGSCAPE_ZOMBIE, Some(Tiers::EXECUTES)),
                (MENDING_TOUCH, None),
            ])
            .card("Dregscape Zombie", 0, 0, Zone::Graveyard { owner })
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Mending Touch", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Murder", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .libraries("Island", 4)
            .prepare(),
            TraceMode::Detailed,
        );
        let grave = Driver::object(&g, 0);
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: grave,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        Driver::pay(&mut g, &[1]);
        resolve_all(&mut g);
        let zombie = Driver::object(&g, 0);
        if regenerate {
            Driver::cast(&mut g, CardId(2));
            Driver::pick_object(&mut g, zombie);
            Driver::pay(&mut g, &[3]);
            resolve_all(&mut g);
        }
        g.actual_journal = Some(Box::default());
        Driver::cast(&mut g, CardId(4));
        Driver::pick_object(&mut g, zombie);
        Driver::pay(&mut g, &[5, 6, 7]);
        resolve_all(&mut g);
        if regenerate {
            assert_eq!(g.zone(zombie), Some(Zone::Battlefield));
            assert!(g.current(zombie).unwrap().tapped);
            assert!(
                !g.actual_journal
                    .as_ref()
                    .unwrap()
                    .actuals
                    .iter()
                    .any(|actual| {
                        actual
                            .zone_change()
                            .is_some_and(|movement| movement.previous == zombie)
                    })
            );
        } else {
            assert_redirect(
                &mut g,
                zombie,
                Zone::Graveyard { owner },
                MoveReplacementKey::Static {
                    source: zombie,
                    ability: 0,
                },
            );
        }
        assert_recoverable((&g).into());
    }
}

/// God-Pharaoh's Statue: "Spells your opponents cast cost {2} more to
/// cast." The engine quote of Mulldrifter's evoke includes the increase
/// (CR 601.2f), so with three Islands the simulator evokes without the
/// Statue and does not cast with it; an observation alone plans no evoke.
#[test]
fn simulator_plans_evoke_only_from_the_engine_quote() {
    use mtg_sim::policy::{Policy, Strategy};
    for statue in [false, true] {
        let mut fixture = board(&[(MULLDRIFTER, None), (GOD_PHARAOHS_STATUE, None)])
            .permanent_or_hand("Mulldrifter", 0, 0, true);
        for _ in 0..3 {
            fixture = fixture.permanent_or_hand("Island", 0, 0, false);
        }
        if statue {
            fixture = fixture.permanent_or_hand("God-Pharaoh's Statue", 1, 1, false);
        }
        let mut g = Game::new(fixture.libraries("Island", 4).prepare());
        Driver::request(&mut g, u64::MAX);
        let o = observation(&g, 0);
        let d = o.decision.clone().unwrap();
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
        let (identity, quote) = g
            .quote_alternative_cast_cost(o.view.viewer, card)
            .unwrap()
            .unwrap();
        assert_eq!(identity, mtg_contracts::EVOKE_COST);
        assert_eq!(quote.generic, Quantity::from(if statue { 4 } else { 2 }));
        assert_eq!(quote.colored, [Color::U]);
        let pass = Candidate::Action {
            action: Action::Pass,
        };
        let catalog = g.prepared.catalog.clone();
        // Without the engine there is no quote, so no evoke is planned.
        let mut blind = Strategy::new(&catalog, Policy::Develop, [0; 4]);
        assert_eq!(blind.choose(&o).unwrap(), d.pick_one(&pass).unwrap());
        let mut strategy = Strategy::new(&catalog, Policy::Develop, [0; 4]);
        let answer = strategy.choose_with_game(&o, &g).unwrap();
        if statue {
            assert_eq!(answer, d.pick_one(&pass).unwrap());
            continue;
        }
        assert_eq!(answer, d.pick_one(&cast).unwrap());
        Driver::cast(&mut g, CardId(0));
        Driver::request(&mut g, u64::MAX);
        let o = observation(&g, 0);
        let d = o.decision.clone().unwrap();
        assert_eq!(d.reason, Reason::AdditionalCosts);
        assert_eq!(
            strategy.choose_with_game(&o, &g).unwrap(),
            Answer::Pick {
                picks: vec![vec![0]]
            },
            "the planned cast announces evoke"
        );
    }
}

/// A synthetic combination on the archived evoke witness verifies both the
/// simulator's alternative quote and the engine's payment against that lock.
#[test]
fn evoke_combines_with_locked_keyword_payments() {
    use mtg_sim::policy::{Policy, Strategy};

    for (delve, convoke, improvise, resource) in [
        (true, false, false, "Forest"),
        (false, true, false, "Grizzly Bears"),
        (false, false, true, "Darksteel Relic"),
    ] {
        let mtg_compiler::CompileResult::Lowered { mut definition } =
            mtg_witness::compile_pinned(MULLDRIFTER)
        else {
            panic!("invalid archived Mulldrifter");
        };
        definition.delve = delve;
        definition.convoke = convoke;
        definition.improvise = improvise;
        let mut catalog = FixtureCatalog::Witness.get().clone();
        catalog.definitions.push(*definition);
        catalog
            .definitions
            .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
        let zone = if delve {
            Zone::Graveyard { owner: PlayerId(0) }
        } else {
            Zone::Battlefield
        };
        let mut game = Game::new(
            Board::new(catalog, "evoke-keyword-payment")
                .step(TurnStep::PrecombatMain)
                .permanent_or_hand("Mulldrifter", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .card(resource, 0, 0, zone)
                .card(resource, 0, 0, zone)
                .libraries("Island", 4)
                .prepare(),
        );
        let catalog = game.prepared.catalog.clone();
        let mut strategy = Strategy::new(&catalog, Policy::Develop, [0; 4]);
        for _ in 0..8 {
            let decision = Driver::request(&mut game, u64::MAX);
            if decision.reason == Reason::Priority && !game.state.rules.stack.is_empty() {
                break;
            }
            let answer = strategy
                .choose_with_game(&observation(&game, 0), &game)
                .unwrap();
            game.respond(decision.player, decision.id, answer).unwrap();
        }
        let spell = game
            .state
            .rules
            .stack
            .last()
            .expect("simulator cast Mulldrifter");
        assert_eq!(spell.total_cost.generic, 2.into());
        assert_eq!(spell.total_cost.colored, [Color::U]);
        assert_eq!(spell.paid.as_ref(), Some(&spell.total_cost));
        for id in [2, 3] {
            let object = &game.state.rules.objects[&CardId(id)];
            if delve {
                assert_eq!(object.zone, Zone::Exile);
            } else {
                assert!(object.tapped);
            }
        }
        checked(&game);
    }
}

/// Flame Jab: "Flame Jab deals 1 damage to any target. Retrace." Without a
/// land card in hand the graveyard card offers no cast. With one, the cast
/// pays {R} and then discards a land card (a nonland card is not offered),
/// and the resolved spell returns to its owner's graveyard rather than
/// exile, so it can be retraced again (CR 702.81a, 601.2h).
#[test]
fn flame_jab_retraces_from_the_graveyard_by_discarding_a_land() {
    let game = |land: bool| {
        Game::with_trace(
            board(&[(FLAME_JAB, Some(Tiers::EXECUTES))])
                .card("Flame Jab", 0, 0, Zone::Graveyard { owner: PlayerId(0) })
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand(if land { "Forest" } else { "Lightning Bolt" }, 0, 0, true)
                .libraries("Island", 4)
                .prepare(),
            TraceMode::Detailed,
        )
    };
    let retrace = |g: &Game| Action::Cast {
        card: Driver::object(g, 0),
    };
    let mut g = game(false);
    let offered = actions(&mut g);
    assert!(!offered.contains(&retrace(&g)), "no land card to discard");
    let mut g = game(true);
    let offered = actions(&mut g);
    assert!(offered.contains(&retrace(&g)));
    let forest = Driver::object(&g, 3);
    let cast = retrace(&g);
    Driver::action(&mut g, cast);
    let d = Driver::request(&mut g, u64::MAX);
    let target = d
        .pick_one(&Candidate::Player {
            player: PlayerId(1),
        })
        .unwrap();
    g.respond(d.player, d.id, target).unwrap();
    Driver::pay(&mut g, &[1]);
    let d = expect(
        &mut g,
        0,
        Reason::ChosenObjectCost {
            action: mtg_contracts::ChosenCostAction::Discard,
        },
    );
    assert_eq!(
        d.candidates,
        vec![Candidate::Object { object: forest }],
        "only the land card can pay retrace"
    );
    checked(&g);
    g.respond(d.player, d.id, d.pick_one(&d.candidates[0]).unwrap())
        .unwrap();
    resolve_all(&mut g);
    assert_eq!(zone(&g, 3), Some(Zone::Graveyard { owner: PlayerId(0) }));
    assert_eq!(life(&g, 1), plus(&Quantity::from(40), -1));
    assert_eq!(
        zone(&g, 0),
        Some(Zone::Graveyard { owner: PlayerId(0) }),
        "a retraced spell is not exiled"
    );
    assert_eq!(zone(&g, 2), Some(Zone::Hand { owner: PlayerId(0) }));
}

/// Mardu Scout: "Dash {1}{R}." Announcing dash replaces {R}{R} with {1}{R}
/// (CR 118.9); the permanent it becomes has haste, attacks the turn it
/// arrives, and the delayed trigger returns it to its owner's hand at the
/// next end step (CR 702.109a, 603.7). Declining pays {R}{R}: the Scout has
/// no haste, is not offered as an attacker and stays on the battlefield.
#[test]
fn mardu_scout_dash_gives_haste_and_returns_it_at_end_step() {
    for dash in [true, false] {
        let mut g = Game::with_trace(
            board(&[(MARDU_SCOUT, Some(Tiers::EXECUTES))])
                .permanent_or_hand("Mardu Scout", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand(if dash { "Forest" } else { "Mountain" }, 0, 0, false)
                .libraries("Island", 4)
                .prepare(),
            TraceMode::Detailed,
        );
        Driver::cast(&mut g, CardId(0));
        let d = expect(&mut g, 0, Reason::AdditionalCosts);
        assert!(
            matches!(d.candidates.as_slice(), [Candidate::AdditionalCost { id, mana }]
                if id == mtg_contracts::DASH_COST && mana.generic == Quantity::from(1)),
            "{d:?}"
        );
        let picks = if dash { vec![0] } else { vec![] };
        g.respond(d.player, d.id, Answer::Pick { picks: vec![picks] })
            .unwrap();
        Driver::request(&mut g, u64::MAX);
        checked(&g);
        Driver::pay(&mut g, &[1, 2]);
        resolve_all(&mut g);
        let scout = Driver::object(&g, 0);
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
        g.respond(d.player, d.id, d.attack(attack)).unwrap();
        advance(&mut g, &[], |g, d| {
            d.reason == Reason::Priority
                && g.state.rules.turn.step == TurnStep::End
                && g.state.rules.stack.is_empty()
                && (!dash || zone(g, 0) == Some(Zone::Hand { owner: PlayerId(0) }))
        });
        checked(&g);
        assert_recoverable((&g).into());
        if dash {
            assert_eq!(
                life(&g, 1),
                plus(&Quantity::from(40), -3),
                "the 3/1 attacked"
            );
            assert_eq!(zone(&g, 0), Some(Zone::Hand { owner: PlayerId(0) }));
        } else {
            assert_eq!(life(&g, 1), Quantity::from(40));
            assert_eq!(g.zone(scout), Some(Zone::Battlefield), "it stays");
        }
    }
}

/// Kolaghan Skirmisher's paid Dash captures its battlefield incarnation.
/// Cloudshift returns the same physical card as a new object (CR 400.7,
/// 603.7c). The new object loses haste and stays on the battlefield.
#[test]
fn dash_leaves_a_new_incarnation_on_the_battlefield() {
    let mut g = Game::with_trace(
        board(&[
            (KOLAGHAN_SKIRMISHER, Some(Tiers::EXECUTES)),
            (CLOUDSHIFT, None),
            (MARDU_SCOUT, Some(Tiers::EXECUTES)),
        ])
        .permanent_or_hand("Kolaghan Skirmisher", 0, 0, true)
        .permanent_or_hand("Cloudshift", 0, 0, true)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Mardu Scout", 0, 0, false)
        .libraries("Island", 4)
        .prepare(),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(0));
    let d = expect(&mut g, 0, Reason::AdditionalCosts);
    assert!(
        matches!(d.candidates.as_slice(), [Candidate::AdditionalCost { id, mana }]
        if id == mtg_contracts::DASH_COST && mana.generic == Quantity::from(2))
    );
    g.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: vec![vec![0]],
        },
    )
    .unwrap();
    Driver::request(&mut g, u64::MAX);
    Driver::pay(&mut g, &[2, 3, 4]);
    resolve_all(&mut g);

    let captured = Driver::object(&g, 0);
    Driver::cast(&mut g, CardId(1));
    let d = Driver::request(&mut g, u64::MAX);
    g.respond(d.player, d.id, d.targets(vec![captured]))
        .unwrap();
    Driver::pay(&mut g, &[5]);
    resolve_all(&mut g);
    let successor = Driver::object(&g, 0);
    assert_eq!(successor.incarnation, captured.incarnation + 2);

    let scout = Driver::object(&g, 6);
    let d = advance(&mut g, &[], |_, d| d.reason == Reason::Attackers);
    assert!(
        d.candidates.contains(&Candidate::Object { object: scout }),
        "the Scout can attack"
    );
    assert!(
        !d.candidates
            .contains(&Candidate::Object { object: successor }),
        "the blinked Skirmisher lost haste"
    );
    g.respond(d.player, d.id, d.attack(vec![])).unwrap();
    advance(&mut g, &[], |g, _| {
        g.state.rules.turn.step == TurnStep::End && !g.state.rules.stack.is_empty()
    });
    checked(&g);
    resolve_all(&mut g);
    assert_eq!(g.zone(successor), Some(Zone::Battlefield));
    assert_eq!(g.zone(captured), None);
    assert_recoverable((&g).into());
}

/// CR 903.9b: a dashed commander going to its owner's hand uses the
/// ordinary replacement choice, even though a delayed trigger moves it.
#[test]
fn dash_return_respects_the_commander_replacement_choice() {
    for choose_command_zone in [false, true] {
        let mut g = Game::with_trace(
            board(&[(KOLAGHAN_STORMS_FURY, Some(Tiers::EXECUTES))])
                .permanent_or_hand("Kolaghan, the Storm's Fury", 0, 0, true)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .commander(CardId(0))
                .libraries("Island", 4)
                .prepare(),
            TraceMode::Detailed,
        );
        Driver::cast(&mut g, CardId(0));
        let d = expect(&mut g, 0, Reason::AdditionalCosts);
        g.respond(
            d.player,
            d.id,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        )
        .unwrap();
        Driver::request(&mut g, u64::MAX);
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
        g.respond(d.player, d.id, answer).unwrap();
        resolve_all(&mut g);
        let expected = if choose_command_zone {
            Zone::Command { owner }
        } else {
            Zone::Hand { owner }
        };
        assert_eq!(zone(&g, 0), Some(expected));
    }
}

/// Glimpse of Freedom's "Exile five other cards from your graveyard" is an
/// "other" on a spell, which excludes no permanent (CR 201.5), so the block
/// account declines it and the card rejects whole.
#[test]
fn glimpse_of_freedom_rejects_its_escape_other_cards() {
    crate::account_rejects(GLIMPSE_OF_FREEDOM, "account:other:context");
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
                .permanent_or_hand("Plains", 0, 0, true)
                .permanent_or_hand("Plains", 0, 0, true);
            for land in lands {
                fixture = fixture.permanent_or_hand(land, 0, 0, false);
            }
            for _ in 0..5 {
                fixture = fixture.card("Swamp", 0, 0, Zone::Graveyard { owner: PlayerId(0) });
            }
            if statue {
                fixture = fixture.permanent_or_hand("God-Pharaoh's Statue", 1, 1, false);
            }
            let mut g = Game::new(fixture.libraries("Island", 4).prepare());
            let catalog = g.prepared.catalog.clone();
            let mut strategy = Strategy::new(&catalog, Policy::Develop, [0; 4]);
            let pass = Candidate::Action {
                action: Action::Pass,
            };
            let (answer, d) = loop {
                let request = Driver::request(&mut g, u64::MAX);
                let o = observation(&g, 0);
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
                    g.respond(request.player, request.id, answer).unwrap();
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

/// Mardu Scout dashed and then phased out before the next end step: a
/// phased-out permanent is treated as though it does not exist, so the dash
/// trigger does not return it, and it stays phased out on the battlefield
/// (CR 702.26b, 702.109a). Phasing is a private fixture action.
#[test]
fn dash_does_not_return_a_phased_out_permanent() {
    let mut g = Game::with_trace(
        board(&[(MARDU_SCOUT, Some(Tiers::EXECUTES))])
            .permanent_or_hand("Mardu Scout", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .libraries("Island", 4)
            .prepare(),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(0));
    let d = expect(&mut g, 0, Reason::AdditionalCosts);
    g.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: vec![vec![0]],
        },
    )
    .unwrap();
    Driver::pay(&mut g, &[1, 2]);
    resolve_all(&mut g);
    let scout = Driver::object(&g, 0);
    g.phase_out_permanents(phasing::PhaseSelection::Target(scout))
        .unwrap();
    let triggered = std::cell::Cell::new(false);
    advance_unchecked(&mut g, &[], |g, d| {
        if g.state.rules.turn.step == TurnStep::End && !g.state.rules.stack.is_empty() {
            triggered.set(true);
        }
        d.reason == Reason::Priority && triggered.get() && g.state.rules.stack.is_empty()
    });
    // A private phasing action does not replay; validate only.
    g.validate_state().unwrap();
    assert_eq!(g.zone(scout), Some(Zone::Battlefield), "not returned");
    assert!(g.current(scout).unwrap().phased_out.is_some());

    let phased_turn = g.state.rules.turn.number;
    advance_unchecked(&mut g, &[], |g, d| {
        d.reason == Reason::Priority
            && g.state.rules.turn_owner == PlayerId(0)
            && g.state.rules.turn.number > phased_turn
    });
    assert_eq!(Driver::object(&g, 0), scout);
    assert!(g.current(scout).unwrap().phased_out.is_none());
    g.validate_state().unwrap();
}

#[test]
fn retired_encore_rejects_at_the_printed_block() {
    let result = mtg_witness::compile_pinned(IMPULSIVE_PILFERER);
    assert!(
        matches!(&result, mtg_compiler::CompileResult::Unsupported { path, reason }
            if path.contains(".lines[") && reason == "keyword:encore"),
        "{result:?}"
    );
}
