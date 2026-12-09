//! Track 3A wave W10: variable, hybrid and Phyrexian mana costs, cycling,
//! kicker, flashback, a spell's additional sacrifice and activation cost
//! terms, from exact current-cut source on private boards. Every choice is
//! checked for state validity and an exact snapshot round trip; every
//! finished resolution replays from its journal.
//! Pinned CR 107.3a, 107.4e-f, 109.1, 118.3, 119.4, 122.1, 601.2b/f-h,
//! 602.2b, 608.2b, 701.21a, 702.29a, 702.33a/d, 702.34a, 734.1:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::HybridPayment;
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;
use mtg_witness::record;

fn answer_candidate(game: &mut Game, decision: &Decision<Rules>, candidate: Candidate<Rules>) {
    let answer = decision.pick_one(&candidate).unwrap();
    game.reply(decision, answer);
}

mod activation_conditions;
mod activation_history;
mod activation_order;
mod alternative_costs;
mod announced_activations;
mod cast_and_life_keywords;
mod chosen_objects;
mod conditional_modes;
mod counter_placement;
pub(crate) use counter_placement::add_creature_counter_replacement;
mod graveyard_and_target_costs;
mod keyword_actions;
mod modal_and_text_costs;
mod monocolored_hybrid;
mod printed_alternatives;
mod target_counts;
mod vehicles;

const BLAZE: &str = record!("0596920f-9946-42f4-a03b-24aab67f9f1b");
const BOROS_RECRUIT: &str = record!("00abb43b-550f-42d2-9049-61ac56ff5d8d");
const VAULT_SKIRGE: &str = record!("64cf5d59-7bcd-4b0b-a160-c8468d4c0f60");
const LAY_WASTE: &str = record!("04cc9d99-69a9-499b-91bc-f2f30d217bdd");
const TOLARIAN_GEYSER: &str = record!("d2240ce8-0bd6-4c4f-a73e-fb0a2af5bfac");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
const BONE_SPLINTERS: &str = record!("0c936582-d4c0-4da8-bc7e-49da5a433939");
const GREED: &str = record!("1ff62220-be95-4901-b8d8-812b9a1a1b0a");
const SPIKE_FEEDER: &str = record!("5b147eab-39dd-4c2a-8f59-d778037788aa");
const QUAGMIRE_DRUID: &str = record!("560e1e81-6675-4d08-8e82-cdf1abd4b3d0");
const GUTTERSNIPE: &str = record!("c6bdaf76-6a03-4695-9c4b-f040e73435af");
const CORROSIVE_GALE: &str = record!("6143073f-4110-4a37-bc0c-89fbda2fc839");

/// A main-phase board whose catalog adds `cards`, each compiled
/// from frozen source and checked against its expected execution tiers, if given.
fn board(cards: &[(&str, Option<Tiers>)]) -> Board {
    board_with_catalog(cards, FixtureCatalog::Witness.get().clone())
}

