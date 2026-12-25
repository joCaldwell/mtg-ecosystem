//! Local client fixtures. The launcher supplies frozen records from the same
//! commit as this testkit binary. Only seat-permitted projections leave it.
use mtg_core::{Advance, Budget, PlayerId};
use mtg_witness::{exec, setup};
use serde::{Deserialize, Serializer, ser::SerializeSeq};
use serde_json::json;
use std::io;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scenario {
    cards: Vec<String>,
    board: String,
    seats: Vec<u8>,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    name: String,
    script: String,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let scenario: Scenario = serde_json::from_reader(io::stdin().lock())?;
    if scenario.seats.is_empty() || scenario.steps.is_empty() {
        return Err("expected seats and named steps".into());
    }
    let cards: Vec<_> = scenario.cards.iter().map(String::as_str).collect();
    let mut game = setup(&cards, &scenario.board);
    for (i, seat) in scenario.seats.iter().enumerate() {
        if !game.seating().has(PlayerId(*seat)) || scenario.seats[..i].contains(seat) {
            return Err("seats must be distinct and in the game".into());
        }
    }
    let mut frames = serde_json::Serializer::new(io::stdout().lock());
    let mut frames = frames.serialize_seq(None)?;
    for (i, step) in scenario.steps.iter().enumerate() {
        if step.name.trim().is_empty() || scenario.steps[..i].iter().any(|s| s.name == step.name) {
            return Err("frame names must be distinct and nonempty".into());
        }
        let mut finished = false;
        let events = game.capture_table_events(|game| {
            exec(game, &step.script);
            match game.advance(Budget::unlimited()) {
                Advance::AwaitingDecision(_) => {}
                Advance::Finished { .. } | Advance::Draw => finished = true,
                other => panic!("{} failed to reach a frame boundary: {other:?}", step.name),
            }
        });
        for &seat in &scenario.seats {
            frames.serialize_element(&json!({
                "name": step.name, "seat": seat, "observation": game.observe_seat(seat),
                "events": events[usize::from(seat)]
            }))?;
        }
        if finished && let Some(next) = scenario.steps.get(i + 1) {
            frames.end()?;
            return Err(format!(
                "game ended in step {:?} before step {:?}",
                step.name, next.name
            )
            .into());
        }
    }
    frames.end()?;
    Ok(())
}
