use super::*;

/// Trusted host verifier for an ordered sequence of snapshots of one run.
/// Each snapshot undergoes the same decoding, hash, invariant, state and trace
/// checks as standalone restore. A private independent replay proves its entire
/// input prefix; previously proved prefixes are never executed a second time.
pub struct SnapshotVerifier {
    replay: Game,
    digest: Option<String>,
}
impl SnapshotVerifier {
    pub fn new(prepared: Prepared, mode: TraceMode) -> Self {
        Self {
            replay: Game::with_trace(prepared, mode),
            digest: None,
        }
    }
    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn for_verified_replay(prepared: Prepared, mode: TraceMode) -> Self {
        Self {
            replay: Game::for_verified_replay(prepared, mode),
            digest: None,
        }
    }
    pub fn verified_digest(&self) -> Option<&str> {
        self.digest.as_deref()
    }
    pub fn verify(&mut self, json: &str) -> Result<Game, String> {
        let (game, digest) = Game::read_snapshot(self.replay.prepared.as_ref().clone(), json)?;
        self.verify_game(game, digest)
    }
    /// Same proof cursor as verify(&str); errors never install decoded state or
    /// advance the verified replay/digest. The source is borrowed, not retained.
    pub fn verify_reader<R: std::io::Read + std::io::Seek>(
        &mut self,
        source: &mut R,
    ) -> Result<Game, String> {
        let (game, digest) =
            Game::read_snapshot_from_reader(self.replay.prepared.as_ref().clone(), source)?;
        self.verify_game(game, digest)
    }
    pub(crate) fn verify_game(&mut self, game: Game, digest: String) -> Result<Game, String> {
        if game.trace.mode != self.replay.trace.mode {
            return Err("snapshot sequence changes trace mode".into());
        }
        // Failure must not change the proved cursor or last verified digest.
        let mut replayed = self.replay.fork();
        replayed.extend_replay(&game.replay_journal(), Some(game.state.rules.rule_steps))?;
        if matches!(game.state.rules.frame, Frame::Fault { .. })
            && !matches!(replayed.state.rules.frame, Frame::Fault { .. })
        {
            let _ = replayed.advance(Budget::new(1));
        }
        if replayed.state != game.state || replayed.trace != game.trace {
            return Err("snapshot is not reachable from this scenario's accepted inputs".into());
        }
        self.replay = replayed;
        self.digest = Some(digest);
        Ok(game)
    }
}
