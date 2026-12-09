//! "Activate only if" conditions from current-cut (CR 602.1b, 602.5, 605.3a,
//! 506.1, 102.1). One measurement decides whether an activation is offered
//! and whether it may begin; the counts it read stay with the activation
//! and a snapshot whose counts fail the condition is rejected.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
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

const TEMPLE: &str = record!("cfdd5dc6-593e-495a-8cfe-3a56b3c4c7df");
const MOX_OPAL: &str = record!("de2440de-e948-4811-903c-0bbe376ff64d");
const TOME: &str = record!("65589538-d3c1-4dfd-a328-71f57f556212");
const GHOST_TOWN: &str = record!("f2c861d3-b302-4e84-b647-099551007269");

fn mana(object: ObjectId) -> Action<Rules> {
    Action::ActivateMana { object }
}

/// The values an activation condition read, in order (CR 602.5).
fn read_values(c: &ConditionEvidence) -> Vec<u32> {
    c.observed
        .iter()
        .filter_map(|o| match o {
            Observed::Value(v) => v.to_u32(),
            Observed::Absent | Observed::Members(_) => None,
        })
        .collect()
}

/// The top stack entry's recorded activation-time counts.
fn evidence(g: &Game) -> Option<Vec<u32>> {
    match &g.state.rules.stack.last()?.kind {
        StackKind::Activated { condition, .. } => condition.as_ref().map(read_values),
        _ => None,
    }
}

/// Temple of the False God: "{T}: Add {C}{C}. Activate only if you control
/// five or more lands." Fool's Tome: "{2}, {T}: Draw a card. Activate only
/// if you have no cards in hand." With five lands the Temple pays the Tome,
/// which draws; with four it is offered neither at priority nor in the
/// Tome's mana window.
#[test]
fn temple_of_the_false_god_pays_only_with_five_lands() {
    for lands in [4u32, 5] {
        let mut b = board(&[
            (TEMPLE, Some(Tiers::EXECUTES)),
            (TOME, Some(Tiers::EXECUTES)),
        ])
        .permanent_or_hand("Temple of the False God", 0, 0, false)
        .permanent_or_hand("Fool's Tome", 0, 0, false);
        for _ in 1..lands {
            b = b.permanent_or_hand("Forest", 0, 0, false);
        }
        let mut g = Game::with_trace(b.libraries("Forest", 3).prepare(), TraceMode::Detailed);
        let temple = Driver::object(&g, 0);
        let tome = Driver::object(&g, 1);
        assert_eq!(actions(&mut g).contains(&mana(temple)), lands == 5);
        assert!(actions(&mut g).contains(&activate(tome, 0)));
        Driver::action(&mut g, activate(tome, 0));
        let window = Driver::request(&mut g, u64::MAX);
        let offered = window
            .index(&Candidate::Action {
                action: mana(temple),
            })
            .is_some();
        assert_eq!(offered, lands == 5);
        if lands == 4 {
            Driver::pay(&mut g, &[2, 3]);
        } else {
            Driver::pay(&mut g, &[0]);
            assert!(g.current(temple).unwrap().tapped);
        }
        // CR 602.5: the Tome read an empty hand as its activation began.
        assert_eq!(evidence(&g), Some(vec![0]));
        checked(&g);
        settle(&mut g);
        assert_eq!(hand_size(&g, 0), 1);
        // A card in hand: the Tome is no longer offered.
        assert!(!actions(&mut g).contains(&activate(tome, 0)));
        assert!(
            g.validate_activation(
                PlayerId(0),
                tome,
                ActivatedAbilityIdentity::Printed { index: 0 }
            )
            .is_err()
        );
    }
}

/// Mox Opal: "Metalcraft — {T}: Add one mana of any color. Activate only if
/// you control three or more artifacts." It counts itself.
#[test]
fn mox_opal_counts_itself_among_three_artifacts() {
    for others in [1usize, 2] {
        let mut b =
            board(&[(MOX_OPAL, Some(Tiers::EXECUTES))]).permanent_or_hand("Mox Opal", 0, 0, false);
        for _ in 0..others {
            b = b.permanent_or_hand("Darksteel Relic", 0, 0, false);
        }
        let mut g = Game::with_trace(b.empty_libraries().prepare(), TraceMode::Detailed);
        let mox = Driver::object(&g, 0);
        assert_eq!(actions(&mut g).contains(&mana(mox)), others == 2);
    }
}

/// Ghost Town: "{0}: Return this land to its owner's hand. Activate only if
/// it's not your turn." (CR 102.1)
#[test]
fn ghost_town_returns_only_on_another_players_turn() {
    let prepared = board(&[(GHOST_TOWN, Some(Tiers::EXECUTES))])
        .permanent_or_hand("Ghost Town", 0, 0, false)
        .permanent_or_hand("Ghost Town", 1, 1, false)
        .empty_libraries()
        .prepare();
    let g = Game::with_trace(prepared, TraceMode::Detailed);
    let ok = |card, seat| {
        g.validate_activation(
            PlayerId(seat),
            Driver::object(&g, card),
            ActivatedAbilityIdentity::Printed { index: 0 },
        )
        .is_ok()
    };
    assert!(!ok(0, 0));
    assert!(ok(1, 1));
}