fn board_with_catalog(cards: &[(&str, Option<Tiers>)], mut catalog: Catalog) -> Board {
    for &(raw, expected_tiers) in cards {
        let def = match expected_tiers {
            Some(tiers) => mtg_witness::lower_tiers(raw, tiers),
            None => mtg_witness::lower(raw),
        };
        catalog.definitions.push(def);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::from_catalog(catalog, "r4-cost-witness")
}

/// Answer the pending one-slot pick with exactly `candidates`.
fn pick(g: &mut Game, seat: u8, reason: Reason<Rules>, candidates: &[Candidate<Rules>]) {
    let d = g.expect_decision(seat, reason);
    let picks = candidates.iter().map(|c| d.index(c).unwrap()).collect();
    g.reply(&d, Answer::Pick { picks: vec![picks] });
}

/// Blaze: "Blaze deals X damage to any target." X is announced before
/// targets, adds that much generic mana, counts on the stack and is the
/// damage dealt (CR 107.3a, 601.2b, 601.2f).
#[test]
fn blaze_announces_x_pays_it_and_deals_that_much_damage() {
    let prepared = board(&[(BLAZE, Some(Tiers::EXECUTES))])
        .hand(0, "Blaze")
        .battlefield_n(0, "Mountain", 3)
        .battlefield(1, "Colossal Dreadmaw")
        .libraries("Island", 2)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let before = g.life(1);
    Driver::cast(&mut g, CardId(0));
    let d = g.expect_decision(0, Reason::AnnounceX);
    assert!(matches!(d.shape, Shape::Number { .. }), "{d:?}");
    g.reply(&d, Answer::Number { value: 2.into() });
    let d = g.req();
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    assert_restorable(&g);
    let player = d
        .candidates
        .iter()
        .position(|c| matches!(c, Candidate::Player { player } if *player == PlayerId(1)))
        .unwrap();
    g.reply(
        &d,
        Answer::Pick {
            picks: vec![vec![u32::try_from(player).unwrap()]],
        },
    );
    // CR 202.3e: X counts toward the mana value of the spell on the stack;
    // the total is locked as the mana window opens (CR 601.2f).
    let d = g.req();
    assert!(matches!(d.reason, Reason::Mana { .. }), "{d:?}");
    assert_restorable(&g);
    let entry = g.state.rules.stack.last().unwrap();
    assert_eq!(entry.x, Some(2.into()));
    assert_eq!(
        entry.total_cost,
        ManaCost {
            generic: 2.into(),
            colored: vec![Color::R],
        }
    );
    // CR 702.34a: only flashback casts a spell from a graveyard.
    let mut forged = g.fork();
    forged.state.rules.stack[0].cast_from = Zone::Graveyard { owner: PlayerId(0) };
    assert!(
        forged
            .validate_state()
            .unwrap_err()
            .contains("casting origin")
    );
    Driver::pay(&mut g, &[1, 2, 3]);
    g.settle_and_recover();
    assert_eq!(g.life(1), plus(&before, -2));
    assert_eq!(g.card_zone(0), Some(Zone::Graveyard { owner: PlayerId(0) }));
}

/// Boros Recruit ({R/W}) and Vault Skirge ({1}{B/P}): each hybrid symbol
/// is announced as one of its alternatives; a Phyrexian symbol paid with
/// life costs 2 life, which a player with less than 2 life cannot pay
/// (CR 107.4e-f, 119.4, 601.2f-h). An unpayable announcement reverses
/// the cast (CR 734.1).
#[test]
fn hybrid_and_phyrexian_symbols_are_announced_and_paid() {
    let prepared = board(&[
        (BOROS_RECRUIT, Some(Tiers::EXECUTES)),
        (VAULT_SKIRGE, Some(Tiers::EXECUTES)),
    ])
    .hand(0, "Boros Recruit")
    .battlefield(0, "Plains")
    .empty_libraries()
    .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    let d = g.expect_decision(0, Reason::ManaCostChoices);
    let offered: Vec<_> = d.candidates.clone();
    assert_eq!(
        offered,
        vec![
            Candidate::HybridPayment {
                payment: HybridPayment::Mana(Color::R)
            },
            Candidate::HybridPayment {
                payment: HybridPayment::Mana(Color::W)
            },
        ]
    );
    pick(
        &mut g,
        0,
        Reason::ManaCostChoices,
        &[Candidate::HybridPayment {
            payment: HybridPayment::Mana(Color::W),
        }],
    );
    Driver::pay(&mut g, &[1]);
    g.settle_and_recover();
    assert_eq!(g.card_zone(0), Some(Zone::Battlefield));

    for (start, payment, paid) in [
        (20, HybridPayment::PayTwoLife, true),
        (2, HybridPayment::PayTwoLife, true),
        (1, HybridPayment::PayTwoLife, false),
        (1, HybridPayment::Mana(Color::B), true),
    ] {
        let prepared = board(&[(VAULT_SKIRGE, Some(Tiers::EXECUTES))])
            .hand(0, "Vault Skirge")
            .battlefield_n(0, "Swamp", 2)
            .life(PlayerId(0), start.into())
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        pick(
            &mut g,
            0,
            Reason::ManaCostChoices,
            &[Candidate::HybridPayment { payment }],
        );
        let lands: &[u32] = if payment == HybridPayment::PayTwoLife {
            &[1]
        } else {
            &[1, 2]
        };
        Driver::pay(&mut g, lands);
        let d = g.req();
        assert_restorable(&g);
        if paid {
            let life_paid = if payment == HybridPayment::PayTwoLife {
                2
            } else {
                0
            };
            assert_eq!(g.life(0), plus(&start.into(), -life_paid));
            if start - life_paid > 0 {
                assert_eq!(d.reason, Reason::Priority);
                g.settle_and_recover();
                assert_eq!(g.card_zone(0), Some(Zone::Battlefield));
            }
        } else {
            // CR 119.4: 1 life cannot pay 2 life; the cast is reversed.
            assert_eq!(d.reason, Reason::Priority);
            assert!(g.state.rules.stack.is_empty());
            assert_eq!(g.life(0), Quantity::from(1));
            assert_eq!(g.card_zone(0), Some(Zone::Hand { owner: PlayerId(0) }));
            assert_recoverable((&g).into());
        }
    }
}

/// Lay Waste: "Cycling {2}": pay {2} and discard this card from hand to
/// draw a card, at instant speed (CR 702.29a). The discard is public; the
/// drawn card stays hidden from the opponent.
#[test]
fn lay_waste_cycles_from_hand_and_draws_privately() {
    let prepared = board(&[(LAY_WASTE, Some(Tiers::EXECUTES))])
        .hand(0, "Lay Waste")
        .battlefield_n(0, "Mountain", 2)
        .library_card("Storm Crow", 0)
        .library_card("Island", 1)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let lay_waste = g.obj(0);
    let cycle = Action::ActivateAbility {
        object: lay_waste,
        ability: ActivatedAbilityIdentity::Printed { index: 0 },
    };
    assert!(g.priority_actions().contains(&cycle));
    Driver::action(&mut g, cycle);
    assert_restorable(&g);
    Driver::pay(&mut g, &[1, 2]);
    assert_eq!(g.card_zone(0), Some(Zone::Graveyard { owner: PlayerId(0) }));
    g.settle_and_recover();
    let crow = g.obj(3);
    assert_eq!(g.zone(crow), Some(Zone::Hand { owner: PlayerId(0) }));
    assert_eq!(g.hand_cards(0).len(), 1);
    let storm_crow = oracle_id(FixtureCatalog::Witness.get(), "Storm Crow");
    assert!(
        g.observe_seat(0)
            .view
            .objects
            .iter()
            .any(|o| o.oracle_id == storm_crow)
    );
    assert!(
        g.observe_seat(1)
            .view
            .objects
            .iter()
            .all(|o| o.oracle_id != storm_crow)
    );
}

/// Tolarian Geyser: "Kicker {W}. Return target creature to its owner's
/// hand. Draw a card. If this spell was kicked, you gain 3 life." The
/// kicker is declared while casting, adds its cost, and the condition reads
/// that declaration (CR 601.2b, 601.2f, 702.33a, 702.33d).
#[test]
fn tolarian_geyser_reads_whether_its_kicker_was_paid() {
    for kicked in [false, true] {
        let prepared = board(&[(TOLARIAN_GEYSER, Some(Tiers::EXECUTES))])
            .hand(0, "Tolarian Geyser")
            .battlefield_n(0, "Island", 3)
            .battlefield(0, "Plains")
            .battlefield(1, "Grizzly Bears")
            .libraries("Island", 2)
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let before = g.life(0);
        Driver::cast(&mut g, CardId(0));
        let d = g.expect_decision(0, Reason::AdditionalCosts);
        assert_eq!(d.candidates.len(), 1);
        let picks = if kicked { vec![0] } else { vec![] };
        g.reply(&d, Answer::Pick { picks: vec![picks] });
        let bears = g.obj(5);
        Driver::pick_object(&mut g, bears);
        g.req();
        assert_restorable(&g);
        let cost = g.state.rules.stack.last().unwrap().total_cost.clone();
        assert_eq!(
            cost.colored.len(),
            if kicked { 2 } else { 1 },
            "kicker adds {{W}}"
        );
        let lands: &[u32] = if kicked { &[1, 2, 3, 4] } else { &[1, 2, 3] };
        Driver::pay(&mut g, lands);
        g.settle_and_recover();
        assert_eq!(g.card_zone(5), Some(Zone::Hand { owner: PlayerId(1) }));
        assert_eq!(g.hand_cards(0).len(), 1);
        assert_eq!(g.life(0), plus(&before, if kicked { 3 } else { 0 }));
    }
}

/// Think Twice: "Draw a card. Flashback {2}{U}." Cast from its owner's
/// graveyard for the flashback cost at normal timing, it is exiled as it
/// resolves; a cast-trigger observer sees the graveyard cast (CR 601.2i,
/// 702.34a). An abandoned graveyard cast returns the card to the graveyard
/// (CR 734.1), and nobody else, and no card without flashback, is offered
/// a graveyard cast.
#[test]
fn think_twice_flashes_back_from_the_graveyard_into_exile() {
    let prepared = board(&[(THINK_TWICE, Some(Tiers::EXECUTES)), (GUTTERSNIPE, None)])
        .graveyard(0, "Think Twice")
        .graveyard(0, "Lightning Bolt")
        .battlefield(0, "Guttersnipe")
        .battlefield_n(0, "Island", 3)
        .libraries("Island", 2)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let think_twice = g.obj(0);
    let bolt = g.obj(1);
    let offered = g.priority_actions();
    assert!(offered.contains(&Action::Cast { card: think_twice }));
    assert!(!offered.contains(&Action::Cast { card: bolt }));

    // An unfinished payment reverses the cast to the graveyard.
    let mut abandoned = g.fork();
    Driver::cast(&mut abandoned, CardId(0));
    abandoned.req();
    assert_restorable(&abandoned);
    assert_eq!(
        abandoned.state.rules.stack.last().unwrap().total_cost,
        ManaCost {
            generic: 2.into(),
            colored: vec![Color::U],
        }
    );
    Driver::pay(&mut abandoned, &[]);
    assert_restorable(&abandoned);
    assert!(abandoned.state.rules.stack.is_empty());
    assert_eq!(
        abandoned.zone(think_twice),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );

    let opponent = g.life(1);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[3, 4, 5]);
    assert_restorable(&g);
    g.settle_and_recover();
    assert_eq!(g.card_zone(0), Some(Zone::Exile));
    assert_eq!(g.hand_cards(0).len(), 1);
    // Guttersnipe saw the graveyard cast.
    assert_eq!(g.life(1), plus(&opponent, -2));
    // The exiled card is not offered again.
    let exiled = g.obj(0);
    assert!(
        !g.priority_actions()
            .contains(&Action::Cast { card: exiled })
    );
}

