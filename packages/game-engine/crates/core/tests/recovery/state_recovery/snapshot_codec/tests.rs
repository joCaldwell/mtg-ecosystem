//! Full old generic SnapshotRef is the byte oracle, not a projection/hash-only
//! comparison. Exercise the complete encoder against the original generic oracle.
use super::*;
use std::io::{self, Write};

fn reference<'a>(game: &'a Game, digest: &'a str) -> SnapshotRef<'a> {
    SnapshotRef {
        snapshot_version: mtg_core::testkit::formats::SNAPSHOT_VERSION,
        build_id: build_id(),
        catalog_digest: &game.prepared.catalog_digest,
        profile_digest: &game.prepared.profile_digest,
        state_sha256: digest,
        state: &game.state,
        trace: &game.trace,
    }
}
fn exact(game: &Game) -> String {
    let generic_state = canonical(&game.state).unwrap();
    let digest = sha256(generic_state.as_bytes());
    assert_eq!(digest, game.state_digest().unwrap());
    let snapshot = reference(game, &digest);
    let old = canonical(&snapshot).unwrap();
    let new = encode(&snapshot).unwrap();
    assert_eq!(new.as_bytes(), old.as_bytes());
    let mut written = Vec::new();
    let info = game.write_snapshot(&mut written).unwrap();
    assert_eq!(written, old.as_bytes());
    assert_eq!(info.bytes, old.len() as u64);
    assert_eq!(info.snapshot_sha256, sha256(old.as_bytes()));
    assert_eq!(info.state_sha256, digest);
    let (read, read_digest) = Game::read_snapshot_from_reader(
        game.prepared.as_ref().clone(),
        &mut std::io::Cursor::new(&written),
    )
    .unwrap();
    assert_eq!(read.state, game.state);
    assert_eq!(read.trace, game.trace);
    assert_eq!(read_digest, digest);

    assert_eq!(game.snapshot_with_digest().unwrap(), (old.clone(), digest));
    let decoded: Snapshot = strict_read(&new).unwrap();
    assert_eq!(decoded.state, game.state);
    assert_eq!(decoded.trace, game.trace);
    assert_eq!(canonical(&decoded).unwrap(), old);
    new
}
fn historical() -> Prepared {
    FixtureCatalog::Base.admit(ScenarioConfig::land_return())
}
fn ready(game: &mut Game) {
    for _ in 0..100_000 {
        match game.advance(Budget::new(1)) {
            Advance::AwaitingDecision(_) => return,
            Advance::Suspended { .. } => (),
            other => panic!("unexpected boundary: {other:?}"),
        }
    }
    panic!("bounded advance did not reach a request")
}

#[test]
fn snapshot_codec_payment_pending_and_each_rule_boundary_restore_and_replay_all_trace_modes() {
    let raw: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../tests/fixtures/payment-inputs.json"
    ))
    .unwrap();
    let inputs: Vec<AcceptedInput> =
        serde_json::from_value(raw["accepted_inputs"].clone()).unwrap();
    for mode in [TraceMode::Off, TraceMode::Compact, TraceMode::Detailed] {
        let mut game = Game::with_trace(historical(), mode);
        exact(&game);
        for input in &inputs {
            ready(&mut game);
            game.respond(input.player, input.decision_id, input.answer.clone())
                .unwrap();
            let json = exact(&game);
            let restored = Game::restore(historical(), &json).unwrap();
            let streamed =
                Game::restore_from_reader(historical(), &mut std::io::Cursor::new(json.as_bytes()))
                    .unwrap();
            assert_eq!(streamed.state, restored.state);
            assert_eq!(streamed.trace, restored.trace);

            assert_eq!(restored.state, game.state);
            assert_eq!(restored.trace, game.trace);
            let mut awaiting = false;
            for _ in 0..100_000 {
                let result = game.advance(Budget::new(1));
                exact(&game); // Includes accepted, suspended and coherent states.
                match result {
                    Advance::Suspended { .. } => (),
                    Advance::AwaitingDecision(_) => {
                        awaiting = true;
                        break;
                    }
                    other => panic!("unexpected payment boundary: {other:?}"),
                }
            }
            assert!(awaiting, "bounded payment continuation did not finish");
        }
        ready(&mut game);
        let replay = Game::replay_with_trace(historical(), &game.replay_journal(), mode).unwrap();
        assert_eq!(replay.state, game.state);
        assert_eq!(replay.trace, game.trace);
        exact(&replay);
    }
}

