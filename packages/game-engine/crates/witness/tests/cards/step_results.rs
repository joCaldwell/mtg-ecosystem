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
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::HybridPayment;
use mtg_contracts::kir::CounterKind;
use mtg_core::testkit::*;

use mtg_witness::record;

/// "Create a 0/0 green and blue Fractal creature token. Put X +1/+1
/// counters on it."
const FRACTAL_SUMMONING: &str = record!("ce690421-db1d-4177-a2db-338f29aab623");
/// "Tap up to two target artifacts and/or creatures. Put two stun counters
/// on each of them. ..."
const INVOLUNTARY_COOLDOWN: &str = record!("4640ce0e-f82f-4bfd-93fc-2d865863fc2e");
const BURST_OF_ENERGY: &str = record!("b795ecfd-31ac-4a2a-9679-97b088932d93");
/// "At the beginning of your upkeep, return up to two target creature cards
/// with power 2 or less from your graveyard to the battlefield. Put a +1/+1
/// counter on each of those creatures."
const SMILE_AT_DEATH: &str = record!("9228f04c-506f-4453-a335-e66876b8ce8d");
const DOUBLING_SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");

const P0: PlayerId = PlayerId(0);

fn board(records: &[&str]) -> Board {
    let catalog = mtg_witness::catalog(records);
    Board::from_catalog(catalog, "s1d2-step-results").seed([7; 32])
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
        let d = g.req();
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
        g.reply(&d, answer);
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

/// Fractal Summoning with X = 2 under Doubling Season: the replacement
/// makes two tokens (CR 614.1), "it" names both, and each gets twice two
/// +1/+1 counters (CR 111.1, 122.6, 608.2c).
#[test]
fn fractal_summoning_counters_every_token_a_replacement_made() {
    for quantum in [1, u64::MAX] {
        let b = board(&[FRACTAL_SUMMONING, DOUBLING_SEASON])
            .hand(0, "Fractal Summoning")
            .battlefield(0, "Doubling Season")
            .battlefield_n(0, "Forest", 4);
        let mut g = Game::new(b.libraries("Island", 4).prepare());
        cast(&mut g, 0, Some(2), &[], &[2, 3, 4, 5]);
        settle(&mut g, quantum);
        let fractals = tokens(&g, P0, "Fractal Token");
        assert_eq!(fractals.len(), 2);
        for fractal in &fractals {
            assert_eq!(
                g.counters(fractal.id, CounterKind::PlusOnePlusOne),
                Quantity::from(4)
            );
        }
        checked(&g);
    }
}

/// CR 608.2c, 608.2f: an already tapped artifact is still one of the targets
/// that receives counters. At its next untap, it spends one (CR 122.1d).
#[test]
fn involuntary_cooldown_counters_a_tapped_noncreature_artifact() {
    for quantum in [1, u64::MAX] {
        let b = board(&[INVOLUNTARY_COOLDOWN, BURST_OF_ENERGY])
            .hand(0, "Involuntary Cooldown")
            .battlefield(0, "Sol Ring")
            .battlefield(1, "Grizzly Bears")
            .battlefield_n(0, "Island", 2)
            .hand(0, "Burst of Energy")
            .battlefield(0, "Plains");
        let mut g = Game::new(b.libraries("Island", 4).prepare());
        let [ring, bears] = [1, 2].map(|card| g.obj(card));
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
        g.reply(&d, answer);
        Driver::pay(&mut g, &[3, 4]);
        settle(&mut g, quantum);
        checked(&g);

        let mut g = Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap();
        for object in [ring, bears] {
            assert!(g.current(object).unwrap().tapped);
            assert_eq!(g.counters(object, CounterKind::Stun), Quantity::from(2));
        }
        cast(&mut g, 5, None, &[ring], &[6]);
        settle(&mut g, quantum);
        assert!(g.current(ring).unwrap().tapped);
        assert_eq!(g.counters(ring, CounterKind::Stun), Quantity::from(1));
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
            .battlefield(0, "Smile at Death")
            .card("Grizzly Bears", 0, 0, graveyard)
            .card("Grizzly Bears", 0, 0, graveyard)
            .card("Grizzly Bears", 0, 0, graveyard);
        let mut g = Game::new(b.libraries("Island", 8).prepare());
        let cards = [1, 2, 3].map(|card| g.obj(card));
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
                Reason::Priority => default_answer(&r),
                Reason::Attackers => r.attack(vec![]),
                ref reason => panic!("unexpected decision {reason:?}"),
            };
            g.reply(&r, answer);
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
