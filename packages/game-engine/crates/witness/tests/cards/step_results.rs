//! A pronoun the block account resolved to what an earlier instruction of
//! the block made or acted on (CR 608.2c), from exact current-cut source on
//! private boards:
//! - "it" after token creation names every token the step created, however
//!   many a replacement made (CR 111.1, 614.1); the producer is the first
//!   member of the instruction's sequence and its durable token provenance.
//! - "them" after a counted target occurrence names the occurrence's legal
//!   members (CR 115.1d, 608.2b), one whole-group instruction after another
//!   (CR 400.7: tapping and counters keep each member the same object).
//! - "those creatures" after a return names the returned permanents (CR
//!   400.7j).
//!
//! Every resolving board is replayed in all trace modes at quanta 1 and
//! u64::MAX. Consumers the account answers but KIR cannot yet carry keep
//! their located rejection.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::HybridPayment;
use mtg_contracts::kir::CounterKind;
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "Create a 0/0 green and blue Fractal creature token. Put X +1/+1
/// counters on it."
const FRACTAL_SUMMONING: &str = record!("ce690421-db1d-4177-a2db-338f29aab623");
/// "When this enchantment enters, create a 0/0 green and blue Fractal
/// creature token. Put three +1/+1 counters on it. ..."
const ADDITIVE_EVOLUTION: &str = record!("ce1a6c1f-6b4e-4d19-b256-48d073b359b7");
/// "Tap up to two target creatures and put a stun counter on each of them.
/// Investigate."
const OUT_COLD: &str = record!("2d16d51b-47e0-4cdc-83dd-a805ba50bd83");
/// "Tap up to two target artifacts and/or creatures. Put two stun counters
/// on each of them. ..."
const INVOLUNTARY_COOLDOWN: &str = record!("4640ce0e-f82f-4bfd-93fc-2d865863fc2e");
const BURST_OF_ENERGY: &str = record!("b795ecfd-31ac-4a2a-9679-97b088932d93");
const IMPRISONED_IN_THE_MOON: &str = record!("339a7418-9a29-4eae-a3c2-ea590d175936");
const VEDALKEN_ORRERY: &str = record!("60d640a4-032b-4279-ac75-8f200ca776fb");
/// "Put a +1/+1 counter on each of up to three target creatures. Untap
/// them."
const LEOS_GUIDANCE: &str = record!("f386bca6-a08e-462b-b1d9-c3b03929c68d");
/// "At the beginning of your upkeep, return up to two target creature cards
/// with power 2 or less from your graveyard to the battlefield. Put a +1/+1
/// counter on each of those creatures."
const SMILE_AT_DEATH: &str = record!("9228f04c-506f-4453-a335-e66876b8ce8d");
const DOUBLING_SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
const HARDENED_SCALES: &str = record!("a1f3da21-af6d-450e-bf0b-985d158418e6");

/// "+2: Untap all creatures you control. Those creatures get +1/+1 until end
/// of turn. ..."
const GIDEON_MARTIAL_PARAGON: &str = record!("4cbce730-7b70-41bd-b463-bfec46afe3b0");
/// "Kicker {G} ... Creatures you control gain first strike until end of
/// turn. If this spell was kicked, they get +1/+1 until end of turn."
const SAVAGE_OFFENSIVE: &str = record!("b5944ca8-d54e-4830-9f66-be8fe97d101d");
/// "Untap all creatures and gain control of them until end of turn. They
/// gain haste until end of turn."
const INSURRECTION: &str = record!("7f7c204f-be1a-47e4-91c6-ba6f906d9012");
/// "When this creature enters, return target creature card from your
/// graveyard to the battlefield. You gain life equal to its mana value."
const SISTER_HOSPITALLER: &str = record!("06c39c1c-0e34-4ef0-bd06-23245cb9cc59");
/// "Return target creature card from your graveyard to the battlefield.
/// Sacrifice that creature at the beginning of the next end step."
const FOOTSTEPS_OF_THE_GORYO: &str = record!("d0e8d9f0-86e9-46b7-ba6f-2976ff9148d6");

const P0: PlayerId = PlayerId(0);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("step-result witness failed to lower: {result:?}");
    };
    *definition
}

fn board(records: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        catalog.definitions.push(lowered(raw));
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "s1d2-step-results")
        .step(TurnStep::PrecombatMain)
        .seats(2)
        .seed([7; 32])
}

/// Pass priority at `quantum` until the stack is empty.
fn settle(g: &mut Game, quantum: u64) {
    for _ in 0..24 {
        let d = Driver::request(g, quantum);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if g.state.rules.stack.is_empty() {
            return;
        }
        Driver::pass(g);
    }
    panic!("stack did not empty");
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    assert_recoverable(g.into());
}