struct BrokenSink {
    remaining: usize,
    flush_error: bool,
    zero: bool,
    interrupted: bool,
    bytes: Vec<u8>,
}
impl Write for BrokenSink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.interrupted {
            self.interrupted = false;
            return Err(io::ErrorKind::Interrupted.into());
        }
        if self.remaining == 0 {
            return if self.zero {
                Ok(0)
            } else {
                Err(io::ErrorKind::Other.into())
            };
        }
        let count = bytes.len().min(self.remaining).min(7);
        self.bytes.extend_from_slice(&bytes[..count]);
        self.remaining -= count;
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.flush_error {
            Err(io::ErrorKind::Other.into())
        } else {
            Ok(())
        }
    }
}
fn sink(remaining: usize) -> BrokenSink {
    BrokenSink {
        remaining,
        flush_error: false,
        zero: false,
        interrupted: false,
        bytes: vec![],
    }
}
#[test]
fn snapshot_codec_short_writes_interrupted_write_zero_write_and_late_flush_fail_closed() {
    let game = Game::new(historical());
    let digest = game.state_digest().unwrap();
    let snapshot = reference(&game, &digest);
    let old = canonical(&snapshot).unwrap();
    let mut good = sink(usize::MAX);
    good.interrupted = true;
    write(&snapshot, &mut good).unwrap();
    assert_eq!(good.bytes, old.as_bytes());
    for length in [0, 1, 63, old.len() / 2, old.len() - 1] {
        for zero in [false, true] {
            let mut bad = sink(length);
            bad.zero = zero;
            assert!(write(&snapshot, &mut bad).is_err());
            assert!(old.as_bytes().starts_with(&bad.bytes));
            assert!(bad.bytes.len() <= length);
        }
    }
    let mut late = sink(usize::MAX);
    late.flush_error = true;
    assert!(write(&snapshot, &mut late).is_err());
    assert_eq!(late.bytes, old.as_bytes()); // Complete output is not success.
}

#[test]
fn snapshot_codec_unchanged_reader_rejects_full_rehashed_shape_and_state_forgeries() {
    let game = Game::new(historical());
    let value: serde_json::Value = serde_json::from_str(&exact(&game)).unwrap();
    let mut previous_format = value.clone();
    previous_format["snapshot_version"] = 29.into();
    let previous_format = canonical(&previous_format).unwrap();
    assert!(Game::restore(historical(), &previous_format).is_err());
    assert!(
        Game::restore_from_reader(
            historical(),
            &mut std::io::Cursor::new(previous_format.as_bytes())
        )
        .is_err()
    );
    for key in [
        "snapshot_version",
        "build_id",
        "catalog_digest",
        "profile_digest",
        "state_sha256",
    ] {
        let mut changed = value.clone();
        changed[key] = if key == "snapshot_version" {
            serde_json::json!(17)
        } else {
            serde_json::json!("wrong")
        };
        let raw = canonical(&changed).unwrap();
        assert!(Game::restore(historical(), &raw).is_err());
        assert!(
            Game::restore_from_reader(historical(), &mut std::io::Cursor::new(raw.as_bytes()))
                .is_err()
        );
    }
    for nested_trace in [false, true] {
        let mut unknown = value.clone();
        let object = if nested_trace {
            &mut unknown["trace"]
        } else {
            &mut unknown
        };
        object["unknown_field"] = serde_json::json!({"ignored_by_no_reader": false});
        let raw = canonical(&unknown).unwrap();
        assert!(Game::restore(historical(), &raw).is_err());
        assert!(
            Game::restore_from_reader(historical(), &mut std::io::Cursor::new(raw.as_bytes()))
                .is_err()
        );
    }
    let mut forged: Snapshot = strict_read(&canonical(&value).unwrap()).unwrap();
    Arc::make_mut(&mut forged.state.rules.cards)
        .get_mut(&CardId(0))
        .unwrap()
        .oracle_id = "unknown".into();
    forged.state_sha256 = digest(&forged.state).unwrap();
    let raw = canonical(&forged).unwrap();
    assert!(Game::restore(historical(), &raw).is_err());
    assert!(
        Game::restore_from_reader(historical(), &mut std::io::Cursor::new(raw.as_bytes())).is_err()
    );
    let duplicate = exact(&game).replacen("{", "{\"snapshot_version\":75,", 1);
    assert!(Game::restore(historical(), &duplicate).is_err());
    assert!(
        Game::restore_from_reader(
            historical(),
            &mut std::io::Cursor::new(duplicate.as_bytes())
        )
        .is_err()
    );
    let trailing = exact(&game) + " trailing";
    assert!(Game::restore(historical(), &trailing).is_err());
    assert!(
        Game::restore_from_reader(historical(), &mut std::io::Cursor::new(trailing.as_bytes()))
            .is_err()
    );
}
