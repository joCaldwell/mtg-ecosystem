//! Streamed snapshot restore and verifier IO/forgery isolation.
use super::*;
use std::io::{self, Read, Seek, SeekFrom};

fn old_json(g: &Game) -> String {
    let sha = sha256(canonical(&g.state).unwrap().as_bytes());
    canonical(&snap_ref(g, &sha)).unwrap()
}

#[derive(Default)]
struct Source {
    inner: Cursor<Vec<u8>>,
    replace: Option<Vec<u8>>,
    intr: bool,
    fail_after: Option<u64>,
    fail_rewind: bool,
}
impl Read for Source {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if std::mem::take(&mut self.intr) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if self.fail_after.is_some_and(|n| self.inner.position() >= n) {
            return Err(io::Error::other("read"));
        }
        let n = buf.len().min(7);
        self.inner.read(&mut buf[..n])
    }
}
impl Seek for Source {
    fn seek(&mut self, off: SeekFrom) -> io::Result<u64> {
        if matches!(off, SeekFrom::Start(_)) {
            if self.fail_rewind {
                return Err(io::Error::other("rewind"));
            }
            if let Some(b) = self.replace.take() {
                self.inner = Cursor::new(b);
            }
        }
        self.inner.seek(off)
    }
}

#[test]
fn streamed_snapshot_restore_uses_same_identity_state_and_full_replay_checks() {
    let prep = land_return();
    let g = Game::new(prep.clone());
    let exp = old_json(&g);
    let mut src = Source {
        inner: Cursor::new(format!("prefix{exp} \n\t").into_bytes()),
        intr: true,
        ..Default::default()
    };
    src.inner.set_position(6);
    let rest = Game::restore_from_reader(prep.clone(), &mut src).unwrap();
    let end = src.inner.get_ref().len() as u64;
    assert_eq!(
        (&rest.state, &rest.trace, src.inner.position()),
        (&g.state, &g.trace, end)
    );
    let unreach = rehash_snap(&exp, |s| {
        let v = &mut s.state.knowledge.visibility[0];
        let last = v.last_view.as_ref().unwrap().clone();
        v.history_len += 1;
        v.history_digest = next_history_digest(&v.history_digest, &last).unwrap();
    });
    assert_both_restore_err(&prep, &unreach);
    let mp = foundations_pod([21; 32], PlayerId(0));
    let rng = rehash_snap(&old_json(&Game::new(mp.clone())), |s| {
        s.state.rules.match_state.as_mut().unwrap().random.seed[0] ^= 1;
    });
    assert_both_restore_err(&mp, &rng);
}

#[test]
fn streamed_snapshot_failed_io_changed_input_and_late_forgery_cannot_poison_verifier() {
    let prep = land_return();
    let mut g = Game::new(prep.clone());
    let init = old_json(&g);
    let mut ver = SnapshotVerifier::new(prep, TraceMode::Detailed);
    ver.verify_reader(&mut Cursor::new(init.as_bytes()))
        .unwrap();
    let proved = ver.verified_digest().unwrap().to_string();
    let old_v = format!(
        "\"snapshot_version\":{}",
        mtg_core::testkit::formats::SNAPSHOT_VERSION
    );
    let rep = init.replace(&old_v, "\"snapshot_version\":17");
    assert_ne!(rep, init);
    let mut ch = Source {
        inner: Cursor::new(init.as_bytes().to_vec()),
        replace: Some(rep.into_bytes()),
        ..Default::default()
    };
    assert!(
        ver.verify_reader(&mut ch)
            .err()
            .unwrap()
            .contains("changed between")
    );
    assert_eq!(ver.verified_digest(), Some(proved.as_str()));
    for at in [Some(0), Some(13), Some(init.len() as u64), None] {
        let mut bad = Source {
            inner: Cursor::new(init.as_bytes().to_vec()),
            fail_after: at,
            fail_rewind: at.is_none(),
            ..Default::default()
        };
        assert!(ver.verify_reader(&mut bad).is_err());
        assert_eq!(ver.verified_digest(), Some(proved.as_str()));
    }
    g.concede(PlayerId(1)).unwrap();
    let good = old_json(&g);
    let forged = rehash_snap(&good, |s| {
        s.state.audit.journal.clear();
        s.state.audit.external_inputs.clear();
    });
    assert!(
        ver.verify_reader(&mut Cursor::new(forged.as_bytes()))
            .is_err()
    );
    assert_eq!(ver.verified_digest(), Some(proved.as_str()));
    let res = ver
        .verify_reader(&mut Cursor::new(good.as_bytes()))
        .unwrap();
    assert_eq!((&res.state, &res.trace), (&g.state, &g.trace));
}