/// Pick `candidates` in order, one slot after another, each slot taking
/// as many as it allows.
fn pick(d: &Decision<Rules>, candidates: &[Candidate<Rules>]) -> Answer {
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("expected pick: {d:?}");
    };
    let mut indices = candidates.iter().map(|c| d.index(c).unwrap());
    Answer::Pick {
        picks: slots
            .iter()
            .map(|slot| indices.by_ref().take(slot.max as usize).collect())
            .collect(),
    }
}

/// Cast `card` with announced X and `targets`, choosing green for each
/// hybrid symbol, and pay with `lands`.
fn cast(g: &mut Game, card: u32, x: Option<i64>, targets: &[ObjectId], lands: &[u32]) {
    Driver::cast(g, CardId(card));
    loop {
        let d = Driver::request(g, u64::MAX);
        let answer = match d.reason {
            Reason::ManaCostChoices => {
                let Shape::Pick { slots, .. } = &d.shape else {
                    panic!("expected pick: {d:?}");
                };
                let green = Candidate::HybridPayment {
                    payment: HybridPayment::Mana(Color::G),
                };
                pick(&d, &vec![green; slots.len()])
            }
            Reason::AnnounceX => Answer::Number {
                value: x.expect("announced X").into(),
            },
            Reason::Targets { .. } => pick(
                &d,
                &targets
                    .iter()
                    .map(|&object| Candidate::Object { object })
                    .collect::<Vec<_>>(),
            ),
            _ => break,
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    Driver::pay(g, lands);
}

/// The battlefield tokens `player` controls named `name`.
fn tokens(g: &Game, player: PlayerId, name: &str) -> Vec<Object> {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && o.controller == player
                && g.state.rules.tokens.contains_key(&o.id.card)
                && g.copiable_definition(o.id).is_ok_and(|d| d.name == name)
        })
        .cloned()
        .collect()
}

fn counters(g: &Game, object: ObjectId, kind: CounterKind) -> Quantity {
    g.current(object).unwrap().counter_count(&kind)
}

/// Fractal Summoning with X = 2 under Doubling Season: the replacement
/// makes two tokens (CR 614.1), "it" names both, and each gets twice two
/// +1/+1 counters (CR 111.1, 122.6, 608.2c).
#[test]
fn fractal_summoning_counters_every_token_a_replacement_made() {
    for quantum in [1, u64::MAX] {
        let mut b = board(&[FRACTAL_SUMMONING, DOUBLING_SEASON])
            .permanent_or_hand("Fractal Summoning", 0, 0, true)
            .permanent_or_hand("Doubling Season", 0, 0, false);
        for _ in 0..4 {
            b = b.permanent_or_hand("Forest", 0, 0, false);
        }
        let mut g = Game::new(b.libraries("Island", 4).prepare());
        cast(&mut g, 0, Some(2), &[], &[2, 3, 4, 5]);
        settle(&mut g, quantum);
        let fractals = tokens(&g, P0, "Fractal Token");
        assert_eq!(fractals.len(), 2);
        for fractal in &fractals {
            assert_eq!(
                counters(&g, fractal.id, CounterKind::PlusOnePlusOne),
                Quantity::from(4)
            );
        }
        checked(&g);
    }
}

/// Additive Evolution under Hardened Scales: its enters trigger creates one
/// token and puts three plus one +1/+1 counters on it (CR 111.1, 614.1).
#[test]
fn additive_evolution_counters_the_token_it_created() {
    for quantum in [1, u64::MAX] {
        let mut b = board(&[ADDITIVE_EVOLUTION, HARDENED_SCALES])
            .permanent_or_hand("Additive Evolution", 0, 0, true)
            .permanent_or_hand("Hardened Scales", 0, 0, false);
        for _ in 0..5 {
            b = b.permanent_or_hand("Forest", 0, 0, false);
        }
        let mut g = Game::new(b.libraries("Island", 4).prepare());
        cast(&mut g, 0, None, &[], &[2, 3, 4, 5, 6]);
        settle(&mut g, quantum);
        let fractals = tokens(&g, P0, "Fractal Token");
        assert_eq!(fractals.len(), 1);
        assert_eq!(
            counters(&g, fractals[0].id, CounterKind::PlusOnePlusOne),
            Quantity::from(4)
        );
        checked(&g);
    }
}

