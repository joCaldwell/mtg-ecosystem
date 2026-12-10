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

    fn prep(cfg: ScenarioConfig) -> Prepared {
        Prepared::admit(
            Catalog::read(include_str!("../../../../tests/fixtures/expected-ir.json")).unwrap(),
            cfg,
        )
        .unwrap()
    }

    #[test]
    fn sequence_verification_departures_and_forged_snapshots() {
        let p = prep(ScenarioConfig::combat_interactions());
        let (mut g, mut v) = (
            Game::with_trace(p.clone(), TraceMode::Detailed),
            SnapshotVerifier::new(p.clone(), TraceMode::Detailed),
        );
        let (mut fin, mut auto, mut dec) = (false, false, false);
        for i in 0..400 {
            let j = g.snapshot().unwrap();
            let rec = v.verify(&j).unwrap();
            assert!(
                rec.state == g.state
                    && rec.trace == g.trace
                    && v.verified_digest() == Some(g.state_digest().unwrap().as_str())
            );
            if i % 23 == 0 {
                let s = Game::restore(p.clone(), &j).unwrap();
                assert!(rec.state == s.state && rec.trace == s.trace);
            }
            match g.advance(Budget::new(if i % 2 == 0 { 1 } else { 8 })) {
                Advance::AwaitingDecision(r) => {
                    dec = true;
                    let a = match r.reason {
                        Reason::Priority => Answer::Pick {
                            picks: vec![vec![0]],
                        },
                        Reason::Attackers => r.attack(vec![]),
                        _ => panic!(),
                    };
                    g.respond(r.player, r.id, a).unwrap();
                }
                Advance::Suspended { .. } => auto = true,
                Advance::Finished { winner } => {
                    assert_eq!(winner, PlayerId(0));
                    v.verify(&g.snapshot().unwrap()).unwrap();
                    fin = true;
                    break;
                }
                other => panic!("{other:?}"),
            }
        }
        assert!(fin && auto && dec);

        let p = prep(ScenarioConfig::land_return());
        let (mut g, mut v) = (
            Game::new(p.clone()),
            SnapshotVerifier::new(p.clone(), TraceMode::Detailed),
        );
        for pl in [PlayerId(1), PlayerId(2)] {
            g.concede(pl).unwrap();
            let j = g.snapshot().unwrap();
            assert_eq!(
                v.verify(&j).unwrap().state,
                Game::restore(p.clone(), &j).unwrap().state
            );
        }
        for _ in 0..2 {
            g.advance(Budget::new(1));
            v.verify(&g.snapshot().unwrap()).unwrap();
        }
        g.concede(PlayerId(3)).unwrap();
        v.verify(&g.snapshot().unwrap()).unwrap();
        assert_eq!(
            g.advance(Budget::new(1)),
            Advance::Finished {
                winner: PlayerId(0)
            }
        );
        v.verify(&g.snapshot().unwrap()).unwrap();

        let p = prep(ScenarioConfig::combat_game());
        let (mut g, mut v) = (
            Game::new(p.clone()),
            SnapshotVerifier::new(p, TraceMode::Detailed),
        );
        let init = g.snapshot().unwrap();
        let mut rec = v.verify(&init).unwrap();
        let pass = Answer::Pick {
            picks: vec![vec![0]],
        };
        assert!(
            rec.submit(g.check_response(PlayerId(0), 0, pass.clone()).unwrap())
                .is_err()
        );
        let forge = |raw: &str, f: fn(&mut Snapshot)| {
            let mut s: Snapshot = strict_read(raw).unwrap();
            f(&mut s);
            s.state_sha256 = digest(&s.state).unwrap();
            canonical(&s).unwrap()
        };
        assert!(
            v.verify(&forge(&init, |s| s.state.rules.turn.lands_played = 1))
                .is_err()
        );
        assert_eq!(v.verify(&init).unwrap().state, g.state);
        g.respond(PlayerId(0), 0, pass.clone()).unwrap();
        let acc = g.snapshot().unwrap();
        v.verify(&acc).unwrap();
        let Advance::AwaitingDecision(req) = g.advance(Budget::unlimited()) else {
            panic!()
        };
        g.respond(req.player, req.id, pass.clone()).unwrap();
        let valid = g.snapshot().unwrap();
        assert!(
            v.verify(&forge(&valid, |s| s.state.rules.turn.lands_played = 1))
                .is_err()
        );
        assert_eq!(v.verify(&acc).unwrap().state.audit.journal.len(), 1);
        let bad_ans = forge(&valid, |s| {
            s.state.audit.journal[0].answer = Answer::Pick {
                picks: vec![vec![u32::MAX]],
            }
        });
        assert!(v.verify(&bad_ans).is_err() && v.verify(&init).is_err());
        let mut bm: Snapshot = strict_read(&valid).unwrap();
        bm.trace.mode = TraceMode::Off;
        assert!(v.verify(&canonical(&bm).unwrap()).is_err());
        let rec = v.verify(&valid).unwrap();
        assert!(rec.state == g.state && rec.trace == g.trace && rec.snapshot().unwrap() == valid);
        assert!(g.check_response(req.player, req.id, pass).is_err());
    }
}
