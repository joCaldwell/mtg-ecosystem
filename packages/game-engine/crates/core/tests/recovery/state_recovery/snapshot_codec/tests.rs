//! Snapshot encoder byte-oracle verification and strict reader rejection.
use super::*;
use crate::support::rehash_snap;
use std::io::{self, Write};

fn exact(g: &Game) -> String {
    let dig = sha256(canonical(&g.state).unwrap().as_bytes());
    assert_eq!(dig, g.state_digest().unwrap());
    let snap = snap_ref(g, &dig);
    let (old, new) = (canonical(&snap).unwrap(), encode(&snap).unwrap());
    assert_eq!(new.as_bytes(), old.as_bytes());
    let mut w = vec![];
    let info = g.write_snapshot(&mut w).unwrap();
    assert_eq!(w, old.as_bytes());
    let exp_i = (old.len() as u64, sha256(old.as_bytes()), dig.clone());
    assert_eq!((info.bytes, info.snapshot_sha256, info.state_sha256), exp_i);
    let p = g.prepared.as_ref().clone();
    let (read, rdig) = Game::read_snapshot_from_reader(p, &mut Cursor::new(&w)).unwrap();
    assert_eq!(
        (&read.state, &read.trace, rdig),
        (&g.state, &g.trace, dig.clone())
    );
    assert_eq!(g.snapshot_with_digest().unwrap(), (old.clone(), dig));
    let dec: Snapshot = strict_read(&new).unwrap();
    assert_eq!(
        (&dec.state, &dec.trace, canonical(&dec).unwrap()),
        (&g.state, &g.trace, old)
    );
    new
}

fn step_to_req(g: &mut Game, check: bool) {
    for _ in 0..100_000 {
        let r = g.advance(Budget::new(1));
        if check {
            exact(g);
        }
        match r {
            Advance::AwaitingDecision(_) => return,
            Advance::Suspended { .. } => {}
            o => panic!("unexpected boundary: {o:?}"),
        }
    }
    panic!("bounded advance did not reach a request")
}

#[test]
fn snapshot_codec_payment_pending_and_each_rule_boundary_restore_and_replay_all_trace_modes() {
    let (inputs, prep) = (payment_inputs(), land_return());
    for mode in [TraceMode::Off, TraceMode::Compact, TraceMode::Detailed] {
        let mut g = Game::with_trace(prep.clone(), mode);
        exact(&g);
        for inp in &inputs {
            step_to_req(&mut g, false);
            g.respond(inp.player, inp.decision_id, inp.answer.clone())
                .unwrap();
            let raw = exact(&g);
            let rest = Game::restore(prep.clone(), &raw).unwrap();
            let mut cur = Cursor::new(raw.as_bytes());
            let strm = Game::restore_from_reader(prep.clone(), &mut cur).unwrap();
            assert_eq!((&strm.state, &strm.trace), (&rest.state, &rest.trace));
            assert_eq!((&rest.state, &rest.trace), (&g.state, &g.trace));
            step_to_req(&mut g, true);
        }
        step_to_req(&mut g, false);
        let rep = Game::replay_with_trace(prep.clone(), &g.replay_journal(), mode).unwrap();
        assert_eq!((&rep.state, &rep.trace), (&g.state, &g.trace));
        exact(&rep);
    }
}

#[derive(Default)]
struct BrokenSink {
    rem: usize,
    flush_err: bool,
    zero: bool,
    intr: bool,
    bytes: Vec<u8>,
}
impl Write for BrokenSink {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if std::mem::take(&mut self.intr) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if self.rem == 0 {
            return if self.zero {
                Ok(0)
            } else {
                Err(io::ErrorKind::Other.into())
            };
        }
        let n = b.len().min(self.rem).min(7);
        self.bytes.extend_from_slice(&b[..n]);
        self.rem -= n;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.flush_err {
            Err(io::ErrorKind::Other.into())
        } else {
            Ok(())
        }
    }
}

#[test]
fn snapshot_codec_short_writes_interrupted_write_zero_write_and_late_flush_fail_closed() {
    let g = Game::new(land_return());
    let dig = g.state_digest().unwrap();
    let snap = snap_ref(&g, &dig);
    let old = canonical(&snap).unwrap();
    let mut good = BrokenSink {
        rem: usize::MAX,
        intr: true,
        ..Default::default()
    };
    write(&snap, &mut good).unwrap();
    assert_eq!(good.bytes, old.as_bytes());
    for len in [0, 1, 63, old.len() / 2, old.len() - 1] {
        for zero in [false, true] {
            let mut bad = BrokenSink {
                rem: len,
                zero,
                ..Default::default()
            };
            assert!(write(&snap, &mut bad).is_err());
            assert!(old.as_bytes().starts_with(&bad.bytes) && bad.bytes.len() <= len);
        }
    }
    let mut late = BrokenSink {
        rem: usize::MAX,
        flush_err: true,
        ..Default::default()
    };
    assert!(write(&snap, &mut late).is_err());
    assert_eq!(late.bytes, old.as_bytes());
}

#[test]
fn snapshot_codec_unchanged_reader_rejects_full_rehashed_shape_and_state_forgeries() {
    let prep = land_return();
    let raw = exact(&Game::new(prep.clone()));
    let val: serde_json::Value = j(&raw);
    let bad_hdr = serde_json::json!([
        ["snapshot_version", 29],
        ["snapshot_version", 17],
        ["build_id", "wrong"],
        ["catalog_digest", "wrong"],
        ["profile_digest", "wrong"],
        ["state_sha256", "wrong"]
    ]);
    for row in bad_hdr.as_array().unwrap() {
        let mut ch = val.clone();
        ch[row[0].as_str().unwrap()] = row[1].clone();
        assert_both_restore_err(&prep, &canonical(&ch).unwrap());
    }
    for nested in [false, true] {
        let mut unk = val.clone();
        let tgt = if nested { &mut unk["trace"] } else { &mut unk };
        tgt["unknown_field"] = serde_json::json!({"ignored_by_no_reader": false});
        assert_both_restore_err(&prep, &canonical(&unk).unwrap());
    }
    let forged = rehash_snap(&raw, |f| {
        Arc::make_mut(&mut f.state.rules.cards)
            .get_mut(&CardId(0))
            .unwrap()
            .oracle_id = "unknown".into();
    });
    assert_both_restore_err(&prep, &forged);
    assert_both_restore_err(&prep, &raw.replacen("{", "{\"snapshot_version\":75,", 1));
    assert_both_restore_err(&prep, &(raw + " trailing"));
}
