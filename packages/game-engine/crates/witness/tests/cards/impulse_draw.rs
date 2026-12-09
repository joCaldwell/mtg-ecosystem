//! Exiling the top of your library with a permission to play the exiled
//! cards (CR 406.3, 611.2a-b, 305.2, 601.2, 400.7), and amounts counting the
//! opponents a player has (CR 102.2, 102.3, 800.4a), from pinned Oracle text.
//! Every finished resolution replays in all trace modes at quanta 1 and
//! u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;
use mtg_witness::{check, exec, setup};

use mtg_witness::record as r7;

const RECKLESS_IMPULSE: &str = r7!("584cf0fd-112a-4ca6-9c0e-1f3228a7d325");
const ABBOT: &str = r7!("09be0f69-9c7f-491f-964d-bfbbc2d4251f");
const RUNDVELT_HORDEMASTER: &str = r7!("1e080c7d-102c-4d28-bcb9-62b36d400d13");
const GOBLIN_DARK_DWELLERS: &str = r7!("bab0ab8d-74d2-49a3-b258-b93d19925d99");

fn can(d: &Decision<Rules>, action: Action<Rules>) -> bool {
    d.index(&Candidate::Action { action }).is_some()
}

fn permissions(g: &Game) -> usize {
    g.state
        .rules
        .effects
        .iter()
        .filter(|e| matches!(e.kind, ResolvedEffectKind::PlayPermission { .. }))
        .count()
}

/// Reckless Impulse: both exiled cards stay playable through the end of the
/// caster's next turn; a land from exile is the turn's land play and a spell
/// from exile is cast with its own cost (CR 305.2, 601.2).
#[test]
fn reckless_impulse_permits_both_cards_through_your_next_turn() {
    // Cards: 0 Reckless Impulse, 1-2 Mountain, 3 Forest (top), 4 Grizzly
    // Bears, then each seat's Islands.
    let mut g = setup(
        &[RECKLESS_IMPULSE],
        "profile=impulse-draw; seed=11; unstarted; 0H Reckless Impulse; 0B Mountain*2; 0L Forest; 0L Grizzly Bears; libs Island*6",
    );
    exec(&mut g, "play 0 pay=1,2 prio; settle");
    check(&g, "zone 3=E; zone 4=E");
    assert_eq!(permissions(&g), 1);

    // The land is playable from exile now; the creature waits for mana.
    let d = g.req();
    let forest = g.obj(3);
    assert!(can(&d, Action::PlayLand { object: forest }));
    exec(&mut g, "land 3; req");
    check(&g, "zone 3=B");
    assert_restorable(&g);

    // The caster's next turn: the Bears are still castable.
    exec(&mut g, "to_main 0");
    let d = g.req();
    assert_eq!(permissions(&g), 1);
    let bears = g.obj(4);
    assert!(can(&d, Action::Cast { card: bears }));
    exec(&mut g, "cast 4; pay 3,1");
    // CR 611.2a-b: the spell cast under the permission is a valid,
    // restorable stack object.
    exec(&mut g, "req");
    assert!(!g.state.rules.stack.is_empty());
    assert_restorable(&g);
    exec(&mut g, "settle");
    check(&g, "zone 4=B");
    // CR 400.7: the permission named the exiled incarnations only.
    assert_eq!(permissions(&g), 1);
    // CR 514.2: it ends in the cleanup step of that turn, before seat 1's
    // next turn.
    exec(&mut g, "to_main 1");
    assert_eq!(permissions(&g), 0);
}

/// Abbot of Keral Keep: a triggered single-card exile playable this turn.
/// Playing the exiled land uses the turn's one land play, so a land in hand
/// is no longer playable (CR 305.2, 305.3); the permission ends this turn.
#[test]
fn abbot_exile_land_uses_the_land_play_and_ends_this_turn() {
    // Cards: 0 Abbot, 1-2 Mountain, 3 Forest in hand, 4 Forest on top.
    let mut g = setup(
        &[ABBOT],
        "profile=impulse-draw; seed=11; unstarted; 0H Abbot of Keral Keep; 0B Mountain*2; 0H Forest; 0L Forest; libs Island*6",
    );
    exec(&mut g, "play 0 pay=1,2 prio; settle");
    check(&g, "zone 0=B; zone 4=E");
    let d = g.req();
    let exiled = g.obj(4);
    let in_hand = g.obj(3);
    assert!(can(&d, Action::PlayLand { object: exiled }));
    assert!(can(&d, Action::PlayLand { object: in_hand }));
    exec(&mut g, "land 4");
    let d = g.req();
    assert!(!can(&d, Action::PlayLand { object: g.obj(3) }));
    assert_restorable(&g);
    assert_recoverable((&g).into());
    exec(&mut g, "to_main 0");
    assert_eq!(permissions(&g), 0);
}

/// Rundvelt Hordemaster: "exile the top card of your library. If it's a
/// Goblin creature card, you may cast that card until the end of your next
/// turn." The condition wraps only the reading sentence, so the exile always
/// happens and only a Goblin creature card is castable (CR 608.2c, 611.2a,
/// 400.7).
#[test]
fn rundvelt_exiles_the_top_card_and_permits_only_a_goblin_creature_card() {
    for (top, goblin) in [("Goblin Dark-Dwellers", true), ("Grizzly Bears", false)] {
        // Cards: 0 Rundvelt, 1 Lightning Bolt, 2-7 Mountain, 8 the top card.
        let mut g = setup(
            &[RUNDVELT_HORDEMASTER, GOBLIN_DARK_DWELLERS],
            &format!(
                "profile=impulse-draw; seed=11; unstarted; 0B Rundvelt Hordemaster; 0H Lightning Bolt; 0B Mountain*6; 0L {top}; libs Island*6"
            ),
        );
        exec(&mut g, "play 1 t=0 pay=2 check");
        check(&g, "zone 0=G0; zone 8=E");
        assert_eq!(permissions(&g), usize::from(goblin), "{top}");
        let d = g.req();
        let card = g.obj(8);
        assert_eq!(can(&d, Action::Cast { card }), goblin, "{top}");
        if goblin {
            exec(&mut g, "cast 8; pay 3,4,5,6,7");
            // CR 611.2a-b: the spell cast under the permission is a valid,
            // restorable stack object.
            exec(&mut g, "req");
            check(&g, "zone 8=S");
            assert_restorable(&g);
            assert_recoverable((&g).into());
        }
    }
}
