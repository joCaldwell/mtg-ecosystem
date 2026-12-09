//! CAP-10 2b: a resolution choice between instructions (CR 608.2d),
//! witnessed from frozen source. The controller chooses one option as the
//! instruction resolves and can't choose one it is impossible to perform:
//! only a tapped permanent can be untapped and only an untapped one tapped
//! (CR 701.26a-b). A printed may is decided first and does nothing when
//! declined. A target that became illegal does nothing while the spell's
//! other instructions still happen (CR 608.2b). Every boundary replays in
//! all trace modes at quanta 1 and u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::ValueKind;
use mtg_witness::{exec, setup};

use mtg_witness::record as fixture;

/// "You may tap or untap target permanent, then you may tap or untap
/// another target permanent."
const TOILS_OF_NIGHT_AND_DAY: &str = fixture!("a50be01d-821f-4fdc-b12a-4a1a76432a21");
/// "Flash / Flying / When this creature enters, you may tap or untap target
/// permanent."
const PESTERMITE: &str = fixture!("83cf4235-eb4e-4c55-839a-f2740d41ed5e");
/// "Put target card from a graveyard on your choice of the top or bottom
/// of its owner's library. Create a 1/1 white Spirit creature token with
/// flying."
const NOT_FORGOTTEN: &str = fixture!("e0fa6d08-1808-4a29-b1e4-5cec9d31d798");

const QUANTA: [u64; 2] = [1, u64::MAX];

/// Pass priority until the next decision that is not priority; `None` once
/// the stack is empty.
fn next_choice(g: &mut Game, quanta: u64) -> Option<Decision<Rules>> {
    for _ in 0..16 {
        let d = Driver::request(g, quanta);
        if d.reason != Reason::Priority {
            return Some(d);
        }
        if g.state.rules.stack.is_empty() {
            g.checked_recoverable();
            return None;
        }
        let pass = d
            .pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap();
        g.reply(&d, pass);
    }
    panic!("no boundary within 16 priority passes")
}

fn objects(g: &Game, cards: &[u32]) -> Vec<TargetEntity> {
    cards
        .iter()
        .map(|card| TargetEntity::Object {
            object: g.obj(*card),
        })
        .collect()
}

fn optional(g: &mut Game, quanta: u64, flag: Flag) {
    let d = next_choice(g, quanta).expect("the may");
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(0), &Reason::OptionalEffect),
        "{d:?}"
    );
    g.checked_recoverable();
    let answer = d.pick_one(&Candidate::Flag { flag }).unwrap();
    g.reply(&d, answer);
}

