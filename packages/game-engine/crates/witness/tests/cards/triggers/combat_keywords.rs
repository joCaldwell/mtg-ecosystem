//! Combat-triggered keywords lowered to their defining triggers, from exact
//! current-cut source on private boards: CR 702.83 (exalted), 702.116
//! (retired Myriad), 702.105 (dethrone), 702.149 (training), 702.130 (afflict),
//! 702.23 (rampage), 702.121 (melee), 702.91 (battle cry) and 702.25
//! (flanking).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_core::HistoryFact;

const IGNOBLE_HIERARCH: &str = record!("c8de43a3-ebd3-4000-b343-a6ffed11d34d");
const NOBLE_HIERARCH: &str = record!("98aa9424-5912-4bd6-9300-b3972a31d8af");
const CATHEDRAL_OF_WAR: &str = record!("5ff647e4-730a-498f-8f2c-5bd64d5a9780");
const GRENZOS_CUTTHROAT: &str = record!("9a133991-8a7a-4bfd-b0ae-d76433450c03");
const KHENRA_ETERNAL: &str = record!("91b46b22-8062-434b-8432-5ed1062ccaf9");
const DEPUTIZED_PROTESTER: &str = record!("09947592-1730-4c1c-bfa5-be53a68d6919");
const BENALISH_CAVALRY: &str = record!("0bf619f9-4b19-404c-995f-f23a4b859dd4");
const SPEAKER_OF_THE_HEAVENS: &str = record!("e4bacf1b-0a45-4c73-857d-dffadb7e6fa5");
const CAT_COLLECTOR: &str = record!("52f1b5a4-62ff-44de-80da-503d4e52d312");

fn power_toughness(g: &Game, object: ObjectId) -> (Option<Quantity>, Option<Quantity>) {
    let c = g.characteristics(object).unwrap();
    (c.power, c.toughness)
}

fn pt(power: i64, toughness: i64) -> (Option<Quantity>, Option<Quantity>) {
    (Some(power.into()), Some(toughness.into()))
}