/// Out Cold taps both targets and stuns each of them, then Leo's Guidance
/// puts a +1/+1 counter on each and tries to untap them: each stun counter
/// is removed instead (CR 122.1d), so both stay tapped. Each "them" is the
/// spell's announced occurrence (CR 115.1d, 608.2b-c).
#[test]
fn out_cold_and_leos_guidance_act_on_their_target_groups() {
    for quantum in [1, u64::MAX] {
        let mut b = board(&[OUT_COLD, LEOS_GUIDANCE])
            .permanent_or_hand("Out Cold", 0, 0, true)
            .permanent_or_hand("Leo's Guidance", 0, 0, true);
        for _ in 0..4 {
            b = b.permanent_or_hand("Island", 0, 0, false);
        }
        for _ in 0..3 {
            b = b.permanent_or_hand("Plains", 0, 0, false);
        }
        let b = b
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false);
        let mut g = Game::new(b.libraries("Island", 4).prepare());
        let bears = [9, 10, 11].map(|card| Driver::object(&g, card));
        cast(&mut g, 0, None, &bears[..2], &[2, 3, 4, 5]);
        settle(&mut g, quantum);
        for bear in &bears[..2] {
            assert!(g.current(*bear).unwrap().tapped);
            assert_eq!(counters(&g, *bear, CounterKind::Stun), Quantity::from(1));
        }
        assert!(!g.current(bears[2]).unwrap().tapped);
        assert_eq!(tokens(&g, P0, "Clue Token").len(), 1);
        checked(&g);
        cast(&mut g, 1, None, &bears[..2], &[6, 7, 8]);
        settle(&mut g, quantum);
        for bear in &bears[..2] {
            assert!(g.current(*bear).unwrap().tapped);
            assert_eq!(counters(&g, *bear, CounterKind::Stun), Quantity::zero());
            assert_eq!(
                counters(&g, *bear, CounterKind::PlusOnePlusOne),
                Quantity::from(1)
            );
        }
        assert_eq!(
            counters(&g, bears[2], CounterKind::PlusOnePlusOne),
            Quantity::zero()
        );
        checked(&g);
    }
}

/// CR 608.2c, 608.2f: an already tapped artifact is still one of the targets
/// that receives counters. At its next untap, it spends one (CR 122.1d).
#[test]
fn involuntary_cooldown_counters_a_tapped_noncreature_artifact() {
    for quantum in [1, u64::MAX] {
        let b = board(&[INVOLUNTARY_COOLDOWN, BURST_OF_ENERGY])
            .permanent_or_hand("Involuntary Cooldown", 0, 0, true)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Burst of Energy", 0, 0, true)
            .permanent_or_hand("Plains", 0, 0, false);
        let mut g = Game::new(b.libraries("Island", 4).prepare());
        let [ring, bears] = [1, 2].map(|card| Driver::object(&g, card));
        let ring_types = g.characteristics(ring).unwrap();
        assert!(ring_types.has_type(CardKind::Artifact));
        assert!(!ring_types.has_type(CardKind::Creature));

        Driver::action(&mut g, Action::ActivateMana { object: ring });
        Driver::cast(&mut g, CardId(0));
        let d = Driver::request(&mut g, quantum);
        assert!(matches!(d.reason, Reason::Targets { .. }));
        assert!(g.current(ring).unwrap().tapped);
        assert!(!g.current(bears).unwrap().tapped);
        let mut offered = d.objects_offered();
        offered.sort_unstable();
        assert_eq!(offered, [ring, bears]);
        let answer = pick(
            &d,
            &[
                Candidate::Object { object: ring },
                Candidate::Object { object: bears },
            ],
        );
        g.respond(d.player, d.id, answer).unwrap();
        Driver::pay(&mut g, &[3, 4]);
        settle(&mut g, quantum);
        checked(&g);

        let mut g = Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap();
        for object in [ring, bears] {
            assert!(g.current(object).unwrap().tapped);
            assert_eq!(counters(&g, object, CounterKind::Stun), Quantity::from(2));
        }
        cast(&mut g, 5, None, &[ring], &[6]);
        settle(&mut g, quantum);
        assert!(g.current(ring).unwrap().tapped);
        assert_eq!(counters(&g, ring, CounterKind::Stun), Quantity::from(1));
        checked(&g);
    }
}

