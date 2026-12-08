//! Host API/IO and unchanged proof-cursor regression sources, not run evidence.
use super::*;
use std::io::{self, Cursor, Read, Seek, SeekFrom};

fn old_json(game: &Game) -> String {
    let state_sha256 = sha256(canonical(&game.state).unwrap().as_bytes());
    // Full original generic SnapshotRef; independent of codec/write_state.
    canonical(&SnapshotRef {
        snapshot_version: mtg_core::testkit::formats::SNAPSHOT_VERSION,
        build_id: build_id(),
        catalog_digest: &game.prepared.catalog_digest,
        profile_digest: &game.prepared.profile_digest,
        state_sha256: &state_sha256,
        state: &game.state,
        trace: &game.trace,
    })
    .unwrap()
}
struct Source {
    inner: Cursor<Vec<u8>>,
    replace_on_rewind: Option<Vec<u8>>,
    interrupted: bool,
    fail_after: Option<u64>,
    fail_rewind: bool,
}
impl Source {
    fn new(bytes: &[u8]) -> Self {
        Self {
            inner: Cursor::new(bytes.to_vec()),
            replace_on_rewind: None,
            interrupted: false,
            fail_after: None,
            fail_rewind: false,
        }
    }
}
impl Read for Source {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.interrupted {
            self.interrupted = false;
            return Err(io::ErrorKind::Interrupted.into());
        }
        if self.fail_after.is_some_and(|n| self.inner.position() >= n) {
            return Err(io::Error::other("injected reader failure"));
        }
        let count = buffer.len().min(7);
        self.inner.read(&mut buffer[..count])
    }
}
impl Seek for Source {
    fn seek(&mut self, offset: SeekFrom) -> io::Result<u64> {
        if matches!(offset, SeekFrom::Start(_)) {
            if self.fail_rewind {
                return Err(io::Error::other("injected rewind failure"));
            }
            if let Some(bytes) = self.replace_on_rewind.take() {
                self.inner = Cursor::new(bytes);
            }
        }
        self.inner.seek(offset)
    }
}

#[test]
fn streamed_snapshot_restore_uses_same_identity_state_and_full_replay_checks() {
    let game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::land_return()));
    let expected = old_json(&game);
    let mut source = Source::new(format!("prefix{expected} \n\t").as_bytes());
    source.inner.set_position(6);
    source.interrupted = true;
    let restored = Game::restore_from_reader(
        FixtureCatalog::Base.admit(ScenarioConfig::land_return()),
        &mut source,
    )
    .unwrap();
    assert_eq!(restored.state, game.state);
    assert_eq!(restored.trace, game.trace);
    assert_eq!(source.inner.position(), source.inner.get_ref().len() as u64);
    let original: Snapshot = strict_read(&expected).unwrap();
    // Validly rehashed but unreachable history must still fail full replay,
    // rather than pass because a streamed decoder verified its raw bytes.
    let mut unreachable = original.clone();
    let last = unreachable.state.knowledge.visibility[0]
        .last_view
        .as_ref()
        .unwrap()
        .clone();
    unreachable.state.knowledge.visibility[0].history_len += 1;
    unreachable.state.knowledge.visibility[0].history_digest =
        mtg_core::testkit::next_history_digest(
            &unreachable.state.knowledge.visibility[0].history_digest,
            &last,
        )
        .unwrap();
    unreachable.state_sha256 = digest(&unreachable.state).unwrap();
    let raw = canonical(&unreachable).unwrap();
    assert!(
        Game::restore(
            FixtureCatalog::Base.admit(ScenarioConfig::land_return()),
            &raw
        )
        .is_err()
    );
    assert!(
        Game::restore_from_reader(
            FixtureCatalog::Base.admit(ScenarioConfig::land_return()),
            &mut Cursor::new(raw.as_bytes())
        )
        .is_err()
    );
    let match_prepared = Prepared::admit_pod(
        FixtureCatalog::Match.get().clone(),
        MatchConfig::for_profile("commander-foundations-v1", [21; 32], PlayerId(0)).unwrap(),
    )
    .unwrap();
    let mut rng: Snapshot = strict_read(&old_json(&Game::new(match_prepared.clone()))).unwrap();
    rng.state.rules.match_state.as_mut().unwrap().random.seed[0] ^= 1;
    rng.state_sha256 = digest(&rng.state).unwrap();
    let raw = canonical(&rng).unwrap();
    assert!(Game::restore(match_prepared.clone(), &raw).is_err());
    assert!(Game::restore_from_reader(match_prepared, &mut Cursor::new(raw.as_bytes())).is_err());
}

#[test]
fn streamed_snapshot_failed_io_changed_input_and_late_forgery_cannot_poison_verifier() {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::land_return()));
    let initial = old_json(&game);
    let mut verifier = SnapshotVerifier::new(
        FixtureCatalog::Base.admit(ScenarioConfig::land_return()),
        TraceMode::Detailed,
    );
    verifier
        .verify_reader(&mut Cursor::new(initial.as_bytes()))
        .unwrap();
    let proved = verifier.verified_digest().unwrap().to_string();
    let mut changed = Source::new(initial.as_bytes());
    changed.replace_on_rewind = Some(
        initial
            .replace(
                &format!(
                    "\"snapshot_version\":{}",
                    mtg_core::testkit::formats::SNAPSHOT_VERSION
                ),
                "\"snapshot_version\":17",
            )
            .into_bytes(),
    );
    assert_ne!(
        changed.replace_on_rewind.as_deref(),
        Some(initial.as_bytes())
    );
    let error = match verifier.verify_reader(&mut changed) {
        Ok(_) => panic!("changed source accepted"),
        Err(e) => e,
    };
    assert!(error.contains("changed between"));
    assert_eq!(verifier.verified_digest(), Some(proved.as_str()));
    for fail_at in [0, 13, initial.len() as u64] {
        let mut bad = Source::new(initial.as_bytes());
        bad.fail_after = Some(fail_at);
        assert!(verifier.verify_reader(&mut bad).is_err());
        assert_eq!(verifier.verified_digest(), Some(proved.as_str()));
    }
    let mut bad = Source::new(initial.as_bytes());
    bad.fail_rewind = true;
    assert!(verifier.verify_reader(&mut bad).is_err());
    assert_eq!(verifier.verified_digest(), Some(proved.as_str()));
    game.concede(PlayerId(1)).unwrap();
    let good = old_json(&game);
    let mut bad: Snapshot = strict_read(&good).unwrap();
    bad.state.audit.journal.clear();
    bad.state.audit.external_inputs.clear();
    bad.state_sha256 = digest(&bad.state).unwrap();
    let raw = canonical(&bad).unwrap();
    assert!(
        verifier
            .verify_reader(&mut Cursor::new(raw.as_bytes()))
            .is_err()
    );
    assert_eq!(verifier.verified_digest(), Some(proved.as_str()));
    let resumed = verifier
        .verify_reader(&mut Cursor::new(good.as_bytes()))
        .unwrap();
    assert_eq!(resumed.state, game.state);
    assert_eq!(resumed.trace, game.trace);
}
