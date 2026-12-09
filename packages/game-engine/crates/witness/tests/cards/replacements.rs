//! E2: replacement before commit, first tranche. Token quantity, counter
//! quantity and fixed counters on entry from exact current-cut source on
//! private boards. A proposal is matched against the battlefield's static
//! quantity replacements, ordered by the affected object's controller when
//! the order matters, transformed once per instance, recorded in lineage and
//! committed as one atomic group.
//! CR 111.1, 111.13, 122.6, 122.6a, 306.5b, 614.1a, 614.1c, 614.5, 614.6,
//! 614.12, 614.16, 616.1, 616.1e-f, 616.2, 714.3a:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use history_query::HistoryFact;
use mtg_contracts::kir::{self, StaticEffect, StaticRule};
use mtg_core::testkit::*;

// A checked private fixture for a replacement whose full printed card is
// outside the compiler's admitted source shapes. The spells exercised below
// retain their frozen definitions.
pub(super) fn add_quantity_fixture(
    catalog: &mut Catalog,
    event: kir::QuantityEvent,
    change: QuantityModification,
) {
    let source = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    source.source_labels = None;
    source.static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: StaticEffect::Rule {
            rule: StaticRule::ModifyQuantity { event, change },
            condition: None,
        },
    });
    source
        .capabilities
        .insert(Capability::QuantityReplacementV1);
}

#[test]
fn draw_instruction_settles_before_individual_draw_attempts() {
    let p = PlayerId(0);
    let catalogue = |skip_empty| {
        let mut catalog = FixtureCatalog::Witness.get().clone();
        add_quantity_fixture(
            &mut catalog,
            kir::QuantityEvent::DrawCards {
                max_hand_size: Some(0),
            },
            QuantityModification::Add {
                amount: Quantity::from(1),
            },
        );
        if skip_empty {
            add_quantity_fixture(
                &mut catalog,
                kir::QuantityEvent::DrawFromEmptyLibrary,
                QuantityModification::Skip,
            );
        }
        catalog
    };
    // Pressure Point resolves a fixed one-card draw after a distinct tap
    // instruction. A card left in hand is the negative neighbour.
    // Sign in Blood targets a player and attempts its entire settled count
    // even with an empty library.
    for (name, land, target_player, library_count, keep_card, skip_empty, expected_count) in [
        ("Pressure Point", "Plains", false, 2, false, true, 2),
        ("Pressure Point", "Plains", false, 2, true, false, 1),
        ("Pressure Point", "Plains", false, 1, false, true, 2),
        ("Sign in Blood", "Swamp", true, 0, false, false, 3),
        ("Sign in Blood", "Swamp", true, 0, false, true, 3),
    ] {
        let mut board = Board::new(catalogue(skip_empty), "e3-draw-count")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand(name, 0, 0, true)
            .permanent_or_hand(land, 0, 0, false)
            .permanent_or_hand(land, 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false);
        if keep_card {
            board = board.permanent_or_hand("Island", 0, 0, true);
        }
        for _ in 0..library_count {
            board = board.card("Island", 0, 0, Zone::Library { owner: p });
        }
        let mut game = Game::with_trace(board.empty_libraries().prepare(), TraceMode::Detailed);
        game.actual_journal = Some(Box::default());
        let target = if target_player {
            TargetEntity::Player { player: p }
        } else {
            TargetEntity::Object {
                object: Driver::object(&game, 3),
            }
        };
        mtg_witness::equipped::cast(&mut game, u64::MAX, 0, vec![target]);
        let journal = game.actual_journal.take().unwrap();
        let draws: Vec<_> = journal
            .actuals
            .iter()
            .filter(|a| {
                a.facet(FacetKind::DrawInstruction).is_some() || a.facet(FacetKind::Draw).is_some()
            })
            .collect();
        let (instruction, attempts) = draws.split_first().unwrap();
        assert_eq!(
            instruction.facet(FacetKind::DrawInstruction),
            Some(&Facet::DrawInstruction {
                player: p,
                count: Quantity::from(expected_count as i64),
            })
        );
        assert_eq!(
            instruction.lineage.as_ref().map(|l| l.applied.len()),
            (!keep_card).then_some(1)
        );
        assert_eq!(attempts.len(), expected_count);
        let completed = expected_count.min(library_count);
        for (i, attempt) in attempts.iter().enumerate() {
            assert_eq!(
                attempt.facet(FacetKind::Draw),
                Some(&Facet::Draw {
                    player: p,
                    status: if i < completed {
                        DrawStatus::Completed
                    } else if skip_empty {
                        DrawStatus::Replaced
                    } else {
                        DrawStatus::Failed
                    },
                })
            );
            assert_eq!(attempt.zone_change().is_some(), i < completed);
            assert_eq!(
                attempt.lineage.as_ref().map(|l| l.applied.len()),
                (i >= completed && skip_empty).then_some(1)
            );
        }
        assert_eq!(
            u32::try_from(
                turn_history(&game, 0)
                    .filter(|fact| matches!(fact, HistoryFact::Drew {}))
                    .count()
            )
            .unwrap(),
            completed as u32
        );
        assert_eq!(game.is_live(p), completed == expected_count || skip_empty);
        assert_recoverable((&game).into());
    }
}