/// CR 608.2b: the same Bears becomes a land in response. The remaining
/// artifact still gets both instructions.
#[test]
fn involuntary_cooldown_skips_a_target_that_loses_its_qualification() {
    for quantum in [1, u64::MAX] {
        let mut b = board(&[
            INVOLUNTARY_COOLDOWN,
            IMPRISONED_IN_THE_MOON,
            VEDALKEN_ORRERY,
        ])
        .permanent_or_hand("Involuntary Cooldown", 0, 0, true)
        .permanent_or_hand("Sol Ring", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Imprisoned in the Moon", 1, 1, true)
        .permanent_or_hand("Vedalken Orrery", 1, 1, false);
        for seat in [0, 0, 0, 0, 1, 1, 1] {
            b = b.permanent_or_hand("Island", seat, seat, false);
        }
        let mut g = Game::new(b.libraries("Island", 4).prepare());
        let [ring, bears] = [1, 2].map(|card| Driver::object(&g, card));
        cast(&mut g, 0, None, &[ring, bears], &[5, 6, 7, 8]);
        Driver::pass(&mut g);
        assert_eq!(Driver::request(&mut g, quantum).player, PlayerId(1));
        cast(&mut g, 3, None, &[bears], &[9, 10, 11]);
        for _ in 0..g.live_players().len() {
            Driver::pass(&mut g);
        }
        assert_eq!(Driver::request(&mut g, quantum).reason, Reason::Priority);
        assert_eq!(g.state.rules.stack.len(), 1);
        assert_eq!(Driver::object(&g, 2), bears);
        let moon_types = g.characteristics(bears).unwrap();
        assert!(moon_types.has_type(CardKind::Land));
        assert!(!moon_types.has_type(CardKind::Artifact));
        assert!(!moon_types.has_type(CardKind::Creature));

        settle(&mut g, quantum);
        assert!(g.current(ring).unwrap().tapped);
        assert_eq!(counters(&g, ring, CounterKind::Stun), Quantity::from(2));
        assert!(!g.current(bears).unwrap().tapped);
        assert_eq!(counters(&g, bears, CounterKind::Stun), Quantity::zero());
        checked(&g);
    }
}

/// Smile at Death returns both chosen Grizzly Bears at seat 0's upkeep and
/// puts a +1/+1 counter on each of those creatures: the returned permanents
/// (CR 400.7j, 608.2c). The third card in the graveyard is not chosen.
#[test]
fn smile_at_death_counters_each_returned_creature() {
    for quantum in [1, u64::MAX] {
        let graveyard = Zone::Graveyard { owner: P0 };
        let b = board(&[SMILE_AT_DEATH])
            .permanent_or_hand("Smile at Death", 0, 0, false)
            .card("Grizzly Bears", 0, 0, graveyard)
            .card("Grizzly Bears", 0, 0, graveyard)
            .card("Grizzly Bears", 0, 0, graveyard);
        let mut g = Game::new(b.libraries("Island", 8).prepare());
        let cards = [1, 2, 3].map(|card| Driver::object(&g, card));
        let turn = g.state.rules.turn.number;
        let mut chose = false;
        for _ in 0..400 {
            let r = Driver::request(&mut g, quantum);
            if chose && r.reason == Reason::Priority && g.state.rules.stack.is_empty() {
                break;
            }
            let answer = match r.reason {
                Reason::Targets { .. } => {
                    assert!(g.state.rules.turn.number > turn);
                    assert_eq!(g.state.rules.active, Some(P0));
                    chose = true;
                    pick(
                        &r,
                        &cards[..2]
                            .iter()
                            .map(|&object| Candidate::Object { object })
                            .collect::<Vec<_>>(),
                    )
                }
                Reason::Priority => mtg_witness::temporary::pass(&r),
                Reason::Attackers => r.attack(vec![]),
                ref reason => panic!("unexpected decision {reason:?}"),
            };
            g.respond(r.player, r.id, answer).unwrap();
        }
        assert!(chose);
        let returned: Vec<&Object> = g
            .state
            .rules
            .objects
            .values()
            .filter(|o| o.zone == Zone::Battlefield && o.controller == P0 && o.id.card.0 <= 3)
            .filter(|o| o.id.card.0 != 0)
            .collect();
        assert_eq!(returned.len(), 2);
        for object in returned {
            assert_eq!(
                object.counter_count(&CounterKind::PlusOnePlusOne),
                Quantity::from(1)
            );
        }
        assert_eq!(g.zone(cards[2]), Some(graveyard));
        checked(&g);
    }
}

/// Readers of an earlier step the account answers but KIR cannot yet
/// carry (CR 608.2c). Gideon's "those creatures" names every creature the
/// untap selected, tapped or not, and an untap records no selection.
/// Savage Offensive's "they" sits behind a kicker condition, so its
/// producer is not the step just before it. Insurrection has two readers
/// of one producer. A continuous step's own set is in
/// `continuous::affected_set`.
#[test]
fn step_result_readers_keep_their_located_rejections() {
    for (raw, reason) in [
        (GIDEON_MARTIAL_PARAGON, "operand:object:step_result"),
        (SAVAGE_OFFENSIVE, "operand:target:ref_them"),
        (INSURRECTION, "operand:target:ref_them"),
    ] {
        let result = format!("{:?}", mtg_witness::compile_pinned(raw));
        assert!(result.contains(reason), "{result}");
    }
}

/// A returned card's characteristic (CR 608.2h) and a result captured by a
/// delayed trigger (CR 603.7c) are not direct sequence reads; both keep
/// their located rejection.
#[test]
fn returned_characteristics_and_delayed_captures_stay_located() {
    for raw in [SISTER_HOSPITALLER, FOOTSTEPS_OF_THE_GORYO] {
        let result = format!("{:?}", mtg_witness::compile_pinned(raw));
        assert!(result.contains("operand:object:step_result"), "{result}");
    }
}