/// Bone Splinters: "As an additional cost to cast this spell, sacrifice a
/// creature. Destroy target creature." The sacrifice is chosen after mana
/// and paid with it; with no creature to sacrifice the spell is not offered
/// (CR 601.2b, 601.2h, 701.21a).
#[test]
fn bone_splinters_sacrifices_a_creature_as_it_is_cast() {
    let prepared = board(&[(BONE_SPLINTERS, Some(Tiers::EXECUTES))])
        .hand(0, "Bone Splinters")
        .battlefield(0, "Swamp")
        .battlefield(1, "Colossal Dreadmaw")
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let splinters = g.obj(0);
    assert!(
        !g.priority_actions()
            .contains(&Action::Cast { card: splinters })
    );

    let prepared = board(&[(BONE_SPLINTERS, Some(Tiers::EXECUTES))])
        .hand(0, "Bone Splinters")
        .battlefield(0, "Swamp")
        .battlefield(0, "Grizzly Bears")
        .battlefield(1, "Colossal Dreadmaw")
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let bears = g.obj(2);
    let dreadmaw = g.obj(3);
    Driver::cast(&mut g, CardId(0));
    Driver::pick_object(&mut g, dreadmaw);
    Driver::pay(&mut g, &[1]);
    let d = g.expect_decision(0, Reason::SacrificeCost);
    // Only a creature the caster controls can be sacrificed.
    assert_eq!(d.candidates, vec![Candidate::Object { object: bears }]);
    pick(
        &mut g,
        0,
        Reason::SacrificeCost,
        &[Candidate::Object { object: bears }],
    );
    g.settle_and_recover();
    assert_eq!(g.card_zone(2), Some(Zone::Graveyard { owner: PlayerId(0) }));
    assert_eq!(g.card_zone(3), Some(Zone::Graveyard { owner: PlayerId(1) }));
}

