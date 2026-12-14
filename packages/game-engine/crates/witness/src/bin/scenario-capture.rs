//! Local client fixtures. The launcher supplies frozen records from the same
//! commit as this testkit binary. Only seat-permitted projections leave it.
use mtg_core::{Advance, Budget, Observation, VisibleTableEvent};
use mtg_witness::{exec, setup};
use serde::{Deserialize, Serialize};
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

#[derive(Serialize)]
struct Frame<'a> {
    name: &'a str,
    seat: u8,
    observation: Observation,
    events: &'a [VisibleTableEvent],
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let scenario: Scenario = serde_json::from_reader(io::stdin().lock())?;
    if scenario.seats.is_empty() || scenario.steps.is_empty() {
        return Err("expected seats and named steps".into());
    }
    for (i, seat) in scenario.seats.iter().enumerate() {
        if *seat >= 4 || scenario.seats[..i].contains(seat) {
            return Err("seats must be distinct and in 0..=3".into());
        }
    }
    let cards = scenario
        .cards
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    let mut game = setup(&cards, &scenario.board);
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut frames = serde_json::Serializer::new(&mut out);
    use serde::{Serializer, ser::SerializeSeq};
    let mut frames = frames.serialize_seq(None)?;
    for (i, step) in scenario.steps.iter().enumerate() {
        if step.name.trim().is_empty() || scenario.steps[..i].iter().any(|s| s.name == step.name) {
            return Err("frame names must be distinct and nonempty".into());
        }
        let events = game.capture_table_events(|game| {
            exec(game, &step.script);
            match game.advance(Budget::unlimited()) {
                Advance::AwaitingDecision(_) | Advance::Finished { .. } | Advance::Draw => {}
                other => panic!("{} failed to reach a frame boundary: {other:?}", step.name),
            }
        });
        for &seat in &scenario.seats {
            frames.serialize_element(&Frame {
                name: &step.name,
                seat,
                observation: game.observe_seat(seat),
                events: &events[usize::from(seat)],
            })?;
        }
    }
    frames.end()?;
    io::Write::flush(&mut out)?;
    Ok(())
}