/// Declare `attacks` and stop with the declaration's triggers on the stack
/// (or none), answering every other decision with the default.
fn declare(g: &mut Game, attacks: &[(ObjectId, PlayerId)]) {
    let mut declared = false;
    for _ in 0..256 {
        let d = Driver::request(g, u64::MAX);
        if declared && d.reason == Reason::Priority {
            return;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => {
                declared = true;
                d.attack(attacks.to_vec())
            }
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("the attack was never declared");
}

fn triggers_of(g: &Game, source: ObjectId) -> usize {
    g.state
        .rules
        .stack
        .iter()
        .filter(|s| s.source == Some(source) && matches!(s.kind, StackKind::Triggered { .. }))
        .count()
}

/// Four seats. Grizzly Bears attacks alone: Ignoble Hierarch's and Cathedral
/// of War's exalted each trigger (a land's too, CR 702.83a) and Bears gets
/// +2/+2. The opponent's Noble Hierarch does not trigger: the attacker is
/// not a creature its controller controls. Each instance triggers
/// separately (CR 702.83b).
#[test]
fn exalted_instances_each_pump_the_creature_attacking_alone() {
    let mut g = Game::with_trace(
        prepare(
            board(
                &[IGNOBLE_HIERARCH, NOBLE_HIERARCH, CATHEDRAL_OF_WAR],
                TurnStep::BeginningCombat,
            )
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Ignoble Hierarch", 0, 0, false)
            .permanent_or_hand("Cathedral of War", 0, 0, false)
            .permanent_or_hand("Noble Hierarch", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    let (bears, ignoble, cathedral, noble) = (
        Driver::object(&g, 0),
        Driver::object(&g, 1),
        Driver::object(&g, 2),
        Driver::object(&g, 3),
    );
    declare(&mut g, &[(bears, PlayerId(2))]);
    assert_eq!(triggers_of(&g, ignoble), 1);
    assert_eq!(triggers_of(&g, cathedral), 1);
    assert_eq!(triggers_of(&g, noble), 0);
    let mut forged: serde_json::Value = strict_read(&g.snapshot().unwrap()).unwrap();
    let binding = &mut forged["state"]["stack"][0]["kind"]["binding"]["objects"]["attacked"];
    assert_eq!(
        binding["facts"]["object"],
        serde_json::to_value(bears).unwrap()
    );
    assert_eq!(
        binding
            .as_object_mut()
            .unwrap()
            .remove("handles")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let forged: Snapshot = serde_json::from_value(forged).unwrap();
    let mut branch = g.fork();
    branch.state = forged.state;
    assert_eq!(
        branch.validate_state().unwrap_err(),
        "snapshot event object handles invariant"
    );
    checked(&g);
    settle(&mut g);
    assert_eq!(power_toughness(&g, bears), pt(4, 4));
    assert_eq!(power_toughness(&g, ignoble), pt(0, 1));
    assert_recoverable((&g).into());
}

/// Drive a combat: declare `attacks`, answer optional effects from
/// `accept` in order, declare no blocks, order triggers as offered, and stop
/// when `stop` holds.
fn combat(
    g: &mut Game,
    attacks: &[(ObjectId, PlayerId)],
    accept: &mut std::collections::VecDeque<bool>,
    stop: impl Fn(&Game) -> bool,
) {
    for _ in 0..512 {
        let d = Driver::request(g, u64::MAX);
        if stop(g) {
            return;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(attacks.to_vec()),
            Reason::Blockers => d.block(vec![]),
            Reason::Targets { .. } => d.pick_one(&d.candidates[0].clone()).unwrap(),
            Reason::OptionalEffect => {
                let flag = if accept.pop_front().expect("an optional answer") {
                    Flag::Accept
                } else {
                    Flag::Decline
                };
                d.pick_one(&Candidate::Flag { flag }).unwrap()
            }
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("the combat never reached its stop");
}

/// Speaker of the Heavens attacks without tapping. Its damage and Vampire
/// Nighthawk's damage simultaneously produce separate gains (CR 508.1f,
/// 702.20b, 702.15e). Only the first gain matches Cat Collector.
#[test]
fn combat_actuals_publish_taps_and_one_lifelink_gain_per_source() {
    check_combat_actuals(false);
}

fn check_combat_actuals(doubled: bool) {
    let mut catalog = catalog_with(compiled(&[SPEAKER_OF_THE_HEAVENS, CAT_COLLECTOR], false));
    if doubled {
        crate::replacements::add_quantity_fixture(
            &mut catalog,
            mtg_contracts::kir::QuantityEvent::GainLife,
            QuantityModification::Multiply {
                factor: Quantity::from(2),
            },
        );
    }
    let prepared = prepare(
        Board::new(catalog, "e3-lifelink-replacement")
            .step(TurnStep::BeginningCombat)
            .permanent_or_hand("Speaker of the Heavens", 0, 0, false)
            .permanent_or_hand("Vampire Nighthawk", 0, 0, false)
            .permanent_or_hand("Cat Collector", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false),
    );
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let player = PlayerId(0);
    let defender = PlayerId(1);
    let speaker = Driver::object(&g, 0);
    let nighthawk = Driver::object(&g, 1);
    let collector = Driver::object(&g, 2);
    g.actual_journal = Some(Box::default());
    combat(
        &mut g,
        &[(speaker, defender), (nighthawk, defender)],
        &mut Default::default(),
        |g| g.state.rules.turn.step == TurnStep::EndCombat,
    );
    let journal = g.actual_journal.take().unwrap();
    let hits: Vec<_> = journal
        .actuals
        .iter()
        .filter_map(|member| match member.facet(FacetKind::Damage) {
            Some(Facet::Damage {
                kind,
                hit,
                assigned,
                replacements,
                ..
            }) => {
                assert_eq!(*kind, DamageKind::Combat);
                assert_eq!(hit.controller, player);
                assert_eq!(hit.recipient, DamageRecipient::Player { player: defender });
                assert_eq!(assigned, &hit.amount);
                assert!(replacements.is_empty());
                Some((member.group.clone(), hit.source.object, hit.amount.clone()))
            }
            _ => None,
        })
        .collect();
    let [
        (group, first_source, first_amount),
        (other_group, second_source, second_amount),
    ] = hits.as_slice()
    else {
        panic!("expected two combat damage members");
    };
    assert!(group.is_some());
    assert_eq!(group, other_group);
    assert_eq!(
        (*first_source, first_amount, *second_source, second_amount),
        (speaker, &1.into(), nighthawk, &2.into())
    );
    assert_eq!(
        turn_history(&g, usize::from(defender.0))
            .filter_map(|fact| match fact {
                HistoryFact::Damaged {
                    combat: true,
                    source,
                    ..
                } => Some(source.object),
                _ => None,
            })
            .collect::<std::collections::BTreeSet<_>>(),
        std::collections::BTreeSet::from([Some(speaker), Some(nighthawk)])
    );
    let taps: Vec<_> = journal
        .actuals
        .iter()
        .filter_map(|member| match member.facet(FacetKind::TapStatus) {
            Some(Facet::TapStatus { object, tapped, .. }) => Some((*object, *tapped)),
            _ => None,
        })
        .collect();
    assert_eq!(taps, [(nighthawk, true)]);
    assert!(!g.current(speaker).unwrap().tapped);

    let gains: Vec<_> = journal
        .actuals
        .iter()
        .filter_map(|member| match member.facet(FacetKind::Life) {
            Some(Facet::Life(change)) if change.current > change.previous => Some((member, change)),
            _ => None,
        })
        .collect();
    let [(first, speaker_gain), (second, nighthawk_gain)] = gains.as_slice() else {
        panic!("expected two distinct lifelink gains");
    };
    assert_eq!(first.group, second.group);
    assert!(first.group.is_some());
    let factor = if doubled { 2 } else { 1 };
    for member in [first, second] {
        assert_eq!(
            member.lineage.as_ref().map(|l| l.applied.len()),
            doubled.then_some(1)
        );
    }
    assert_eq!(
        (
            speaker_gain.player,
            speaker_gain.source,
            speaker_gain.amount()
        ),
        (player, Some(speaker), factor.into())
    );
    assert_eq!(
        (
            nighthawk_gain.player,
            nighthawk_gain.source,
            nighthawk_gain.amount()
        ),
        (player, Some(nighthawk), (2 * factor).into())
    );
    let gains: Vec<_> = journal
        .ledger
        .records
        .iter()
        .filter_map(|row| match &row.fact {
            HistoryFact::Life { gain: true, amount } if row.player == player => {
                Some(amount.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(gains, [factor.into(), (2 * factor).into()]);
    assert_eq!(
        g.trace()
            .diagnostics()
            .filter(|e| {
                matches!(e, Event::TriggerCollected { source, .. } if *source == Some(collector))
            })
            .count(),
        1
    );
    assert_recoverable((&g).into());
}

fn plus_one(g: &Game, object: ObjectId) -> Quantity {
    g.current(object).unwrap().plus_one_counters.clone()
}

/// Four seats at 40, 40, 30 and 40 life. Grenzo's Cutthroat attacking seat
/// 1, tied with seats 0 and 3 for the most life, gets a +1/+1 counter;
/// attacking seat 2 it gets none (CR 702.105a, read at the declaration).
#[test]
fn dethrone_counts_only_an_attack_on_the_player_with_the_most_life() {
    for (defender, counters) in [(1, 1), (2, 0)] {
        let mut g = Game::with_trace(
            prepare(
                board(&[GRENZOS_CUTTHROAT], TurnStep::BeginningCombat)
                    .life(PlayerId(2), Quantity::from(30))
                    .permanent_or_hand("Grenzo's Cutthroat", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        let cutthroat = Driver::object(&g, 0);
        declare(&mut g, &[(cutthroat, PlayerId(defender))]);
        assert_eq!(triggers_of(&g, cutthroat), counters);
        settle(&mut g);
        assert_eq!(plus_one(&g, cutthroat), Quantity::from(counters as i64));
        assert_recoverable((&g).into());
    }
}

/// Drive a combat with explicit blocks by `blocks`, stopping at the first
/// priority in the declare blockers step with an empty stack.
fn blocked_combat(g: &mut Game, attacks: &[(ObjectId, PlayerId)], blocks: &[(ObjectId, ObjectId)]) {
    for _ in 0..512 {
        let d = Driver::request(g, u64::MAX);
        if g.state.rules.turn.step == TurnStep::DeclareBlockers
            && d.reason == Reason::Priority
            && g.state.rules.stack.is_empty()
        {
            return;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(attacks.to_vec()),
            Reason::Blockers => d.block(
                blocks
                    .iter()
                    .copied()
                    .filter(|(b, _)| g.current(*b).unwrap().controller == d.player)
                    .collect(),
            ),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            Reason::Discard | Reason::ResolveDiscard => {
                d.pick_one(&d.candidates[0].clone()).unwrap()
            }
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("the blocks were never declared");
}

/// Four seats. Two Khenra Eternals ("Afflict 1") attack seats 1 and 2; seat
/// 2 blocks its attacker. Only that Eternal's defending player, seat 2,
/// loses 1 life (CR 702.130a, 506.2); seat 1, not blocking, loses none.
#[test]
fn afflict_makes_the_blocking_defender_lose_life() {
    let mut g = Game::with_trace(
        prepare(
            board(&[KHENRA_ETERNAL], TurnStep::BeginningCombat)
                .permanent_or_hand("Khenra Eternal", 0, 0, false)
                .permanent_or_hand("Khenra Eternal", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 2, 2, false),
        ),
        TraceMode::Detailed,
    );
    let (first, second, bears) = (
        Driver::object(&g, 0),
        Driver::object(&g, 1),
        Driver::object(&g, 2),
    );
    let life = |g: &Game, p: usize| g.state.rules.players[p].life.clone();
    let before = [life(&g, 1), life(&g, 2)];
    blocked_combat(
        &mut g,
        &[(first, PlayerId(1)), (second, PlayerId(2))],
        &[(bears, second)],
    );
    let mut lost = before[1].clone();
    lost.subtract(&Quantity::from(1));
    assert_eq!([life(&g, 1), life(&g, 2)], [before[0].clone(), lost]);
    checked(&g);
    assert_recoverable((&g).into());
}

/// Four seats. Deputized Protester (2/1, melee) attacks seat 1 and Grizzly
/// Bears attacks seat 2: two opponents were attacked, so the Protester gets
/// +2/+2 (CR 702.121a). Attacking alone it gets +1/+1.
#[test]
fn melee_counts_each_opponent_attacked_this_combat() {
    for (with_bears, expected) in [(true, pt(4, 3)), (false, pt(3, 2))] {
        let mut g = Game::with_trace(
            prepare(
                board(&[DEPUTIZED_PROTESTER], TurnStep::BeginningCombat)
                    .permanent_or_hand("Deputized Protester", 0, 0, false)
                    .permanent_or_hand("Grizzly Bears", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        let (protester, bears) = (Driver::object(&g, 0), Driver::object(&g, 1));
        let mut attacks = vec![(protester, PlayerId(1))];
        if with_bears {
            attacks.push((bears, PlayerId(2)));
        }
        declare(&mut g, &attacks);
        assert_eq!(triggers_of(&g, protester), 1);
        settle(&mut g);
        assert_eq!(power_toughness(&g, protester), expected);
        assert_recoverable((&g).into());
    }
}

/// Benalish Cavalry (2/2, flanking) is blocked by Grizzly Bears and by the
/// opponent's own Benalish Cavalry. Flanking triggers once, for the blocker
/// without flanking (CR 702.25a): the Bears become 1/1, the other Cavalry
/// stays 2/2. Damage then kills the Bears.
#[test]
fn flanking_shrinks_each_blocker_without_flanking() {
    let mut g = Game::with_trace(
        prepare(
            board(&[BENALISH_CAVALRY], TurnStep::BeginningCombat)
                .permanent_or_hand("Benalish Cavalry", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Benalish Cavalry", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    let [cavalry, bears, other] = [0, 1, 2].map(|i| Driver::object(&g, i));
    assert!(
        g.definition(CardId(0))
            .unwrap()
            .keywords
            .contains(&KeywordAbility::Flanking)
    );
    blocked_combat(
        &mut g,
        &[(cavalry, PlayerId(1))],
        &[(bears, cavalry), (other, cavalry)],
    );
    assert_eq!(power_toughness(&g, bears), pt(1, 1));
    assert_eq!(power_toughness(&g, other), pt(2, 2));
    assert_eq!(power_toughness(&g, cavalry), pt(2, 2));
    checked(&g);
    assert_recoverable((&g).into());
}

// CR 508.6, 702.121a: attacking Jace still triggers melee. Only the optional
// direct attack on another opponent adds to its bonus.