/// Greed: "{B}, Pay 2 life: Draw a card." Life is paid with the mana; a
/// player with less than 2 life is not offered the ability (CR 119.4,
/// 602.2b).
#[test]
fn greed_pays_life_with_mana_and_is_not_offered_without_it() {
    for start in [20, 1] {
        let prepared = board(&[(GREED, Some(Tiers::EXECUTES))])
            .battlefield(0, "Greed")
            .battlefield(0, "Swamp")
            .life(PlayerId(0), start.into())
            .libraries("Island", 2)
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let greed = Action::ActivateAbility {
            object: g.obj(0),
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        };
        if start < 2 {
            assert!(!g.priority_actions().contains(&greed));
            continue;
        }
        Driver::action(&mut g, greed);
        Driver::pay(&mut g, &[1]);
        assert_eq!(g.life(0), plus(&start.into(), -2));
        g.settle_and_recover();
        assert_eq!(g.hand_cards(0).len(), 1);
    }
}

/// Spike Feeder: "This creature enters with two +1/+1 counters on it.
/// Remove a +1/+1 counter from this creature: You gain 2 life." Each
/// activation removes one counter as its cost (CR 122.1, 602.2b).
#[test]
fn spike_feeder_removes_its_own_counters_as_a_cost() {
    let prepared = board(&[(SPIKE_FEEDER, Some(Tiers::EXECUTES))])
        .hand(0, "Spike Feeder")
        .battlefield_n(0, "Forest", 3)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    g.play_spell(0).pay(&[1, 2, 3]).to_priority();
    g.settle_and_recover();
    let feeder = g.obj(0);
    assert_eq!(
        g.current(feeder).unwrap().plus_one_counters,
        Quantity::from(2)
    );
    let gain = Action::ActivateAbility {
        object: feeder,
        ability: ActivatedAbilityIdentity::Printed { index: 1 },
    };
    let before = g.life(0);
    Driver::action(&mut g, gain.clone());
    g.req();
    assert_restorable(&g);
    assert_eq!(
        g.current(feeder).unwrap().plus_one_counters,
        Quantity::from(1)
    );
    g.settle_and_recover();
    assert_eq!(g.life(0), plus(&before, 2));
    // The last counter is paid too: the 0/0 creature dies to the state-based
    // action (CR 704.5f) and its paid ability still resolves (CR 113.7a).
    Driver::action(&mut g, gain.clone());
    g.settle_and_recover();
    assert_eq!(g.card_zone(0), Some(Zone::Graveyard { owner: PlayerId(0) }));
    assert_eq!(g.life(0), plus(&before, 4));
}

