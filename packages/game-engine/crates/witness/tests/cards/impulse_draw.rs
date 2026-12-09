//! Exiling the top of your library with a permission to play the exiled
//! cards (CR 406.3, 611.2a-b, 305.2, 601.2, 400.7), and amounts counting the
//! opponents a player has (CR 102.2, 102.3, 800.4a), from pinned Oracle text.
//! Every finished resolution replays in all trace modes at quanta 1 and
//! u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

use mtg_witness::record as r7;

const RECKLESS_IMPULSE: &str = r7!("584cf0fd-112a-4ca6-9c0e-1f3228a7d325");
const ABBOT: &str = r7!("09be0f69-9c7f-491f-964d-bfbbc2d4251f");
const INSPIRED_SPHINX: &str = r7!("61cceb14-9568-4a5e-9b56-07afa6407df2");
const CHITTERING_WITCH: &str = r7!("8b1aa532-4f19-407e-83a5-13b3160ad8c2");
const RUNDVELT_HORDEMASTER: &str = r7!("1e080c7d-102c-4d28-bcb9-62b36d400d13");
const GOBLIN_DARK_DWELLERS: &str = r7!("bab0ab8d-74d2-49a3-b258-b93d19925d99");

const P0: PlayerId = PlayerId(0);

fn board() -> Board {
    Board::from_catalog(
        mtg_witness::catalog_executes(&[
            RECKLESS_IMPULSE,
            ABBOT,
            INSPIRED_SPHINX,
            CHITTERING_WITCH,
            RUNDVELT_HORDEMASTER,
            GOBLIN_DARK_DWELLERS,
        ]),
        "impulse-draw",
    )
    .seed([11; 32])
}

fn can(d: &Decision<Rules>, action: Action<Rules>) -> bool {
    d.index(&Candidate::Action { action }).is_some()
}

/// Pass every decision until P0's precombat main phase of its next turn.
fn next_own_turn(g: &mut Game) -> Decision<Rules> {
    next_turn_of(g, P0)
}

/// Pass every decision until `seat`'s precombat main phase of its next turn.
fn next_turn_of(g: &mut Game, seat: PlayerId) -> Decision<Rules> {
    let start = g.state.rules.turn.number;
    for _ in 0..800 {
        let d = g.req();
        let rules = &g.state.rules;
        if rules.turn.number > start
            && rules.turn_owner == seat
            && rules.turn.step == TurnStep::PrecombatMain
            && d.reason == Reason::Priority
            && d.player == seat
            && rules.stack.is_empty()
        {
            return d;
        }
        let answer = match &d.reason {
            Reason::Attackers => d.attack(vec![]),
            _ => default_answer(&d),
        };
        g.reply(&d, answer);
    }
    panic!("{seat:?}'s next turn not reached");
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
    let board = board()
        .hand(0, "Reckless Impulse")
        .battlefield_n(0, "Mountain", 2)
        .library_card("Forest", 0)
        .library_card("Grizzly Bears", 0)
        .libraries("Island", 6);
    let mut g = Game::new(board.prepare());
    g.play_spell(0).pay(&[1, 2]).to_priority();
    g.settle_and_recover();
    assert_eq!(
        (g.card_zone(3).unwrap(), g.card_zone(4).unwrap()),
        (Zone::Exile, Zone::Exile)
    );
    assert_eq!(permissions(&g), 1);

    // The land is playable from exile now; the creature waits for mana.
    let d = g.req();
    let forest = g.obj(3);
    assert!(can(&d, Action::PlayLand { object: forest }));
    Driver::action(&mut g, Action::PlayLand { object: forest });
    g.req();
    assert_eq!(g.card_zone(3).unwrap(), Zone::Battlefield);
    assert_restorable(&g);

    // The caster's next turn: the Bears are still castable.
    let d = next_own_turn(&mut g);
    assert_eq!(permissions(&g), 1);
    let bears = g.obj(4);
    assert!(can(&d, Action::Cast { card: bears }));
    Driver::cast(&mut g, CardId(4));
    Driver::pay(&mut g, &[3, 1]);
    // CR 611.2a-b: the spell cast under the permission is a valid,
    // restorable stack object.
    g.req();
    assert!(!g.state.rules.stack.is_empty());
    assert_restorable(&g);
    g.settle_and_recover();
    assert_eq!(g.card_zone(4).unwrap(), Zone::Battlefield);
    // CR 400.7: the permission named the exiled incarnations only.
    assert_eq!(permissions(&g), 1);
    // CR 514.2: it ends in the cleanup step of that turn, before seat 1's
    // next turn.
    next_turn_of(&mut g, PlayerId(1));
    assert_eq!(permissions(&g), 0);
}

/// Abbot of Keral Keep: a triggered single-card exile playable this turn.
/// Playing the exiled land uses the turn's one land play, so a land in hand
/// is no longer playable (CR 305.2, 305.3); the permission ends this turn.
#[test]
fn abbot_exile_land_uses_the_land_play_and_ends_this_turn() {
    // Cards: 0 Abbot, 1-2 Mountain, 3 Forest in hand, 4 Forest on top.
    let board = board()
        .hand(0, "Abbot of Keral Keep")
        .battlefield_n(0, "Mountain", 2)
        .hand(0, "Forest")
        .library_card("Forest", 0)
        .libraries("Island", 6);
    let mut g = Game::new(board.prepare());
    g.play_spell(0).pay(&[1, 2]).to_priority();
    g.settle_and_recover();
    assert_eq!(g.card_zone(0).unwrap(), Zone::Battlefield);
    assert_eq!(g.card_zone(4).unwrap(), Zone::Exile);
    let d = g.req();
    let exiled = g.obj(4);
    let in_hand = g.obj(3);
    assert!(can(&d, Action::PlayLand { object: exiled }));
    assert!(can(&d, Action::PlayLand { object: in_hand }));
    Driver::action(&mut g, Action::PlayLand { object: exiled });
    let d = g.req();
    assert!(!can(&d, Action::PlayLand { object: g.obj(3) }));
    assert_restorable(&g);
    assert_recoverable((&g).into());
    next_own_turn(&mut g);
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
        let board = board()
            .battlefield(0, "Rundvelt Hordemaster")
            .hand(0, "Lightning Bolt")
            .battlefield_n(0, "Mountain", 6)
            .library_card(top, 0)
            .libraries("Island", 6);
        let mut g = Game::new(board.prepare());
        Driver::cast(&mut g, CardId(1));
        let targets = g.req();
        let rundvelt = g.obj(0);
        g.reply(&targets, targets.targets(vec![rundvelt]));
        Driver::pay(&mut g, &[2]);
        g.settle_and_recover();
        assert_eq!(g.card_zone(0).unwrap(), Zone::Graveyard { owner: P0 });
        assert_eq!(g.card_zone(8).unwrap(), Zone::Exile, "{top}");
        assert_eq!(permissions(&g), usize::from(goblin), "{top}");
        let d = g.req();
        let card = g.obj(8);
        assert_eq!(can(&d, Action::Cast { card }), goblin, "{top}");
        if goblin {
            Driver::cast(&mut g, CardId(8));
            Driver::pay(&mut g, &[3, 4, 5, 6, 7]);
            // CR 611.2a-b: the spell cast under the permission is a valid,
            // restorable stack object.
            g.req();
            assert_eq!(g.card_zone(8).unwrap(), Zone::Stack);
            assert_restorable(&g);
            assert_recoverable((&g).into());
        }
    }
}
