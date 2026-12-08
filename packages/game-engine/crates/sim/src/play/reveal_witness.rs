//! CR 103.6b whole-card witnesses: "You may reveal this card from your
//! opening hand. If you do, ..." Four copies of one deck, lowered from the
//! pinned fixture cut: Kyodai, Soul of Kamigawa, Chancellor of the Forge,
//! Chancellor of the Tangle, Sphinx of Foresight and basics. Each seed below
//! was found once by `probe_reveals` and is pinned with an assertion on the
//! opening hands it deals.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::capacity_witness::{DeckRow, bulk_artifact, witness_catalog};
use super::opening_hand_witness::{
    Staged, Table, battlefield, hand, name, named, none, offered_names, opening_actions,
};
use super::*;
use mtg_contracts::Quantity;
use mtg_core::testkit::assert_recoverable;
use mtg_core::{DeckRole, DynamicPodTemplate, Reason, TurnStep};
use std::sync::OnceLock;

macro_rules! card {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const FORGE: &str = "Chancellor of the Forge";
const TANGLE: &str = "Chancellor of the Tangle";
const SPHINX: &str = "Sphinx of Foresight";
const REVEALS: [&str; 3] = [FORGE, TANGLE, SPHINX];
const SEED_DOMAIN: &str = "cap53-opening-hand";

fn printed() -> &'static Staged {
    static STAGED: OnceLock<Staged> = OnceLock::new();
    STAGED.get_or_init(|| {
        let catalog = witness_catalog(&[
            card!("d89bd776-8489-4c34-94ea-db1b088d9379"), // Kyodai, Soul of Kamigawa
            card!("0aedf049-db6b-420e-80e7-591ed38d4fba"), // Chancellor of the Forge
            card!("2a521811-7106-4531-b69c-631e207b8988"), // Chancellor of the Tangle
            card!("d1108bd1-87b2-4795-9690-54ff4504e04f"), // Sphinx of Foresight
            card!("bc71ebf6-2056-41f7-be35-b2e5c34afa99"), // Plains
            card!("b2c6aa39-2d2a-459c-a555-fb48ba993373"), // Island
            card!("b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6"), // Forest
            card!("a3fb7228-e76b-4e96-a40e-20b5fed75685"), // Mountain
        ]);
        let mut deck: Vec<DeckRow> = vec![("Kyodai, Soul of Kamigawa", DeckRole::Commander, 1)];
        deck.extend(REVEALS.map(|name| (name, DeckRole::Main, 1)));
        deck.extend([
            ("Plains", DeckRole::Main, 40),
            ("Island", DeckRole::Main, 24),
            ("Forest", DeckRole::Main, 16),
            ("Mountain", DeckRole::Main, 16),
        ]);
        bulk_artifact(catalog, [&deck; 4])
    })
}

fn reveals_in_hand(game: &Game, player: PlayerId) -> Vec<&str> {
    let mut names: Vec<_> = hand(game, player)
        .into_iter()
        .map(|object| name(game, object))
        .filter(|name| REVEALS.contains(name))
        .collect();
    names.sort();
    names
}

#[test]
#[ignore = "seed search; run by hand"]
fn probe_reveals() {
    let (artifact, decks) = printed();
    let template = DynamicPodTemplate::admit(artifact, decks).unwrap();
    for index in 0..2048 {
        let pod = template
            .prepare(PlayerId(1), seed_for(SEED_DOMAIN, index), 0)
            .unwrap();
        let mut game = Game::new(pod.prepared);
        mtg_core::testkit::Driver::request(&mut game, u64::MAX);
        let hands: Vec<Vec<&str>> = (0..4)
            .map(|seat| reveals_in_hand(&game, PlayerId(seat)))
            .collect();
        if hands.iter().filter(|h| !h.is_empty()).count() >= 2 {
            println!("{index} {hands:?}");
        }
    }
}

/// One step of the public record, as seat 0 sees it at a decision.
#[derive(Debug, PartialEq, Eq, Clone)]
enum Seen {
    /// A triggered ability on the stack: turn, step, controller, source.
    Trigger(u64, String, u64, String),
    /// A player's mana pool became non-empty: turn, step, player, pool.
    Mana(u64, String, u64, String),
    /// A scry decision: turn, step, player.
    Scry(u64, String, u64),
}

fn oracle_name(oracle: &str) -> &'static str {
    match oracle {
        "0aedf049-db6b-420e-80e7-591ed38d4fba" => FORGE,
        "2a521811-7106-4531-b69c-631e207b8988" => TANGLE,
        "d1108bd1-87b2-4795-9690-54ff4504e04f" => SPHINX,
        _ => "other",
    }
}

