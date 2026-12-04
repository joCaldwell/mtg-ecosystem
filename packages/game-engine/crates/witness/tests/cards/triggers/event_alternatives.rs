//! current-cut witnesses for disjoint trigger alternatives and same-kind
//! departures (CR 119.9, 506.4, 509.1a, 509.3a, 603.2c, 603.6c, 603.10a,
//! 700.7).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const SAVVY_HUNTER: &str = record!("602132c2-8ee8-41f8-bfac-cb17d32203f5");
const VELA: &str = record!("185e34f0-60ae-4b07-94ac-96cef11b1604");
const BRANDYWINE_FARMER: &str = record!("0fea3406-e5c7-4d5c-9890-6f1bc04a7cb8");
const MACH_1: &str = record!("75810ce7-328c-4512-8e36-fd3badbd3997");
const ZULAPORT_CUTTHROAT: &str = record!("76b003e0-15af-4f22-bdf2-1ade5430964a");
const BLOOD_ARTIST: &str = record!("310f141c-7f37-4729-aed6-dd9c09db448d");
const FALKENRATH_NOBLE: &str = record!("3739b179-bc81-4737-8376-66a57e16b942");
const DREGSCAPE_ZOMBIE: &str = record!("be9d1346-4416-4ade-ae84-7a4121e0bd12");

fn tokens(g: &Game, seat: u8) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && o.controller == PlayerId(seat)
                && g.state.rules.tokens.contains_key(&o.id.card)
        })
        .count()
}

/// Triggers collected so far from `source`.
fn collected(g: &Game, source: ObjectId) -> usize {
    g.trace()
        .diagnostics()
        .filter(|e| matches!(e, Event::TriggerCollected { source: s, .. } if *s == Some(source)))
        .count()
}

/// Savvy Hunter: "Whenever this creature attacks or blocks, create a Food
/// token." One Hunter attacks and the other blocks it: each declaration
/// triggers its own Hunter once (CR 508.3a, 509.3a).
#[test]
fn event_alternatives_attack_or_block_trigger_once_each() {
    let mut g = Game::with_trace(
        prepare(
            board(&[SAVVY_HUNTER], TurnStep::BeginningCombat)
                .permanent_or_hand("Savvy Hunter", 0, 0, false)
                .permanent_or_hand("Savvy Hunter", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    let (attacker, blocker) = (Driver::object(&g, 0), Driver::object(&g, 1));
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0].condition.pattern(),
        EventPattern::AnyOf { first, second }
            if matches!(**first, EventPattern::Attacks { .. })
                && matches!(**second, EventPattern::Blocks { .. })
    ));
    for _ in 0..64 {
        let d = Driver::request(&mut g, u64::MAX);
        if tokens(&g, 1) == 1 {
            break;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(vec![(attacker, PlayerId(1))]),
            Reason::Blockers => {
                // The attack trigger resolved before blockers.
                assert_eq!(tokens(&g, 0), 1);
                d.block(vec![(blocker, attacker)])
            }
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
        if triggered(&g) {
            checked(&g);
        }
    }
    assert_eq!((tokens(&g, 0), tokens(&g, 1)), (1, 1));
    assert_eq!((collected(&g, attacker), collected(&g, blocker)), (1, 1));
    settle(&mut g);
    assert_recoverable((&g).into());
}

#[test]
fn event_alternatives_match_the_committed_destination_once() {
    use mtg_contracts::kir::{Atom, Pred};

    for unearth in [false, true] {
        let mut definitions = compiled(&[VELA, DREGSCAPE_ZOMBIE], false);
        let observer = &mut definitions[0];
        let creature = Pred(vec![Atom::Type {
            kind: CardKind::Creature,
        }]);
        let dies = EventPattern::Dies {
            object: creature.clone(),
        };
        let mut death_only = observer.triggered[0].clone();
        death_only.condition = TriggerCondition::on(dies.clone());
        observer.triggered[0].condition = TriggerCondition::on(EventPattern::AnyOf {
            first: Box::new(dies),
            second: Box::new(EventPattern::LeavesBattlefield {
                object: creature,
                without_dying: false,
            }),
        });
        observer.triggered.push(death_only);
        observer.source_labels = None;
        observer.capabilities = observer.requirements();
        let owner = PlayerId(0);
        let prepared = prepare(
            board_with(definitions, TurnStep::PrecombatMain)
                .permanent_or_hand("Vela the Night-Clad", 0, 0, false)
                .card(
                    "Dregscape Zombie",
                    0,
                    0,
                    if unearth {
                        Zone::Graveyard { owner }
                    } else {
                        Zone::Battlefield
                    },
                )
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false),
        );
        let mut game = Game::with_trace(prepared, TraceMode::Detailed);
        let observer = Driver::object(&game, 0);
        if unearth {
            let object = Driver::object(&game, 1);
            Driver::action(
                &mut game,
                Action::ActivateAbility {
                    object,
                    ability: ActivatedAbilityIdentity::Printed { index: 0 },
                },
            );
            Driver::pay(&mut game, &[2]);
            settle(&mut game);
        }
        let subject = Driver::object(&game, 1);
        Driver::cast(&mut game, CardId(3));
        Driver::pick_object(&mut game, subject);
        Driver::pay(&mut game, &[4]);
        settle(&mut game);
        let successor = Driver::object(&game, 1);
        assert_eq!(
            game.zone(successor),
            Some(if unearth {
                Zone::Exile
            } else {
                Zone::Graveyard { owner }
            })
        );
        assert_eq!(collected(&game, observer), if unearth { 1 } else { 2 });
        assert_recoverable((&game).into());
    }
}