/// Corrosive Gale: the last opponents concede while the caster is still
/// announcing the Phyrexian symbol, or X (CR 104.2a, 800.4a). The game ends
/// with the unpaid spell on the stack; the finished state validates,
/// round-trips and replays from its journal.
#[test]
fn corrosive_gale_survives_a_concession_during_its_announcement() {
    for at_x in [false, true] {
        let prepared = board(&[(CORROSIVE_GALE, Some(Tiers::EXECUTES))])
            .hand(0, "Corrosive Gale")
            .battlefield_n(0, "Forest", 2)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        if at_x {
            pick(
                &mut g,
                0,
                Reason::ManaCostChoices,
                &[Candidate::HybridPayment {
                    payment: HybridPayment::Mana(Color::G),
                }],
            );
            g.expect_decision(0, Reason::AnnounceX);
        } else {
            g.expect_decision(0, Reason::ManaCostChoices);
        }
        finish_by_concession(&mut g);
        let entry = g.state.rules.stack.last().unwrap();
        assert!(entry.paid.is_none());
        assert_eq!(entry.x, None);
        assert_eq!(entry.hybrid_colors.is_empty(), !at_x);
        // CR 601.2b: X follows the hybrid choice, so an X bound ahead of
        // it is an impossible announcement even after the game ends.
        if !at_x {
            let mut forged = g.fork();
            forged.state.rules.stack.last_mut().unwrap().x = Some(1.into());
            assert!(
                forged
                    .validate_state()
                    .unwrap_err()
                    .contains("announcement order")
            );
        }
    }
}

/// The last opponents concede, and the game finishes for seat 0 (CR 104.2a,
/// 800.4a); the finished state validates, round-trips and replays.
fn finish_by_concession(g: &mut Game) {
    for opponent in 1..4 {
        if g.is_live(PlayerId(opponent)) {
            g.concede(PlayerId(opponent)).unwrap();
        }
    }
    let mut end = g.advance(Budget::new(1));
    for _ in 0..16 {
        if !matches!(
            end,
            Advance::Suspended { .. } | Advance::AwaitingDecision(_)
        ) {
            break;
        }
        g.drain_trace(&mut |_| {});
        end = g.advance(Budget::new(1));
    }
    assert!(
        matches!(
            end,
            Advance::Finished {
                winner: PlayerId(0)
            }
        ),
        "{end:?}"
    );
    assert_restorable(g);
    assert_recoverable((&*g).into());
}