/// The instruction choice: the offered option indices and their labels.
fn options(g: &mut Game, quanta: u64) -> (Decision<Rules>, Vec<u8>, Vec<String>) {
    let d = next_choice(g, quanta).expect("the instruction choice");
    assert_eq!(
        (d.player, &d.reason),
        (
            PlayerId(0),
            &Reason::ChooseValue {
                kind: ValueKind::Instruction
            }
        ),
        "{d:?}"
    );
    g.checked_recoverable();
    let indices = d
        .candidates
        .iter()
        .map(|candidate| match candidate {
            Candidate::Instruction { index } => *index,
            other => panic!("not an instruction option: {other:?}"),
        })
        .collect();
    let QueryResult::Complete(QueryValue::Observation(view)) =
        g.observe(PlayerId(0), Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    let labels = view
        .decision_context
        .expect("labelled options")
        .candidates
        .into_iter()
        .map(|label| label.text)
        .collect();
    (d, indices, labels)
}

fn choose(g: &mut Game, d: &Decision<Rules>, index: u8) {
    let answer = d.pick_one(&Candidate::Instruction { index }).unwrap();
    g.reply(d, answer);
}

fn tapped(g: &Game, card: u32) -> bool {
    g.current(g.obj(card)).unwrap().tapped
}

/// CR 608.2d, 701.26a-b: Toils untaps the Island that paid for it and taps
/// an opponent's Sol Ring, a land and an artifact. Each choice offers only
/// the option it is possible to perform.
#[test]
fn toils_untaps_a_tapped_land_and_taps_an_untapped_artifact() {
    for quanta in QUANTA {
        let mut g = setup(
            &[TOILS_OF_NIGHT_AND_DAY],
            "0H Toils of Night and Day; 0B Island*3; 0B Swamp*3; 0H Murder; \
             1B Sol Ring; 1B Grizzly Bears; 1B Forest",
        );
        exec(&mut g, "play 0 t=1,8 pay=1,2,3 prio");
        assert!(tapped(&g, 1) && !tapped(&g, 8));
        optional(&mut g, quanta, Flag::Accept);
        let (d, offered, labels) = options(&mut g, quanta);
        assert_eq!((offered, labels), (vec![1], vec!["Untap".to_owned()]));
        choose(&mut g, &d, 1);
        optional(&mut g, quanta, Flag::Accept);
        let (d, offered, labels) = options(&mut g, quanta);
        assert_eq!((offered, labels), (vec![0], vec!["Tap".to_owned()]));
        choose(&mut g, &d, 0);
        assert!(next_choice(&mut g, quanta).is_none());
        assert!(!tapped(&g, 1) && tapped(&g, 8));
    }
}

/// CR 603.3d, 608.2d: Pestermite's entry trigger targets the untapped
/// Bears and offers only tap. When Pressure Point taps them in response,
/// the same trigger offers only untap.
#[test]
fn pestermite_offers_what_the_target_allows_when_it_resolves() {
    for quanta in QUANTA {
        for tapped_in_response in [false, true] {
            let mut g = setup(
                &[PESTERMITE],
                "0H Pestermite; 0H Pressure Point; 0B Island*3; 0B Plains*2; 1B Grizzly Bears",
            );
            exec(&mut g, "cast 0; pay 2,3,4");
            let d = next_choice(&mut g, quanta).expect("the entry trigger's target");
            assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
            g.reply(&d, d.entity_targets(objects(&g, &[7])));
            g.checked_recoverable();
            if tapped_in_response {
                exec(&mut g, "play 1 t=7 pay=5,6 prio");
                // Every seat passes until Pressure Point resolves.
                while g.state.rules.stack.len() > 1 {
                    Driver::pass(&mut g);
                }
                assert!(tapped(&g, 7));
            }
            optional(&mut g, quanta, Flag::Accept);
            let (d, offered, labels) = options(&mut g, quanta);
            let (index, label) = if tapped_in_response {
                (1, "Untap")
            } else {
                (0, "Tap")
            };
            assert_eq!((offered, labels), (vec![index], vec![label.to_owned()]));
            choose(&mut g, &d, index);
            assert!(next_choice(&mut g, quanta).is_none());
            assert_eq!(tapped(&g, 7), !tapped_in_response);
        }
    }
}

/// CR 401.1, 608.2d: Not Forgotten offers both places; the chosen one puts
/// the card there in its owner's library, and the token is still created.
#[test]
fn not_forgotten_puts_the_card_on_the_chosen_end_of_its_owners_library() {
    for quanta in QUANTA {
        for (index, top) in [(0u8, true), (1, false)] {
            let mut g = setup(
                &[NOT_FORGOTTEN],
                "unstarted; 0H Not Forgotten; 0B Plains*2; 1G Grizzly Bears; libs Island*4",
            );
            exec(&mut g, "play 0 t=3 pay=1,2 prio");
            let (d, offered, labels) = options(&mut g, quanta);
            assert_eq!(offered, [0, 1]);
            assert_eq!(
                labels,
                ["Move: owner library top", "Move: owner library bottom"]
            );
            choose(&mut g, &d, index);
            assert!(next_choice(&mut g, quanta).is_none());
            let library = &g.state.rules.libraries[&PlayerId(1)];
            let at = if top { library.first() } else { library.last() };
            assert_eq!(at, Some(&CardId(3)));
            assert_eq!(g.state.rules.tokens.len(), 1);
        }
    }
}