/// Vela the Night-Clad: "Whenever Vela or another creature you control
/// leaves the battlefield, each opponent loses 1 life." The Grizzly Bears
/// dying and Vela being returned to hand each trigger it, Vela looking back
/// at itself (CR 603.6c, 603.10a).
#[test]
fn event_alternatives_self_or_another_creature_leaves() {
    let mut g = Game::with_trace(
        prepare(
            board(&[VELA], TurnStep::PrecombatMain)
                .permanent_or_hand("Vela the Night-Clad", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Lightning Bolt", 1, 1, true)
                .permanent_or_hand("Unsummon", 1, 1, true)
                .permanent_or_hand("Mountain", 1, 1, false)
                .permanent_or_hand("Island", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    let (vela, bears) = (Driver::object(&g, 0), Driver::object(&g, 1));
    let before = life(&g, 1);
    drive(&mut g, &[], |g| g.state.rules.priority == PlayerId(1));
    Driver::cast(&mut g, CardId(2));
    Driver::pick_object(&mut g, bears);
    Driver::pay(&mut g, &[4]);
    drive(&mut g, &[], triggered);
    checked(&g);
    settle(&mut g);
    assert!(g.current(bears).is_err());
    assert_eq!(life(&g, 1), plus(&before, -1));
    drive(&mut g, &[], |g| g.state.rules.priority == PlayerId(1));
    Driver::cast(&mut g, CardId(3));
    Driver::pick_object(&mut g, vela);
    Driver::pay(&mut g, &[5]);
    drive(&mut g, &[], triggered);
    checked(&g);
    settle(&mut g);
    assert!(g.current(vela).is_err());
    assert_eq!(life(&g, 1), plus(&before, -2));
    assert_eq!(collected(&g, vela), 2);
    assert_recoverable((&g).into());
}

/// Zulaport Cutthroat: "Whenever this creature or another creature you
/// control dies, each opponent loses 1 life and you gain 1 life." An
/// opponent's creature dying does not trigger it; your Grizzly Bears and
/// then the Cutthroat itself each do, the source matched by identity
/// (CR 603.2c, 603.10a, 700.7).
#[test]
fn event_alternatives_self_or_another_creature_you_control_dies() {
    let mut g = Game::with_trace(
        prepare(
            board_with(
                compiled(&[ZULAPORT_CUTTHROAT], false),
                TurnStep::PrecombatMain,
            )
            .permanent_or_hand("Zulaport Cutthroat", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Lightning Bolt", 1, 1, true)
            .permanent_or_hand("Lightning Bolt", 1, 1, true)
            .permanent_or_hand("Lightning Bolt", 1, 1, true)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0].condition.pattern(),
        EventPattern::Dies { object } if matches!(object.0.as_slice(), [kir::Atom::AnyOf { .. }])
    ));
    let (cutthroat, ours, theirs) = (
        Driver::object(&g, 0),
        Driver::object(&g, 1),
        Driver::object(&g, 2),
    );
    let before = life(&g, 1);
    for (bolt, mountain, victim, lost) in
        [(3, 6, theirs, 0), (4, 7, ours, -1), (5, 8, cutthroat, -2)]
    {
        drive(&mut g, &[], |g| g.state.rules.priority == PlayerId(1));
        Driver::cast(&mut g, CardId(bolt));
        Driver::pick_object(&mut g, victim);
        Driver::pay(&mut g, &[mountain]);
        drive(&mut g, &[], |g| triggered(g) || g.current(victim).is_err());
        if triggered(&g) {
            checked(&g);
        }
        settle(&mut g);
        assert!(g.current(victim).is_err());
        assert_eq!(life(&g, 1), plus(&before, lost));
    }
    assert_eq!(collected(&g, cutthroat), 2);
    assert_recoverable((&g).into());
}

/// Each seat's library on the wipe board: a search root's own library is
/// what remains of a 99-card library after the opening seven.
const WIPE_LIBRARY: usize = 92;

/// Answer one wipe-board decision: seat 0 casts Infest once, pays with its
/// Swamps and aims each trigger at seat 1; everything else passes or keeps
/// the offered order.
fn wipe_answer(d: &Decision<Rules>, cast: &mut bool, paid: &mut usize) -> Answer {
    match &d.reason {
        Reason::Priority if !*cast && d.player == PlayerId(0) => {
            *cast = true;
            let infest = d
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
                .expect("Infest is castable")
                .clone();
            d.pick_one(&infest).unwrap()
        }
        Reason::Priority => mtg_witness::temporary::pass(d),
        Reason::Mana { .. } if *paid < 3 => {
            *paid += 1;
            let source = d
                .candidates
                .iter()
                .position(|c| {
                    matches!(
                        c,
                        Candidate::Action {
                            action: Action::ActivateMana { .. }
                        }
                    )
                })
                .expect("an untapped Swamp");
            Answer::Pay {
                pay: PayAnswer::Activate {
                    source: u32::try_from(source).unwrap(),
                },
            }
        }
        Reason::Mana { .. } => Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
        // The three Swamps' {B}{B}{B} pays {1}{B}{B} exactly.
        Reason::SpendMana { .. } => {
            let Shape::Pay {
                pool: ManaPool { unrestricted, .. },
                ..
            } = &d.shape
            else {
                panic!("a spend decision pays");
            };
            Answer::Pay {
                pay: PayAnswer::Spend {
                    unrestricted: unrestricted.clone(),
                },
            }
        }
        Reason::Targets { .. } => d.entity_targets(vec![TargetEntity::Player {
            player: PlayerId(1),
        }]),
        Reason::OrderTriggers => Answer::Order {
            order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
        },
        other => panic!("unexpected wipe decision {other:?}"),
    }
}

/// A sampled-world query run to completion.
fn settled(sample: &SampledGame, mut query: QueryResult, budget: Budget) -> QueryValue {
    loop {
        match query {
            QueryResult::Complete(value) => return value,
            QueryResult::Incomplete { work, .. } => query = sample.resume_work(work, budget),
            _ => panic!("sample query rejected"),
        }
    }
}

/// The wipe has resolved and every trigger it caused has too.
fn wiped(g: &Game, cast: bool) -> bool {
    cast && g.state.rules.stack.is_empty()
        && g.state.rules.pending_triggers.is_empty()
        && matches!(g.state.rules.frame, Frame::Priority)
}

/// Blood Artist and Falkenrath Noble: "Whenever this creature or another
/// creature dies, target player loses 1 life and you gain 1 life."
/// Zulaport Cutthroat: "Whenever this creature or another creature you
/// control dies, each opponent loses 1 life and you gain 1 life." Infest gives every creature -2/-2, so each
/// source, a Grizzly Bears of seat 0 and one of seat 1 die in one
/// state-based event. Each source looks back and triggers once for every
/// matching death, itself included (CR 603.2c, 603.10a, 704.3, 704.5f);
/// the opponent's Bears is the negative neighbour of the "you control" row.
/// Blood Artist is admitted for search and hosting, and the same wipe runs
/// in a search-reconstructed world at both quanta.
#[test]
fn event_alternatives_simultaneous_wipe_triggers_for_each_death_under_search() {
    for (raw, name, triggers, expected) in [
        (BLOOD_ARTIST, "Blood Artist", 3, Tiers::SEARCH_HOSTING),
        (FALKENRATH_NOBLE, "Falkenrath Noble", 3, Tiers::HOSTING),
        (ZULAPORT_CUTTHROAT, "Zulaport Cutthroat", 2, Tiers::EXECUTES),
    ] {
        let definitions = compiled(&[raw], false);
        // The Noble's other rows admit hosting only; a death of a creature
        // you control also derives the Executes-only sacrifice row.
        assert_eq!(definition_tiers(&definitions[0]).unwrap(), expected);
        let search = expected.admits(kir::ExecutionTier::Search);
        let mut alone = FixtureCatalog::Witness.get().clone();
        alone.definitions = definitions.clone();
        let mut profile = match_profile("commander-foundations-v1").unwrap().clone();
        for (tier, searched) in [
            (kir::ExecutionTier::Search, true),
            (kir::ExecutionTier::Hosting, false),
        ] {
            (profile.search, profile.hosted) = (searched, !searched);
            assert_eq!(
                profile.validate_requested_features(&alone).is_ok(),
                expected.admits(tier)
            );
        }
        (profile.search, profile.hosted) = (true, true);
        // Any other union stays outside search: an artifact alternative.
        let mut broader = definitions[0].clone();
        let mtg_contracts::TriggerCondition::Event {
            pattern: EventPattern::Dies { object },
            ..
        } = &mut broader.triggered[0].condition
        else {
            panic!("{name} is a death trigger");
        };
        let [kir::Atom::AnyOf { alternatives }] = object.0.as_mut_slice() else {
            panic!("{name} is a death union");
        };
        alternatives[1].0.push(kir::Atom::Type {
            kind: CardKind::Artifact,
        });
        broader.capabilities = broader.requirements();
        alone.definitions = vec![broader];
        assert!(matches!(
            profile.validate_requested_features(&alone),
            Err(ProfileError::UnreviewedCapabilities { capabilities, .. })
                if capabilities.contains(&Capability::EventTriggerV1)
        ));

        let prepared = Board::new(catalog_with(definitions), "wipe-under-search")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand(name, 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Infest", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .libraries("Island", WIPE_LIBRARY)
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        assert_eq!(Driver::request(&mut g, u64::MAX).reason, Reason::Priority);
        let root = SearchWorldWitness::new(&g);
        let creatures = [0, 1, 2].map(|card| Driver::object(&g, card));
        let source = creatures[0];
        let (ours, theirs) = (life(&g, 0), life(&g, 1));
        let (mut cast, mut paid) = (false, 0);
        for _ in 0..256 {
            let d = Driver::request(&mut g, u64::MAX);
            if wiped(&g, cast) {
                break;
            }
            let answer = wipe_answer(&d, &mut cast, &mut paid);
            g.respond(d.player, d.id, answer).unwrap();
        }
        assert!(wiped(&g, cast));
        checked(&g);
        for creature in creatures {
            assert!(g.current(creature).is_err());
        }
        assert_eq!(collected(&g, source), triggers);
        assert_eq!(life(&g, 0), plus(&ours, triggers as i64));
        assert_eq!(life(&g, 1), plus(&theirs, -(triggers as i64)));
        assert_recoverable((&g).into());
        if !search {
            continue;
        }

        // The same wipe in a sampled world built from a search capture.
        let island = oracle_id(&g.prepared.catalog, "Island").to_owned();
        for quantum in [1, u64::MAX] {
            let budget = Budget::new(quantum);
            let capture = root.capture(PlayerId(0), budget).unwrap();
            let proposal = WorldProposal {
                proposal_version: formats::PROPOSAL_VERSION,
                context_id: capture.context_id().into(),
                sampler_version: SEARCH_SAMPLER.into(),
                world_index: 0,
                seats: std::array::from_fn(|seat| SeatHypothesis {
                    hidden_hand: vec![],
                    ordered_library: (0..WIPE_LIBRARY)
                        .map(|index| HypotheticalCard {
                            symbol: format!("island-{seat}-{index}"),
                            oracle_id: island.clone(),
                        })
                        .collect(),
                }),
                future_seed: [31; 32],
            };
            let mut built = root.build(&capture, proposal, budget);
            let mut sample = loop {
                match built {
                    SampleBuildOutcome::Complete { game, .. } => break game,
                    SampleBuildOutcome::Incomplete { work, .. } => built = work.resume(budget),
                    SampleBuildOutcome::Rejected(reason) => panic!("sample build: {reason:?}"),
                }
            };
            let (mut cast, mut paid) = (false, 0);
            for _ in 0..4096 {
                let d = match sample.advance(budget) {
                    Advance::Suspended { .. } => continue,
                    Advance::AwaitingDecision(d) => d,
                    other => panic!("sample advance: {other:?}"),
                };
                if wiped(sample.test_game(), cast) {
                    break;
                }
                let answer = wipe_answer(&d, &mut cast, &mut paid);
                let query = sample.player_decision_for(d.player, budget);
                let QueryValue::Decision(Some(viewed)) = settled(&sample, query, budget) else {
                    panic!("sample decision for {:?}", d.player);
                };
                let response = sample.check_player_response(d.player, viewed.id, answer, budget);
                let QueryValue::Validated(receipt) = settled(&sample, response, budget) else {
                    panic!("sample response to {:?}", d.reason);
                };
                sample.submit_validated(receipt).unwrap();
            }
            let world = sample.test_game();
            assert!(wiped(world, cast));
            world.validate_state().unwrap();
            assert_eq!(life(world, 0), plus(&ours, triggers as i64));
            assert_eq!(life(world, 1), plus(&theirs, -(triggers as i64)));
            let snapshot = sample.snapshot().unwrap();
            let mut restored = root.restore(&capture, &snapshot, budget);
            loop {
                match restored {
                    SampleRestoreOutcome::Complete(again) => {
                        assert_eq!(again.snapshot().unwrap(), snapshot);
                        break;
                    }
                    SampleRestoreOutcome::Incomplete { work, .. } => restored = work.resume(budget),
                    SampleRestoreOutcome::Rejected(reason) => panic!("sample restore: {reason:?}"),
                }
            }
        }
    }
}

/// Brandywine Farmer: "When this creature enters or leaves the battlefield,
/// create a Food token." Casting it and then returning it to hand each
/// trigger the one ability (CR 603.2c, 603.6a, 603.6c).
#[test]
fn event_alternatives_enters_or_leaves() {
    let mut g = Game::with_trace(
        prepare(
            board(&[BRANDYWINE_FARMER], TurnStep::PrecombatMain)
                .permanent_or_hand("Brandywine Farmer", 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Unsummon", 1, 1, true)
                .permanent_or_hand("Island", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    drive(&mut g, &[], triggered);
    checked(&g);
    settle(&mut g);
    assert_eq!(tokens(&g, 0), 1);
    let farmer = g
        .state
        .rules
        .objects
        .values()
        .find(|o| o.id.card == CardId(0) && o.zone == Zone::Battlefield)
        .unwrap()
        .id;
    drive(&mut g, &[], |g| g.state.rules.priority == PlayerId(1));
    Driver::cast(&mut g, CardId(4));
    Driver::pick_object(&mut g, farmer);
    Driver::pay(&mut g, &[5]);
    drive(&mut g, &[], triggered);
    checked(&g);
    settle(&mut g);
    assert_eq!(hand(&g, 0), 1);
    assert_eq!(tokens(&g, 0), 2);
    assert_recoverable((&g).into());
}

/// Answer the default to every decision, keeping cards on top for surveil,
/// until `stop` holds.
fn drive_surveil(g: &mut Game, stop: impl Fn(&Game) -> bool) {
    for _ in 0..256 {
        let d = Driver::request(g, u64::MAX);
        if stop(g) {
            return;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::OptionalEffect => d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
            Reason::LibraryPartition {
                destination: mtg_contracts::kir::LibraryPartitionDestination::Graveyard,
            } => Answer::Pick {
                picks: vec![vec![]],
            },
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("the board never reached its stop");
}

/// MACH-1: "When MACH-1 enters and whenever you gain life, surveil 1. This
/// ability triggers only once each turn." Two Grizzly Bears entering make
/// Soul's Attendant gain life twice; MACH-1 triggers for the first gain only
/// (CR 119.9, 603.2c).
#[test]
fn event_alternatives_entry_or_life_gain_once_each_turn() {
    let mut g = Game::with_trace(
        prepare(
            board(&[MACH_1], TurnStep::PrecombatMain)
                .permanent_or_hand("MACH-1, Swooping Scoundrel", 0, 0, false)
                .permanent_or_hand("Soul's Attendant", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let mach = Driver::object(&g, 0);
    let definition = g.definition(CardId(0)).unwrap();
    assert!(definition.triggered[0].condition.once_each_turn());
    assert!(matches!(
        definition.triggered[0].condition.pattern(),
        EventPattern::AnyOf { second, .. } if matches!(**second, EventPattern::GainsLife { .. })
    ));
    let before = life(&g, 0);
    for (card, lands) in [(2, [4, 5]), (3, [6, 7])] {
        Driver::cast(&mut g, CardId(card));
        Driver::pay(&mut g, &lands);
        drive_surveil(&mut g, |g| {
            g.state.rules.stack.is_empty()
                && g.state.rules.pending_triggers.is_empty()
                && matches!(g.state.rules.frame, Frame::Priority)
        });
        checked(&g);
    }
    assert_eq!(life(&g, 0), plus(&before, 2));
    assert_eq!(collected(&g, mach), 1);
    assert_eq!(g.state.rules.trigger_uses.len(), 1);
    assert_recoverable((&g).into());
}

const HIGH_RISE_SAWJACK: &str = record!("0049438b-e37e-4c57-820e-f2ddf3322170");
const CAVE_TIGER: &str = record!("d3bac8b8-0b2a-4c67-b087-7a0bf1359468");

/// Declare `attackers` against seat 1 and `blocks`, then stop with every
/// trigger of the declaration on the stack.
fn declare(g: &mut Game, attackers: &[ObjectId], blocks: &[(ObjectId, ObjectId)], stack: usize) {
    for _ in 0..64 {
        let d = Driver::request(g, u64::MAX);
        if g.state.rules.stack.len() == stack {
            return;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(attackers.iter().map(|a| (*a, PlayerId(1))).collect()),
            Reason::Blockers => d.block(blocks.to_vec()),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("the declaration never triggered");
}

/// Cave Tiger: "Whenever this creature becomes blocked by a creature, this
/// creature gets +1/+1 until end of turn." Two blockers trigger it twice,
/// once per blocking creature (CR 509.3d).
#[test]
fn event_alternatives_becomes_blocked_by_a_creature_triggers_per_blocker() {
    let mut g = Game::with_trace(
        prepare(
            board(&[CAVE_TIGER], TurnStep::BeginningCombat)
                .permanent_or_hand("Cave Tiger", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    let (tiger, a, b) = (
        Driver::object(&g, 0),
        Driver::object(&g, 1),
        Driver::object(&g, 2),
    );
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0]
            .condition
            .pattern(),
        EventPattern::BlockingPair {
            subject: mtg_contracts::kir::BlockingSubject::Attacker,
            ..
        }
    ));
    declare(&mut g, &[tiger], &[(a, tiger), (b, tiger)], 2);
    checked(&g);
    assert_eq!(collected(&g, tiger), 2);
    settle(&mut g);
    assert_recoverable((&g).into());
}

/// High-Rise Sawjack: "Whenever this creature blocks a creature with
/// flying, this creature gets +2/+0 until end of turn." The Sawjack blocking
/// Storm Crow triggers; the one blocking Grizzly Bears does not. Each
/// attacker is read as it was declared (CR 509.3b, 509.3f).
#[test]
fn event_alternatives_blocks_a_filtered_creature_reads_the_attacker() {
    let mut g = Game::with_trace(
        prepare(
            board(&[HIGH_RISE_SAWJACK], TurnStep::BeginningCombat)
                .permanent_or_hand("Storm Crow", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("High-Rise Sawjack", 1, 1, false)
                .permanent_or_hand("High-Rise Sawjack", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    let (crow, bears, high, low) = (
        Driver::object(&g, 0),
        Driver::object(&g, 1),
        Driver::object(&g, 2),
        Driver::object(&g, 3),
    );
    declare(&mut g, &[crow, bears], &[(high, crow), (low, bears)], 1);
    checked(&g);
    assert_eq!((collected(&g, high), collected(&g, low)), (1, 0));
    settle(&mut g);
    assert_recoverable((&g).into());
}

const CAT_COLLECTOR: &str = record!("52f1b5a4-62ff-44de-80da-503d4e52d312");

/// Cat Collector: "Whenever you gain life for the first time during each of
/// your turns, create a 1/1 white Cat creature token." Each player's Soul's
/// Attendant gains life as two Grizzly Bears and the Cat enter on seat 0's
/// turn: only seat 0's Collector triggers, and only for its first gain
/// (CR 102.1, 119.9, 603.2).
#[test]
fn event_alternatives_first_life_gain_during_your_turn() {
    let mut g = Game::with_trace(
        prepare(
            board(&[CAT_COLLECTOR], TurnStep::PrecombatMain)
                .permanent_or_hand("Cat Collector", 0, 0, false)
                .permanent_or_hand("Soul's Attendant", 0, 0, false)
                .permanent_or_hand("Cat Collector", 1, 1, false)
                .permanent_or_hand("Soul's Attendant", 1, 1, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let (mine, theirs) = (Driver::object(&g, 0), Driver::object(&g, 2));
    let condition = &g.definition(CardId(0)).unwrap().triggered[1].condition;
    assert!(condition.your_turn() && condition.match_if().is_some());
    let before = (life(&g, 0), life(&g, 1));
    for (card, lands) in [(4, [6, 7]), (5, [8, 9])] {
        Driver::cast(&mut g, CardId(card));
        Driver::pay(&mut g, &lands);
        settle(&mut g);
    }
    assert_eq!(
        (life(&g, 0), life(&g, 1)),
        (plus(&before.0, 3), plus(&before.1, 3))
    );
    assert_eq!((collected(&g, mine), collected(&g, theirs)), (1, 0));
    assert_eq!((tokens(&g, 0), tokens(&g, 1)), (1, 0));
    assert_recoverable((&g).into());
}

const MOCKINGBIRD: &str = record!("1fd00656-83ba-4feb-b089-224007936b99");
const REHEARSED_DEBATER: &str = record!("e30ccf07-0969-4e81-ba43-c50a2ff9c040");

/// Mockingbird, Ace Agent: "Whenever you cast a spell that targets a
/// creature you control, put a +1/+1 counter on Mockingbird." Rehearsed
/// Debater: "Repartee — Whenever you cast an instant or sorcery spell that
/// targets a creature, this creature gets +1/+1 until end of turn." Giant
/// Growth on your Grizzly Bears triggers both; Lightning Bolt on the
/// opponent's triggers only the Debater. Targets are read as the spell
/// becomes cast (CR 115.1, 601.2c, 601.2i).
#[test]
fn event_alternatives_cast_spell_targeting_a_filtered_creature() {
    let mut g = Game::with_trace(
        prepare(
            board(&[MOCKINGBIRD, REHEARSED_DEBATER], TurnStep::PrecombatMain)
                .permanent_or_hand("Mockingbird, Ace Agent", 0, 0, false)
                .permanent_or_hand("Rehearsed Debater", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Giant Growth", 0, 0, true)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let (mockingbird, debater, mine, theirs) = (
        Driver::object(&g, 0),
        Driver::object(&g, 1),
        Driver::object(&g, 2),
        Driver::object(&g, 3),
    );
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0].condition.pattern(),
        EventPattern::Cast { target, .. } if target.reads_characteristics()
    ));
    for (card, target, land, expected) in [(4, mine, 6, (1, 1)), (5, theirs, 7, (1, 2))] {
        Driver::cast(&mut g, CardId(card));
        Driver::pick_object(&mut g, target);
        Driver::pay(&mut g, &[land]);
        drive(&mut g, &[], triggered);
        // The pending trigger retains the targeted permanents' facts.
        checked(&g);
        settle(&mut g);
        assert_eq!(
            (collected(&g, mockingbird), collected(&g, debater)),
            expected
        );
    }
    assert_eq!(g.current(mockingbird).unwrap().plus_one_counters, 1.into());
    assert!(g.current(theirs).is_err());
    assert_recoverable((&g).into());
}

const IMPERIAL_COSMOGRAPHER: &str = record!("b2aa052c-08b7-4334-9ea7-e78da57ff9ea");

/// Imperial Cosmographer: "Whenever another creature you control leaves
/// the battlefield without dying, put two +1/+1 counters on this creature."
/// Returning one Grizzly Bears to hand triggers it; Lightning Bolt killing
/// the other does not (CR 603.6c, 700.4).
#[test]
fn event_alternatives_leaves_without_dying() {
    let mut g = Game::with_trace(
        prepare(
            board(&[IMPERIAL_COSMOGRAPHER], TurnStep::PrecombatMain)
                .permanent_or_hand("Imperial Cosmographer", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Unsummon", 0, 0, true)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let (cosmographer, bounced, killed) = (
        Driver::object(&g, 0),
        Driver::object(&g, 1),
        Driver::object(&g, 2),
    );
    for (card, target, land) in [(3, bounced, 5), (4, killed, 6)] {
        Driver::cast(&mut g, CardId(card));
        Driver::pick_object(&mut g, target);
        Driver::pay(&mut g, &[land]);
        settle(&mut g);
        assert!(g.current(target).is_err());
    }
    assert_eq!(collected(&g, cosmographer), 1);
    assert_eq!(g.current(cosmographer).unwrap().plus_one_counters, 2.into());
    assert_recoverable((&g).into());
}

const RAISE_DEAD: &str = record!("cbc9c731-181a-4f00-a7b0-eb7e56eac2ea");
const BRAZEN_FREEBOOTER: &str = record!("13e8d063-eece-4f38-83f6-02403130defa");
const QUICKSILVER_GEYSER: &str = record!("6ee7b00b-b875-48e2-92f2-889c154b0f82");

/// Raise Dead targets a creature card in a graveyard, which is no creature
/// on the battlefield: neither Mockingbird nor Rehearsed Debater triggers
/// (CR 109.2, 115.1).
#[test]
fn event_alternatives_cast_target_in_a_graveyard_is_no_creature() {
    let mut g = Game::with_trace(
        prepare(
            board(
                &[MOCKINGBIRD, REHEARSED_DEBATER, RAISE_DEAD],
                TurnStep::PrecombatMain,
            )
            .permanent_or_hand("Mockingbird, Ace Agent", 0, 0, false)
            .permanent_or_hand("Rehearsed Debater", 0, 0, false)
            .card(
                "Grizzly Bears",
                0,
                0,
                Zone::Graveyard { owner: PlayerId(0) },
            )
            .permanent_or_hand("Raise Dead", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let (mockingbird, debater, bears) = (
        Driver::object(&g, 0),
        Driver::object(&g, 1),
        Driver::object(&g, 2),
    );
    Driver::cast(&mut g, CardId(3));
    Driver::pick_object(&mut g, bears);
    Driver::pay(&mut g, &[4]);
    checked(&g);
    settle(&mut g);
    assert_eq!((collected(&g, mockingbird), collected(&g, debater)), (0, 0));
    assert_eq!(hand(&g, 0), 1);
    assert_recoverable((&g).into());
}

/// Quicksilver Geyser targets Mockingbird and a Treasure, and the Treasure
/// is sacrificed for mana while the spell's costs are paid. The cast is
/// legal and Mockingbird triggers once from the target still on the
/// battlefield (CR 115.9b, 601.2c, 601.2i).
#[test]
fn event_alternatives_cast_target_sacrificed_during_payment() {
    let mut setup = board(
        &[MOCKINGBIRD, BRAZEN_FREEBOOTER, QUICKSILVER_GEYSER],
        TurnStep::PrecombatMain,
    )
    .permanent_or_hand("Mockingbird, Ace Agent", 0, 0, false)
    .permanent_or_hand("Brazen Freebooter", 0, 0, true)
    .permanent_or_hand("Quicksilver Geyser", 0, 0, true);
    for land in ["Mountain", "Mountain", "Mountain", "Mountain"] {
        setup = setup.permanent_or_hand(land, 0, 0, false);
    }
    for _ in 0..4 {
        setup = setup.permanent_or_hand("Island", 0, 0, false);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    let mockingbird = Driver::object(&g, 0);
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[3, 4, 5, 6]);
    settle(&mut g);
    let treasure = g
        .state
        .rules
        .objects
        .values()
        .find(|o| o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card))
        .unwrap()
        .id;
    Driver::cast(&mut g, CardId(2));
    let d = Driver::request(&mut g, u64::MAX);
    let picks = [mockingbird, treasure]
        .iter()
        .map(|object| d.index(&Candidate::Object { object: *object }).unwrap())
        .collect();
    g.respond(d.player, d.id, Answer::Pick { picks: vec![picks] })
        .unwrap();
    // CR 111.10a: the Treasure is sacrificed as it adds mana.
    let d = Driver::request(&mut g, u64::MAX);
    let source = d
        .index(&Candidate::Action {
            action: Action::ActivateMana { object: treasure },
        })
        .unwrap();
    Driver::answer(
        &mut g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    );
    let d = Driver::request(&mut g, u64::MAX);
    let blue = d.pick_one(&Candidate::Color { color: Color::U }).unwrap();
    g.respond(d.player, d.id, blue).unwrap();
    Driver::pay(&mut g, &[7, 8, 9, 10]);
    assert!(g.current(treasure).is_err());
    drive(&mut g, &[], triggered);
    checked(&g);
    settle(&mut g);
    assert_eq!(collected(&g, mockingbird), 1);
    assert!(g.current(mockingbird).is_err());
    assert_recoverable((&g).into());
}