// Lane E: typecycling, a graveyard source exiled as its cost, and printed
// activation restrictions. Pinned CR 113.6j, 307.5, 508.1, 602.2a-b,
// 602.5b-d, 701.13a, 702.29a/e-f:
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
const ASH_BARRENS: &str = record!("58257464-278e-45fa-8e0b-bcd9a7500bc1");
const SHORELINE_RANGER: &str = record!("606fbf99-d3e3-4131-b991-3cb71c003834");

fn offered_objects(d: &Decision<Rules>) -> Vec<ObjectId> {
    d.candidates
        .iter()
        .map(|c| match c {
            Candidate::Object { object } => *object,
            other => panic!("{other:?}"),
        })
        .collect()
}

fn shuffles(g: &Game, seat: u8) -> u64 {
    g.state.rules.match_state.as_ref().unwrap().library_shuffles[usize::from(seat)]
}

fn activate(object: ObjectId, ability: u32) -> Action<Rules> {
    Action::ActivateAbility {
        object,
        ability: ActivatedAbilityIdentity::Printed { index: ability },
    }
}

/// Ash Barrens: "Basic landcycling {1}" and Shoreline Ranger: "Islandcycling
/// {2}". Each discards itself from hand after mana, then searches for one
/// matching card, reveals it, puts it into hand and always shuffles
/// (CR 702.29a, 702.29e, 701.23a-b).
#[test]
fn typecycling_searches_only_its_land_type_and_always_shuffles() {
    for (raw, name, cost, expected) in [
        (ASH_BARRENS, "Ash Barrens", &[1u32][..], &[3u32, 5][..]),
        (SHORELINE_RANGER, "Shoreline Ranger", &[1, 2][..], &[3][..]),
    ] {
        for find in [true, false] {
            let prepared = board(&[(raw, Some(Tiers::EXECUTES))])
                .seed([7; 32])
                .hand(0, name)
                .battlefield_n(0, "Island", 2)
                .library_card("Island", 0)
                .library_card("Grizzly Bears", 0)
                .library_card("Forest", 0)
                .library_card("Island", 1)
                .empty_libraries()
                .prepare();
            let mut g = Game::with_trace(prepared, TraceMode::Detailed);
            let source = g.obj(0);
            // Only the hand ability is offered; the land's mana ability is not
            // a hand activation.
            assert!(g.priority_actions().contains(&activate(source, 0)));
            Driver::action(&mut g, activate(source, 0));
            assert_restorable(&g);
            Driver::pay(&mut g, cost);
            assert_eq!(g.card_zone(0), Some(Zone::Graveyard { owner: PlayerId(0) }));
            let d = {
                let decision = g.next_choice();
                assert_restorable(&g);
                decision
            };
            assert_eq!((d.player, &d.reason), (PlayerId(0), &Reason::SearchLibrary));
            let lands: Vec<_> = expected.iter().map(|id| g.obj(*id)).collect();
            assert_eq!(offered_objects(&d), lands, "{name}");
            let picks = if find {
                vec![d.index(&Candidate::Object { object: lands[0] }).unwrap()]
            } else {
                vec![]
            };
            g.reply(&d, Answer::Pick { picks: vec![picks] });
            g.settle_and_recover();
            assert_eq!(shuffles(&g, 0), 1);
            assert_eq!(shuffles(&g, 1), 0);
            assert_eq!(
                g.card_zone(3),
                Some(if find {
                    Zone::Hand { owner: PlayerId(0) }
                } else {
                    Zone::Library { owner: PlayerId(0) }
                })
            );
            assert_eq!(g.hand_cards(0).len(), usize::from(find));
        }
    }
}