/// Answer each seat's opening-hand requests with `reveal(seat, offered)`
/// until the first priority, recording what each request offered.
fn open(
    table: &mut Table,
    reveal: fn(u8, &[&'static str]) -> Option<&'static str>,
) -> Vec<(u8, Vec<&'static str>)> {
    let mut asked = vec![];
    loop {
        let request = table
            .until(|_, r| r.reason == Reason::OpeningHandAction || r.reason == Reason::Priority);
        if request.reason == Reason::Priority {
            return asked;
        }
        let offered: Vec<&'static str> = offered_names(&table.game, &request)
            .into_iter()
            .map(|card| REVEALS.into_iter().find(|r| *r == card).unwrap())
            .collect();
        let answer = match reveal(request.player.0, &offered) {
            Some(card) => {
                let hand = hand(&table.game, request.player);
                request.pick_object(named(&table.game, &hand, card))
            }
            None => none(),
        };
        asked.push((request.player.0, offered));
        table.respond(&request, answer);
    }
}

/// Reveal the first card offered.
fn first(_: u8, offered: &[&'static str]) -> Option<&'static str> {
    offered.first().copied()
}

/// Each seat's published knowledge of revealed hand cards: owner and card.
fn known(table: &Table, seat: u8) -> Vec<(u64, &'static str)> {
    table.observation(PlayerId(seat))["view"]["known_searched_hand"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row[0].as_u64().unwrap(),
                oracle_name(row[1].as_str().unwrap()),
            )
        })
        .collect()
}

/// Record what seat 0 sees, answering routine decisions, until turn `last`
/// ends.
fn record(table: &mut Table, last: u64) -> Vec<Seen> {
    let mut seen = vec![];
    let mut stacked = std::collections::BTreeSet::new();
    table.until(|game, request| {
        let turn = game.turn();
        if turn.number > last {
            return true;
        }
        let step = format!("{:?}", turn.step);
        let observation =
            serde_json::to_value(observe(game, PlayerId(0), u64::MAX, &mut 0, &mut 0).unwrap())
                .unwrap();
        let view = &observation["view"];
        for entry in view["stack"].as_array().unwrap() {
            let triggered = &entry["triggered"];
            if triggered.is_object() && stacked.insert((turn.number, entry["handle"].to_string())) {
                seen.push(Seen::Trigger(
                    turn.number,
                    step.clone(),
                    entry["controller"].as_u64().unwrap(),
                    oracle_name(triggered["oracle_id"].as_str().unwrap_or("")).into(),
                ));
            }
        }
        for player in view["players"].as_array().unwrap() {
            let mana = &player["mana"];
            let row = Seen::Mana(
                turn.number,
                step.clone(),
                player["player"].as_u64().unwrap(),
                mana.to_string(),
            );
            if mana.as_object().is_some_and(|m| !m.is_empty()) && !seen.contains(&row) {
                seen.push(row);
            }
        }
        if matches!(request.reason, Reason::LibraryPartition { .. }) {
            let row = Seen::Scry(turn.number, step.clone(), u64::from(request.player.0));
            if !seen.contains(&row) {
                seen.push(row);
            }
        }
        false
    });
    seen
}

fn seen(turn: u64, step: &str) -> impl Fn(Seen) -> Seen {
    let step = step.to_owned();
    move |row| match row {
        Seen::Trigger(_, _, seat, card) => Seen::Trigger(turn, step.clone(), seat, card),
        Seen::Mana(_, _, seat, pool) => Seen::Mana(turn, step.clone(), seat, pool),
        Seen::Scry(_, _, seat) => Seen::Scry(turn, step.clone(), seat),
    }
}

fn trigger(seat: u64, card: &str) -> Seen {
    Seen::Trigger(0, String::new(), seat, card.into())
}

fn green(seat: u64) -> Seen {
    Seen::Mana(0, String::new(), seat, r#"{"G":"1"}"#.into())
}

/// Seed 278, seat 1 starts, so turns run 1, 2, 3, 0. Seat 1 reveals
/// Chancellor of the Tangle, seat 3 reveals the Tangle and Sphinx of
/// Foresight, and seat 0 declines its Sphinx. Each revealed card is offered
/// once and is known to every seat (CR 701.20a). Each delayed trigger fires
/// once, in its controller's first turn: the Tangle in the first main phase
/// (CR 505.1), the Sphinx in the first upkeep of seat 3, not of the starting
/// player. Nothing fires for the declined Sphinx, and nothing fires again by
/// turn 8, past each controller's next untap step.
#[test]
fn reveals_fire_once_in_their_controllers_first_turns() {
    let mut table = Table::new(printed(), 278, 1);
    fn decline_seat_0(seat: u8, offered: &[&'static str]) -> Option<&'static str> {
        match seat {
            0 => None,
            _ => first(seat, offered),
        }
    }
    let asked = open(&mut table, decline_seat_0);
    assert_eq!(
        asked,
        [
            (1, vec![TANGLE]),
            (1, vec![]),
            (2, vec![]),
            (3, vec![TANGLE, SPHINX]),
            (3, vec![SPHINX]),
            (3, vec![]),
            (0, vec![SPHINX]),
        ]
    );
    let actions = opening_actions(&table.batches);
    assert_eq!(
        actions
            .iter()
            .map(|(seat, card)| (*seat, card.is_some()))
            .collect::<Vec<_>>(),
        [
            (1, true),
            (1, false),
            (2, false),
            (3, true),
            (3, true),
            (3, false),
            (0, false)
        ]
    );
    for seat in 0..4 {
        assert_eq!(known(&table, seat), [(1, TANGLE), (3, TANGLE), (3, SPHINX)]);
    }
    assert_eq!(
        (table.game.turn().number, table.game.turn().step),
        (1, TurnStep::Upkeep)
    );
    // Restore after setup finishes and before any reveal fires.
    assert_recoverable((&table.game).into());
    let seen_rows = record(&mut table, 8);
    assert_eq!(
        seen_rows,
        [
            seen(1, "PrecombatMain")(trigger(1, TANGLE)),
            seen(1, "PrecombatMain")(green(1)),
            seen(3, "Upkeep")(trigger(3, SPHINX)),
            Seen::Scry(3, "Upkeep".into(), 3),
            seen(3, "PrecombatMain")(trigger(3, TANGLE)),
            seen(3, "PrecombatMain")(green(3)),
        ]
    );
    // Negative neighbour: the declined Sphinx stays in seat 0's hand.
    assert_eq!(reveals_in_hand(&table.game, PlayerId(0)), [SPHINX]);
    assert_recoverable((&table.game).into());
}

/// Seed 316, seat 1 starts. Seats 2 and 3 reveal Chancellor of the Forge
/// and seat 1 the Tangle. Both Forge triggers fire in the first upkeep of
/// the game, the starting player's (CR 103.6b), and each makes its
/// controller a 1/1 red Phyrexian Goblin with haste; no later upkeep fires
/// them again.
#[test]
fn forge_tokens_arrive_in_the_first_upkeep_of_the_game() {
    let mut table = Table::new(printed(), 316, 1);
    let asked = open(&mut table, first);
    assert_eq!(
        asked
            .iter()
            .filter(|(_, offered)| !offered.is_empty())
            .cloned()
            .collect::<Vec<_>>(),
        [(1, vec![TANGLE]), (2, vec![FORGE]), (3, vec![FORGE])]
    );
    // Restore at the first priority, with both Forge triggers on the stack.
    assert_recoverable((&table.game).into());
    let seen_rows = record(&mut table, 4);
    assert_eq!(
        seen_rows,
        [
            seen(1, "Upkeep")(trigger(2, FORGE)),
            seen(1, "Upkeep")(trigger(3, FORGE)),
            seen(1, "PrecombatMain")(trigger(1, TANGLE)),
            seen(1, "PrecombatMain")(green(1)),
        ]
    );
    for seat in [2, 3] {
        let tokens: Vec<_> = battlefield(&table.game, PlayerId(seat))
            .into_iter()
            .filter(|object| name(&table.game, *object) == "token")
            .collect();
        assert_eq!(tokens.len(), 1, "seat {seat}");
        let c = table.game.characteristics(tokens[0]).unwrap();
        assert_eq!(
            (c.power.clone(), c.toughness.clone()),
            (Some(Quantity::from(1i64)), Some(Quantity::from(1i64)))
        );
    }
    assert!(
        battlefield(&table.game, PlayerId(1))
            .iter()
            .all(|o| name(&table.game, *o) != "token")
    );
    assert_recoverable((&table.game).into());
}

/// CR 103.6b, 800.4a: seed 316 with seat 2 starting. Seat 2 reveals
/// Chancellor of the Forge, then concedes while setup still asks it. Its
/// delayed trigger leaves with it: the first upkeep, seat 3's, fires only
/// seat 3's Forge, and seat 2 makes no token.
#[test]
fn a_revealing_seat_that_concedes_takes_its_trigger_with_it() {
    let mut table = Table::new(printed(), 316, 2);
    let request = table.until(|_, request| request.reason == Reason::OpeningHandAction);
    assert_eq!(request.player, PlayerId(2));
    assert_eq!(offered_names(&table.game, &request), [FORGE]);
    let forge = named(&table.game, &hand(&table.game, PlayerId(2)), FORGE);
    table.respond(&request, request.pick_object(forge));
    let request = table.request();
    assert_eq!(request.player, PlayerId(2));
    assert!(request.objects_offered().is_empty());
    table.game.concede(PlayerId(2)).unwrap();
    let asked = open(&mut table, first);
    assert_eq!(asked[0], (3, vec![FORGE]));
    assert_eq!(table.game.active_player(), Some(PlayerId(3)));
    // Restore after setup finishes with the departed seat's row retired.
    assert_recoverable((&table.game).into());
    let seen_rows = record(&mut table, 1);
    assert_eq!(seen_rows, [seen(1, "Upkeep")(trigger(3, FORGE))]);
    assert!(battlefield(&table.game, PlayerId(2)).is_empty());
    assert_recoverable((&table.game).into());
}
