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

#[cfg(test)]
mod tests {
    use super::*;
    fn prepared(config: ScenarioConfig) -> Prepared {
        Prepared::admit(
            Catalog::read(include_str!("../../../../tests/fixtures/expected-ir.json")).unwrap(),
            config,
        )
        .unwrap()
    }
    // One test per trace mode, so the four 400-step journals run in parallel.
    #[test]
    fn sequence_verification_matches_standalone_restore_off() {
        sequence_verification_matches_standalone_restore(TraceMode::Off);
    }
    #[test]
    fn sequence_verification_matches_standalone_restore_compact() {
        sequence_verification_matches_standalone_restore(TraceMode::Compact);
    }
    #[test]
    fn sequence_verification_matches_standalone_restore_stream() {
        sequence_verification_matches_standalone_restore(TraceMode::Stream);
    }
    #[test]
    fn sequence_verification_matches_standalone_restore_detailed() {
        sequence_verification_matches_standalone_restore(TraceMode::Detailed);
    }
    /// Verifies the snapshot sequence through pending and automatic work.
    fn sequence_verification_matches_standalone_restore(mode: TraceMode) {
        let p = prepared(ScenarioConfig::combat_interactions());
        let mut game = Game::with_trace(p.clone(), mode);
        let mut verifier = SnapshotVerifier::new(p.clone(), mode);
        let mut finished = false;
        let mut saw_automatic_work = false;
        let mut saw_decision = false;
        for index in 0..400 {
            let json = game.snapshot().unwrap();
            let recovered = verifier.verify(&json).unwrap();
            assert_eq!(recovered.state, game.state);
            assert_eq!(recovered.trace, game.trace);
            assert_eq!(
                verifier.verified_digest(),
                Some(game.state_digest().unwrap().as_str())
            );
            if index % 23 == 0 {
                let standalone = Game::restore(p.clone(), &json).unwrap();
                assert_eq!(recovered.state, standalone.state);
                assert_eq!(recovered.trace, standalone.trace);
            }
            // Alternating short and long advances exercises the cursor across
            // both adjacent and skipped automatic boundaries in the same journal.
            let quantum = if index % 2 == 0 { 1 } else { 8 };
            match game.advance(Budget::new(quantum)) {
                Advance::AwaitingDecision(request) => {
                    saw_decision = true;
                    let response = match request {
                        Decision {
                            reason: Reason::Priority,
                            ..
                        } => Answer::Pick {
                            picks: vec![vec![0]],
                        },
                        Decision {
                            reason: Reason::Attackers,
                            ..
                        } => request.attack(vec![]),
                        _ => panic!("unexpected passive request"),
                    };
                    game.respond(request.player, request.id, response).unwrap();
                }
                Advance::Suspended { .. } => saw_automatic_work = true,
                Advance::Finished { winner } => {
                    assert_eq!(winner, PlayerId(0));
                    verifier.verify(&game.snapshot().unwrap()).unwrap();
                    finished = true;
                    break;
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        assert!(finished && saw_automatic_work && saw_decision);
    }
    #[test]
    fn queued_departures_at_same_boundary_extend_and_recover_without_repeating_inputs() {
        let p = prepared(ScenarioConfig::land_return());
        let mut game = Game::new(p.clone());
        let mut verifier = SnapshotVerifier::new(p.clone(), TraceMode::Detailed);
        for player in [PlayerId(1), PlayerId(2)] {
            game.concede(player).unwrap();
            let json = game.snapshot().unwrap();
            assert_eq!(
                verifier.verify(&json).unwrap().state,
                Game::restore(p.clone(), &json).unwrap().state
            );
        }
        for _ in 0..2 {
            game.advance(Budget::new(1));
            verifier.verify(&game.snapshot().unwrap()).unwrap();
        }
        game.concede(PlayerId(3)).unwrap();
        verifier.verify(&game.snapshot().unwrap()).unwrap();
        assert_eq!(
            game.advance(Budget::new(1)),
            Advance::Finished {
                winner: PlayerId(0)
            }
        );
        verifier.verify(&game.snapshot().unwrap()).unwrap();
    }
    #[test]
    fn empty_stack_transition_reachability_is_verified() {
        let p = prepared(ScenarioConfig::land_return());
        let mut game = Game::new(p.clone());
        let mut verifier = SnapshotVerifier::new(p, TraceMode::Detailed);
        for _ in 0..4 {
            let Advance::AwaitingDecision(request) = game.advance(Budget::unlimited()) else {
                panic!("expected priority before the unsupported transition");
            };
            game.respond(
                request.player,
                request.id,
                Answer::Pick {
                    picks: vec![vec![0]],
                },
            )
            .unwrap();
            verifier.verify(&game.snapshot().unwrap()).unwrap();
        }
        let before_fault = game.snapshot().unwrap();
        let boundary = game.rule_boundary();
        assert!(matches!(
            game.advance(Budget::unlimited()),
            Advance::AwaitingDecision(_)
        ));
        assert!(game.rule_boundary() > boundary);
        let fault = game.snapshot().unwrap();
        verifier.verify(&fault).unwrap();
        verifier.verify(&fault).unwrap();
        assert!(verifier.verify(&before_fault).is_err());
        assert_eq!(verifier.verify(&fault).unwrap().state, game.state);
    }
    #[test]
    fn forged_backward_and_changed_prefix_snapshots_cannot_poison_the_verified_cursor() {
        let p = prepared(ScenarioConfig::combat_game());
        let mut game = Game::new(p.clone());
        let mut verifier = SnapshotVerifier::new(p.clone(), TraceMode::Detailed);
        let initial = game.snapshot().unwrap();
        verifier.verify(&initial).unwrap();
        let mut recovered = verifier.verify(&initial).unwrap();
        let receipt = game
            .check_response(
                PlayerId(0),
                0,
                Answer::Pick {
                    picks: vec![vec![0]],
                },
            )
            .unwrap();
        assert!(
            recovered.submit(receipt).is_err(),
            "restored games need a fresh receipt scope"
        );
        let mut forged: Snapshot = strict_read(&initial).unwrap();
        forged.state.rules.turn.lands_played = 1;
        forged.state_sha256 = digest(&forged.state).unwrap();
        assert!(verifier.verify(&canonical(&forged).unwrap()).is_err());
        assert_eq!(verifier.verify(&initial).unwrap().state, game.state);
        game.respond(
            PlayerId(0),
            0,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        )
        .unwrap();
        let accepted = game.snapshot().unwrap();
        verifier.verify(&accepted).unwrap();
        let request = match game.advance(Budget::unlimited()) {
            Advance::AwaitingDecision(request) => request,
            other => panic!("unexpected {other:?}"),
        };
        game.respond(
            request.player,
            request.id,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        )
        .unwrap();
        let valid = game.snapshot().unwrap();
        let mut later_forgery: Snapshot = strict_read(&valid).unwrap();
        later_forgery.state.rules.turn.lands_played = 1;
        later_forgery.state_sha256 = digest(&later_forgery.state).unwrap();
        assert!(
            verifier
                .verify(&canonical(&later_forgery).unwrap())
                .is_err()
        );
        // Even a failure after consuming additional inputs must leave the
        // original pending-input boundary available to the cursor.
        assert_eq!(
            verifier
                .verify(&accepted)
                .unwrap()
                .state
                .audit
                .journal
                .len(),
            1
        );
        let mut forged: Snapshot = strict_read(&valid).unwrap();
        forged.state.audit.journal[0].answer = Answer::Pick {
            picks: vec![vec![u32::MAX]],
        };
        forged.state_sha256 = digest(&forged.state).unwrap();
        assert!(verifier.verify(&canonical(&forged).unwrap()).is_err());
        assert!(verifier.verify(&initial).is_err());
        let mut changed: Snapshot = strict_read(&valid).unwrap();
        changed.trace.mode = TraceMode::Off;
        assert!(verifier.verify(&canonical(&changed).unwrap()).is_err());
        let recovered = verifier.verify(&valid).unwrap();
        assert_eq!(recovered.state, game.state);
        assert_eq!(recovered.trace, game.trace);
        let receipt = game.check_response(
            request.player,
            request.id,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
        assert!(
            receipt.is_err(),
            "accepted pending input still suppresses another response"
        );
        assert_eq!(recovered.snapshot().unwrap(), valid);
    }
}