/// CR 702.27a: Whispers of the Muse draws a card with or without buyback.
/// The original spell returns to its owner's hand only when the cost was paid.
#[test]
fn whispers_of_the_muse_buyback_changes_successful_departure() {
    const WHISPERS: &str = record!("a4a8af4e-8686-45ba-94fd-ccf6cc8adaae");
    for (buyback, can_pay) in [(false, true), (true, true), (true, false)] {
        let mut fixture =
            board(&[(WHISPERS, Some(Tiers::EXECUTES))]).hand(0, "Whispers of the Muse");
        let lands: Vec<u32> = (1..=if buyback && can_pay { 6 } else { 1 }).collect();
        for _ in &lands {
            fixture = fixture.battlefield(0, "Island");
        }
        let mut g = fixture.libraries("Island", 2).game(TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        let d = g.expect_decision(0, Reason::AdditionalCosts);
        assert!(matches!(
            d.candidates.as_slice(),
            [Candidate::AdditionalCost { id, .. }] if id == mtg_contracts::BUYBACK_COST
        ));
        let picks = if buyback { vec![0] } else { vec![] };
        g.reply(&d, Answer::Pick { picks: vec![picks] });
        // Finish with insufficient mana through the normal announcement
        // reversal path. The draw and the buyback replacement never occur.
        Driver::pay(&mut g, &lands);
        if !can_pay {
            g.expect_decision(0, Reason::Priority);
            g.settle_and_recover();
            assert_eq!(g.hand_cards(0).len(), 1);
            assert_eq!(g.card_zone(0), Some(Zone::Hand { owner: PlayerId(0) }));
            continue;
        }
        g.expect_decision(0, Reason::Priority);
        g.settle_and_recover();
        let owner = PlayerId(0);
        assert_eq!(g.hand_cards(0).len(), if buyback { 2 } else { 1 });
        assert_eq!(
            g.card_zone(0),
            Some(if buyback {
                Zone::Hand { owner }
            } else {
                Zone::Graveyard { owner }
            })
        );
    }
}

/// CR 702.66 and 601.2h: delve covers generic payment only and survives
/// restoring the spend decision after graveyard cards have been chosen.
#[test]
fn treasure_cruise_partial_delve_survives_restore() {
    use mtg_sim::policy::{Policy, Strategy};

    const CRUISE: &str = record!("5b6bdf5a-2742-4851-92cd-a857a3852836");
    let mut setup = board(&[(CRUISE, None)])
        .hand(0, "Treasure Cruise")
        .battlefield(0, "Island")
        .battlefield(0, "Forest")
        .graveyard(1, "Island");
    for _ in 0..6 {
        setup = setup.graveyard(0, "Forest");
    }
    let mut game = Game::new(setup.libraries("Island", 4).prepare());
    let catalog = game.prepared.clone();
    let mut strategy = Strategy::new(&catalog.catalog, Policy::Develop, [0; 4]);
    let mut saw_delve = false;
    for _ in 0..12 {
        let decision = game.req();
        let view = game.observe_seat(0);
        if saw_delve {
            assert!(
                matches!(&decision.shape, Shape::Pay { cost, step: PayStep::Spend, .. }
                if cost.generic == 1.into() && cost.colored == [Color::U])
            );
            crate::payment_advice::assert_no_advice(&game, decision.player);
            game = Game::restore(catalog.as_ref().clone(), &game.snapshot().unwrap()).unwrap();
            let answer = strategy.choose_with_game(&view, &game).unwrap();
            game.reply(&decision, answer);
            game.req();
            assert_eq!(
                game.state
                    .rules
                    .objects
                    .values()
                    .filter(|object| object.zone == Zone::Exile)
                    .count(),
                6
            );
            assert_eq!(
                game.state.rules.stack.last().unwrap().total_cost.generic,
                7.into()
            );
            assert_restorable(&game);
            return;
        }
        if let Reason::ChosenObjectCost {
            action:
                CostChoiceAction::Exile {
                    from: mtg_contracts::CostCardZone::Graveyard,
                },
        } = decision.reason
        {
            assert_eq!(decision.candidates.len(), 6);
            saw_delve = true;
        }
        let answer = strategy.choose_with_game(&view, &game).unwrap();
        game.reply(&decision, answer);
    }
    panic!("Treasure Cruise did not reach delve payment");
}

/// CR 702.51: creatures cover only generic mana or their own colors.
#[test]
fn hour_of_reckoning_convokes_white_and_generic() {
    use mtg_sim::policy::{Policy, Strategy};

    const HOUR: &str = record!("3bc13640-03f8-4b19-b0a4-7e7cb5271c0c");
    const DRUM: &str = record!("bdeb440d-a714-40e8-9038-f651e6ae45fb");
    let mut setup = board(&[(HOUR, Some(Tiers::EXECUTES)), (DRUM, Some(Tiers::EXECUTES))])
        .hand(0, "Hour of Reckoning")
        .battlefield(1, "Leonin Snarecaster")
        .battlefield(0, "Llanowar Elves")
        .hand(0, "Isamaru, Hound of Konda");
    setup = setup.battlefield_n(0, "Leonin Snarecaster", 2);
    setup = setup.battlefield_n(0, "Grizzly Bears", 3);
    let mut game = Game::new(
        setup
            .battlefield(0, "Plains")
            .battlefield(0, "Springleaf Drum")
            .libraries("Island", 2)
            .prepare(),
    );
    let elf = game.obj(2);
    let drum = game.obj(10);
    game.play_spell(3).pay(&[9]).to_priority();
    game.settle_and_recover();
    assert!(!game.state.rules.objects[&CardId(3)].attack_ready);
    let catalog = game.prepared.clone();
    let mut strategy = Strategy::new(&catalog.catalog, Policy::Develop, [0; 4]);
    Driver::cast(&mut game, CardId(0));
    let decision = Driver::request(&mut game, 1);
    crate::payment_advice::assert_no_advice(&game, decision.player);
    let source = decision
        .index(&Candidate::Action {
            action: Action::ActivateMana { object: drum },
        })
        .unwrap();
    Driver::answer(
        &mut game,
        1,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    );
    Driver::pick_object(&mut game, elf);
    let decision = Driver::request(&mut game, 1);
    let answer = decision
        .pick_one(&Candidate::Color { color: Color::G })
        .unwrap();
    Driver::answer(&mut game, 1, answer);
    for _ in 0..3 {
        let decision = game.req();
        let view = game.observe_seat(0);
        if let Shape::Pick { slots, .. } = &decision.shape {
            assert_eq!(slots.len(), 2);
            assert_eq!(slots[0].min, 3);
            assert_eq!(slots[0].allowed.len(), 3);
            assert_eq!(slots[1].allowed.len(), 6);
            // CR 601.2h, 702.51a: the Elf already tapped for Drum in
            // the mana window, so it can't pay for convoke as well.
            assert!(decision.index(&Candidate::Object { object: elf }).is_none());
            let subject = slots[0].subject.unwrap();
            assert_eq!(
                decision.candidate(subject).unwrap(),
                &Candidate::Color { color: Color::W }
            );
            assert_restorable(&game);
        }
        let answer = strategy.choose_with_game(&view, &game).unwrap();
        game.reply(&decision, answer);
    }
    assert_eq!(game.req().reason, Reason::Priority);
    for id in 2..9 {
        assert!(game.state.rules.objects[&CardId(id)].tapped);
    }
    assert!(!game.state.rules.objects[&CardId(1)].tapped);
    assert_restorable(&game);
}

/// CR 702.126: artifacts can pay only generic mana and must be controlled
/// by the caster. The two white symbols still require mana.
#[test]
fn organic_extinction_improvises_generic_only() {
    use mtg_sim::policy::{Policy, Strategy};

    const ORGANIC: &str = record!("d9e24d7c-0907-45c1-b5d3-9fb16a929868");
    let setup = board(&[(ORGANIC, Some(Tiers::EXECUTES))])
        .hand(0, "Organic Extinction")
        .battlefield(1, "Darksteel Relic")
        .battlefield(0, "Leonin Snarecaster")
        .battlefield_n(0, "Plains", 2)
        .battlefield_n(0, "Darksteel Relic", 8);
    let mut game = Game::new(setup.libraries("Island", 2).prepare());
    let catalog = game.prepared.clone();
    let mut strategy = Strategy::new(&catalog.catalog, Policy::Develop, [0; 4]);
    Driver::cast(&mut game, CardId(0));
    let mut saw_improvise = false;
    for _ in 0..10 {
        let decision = game.req();
        if decision.reason == Reason::Priority {
            assert!(saw_improvise);
            assert!(!game.state.rules.objects[&CardId(1)].tapped);
            assert!(!game.state.rules.objects[&CardId(2)].tapped);
            for id in 3..13 {
                assert!(game.state.rules.objects[&CardId(id)].tapped);
            }
            assert_restorable(&game);
            return;
        }
        if let Shape::Pick { slots, .. } = &decision.shape {
            assert_eq!(slots.len(), 1);
            assert_eq!(slots[0].subject, None);
            assert_eq!(slots[0].allowed.len(), 8);
            saw_improvise = true;
        }
        if let Shape::Pay {
            cost,
            step: PayStep::Spend,
            ..
        } = &decision.shape
        {
            assert!(saw_improvise);
            assert_eq!(cost.generic, 0.into());
            assert_eq!(cost.colored, [Color::W, Color::W]);
            crate::payment_advice::assert_no_advice(&game, decision.player);
            assert_restorable(&game);
        }
        let answer = strategy
            .choose_with_game(&game.observe_seat(0), &game)
            .unwrap();
        game.reply(&decision, answer);
    }
    panic!("Organic Extinction did not complete payment");
}
