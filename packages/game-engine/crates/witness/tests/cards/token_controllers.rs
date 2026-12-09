//! "Its controller creates": the creating player is a player the ability's
//! account derives from an object it names (CR 111.1-111.2, 608.2h). The
//! object's controller is read as the step is performed, from the object
//! as it currently exists, or as it last existed if it has left its zone
//! (CR 608.2h). Each board runs at quanta 1 and u64::MAX, and every
//! resolved board is checked for state validity, a snapshot round trip and
//! journal recovery.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

use mtg_witness::record;

/// "Whenever a nontoken creature enters, if this artifact is untapped, that
/// creature's controller creates a 1/1 colorless Myr artifact creature
/// token."
const GENESIS_CHAMBER: &str = record!("150ab025-5cc3-4468-a724-bbba8838445d");
/// "Gain control of target creature an opponent controls until end of turn.
/// Untap that creature. It gains haste until end of turn."
pub(crate) const ACT_OF_AGGRESSION: &str = record!("9d7624ea-ffff-470b-928b-bbac66ddbd1c");
/// "When this creature enters, each opponent creates a 1/1 white Human
/// creature token."
const SLAUGHTER_SPECIALIST: &str = record!("ab431f93-73bb-49d9-9321-a0712f096ed7");

/// "Whenever Varchild deals combat damage to a player, that player creates
/// that many 1/1 red Survivor creature tokens."
const VARCHILD: &str = record!("26ae37ab-91f8-4113-beb0-1154f9b62d28");
const TRANSMOGRIFYING_WAND: &str = record!("921345ce-2eaf-4b95-b65d-1c27204665ed");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn game(records: &[&str], cards: &[(&str, u8, bool)]) -> Game {
    let catalog = mtg_witness::catalog(records);
    let mut b = Board::from_catalog(catalog, "cap5-token-controllers-witness");
    for &(name, seat, hand) in cards {
        b = b.permanent_or_hand(name, seat, seat, hand);
    }
    b.libraries("Island", 6)
        .seed([11; 32])
        .game(TraceMode::Detailed)
}

/// Pass priority until seat 1 holds priority over a trigger, with card
/// `entered` on the battlefield.
fn to_response(g: &mut Game, entered: u32) {
    for _ in 0..24 {
        let d = g.req();
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        let entered = g
            .object_id(CardId(entered))
            .and_then(|o| g.current(o).ok())
            .is_some_and(|o| o.zone == Zone::Battlefield);
        if d.player == P1 && entered && !g.state.rules.stack.is_empty() {
            return;
        }
        Driver::pass(g);
    }
    panic!("no response window");
}

/// Pass priority at `quantum` until the stack is empty, then check.
fn resolve(g: &mut Game, quantum: u64) {
    for _ in 0..24 {
        let d = Driver::request(g, quantum);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if g.state.rules.stack.is_empty() {
            g.checked_recoverable();
            return;
        }
        let pass = default_answer(&d);
        g.reply(&d, pass);
    }
    panic!("stack did not empty");
}

/// CR 608.2b, 608.2h: a creature destroyed during resolution still has
/// last-known information. A creature that left before resolution is illegal.
#[test]
fn transmogrifying_wand_uses_the_destroyed_creatures_controller() {
    for quantum in [1, u64::MAX] {
        for returned_in_response in [false, true] {
            let mut g = game(
                &[TRANSMOGRIFYING_WAND],
                &[
                    ("Transmogrifying Wand", 0, true),
                    ("Unsummon", 0, true),
                    ("Grizzly Bears", 1, false),
                    ("Island", 0, false),
                    ("Island", 0, false),
                    ("Island", 0, false),
                    ("Island", 0, false),
                    ("Island", 0, false),
                ],
            );
            g.play_spell(0).pay(&[3, 4, 5]).to_priority();
            resolve(&mut g, quantum);
            let wand = g.obj(0);
            let bears = g.obj(2);
            let island = g.obj(6);
            Driver::action(
                &mut g,
                Action::ActivateAbility {
                    object: wand,
                    ability: mtg_core::ActivatedAbilityIdentity::Printed { index: 0 },
                },
            );
            let targets = Driver::request(&mut g, quantum);
            assert!(
                matches!(targets.reason, Reason::Targets { .. }),
                "{targets:?}"
            );
            assert!(
                targets
                    .pick_one(&Candidate::Object { object: island })
                    .is_err()
            );
            Driver::pick_object(&mut g, bears);
            Driver::pay(&mut g, &[6]);
            if returned_in_response {
                g.play_spell(1).target_obj(bears).pay(&[7]).to_priority();
            }
            resolve(&mut g, quantum);
            let zone = if returned_in_response {
                Zone::Hand { owner: P1 }
            } else {
                Zone::Graveyard { owner: P1 }
            };
            assert_eq!(g.zone(g.obj(2)), Some(zone));
            assert_eq!(g.tokens(P0.0, Some("Ox Token")).len(), 0);
            assert_eq!(
                g.tokens(P1.0, Some("Ox Token")).len(),
                usize::from(!returned_in_response)
            );
        }
    }
}

