//! CAP-10 3c: "return that permanent card to the battlefield instead" moves
//! the one announced graveyard card through the shared battlefield entry.
//! Court of Ardenvale ("At the beginning of your upkeep, return target
//! permanent card with mana value 3 or less from your graveyard to your
//! hand. If you're the monarch, return that permanent card to the
//! battlefield instead.") is cast to make seat 0 the monarch, or starts on
//! the battlefield so no one is.
//! Pinned CR 110.2a, 303.4f, 303.4g, 608.2c, 614.1a, 725:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const COURT_OF_ARDENVALE: &str = record!("be14d3be-295e-431c-b891-590164b730dd");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");

/// Seat 0's upkeep with the Court's trigger announced at `returned` (card 1
/// in seat 0's graveyard). A monarch Court is cast from hand with four
/// Plains first; `bears` gives seat 1 a Grizzly Bears (card 6).
fn announced(monarch: bool, returned: &str, bears: bool) -> Game {
    let mut setup = board_with(
        compiled(&[COURT_OF_ARDENVALE, PACIFISM], false),
        TurnStep::PostcombatMain,
    )
    .permanent_or_hand("Court of Ardenvale", 0, 0, monarch)
    .card(
        returned,
        0,
        0,
        Zone::Graveyard {
            owner: PlayerId(0),
        },
    );
    for _ in 0..4 {
        setup = setup.permanent_or_hand("Plains", 0, 0, false);
    }
    if bears {
        setup = setup.permanent_or_hand("Grizzly Bears", 1, 1, false);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    if monarch {
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[2, 3, 4, 5]);
        settle(&mut g);
    }
    assert_eq!(g.state.rules.monarch, monarch.then_some(PlayerId(0)));
    drive(&mut g, &[], |g| {
        matches!(g.state.rules.frame, Frame::TriggerTargets { .. })
    });
    assert_eq!(g.state.rules.active, Some(PlayerId(0)));
    assert_eq!(g.state.rules.turn.step, TurnStep::Upkeep);
    checked(&g);
    let card = Driver::object(&g, 1);
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!(d.player, PlayerId(0));
    assert!(matches!(d.reason, Reason::Targets { .. }), "{:?}", d.reason);
    assert_eq!(d.candidates, vec![Candidate::Object { object: card }]);
    Driver::pick_object(&mut g, card);
    g
}

/// Pass priority until the stack is empty, returning the first other
/// decision. The trigger announced its one target already; any second
/// announcement is such a decision and fails the caller's expectation.
fn resolve(g: &mut Game) -> Option<Decision<Rules>> {
    for _ in 0..32 {
        let d = Driver::request(g, u64::MAX);
        checked(g);
        if d.reason != Reason::Priority {
            return Some(d);
        }
        if g.state.rules.stack.is_empty() && g.state.rules.pending_triggers.is_empty() {
            return None;
        }
        Driver::pass(g);
    }
    panic!("the trigger never resolved");
}

/// The monarch's alternative is type-blind: an artifact and an enchantment
/// card each enter under seat 0's control (CR 110.2a); without the
/// designation the same announced card goes to hand.
#[test]
fn court_of_ardenvale_returns_the_announced_card_by_the_monarch_read() {
    for (monarch, returned) in [
        (true, "Sol Ring"),
        (true, "Glorious Anthem"),
        (false, "Sol Ring"),
    ] {
        let mut g = announced(monarch, returned, false);
        assert!(resolve(&mut g).is_none(), "{returned}");
        let card = Driver::object(&g, 1);
        let expected = if monarch {
            Zone::Battlefield
        } else {
            Zone::Hand {
                owner: PlayerId(0),
            }
        };
        assert_eq!(g.zone(card), Some(expected), "{monarch} {returned}");
        assert_eq!(g.current(card).unwrap().controller, PlayerId(0));
        assert_recoverable((&g).into());
    }
}

/// CR 303.4f: the Aura's controller (seat 0, who puts it there) chooses its
/// host as it enters, even an opponent's creature. CR 303.4g: with nothing
/// it could enchant it stays in the graveyard; it does not go to hand.
#[test]
fn court_of_ardenvale_returns_an_aura_only_with_a_host() {
    let mut g = announced(true, "Pacifism", true);
    let bears = Driver::object(&g, 6);
    let choice = resolve(&mut g).expect("an entry attachment choice");
    assert_eq!(
        (choice.player, choice.reason),
        (PlayerId(0), Reason::EntryAttachment)
    );
    // The shared entry question names the Aura as its subject beside the
    // one legal host.
    let aura = Driver::object(&g, 1);
    assert_eq!(choice.candidates.len(), 2);
    for object in [aura, bears] {
        assert!(choice.candidates.contains(&Candidate::Object { object }));
    }
    assert_recoverable((&g).into());
    Driver::pick_object(&mut g, bears);
    assert!(resolve(&mut g).is_none());
    let aura = Driver::object(&g, 1);
    assert_eq!(g.zone(aura), Some(Zone::Battlefield));
    assert_eq!(
        g.current(aura).unwrap().attached_to,
        Some(AttachmentHost::Object(bears))
    );
    assert_recoverable((&g).into());

    let mut g = announced(true, "Pacifism", false);
    let held = hand(&g, 0);
    assert!(resolve(&mut g).is_none());
    assert_eq!(
        g.zone(Driver::object(&g, 1)),
        Some(Zone::Graveyard {
            owner: PlayerId(0)
        })
    );
    assert_eq!(hand(&g, 0), held);
    assert_recoverable((&g).into());
}
