//! Private-board adapter for exercising search reconstruction with frozen
//! cards outside the production Foundations search catalog.
use super::*;

pub struct SearchWorldWitness {
    root: Game,
}

impl SearchWorldWitness {
    pub fn new(board: &Game) -> Self {
        assert_eq!(board.prepared.config.mode, Mode::Scenario);
        assert_eq!(board.prepared.seating().len(), 4);
        assert_eq!(board.state.rules.turn.step, TurnStep::PrecombatMain);
        assert!(matches!(board.state.rules.frame, Frame::Priority));
        assert!(board.state.rules.stack.is_empty());
        assert!(board.state.rules.passes.is_empty());
        let active = board.state.rules.active.expect("fresh precombat main");
        assert_eq!(board.state.rules.priority, active);
        let mut root = board.fork();
        let config = MatchConfig {
            profile: "commander-foundations-v1".into(),
            format: mtg_contracts::format::FormatId::of_fixed_profiles(),
            decks: root.seating().seats(|seat| {
                let mut cards = BTreeMap::<_, u32>::new();
                for card in root
                    .prepared
                    .config
                    .cards
                    .iter()
                    .filter(|c| c.owner == seat)
                {
                    *cards.entry(card.oracle_id.clone()).or_default() += 1;
                }
                Decklist {
                    commanders: Vec::new(),
                    cards: cards
                        .into_iter()
                        .map(|(oracle_id, count)| DeckEntry { oracle_id, count })
                        .collect(),
                }
            }),
            starting_player: PlayerId(0),
            seed: [0; 32],
        };
        Arc::make_mut(&mut root.prepared).match_source = Some(PreparedMatch::Profile(config));
        Self { root }
    }

    pub fn capture(
        &self,
        viewer: PlayerId,
        budget: Budget,
    ) -> Result<SearchCapture, SearchRejection> {
        self.capture_with_progress(viewer, budget).1
    }

    /// Count the incomplete responses visible to the caller before capture ends.
    pub fn capture_with_progress(
        &self,
        viewer: PlayerId,
        budget: Budget,
    ) -> (usize, Result<SearchCapture, SearchRejection>) {
        let mut outcome = self.root.capture_admitted_root(viewer, budget);
        let mut resumes = 0;
        loop {
            match outcome {
                CaptureOutcome::Complete(capture) => return (resumes, Ok(capture)),
                CaptureOutcome::Rejected(reason) => return (resumes, Err(reason)),
                CaptureOutcome::Incomplete { work, .. } => {
                    resumes += 1;
                    outcome = self.root.resume_search_capture(work, budget);
                }
            }
        }
    }

    fn build_work(
        &self,
        capture: &SearchCapture,
        proposal: WorldProposal,
    ) -> Result<SampleBuildWork, SearchRejection> {
        let mut prepared = self.root.prepared.as_ref().clone();
        let Some(PreparedMatch::Profile(config)) = &mut prepared.match_source else {
            unreachable!("witness match config")
        };
        config.seed = proposal.future_seed;
        SampleBuildWork::from_admitted(prepared, capture, proposal)
    }

    pub fn build(
        &self,
        capture: &SearchCapture,
        proposal: WorldProposal,
        budget: Budget,
    ) -> SampleBuildOutcome {
        match self.build_work(capture, proposal) {
            Ok(work) => work.resume(budget),
            Err(reason) => SampleBuildOutcome::Rejected(reason),
        }
    }

    pub fn restore(
        &self,
        capture: &SearchCapture,
        snapshot: &str,
        budget: Budget,
    ) -> SampleRestoreOutcome {
        SampledGame::restore_from(capture, snapshot, budget, |proposal| {
            self.build_work(capture, proposal)
        })
    }
}