/// Varchild, controlled by seat 0, deals 3 combat damage to seat 1:
/// seat 1, the damaged player, creates exactly that many Survivors
/// (CR 510.2, 603.2).
#[test]
fn varchild_gives_survivors_to_the_damaged_player() {
    for quantum in [1, u64::MAX] {
        let mut g = game(&[VARCHILD], &[("Varchild, Betrayer of Kjeldor", 0, false)]);
        let varchild = g.obj(0);
        let mut attacked = false;
        for _ in 0..60 {
            let d = Driver::request(&mut g, quantum);
            if g.state.rules.turn.step == TurnStep::PostcombatMain && g.state.rules.stack.is_empty()
            {
                break;
            }
            let answer = match d.reason {
                Reason::Attackers if !attacked => {
                    attacked = true;
                    d.attack(vec![(varchild, P1)])
                }
                Reason::Attackers => d.attack(vec![]),
                Reason::Blockers => d.block(vec![]),
                Reason::Priority => default_answer(&d),
                ref reason => panic!("unexpected decision {reason:?}"),
            };
            g.reply(&d, answer);
        }
        assert!(attacked);
        assert_eq!(g.state.rules.turn.step, TurnStep::PostcombatMain);
        assert_eq!(g.tokens(P1.0, Some("Survivor Token")).len(), 3);
        assert_eq!(g.tokens(P0.0, Some("Survivor Token")).len(), 0);
        g.checked_recoverable();
    }
}

/// Genesis Chamber, controlled by seat 1, sees seat 0's Grizzly Bears
/// enter. Unanswered, seat 0 creates the Myr. When seat 1 takes the Bears
/// with Act of Aggression in response, the Bears' current controller,
/// seat 1, creates it: the owner is not the controller (CR 608.2h).
#[test]
fn genesis_chamber_gives_the_myr_to_the_creatures_current_controller() {
    for quantum in [1, u64::MAX] {
        for steal in [false, true] {
            let mut g = game(
                &[GENESIS_CHAMBER, ACT_OF_AGGRESSION],
                &[
                    ("Genesis Chamber", 1, false),
                    ("Grizzly Bears", 0, true),
                    ("Forest", 0, false),
                    ("Forest", 0, false),
                    ("Act of Aggression", 1, true),
                    ("Mountain", 1, false),
                    ("Mountain", 1, false),
                    ("Mountain", 1, false),
                    ("Mountain", 1, false),
                    ("Mountain", 1, false),
                ],
            );
            g.play_spell(1).pay(&[2, 3]).to_priority();
            to_response(&mut g, 1);
            let bears = g.obj(1);
            if steal {
                aggression(&mut g, 4, bears, &[5, 6, 7, 8, 9]);
            }
            resolve(&mut g, quantum);
            let bears = g.current(bears).unwrap();
            assert_eq!(g.state.rules.cards[&bears.id.card].owner, P0);
            let (taker, other) = if steal { (P1, P0) } else { (P0, P1) };
            assert_eq!(bears.controller, taker);
            assert_eq!(g.tokens(taker.0, Some("Myr Token")).len(), 1);
            assert_eq!(g.tokens(other.0, Some("Myr Token")).len(), 0);
        }
    }
}

/// Cast Act of Aggression (`card`) on `object`, paying {R} for each
/// Phyrexian symbol with `lands`. Shared by the other stolen-source witnesses.
pub(crate) fn aggression(g: &mut Game, card: u32, object: ObjectId, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    loop {
        let d = g.req();
        let answer = match d.reason {
            Reason::ManaCostChoices => {
                let Shape::Pick { slots, .. } = &d.shape else {
                    panic!("expected pick: {d:?}");
                };
                let red = d
                    .index(&Candidate::HybridPayment {
                        payment: HybridPayment::Mana(Color::R),
                    })
                    .unwrap();
                Answer::Pick {
                    picks: slots.iter().map(|_| vec![red]).collect(),
                }
            }
            Reason::Targets { .. } => d.pick_one(&Candidate::Object { object }).unwrap(),
            _ => break,
        };
        g.reply(&d, answer);
    }
    Driver::pay(g, lands);
}

/// CR 111.1–2, 608.2f: all opponents create their own tokens in one batch.
#[test]
fn slaughter_specialists_opponents_create_together() {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog
        .definitions
        .push(mtg_witness::lower(SLAUGHTER_SPECIALIST));
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut g = Board::from_catalog(catalog, "cap5-slaughter-specialist")
        .hand(0, "Slaughter Specialist")
        .battlefield_n(0, "Swamp", 2)
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    g.play_spell(0).pay(&[1, 2]).to_priority();
    resolve(&mut g, 1);
    let creators: Vec<_> = g
        .trace()
        .batches()
        .filter_map(|batch| {
            let creators: Vec<_> = batch
                .occurrences
                .iter()
                .filter_map(|row| {
                    row.actual
                        .creation
                        .as_ref()
                        .map(|creation| creation.controller)
                })
                .collect();
            (!creators.is_empty()).then_some(creators)
        })
        .collect();
    assert_eq!(creators, [vec![P1, PlayerId(2), PlayerId(3)]]);
}