#[test]
fn life_gain_quantity_replacement_settles_mana_ability_gain_once() {
    let player = PlayerId(0);
    for (controller, expected) in [(0, 2), (1, 1)] {
        let mut catalog = FixtureCatalog::Witness.get().clone();
        add_quantity_fixture(
            &mut catalog,
            kir::QuantityEvent::GainLife,
            QuantityModification::Multiply {
                factor: Quantity::from(2),
            },
        );
        let mut g = Game::with_trace(
            Board::new(catalog, "e3-life-gain")
                .step(TurnStep::PrecombatMain)
                .permanent_or_hand("Pristine Talisman", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", controller, controller, false)
                .empty_libraries()
                .prepare(),
            TraceMode::Detailed,
        );
        let source = Driver::object(&g, 0);
        g.actual_journal = Some(Box::default());
        Driver::action(&mut g, Action::ActivateMana { object: source });
        Driver::request(&mut g, u64::MAX);
        let journal = g.actual_journal.take().unwrap();
        let (gain, change) = journal
            .actuals
            .iter()
            .find_map(|a| match a.facet(FacetKind::Life) {
                Some(Facet::Life(change)) => Some((a, change)),
                _ => None,
            })
            .unwrap();
        assert_eq!((change.player, change.amount()), (player, expected.into()));
        assert_eq!(
            gain.lineage.as_ref().map(|l| l.applied.len()),
            (controller == 0).then_some(1)
        );
        assert_eq!(
            (
                u32::try_from(
                    turn_history(&g, 0)
                        .filter(|fact| matches!(fact, HistoryFact::Life { gain: true, .. }))
                        .count()
                )
                .unwrap(),
                &turn_history(&g, 0)
                    .filter_map(|fact| match fact {
                        HistoryFact::Life { gain: true, amount } => Some(amount.clone()),
                        _ => None,
                    })
                    .fold(Quantity::zero(), |mut total, amount| {
                        total.add(&amount);
                        total
                    })
            ),
            (1, &expected.into())
        );
        assert_recoverable((&g).into());
    }
}

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "If an effect would create one or more tokens under your control, it
/// creates twice that many of those tokens instead. / If an effect would put
/// one or more counters on a permanent you control, it puts twice that many
/// of those counters on that permanent instead."
const DOUBLING_SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
/// "If one or more +1/+1 counters would be put on a creature you control,
/// that many plus one +1/+1 counters are put on it instead."
const HARDENED_SCALES: &str = record!("a1f3da21-af6d-450e-bf0b-985d158418e6");
/// "If one or more -1/-1 counters would be put on a creature you control,
/// that many minus one -1/-1 counters are put on it instead."
/// "Put a +1/+1 counter on each of up to two target creatures."
const GIRD_FOR_BATTLE: &str = record!("bc72d463-8818-4c19-bd5a-f47841d1adb0");

fn lowered(raw: &str) -> Definition {
    match mtg_witness::compile_pinned(raw) {
        mtg_compiler::CompileResult::Lowered { definition } => *definition,
        other => panic!("frozen replacement witness failed: {other:?}"),
    }
}

/// "Put a +1/+1 counter on target creature."
const BATTLEGROWTH: &str = record!("650bf82e-7f83-470c-bf4a-34281bfe9341");
/// "Vigilance / This creature enters with three +1/+1 counters on it."
const FAITHFUL_WATCHDOG: &str = record!("139fb542-89fd-4b9e-87e6-ec925bcca93a");
/// Saga: "I, II — Create a 2/2 white Knight creature token with vigilance.
/// III — Knights you control get +2/+1 until end of turn."
const HISTORY_OF_BENALIA: &str = record!("c15bb7eb-aaaa-4468-9641-8f706d6137e8");

const P0: PlayerId = PlayerId(0);
fn catalog(records: &[&str]) -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        catalog.definitions.push(lowered(raw));
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

fn board(records: &[&str]) -> Board {
    Board::new(catalog(records), "e2-replacements").step(TurnStep::PrecombatMain)
}

fn checked(g: &Game) {
    assert_restorable(g);
}

/// Pass priority until a decision other than priority, or an empty stack.
fn until_choice(g: &mut Game) -> Decision<Rules> {
    for _ in 0..48 {
        let d = Driver::request(g, u64::MAX);
        if d.reason != Reason::Priority || g.state.rules.stack.is_empty() {
            checked(g);
            return d;
        }
        Driver::pass(g);
    }
    panic!("no decision");
}

fn pick(g: &mut Game, d: &Decision<Rules>, objects: &[ObjectId]) {
    let picks = objects
        .iter()
        .map(|&object| {
            let candidate = if matches!(d.reason, Reason::Replacement { .. }) {
                Candidate::Replacement {
                    choice: ReplacementOption::Source { object },
                }
            } else {
                Candidate::Object { object }
            };
            d.index(&candidate).unwrap()
        })
        .collect();
    g.respond(d.player, d.id, Answer::Pick { picks: vec![picks] })
        .unwrap();
}

fn plus(g: &Game, card: u32) -> Quantity {
    g.current(Driver::object(g, card))
        .unwrap()
        .plus_one_counters
        .clone()
}

fn named(g: &Game, name: &str) -> ObjectId {
    let oracle = oracle_id(&g.prepared.catalog, name).to_owned();
    g.state
        .rules
        .objects
        .values()
        .find(|o| {
            o.zone == Zone::Battlefield
                && g.copiable_definition(o.id)
                    .is_ok_and(|d| d.oracle_id == oracle)
        })
        .unwrap()
        .id
}

fn key(g: &Game, name: &str, ability: u32) -> ReplacementKey {
    ReplacementKey {
        source: named(g, name),
        ability,
    }
}

/// The lineage of every published counter member on `object`.
fn counter_lineage(
    journal: &ActualJournal,
    object: ObjectId,
) -> Vec<(Quantity, Vec<ReplacementKey>)> {
    journal
        .actuals
        .iter()
        .filter_map(|a| {
            let change = a.counters()?;
            (change.holder
                == CounterHolder::Permanent {
                    object,
                    controller: P0,
                })
            .then(|| {
                (
                    change.delta(),
                    a.lineage.as_ref().map_or(vec![], |l| l.applied.clone()),
                )
            })
        })
        .collect()
}

/// One +1/+1 counter by an effect with Hardened Scales and Doubling Season:
/// the creature's controller chooses which applies first (CR 616.1e).
/// Scales then Season gives (1 + 1) × 2 = 4; Season then Scales gives
/// 1 × 2 + 1 = 3. The choice suspends the resolution unwritten and replays
/// it, recoverably at every quantum and in every trace mode.
fn scales_and_season(scales_first: bool) -> (Game, ActualJournal) {
    let p = board(&[BATTLEGROWTH, HARDENED_SCALES, DOUBLING_SEASON])
        .permanent_or_hand("Battlegrowth", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Hardened Scales", 0, 0, false)
        .permanent_or_hand("Doubling Season", 0, 0, false)
        .libraries("Island", 6)
        .seed([12; 32])
        .prepare();
    let mut g = Game::new(p);
    let bears = Driver::object(&g, 2);
    Driver::cast(&mut g, CardId(0));
    let d = Driver::request(&mut g, u64::MAX);
    pick(&mut g, &d, &[bears]);
    Driver::pay(&mut g, &[1]);
    let d = until_choice(&mut g);
    assert_eq!(d.player, P0);
    assert_eq!(
        d.reason,
        Reason::Replacement {
            affected: Some(TargetEntity::Object { object: bears })
        }
    );
    // Nothing is written while the order is pending (CR 614.6).
    assert_eq!(plus(&g, 2), Quantity::zero());
    let seen = crate::checked_decision_labels(&g, &d);
    let labels = seen.decision_context.unwrap().candidates;
    for (candidate, label) in d.candidates.iter().zip(labels) {
        match candidate {
            Candidate::Replacement {
                choice: ReplacementOption::Source { object },
            } => {
                let quote = match object.card {
                    CardId(3) => {
                        "If one or more +1/+1 counters would be put on a creature you control, that many plus one +1/+1 counters are put on it instead."
                    }
                    CardId(4) => {
                        "If an effect would put one or more counters on a permanent you control, it puts twice that many of those counters on that permanent instead."
                    }
                    _ => panic!("{candidate:?}"),
                };
                let handle = g.handle_for(P0, *object).unwrap();
                assert_eq!(label.text, quote);
                assert!(!label.text.contains(&handle.0));
                assert_eq!(label.source.unwrap().object, Some(handle));
            }
            Candidate::Object { object } if *object == bears => {
                assert_eq!(label.text, "Grizzly Bears");
                assert_eq!(label.source, None);
            }
            _ => panic!("{candidate:?}"),
        }
    }
    assert_recoverable((&g).into());
    let first = named(
        &g,
        if scales_first {
            "Hardened Scales"
        } else {
            "Doubling Season"
        },
    );
    g.actual_journal = Some(Box::default());
    pick(&mut g, &d, &[first]);
    let d = until_choice(&mut g);
    assert_eq!(d.reason, Reason::Priority);
    let journal = *g.actual_journal.take().unwrap();
    (g, journal)
}

#[test]
fn scales_and_season_order_gives_four_or_three() {
    for scales_first in [true, false] {
        let (g, journal) = scales_and_season(scales_first);
        let expected = if scales_first { 4 } else { 3 };
        assert_eq!(plus(&g, 2), Quantity::from(expected));
        let scales = key(&g, "Hardened Scales", 0);
        let season = key(&g, "Doubling Season", 1);
        let order = if scales_first {
            vec![scales, season]
        } else {
            vec![season, scales]
        };
        assert_eq!(
            counter_lineage(&journal, Driver::object(&g, 2)),
            vec![(Quantity::from(expected), order)]
        );
        checked(&g);
        assert_recoverable((&g).into());
    }
}

/// Fixed counters on a card's entry (CR 122.6, 614.1c): Faithful Watchdog
/// enters with three, (3 + 1) × 2 = 8 under Scales then Season. The
/// entering spell is the choice's subject.
#[test]
fn entry_counters_on_a_card_are_replaced() {
    let p = board(&[FAITHFUL_WATCHDOG, HARDENED_SCALES, DOUBLING_SEASON])
        .permanent_or_hand("Faithful Watchdog", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Hardened Scales", 0, 0, false)
        .permanent_or_hand("Doubling Season", 0, 0, false)
        .libraries("Island", 6)
        .prepare();
    let mut g = Game::with_trace(p, TraceMode::Stream);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    let spell = Driver::object(&g, 0);
    let d = until_choice(&mut g);
    assert_eq!(
        d.reason,
        Reason::Replacement {
            affected: Some(TargetEntity::Object { object: spell })
        }
    );
    let scales = named(&g, "Hardened Scales");
    pick(&mut g, &d, &[scales]);
    let d = until_choice(&mut g);
    assert_eq!(d.reason, Reason::Priority);
    assert_eq!(plus(&g, 0), Quantity::from(8));
    checked(&g);
    assert_recoverable((&g).into());
}

/// Doubling Season's effect-only counter clause sees entry counters
/// (CR 614.16, 306.5b, 715.3a): a Saga enters with two lore counters, so
/// chapters I and II each trigger once; the precombat-main lore counter is
/// a turn-based action and is not doubled.
#[test]
fn saga_entry_lore_is_doubled_but_its_turn_based_lore_is_not() {
    let p = board(&[HISTORY_OF_BENALIA, DOUBLING_SEASON])
        .permanent_or_hand("History of Benalia", 0, 0, true)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Doubling Season", 0, 0, false)
        .libraries("Island", 6)
        .prepare();
    let mut g = Game::with_trace(p, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    for _ in 0..48 {
        let d = Driver::request(&mut g, u64::MAX);
        if d.reason == Reason::Priority
            && g.state.rules.stack.is_empty()
            && g.current(Driver::object(&g, 0))
                .is_ok_and(|o| o.zone == Zone::Battlefield)
        {
            break;
        }
        match d.reason {
            Reason::OrderTriggers => {
                let Shape::Order { items, .. } = &d.shape else {
                    panic!("{d:?}")
                };
                g.respond(
                    d.player,
                    d.id,
                    Answer::Order {
                        order: items.clone(),
                    },
                )
                .unwrap();
            }
            _ => Driver::pass(&mut g),
        }
    }
    let saga = g.current(Driver::object(&g, 0)).unwrap();
    assert_eq!(
        saga.counter_count(&kir::CounterKind::Lore),
        Quantity::from(2)
    );
    let knights = g
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card))
        .count();
    // Two chapter triggers, each creating one Knight doubled to two.
    assert_eq!(knights, 4);
    checked(&g);
    assert_recoverable((&g).into());
}

/// "Proliferate. / Draw a card."
const CONTENTIOUS_PLAN: &str = record!("2fc6de19-9d04-422b-90bc-eee2f9f8c84c");

fn loyalty(g: &Game, card: u32) -> Quantity {
    g.current(Driver::object(g, card))
        .unwrap()
        .loyalty_counters
        .clone()
}

/// Cost versus effect origin (CR 118.11, 306.5b, 614.16). Doubling Season's
/// counter clause is effect-only: Jace Beleren's intrinsic entry loyalty is
/// a replacement's placement and doubles to six; its +2 loyalty cost stays
/// +2; a resolving proliferate is an effect and puts two.
#[test]
fn doubling_season_doubles_effects_but_not_a_loyalty_cost() {
    let p = board(&[super::planeswalker::JACE, DOUBLING_SEASON, CONTENTIOUS_PLAN])
        .permanent_or_hand("Jace Beleren", 0, 0, true)
        .permanent_or_hand("Contentious Plan", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Doubling Season", 0, 0, false)
        .libraries("Island", 8)
        .prepare();
    let mut g = Game::with_trace(p, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[2, 3, 4]);
    until_choice(&mut g);
    assert_eq!(loyalty(&g, 0), Quantity::from(6));
    let jace = Driver::object(&g, 0);
    g.actual_journal = Some(Box::default());
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: jace,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!(d.reason, Reason::Priority);
    assert_eq!(loyalty(&g, 0), Quantity::from(8));
    let journal = *g.actual_journal.take().unwrap();
    let cost: Vec<_> = journal
        .actuals
        .iter()
        .filter(|a| a.counters().is_some())
        .map(|a| {
            (
                a.origin.root,
                a.lineage.is_some(),
                a.counters().unwrap().delta(),
            )
        })
        .collect();
    assert_eq!(
        cost,
        vec![(Root::Cost(CostOf::Loyalty), false, Quantity::from(2))]
    );
    until_choice(&mut g);
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[5, 6]);
    crate::proliferate(&mut g, 0, &[(jace, true)], None);
    until_choice(&mut g);
    assert_eq!(loyalty(&g, 0), Quantity::from(10));
    checked(&g);
    assert_recoverable((&g).into());
}

fn gird_at_two_players(active_replacements: bool, reverse: bool) -> (Game, [ObjectId; 2]) {
    let mut board = board(&[GIRD_FOR_BATTLE, HARDENED_SCALES, DOUBLING_SEASON])
        .permanent_or_hand("Gird for Battle", 0, 0, true)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 2, 2, false)
        .permanent_or_hand("Hardened Scales", 2, 2, false)
        .permanent_or_hand("Doubling Season", 2, 2, false);
    if active_replacements {
        board = board
            .permanent_or_hand("Hardened Scales", 0, 0, false)
            .permanent_or_hand("Doubling Season", 0, 0, false);
    }
    let mut game = Game::new(board.libraries("Island", 6).prepare());
    let bears = [Driver::object(&game, 2), Driver::object(&game, 3)];
    let mut targets = bears;
    if reverse {
        targets.reverse();
    }
    Driver::cast(&mut game, CardId(0));
    let d = Driver::request(&mut game, u64::MAX);
    pick(&mut game, &d, &targets);
    Driver::pay(&mut game, &[1]);
    (game, bears)
}

#[test]
fn simultaneous_replacement_choices_follow_apnap_in_either_target_order() {
    // CR 616.1, 101.4: both orders ask the active player first. The
    // target order only determines the members' positions in the batch.
    for reverse in [false, true] {
        let (mut game, [ours, theirs]) = gird_at_two_players(true, reverse);
        let first = until_choice(&mut game);
        assert_eq!(first.player, P0);
        assert_eq!(
            first.reason,
            Reason::Replacement {
                affected: Some(TargetEntity::Object { object: ours })
            }
        );
        let scales = Driver::object(&game, 6);
        pick(&mut game, &first, &[scales]);
        let second = until_choice(&mut game);
        assert_eq!(second.player, PlayerId(2));
        assert_eq!(
            second.reason,
            Reason::Replacement {
                affected: Some(TargetEntity::Object { object: theirs })
            }
        );
        assert_eq!(plus(&game, 2), Quantity::zero());
        assert_eq!(plus(&game, 3), Quantity::zero());
        let season = Driver::object(&game, 5);
        pick(&mut game, &second, &[season]);
        // An unrelated departure leaves both accepted answers applicable.
        game.concede(PlayerId(1)).unwrap();
        assert_eq!(until_choice(&mut game).reason, Reason::Priority);
        assert_eq!(plus(&game, 2), Quantity::from(4));
        assert_eq!(plus(&game, 3), Quantity::from(3));
        assert_recoverable((&game).into());
    }
}

#[test]
fn a_concession_rebuilds_a_suspended_order_and_restores() {
    // CR 800.4a: the opponent's Bear and both replacement sources leave
    // immediately. The survivor still gets the original single counter.
    let (mut game, [_, theirs]) = gird_at_two_players(false, true);
    let opponent = PlayerId(2);
    let request = until_choice(&mut game);
    assert_eq!(request.player, opponent);
    assert_eq!(
        request.reason,
        Reason::Replacement {
            affected: Some(TargetEntity::Object { object: theirs })
        }
    );
    assert_eq!(plus(&game, 2), Quantity::zero());
    game.concede(opponent).unwrap();
    assert_recoverable((&game).into());
    assert!(matches!(
        game.advance(Budget::new(1)),
        Advance::Suspended { .. }
    ));
    assert_eq!(game.live_players(), vec![P0, PlayerId(1), PlayerId(3)]);
    assert!(game.current(theirs).is_err());
    assert_eq!(plus(&game, 2), Quantity::zero());
    assert_recoverable((&game).into());
    let snapshot = game.snapshot().unwrap();
    let mut restored = restore_snapshot(&game, &snapshot);
    for replay in [&mut game, &mut restored] {
        assert_eq!(until_choice(replay).reason, Reason::Priority);
        assert_eq!(plus(replay, 2), Quantity::from(1));
    }
    assert_eq!(restored.snapshot().unwrap(), game.snapshot().unwrap());
    assert_recoverable((&game).into());
}

const UNCLAIMED_TERRITORY: &str = record!("584b15f2-6ae9-413a-8b8d-9244dbea4878");
const SECLUDED_COURTYARD: &str = record!("79ba18fd-f184-43c1-86df-56ee18ce806c");
const CAVERN_OF_SOULS: &str = record!("89ca686a-7c72-4d8f-9290-e89635624a83");

fn play_land(g: &mut Game, id: u32) {
    let object = Driver::object(g, id);
    Driver::action(g, Action::PlayLand { object });
}

fn answer_candidate(g: &mut Game, decision: &Decision<Rules>, candidate: Candidate<Rules>) {
    let answer = decision.pick_one(&candidate).unwrap();
    g.respond(decision.player, decision.id, answer).unwrap();
}

#[test]
fn chosen_creature_type_mana_can_only_pay_the_linked_purchase() {
    let elf = kir::CreatureType::from_name("Elf").unwrap();
    for (raw, land, spell, protects) in [
        (
            UNCLAIMED_TERRITORY,
            "Unclaimed Territory",
            "Llanowar Elves",
            false,
        ),
        (
            SECLUDED_COURTYARD,
            "Secluded Courtyard",
            "Grizzly Bears",
            false,
        ),
        (CAVERN_OF_SOULS, "Cavern of Souls", "Llanowar Elves", true),
    ] {
        let mut g = Game::new(
            board(&[raw])
                .permanent_or_hand(land, 0, 0, true)
                .permanent_or_hand(spell, 0, 0, true)
                .libraries("Island", 6)
                .prepare(),
        );
        play_land(&mut g, 0);
        let request = Driver::request(&mut g, 1);
        assert_eq!(request.player, PlayerId(0));
        assert!(matches!(request.reason, Reason::Replacement { .. }));
        assert!(matches!(
            g.current(Driver::object(&g, 0)).unwrap().zone,
            Zone::Hand { .. }
        ));
        checked(&g);
        for seat in 1..4 {
            let QueryResult::Complete(QueryValue::Observation(observed)) =
                g.observe(PlayerId(seat), Budget::unlimited())
            else {
                panic!("missing observation");
            };
            assert!(observed.decision.is_none());
            assert!(
                observed
                    .view
                    .objects
                    .iter()
                    .all(|o| o.oracle_id != lowered(raw).oracle_id)
            );
        }
        assert_recoverable((&g).into());
        answer_candidate(&mut g, &request, Candidate::CreatureType { kind: elf });
        Driver::request(&mut g, 1);
        let land = Driver::object(&g, 0);
        assert_eq!(
            g.current(land).unwrap().entry_selection,
            Some(EntrySelection::CreatureType { kind: elf })
        );
        Driver::cast(&mut g, CardId(1));
        let request = Driver::request(&mut g, 1);
        let source = request
            .index(&Candidate::Action {
                action: Action::ActivateMana { object: land },
            })
            .unwrap();
        g.respond(
            request.player,
            request.id,
            Answer::Pay {
                pay: PayAnswer::Activate { source },
            },
        )
        .unwrap();
        let request = Driver::request(&mut g, 1);
        answer_candidate(
            &mut g,
            &request,
            Candidate::ManaAbility {
                ability: ManaAbilityIdentity::Printed { index: 1 },
            },
        );
        let request = Driver::request(&mut g, 1);
        answer_candidate(&mut g, &request, Candidate::Color { color: Color::G });
        let request = Driver::request(&mut g, 1);
        let Shape::Pay { pool, .. } = &request.shape else {
            panic!("{request:?}");
        };
        assert_eq!(
            pool.restricted.len(),
            usize::from(spell == "Llanowar Elves")
        );
        let held = &g.state.rules.players[0].restricted_mana;
        assert_eq!(held.len(), 1);
        assert_recoverable((&g).into());
        let restricted = held.clone();
        Driver::answer(
            &mut g,
            1,
            Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: true,
                },
            },
        );
        if spell == "Llanowar Elves" {
            Driver::answer(
                &mut g,
                1,
                Answer::Pay {
                    pay: PayAnswer::SpendRestricted {
                        unrestricted: Default::default(),
                        restricted,
                    },
                },
            );
            Driver::request(&mut g, 1);
            assert!(g.state.rules.players[0].restricted_mana.is_empty());
            assert_eq!(
                g.state.rules.stack.last().unwrap().mana_uncounterable,
                protects
            );
        } else {
            Driver::request(&mut g, 1);
            assert!(g.state.rules.stack.is_empty());
            assert!(g.state.rules.players[0].restricted_mana.is_empty());
        }
        checked(&g);
        assert_recoverable((&g).into());
    }
}
