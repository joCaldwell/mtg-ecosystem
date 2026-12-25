//! Test-only access (cargo feature `testkit`, which only mtg-witness enables)
//! to the sampled-pod truncation proof and the shared end classifier, so a
//! small witness board proves per PR what the slow-tier Krenko mirror proves
//! with full games. Engine build identity excludes this module.
use super::*;
use crate::play::{OutcomeClass, observe};
use mtg_core::RuleFault;

/// A Develop game driven to its typed resource truncation with live Stream
/// analytics, kept as the sampled pod row the proof checks.
pub struct Truncated {
    prepared: Prepared,
    game: Game,
    facts: Seats<analytics::SeatFacts>,
    row: ResultRow,
}

/// Drive `prepared` with Develop decisions and zero mulligans, feeding live
/// analytics, until it stops at a typed resource truncation. Any other end
/// panics.
pub fn truncate(catalog: &Catalog, prepared: Prepared) -> Truncated {
    let mut game = Game::with_trace(prepared.clone(), TraceMode::Stream);
    let mut sink = analytics::AnalyticsSink::new(catalog, game.config(), game.turn().number);
    let mut strategy = Strategy::new(catalog, Policy::Develop);
    let (mut work, mut queries) = (0, 0);
    let detail = loop {
        let next = game.advance(Budget::new(QUANTUM));
        drain(&mut game, &mut sink).unwrap();
        let request = match next {
            Advance::Suspended { .. } => continue,
            Advance::AwaitingDecision(request) => request,
            Advance::Fault(detail) if game.typed_fault().is_some() => break detail,
            other => panic!("expected a typed resource truncation, got {other:?}"),
        };
        let observation = observe(&game, request.player, QUANTUM, &mut work, &mut queries).unwrap();
        let answer = strategy.choose_with_game(&observation, &game).unwrap();
        game.respond(request.player, request.id, answer.clone())
            .unwrap();
        sink.decision(&observation, &answer).unwrap();
    };
    let row = ResultRow {
        case: Options::parse(&[]).unwrap().case(game.seating(), 0),
        starting_seat: 0,
        admission_sha256: None,
        outcome: Outcome::ResourceTruncation,
        detail: Some(detail),
        winner: None,
        placements: game.seating().seats(|_| None),
        turns: game.turn().number,
        decisions: game.journal().len(),
        rule_steps: game.rule_boundary(),
        query_calls: queries,
    };
    sink.finish(&row.pod_outcome()).unwrap();
    Truncated {
        prepared,
        game,
        facts: sink.facts,
        row,
    }
}

impl Truncated {
    pub fn game(&self) -> &Game {
        &self.game
    }

    /// The live diagnostic the row records.
    pub fn detail(&self) -> &str {
        self.row.detail.as_deref().unwrap()
    }

    /// The sampled-pod proof of this row (replayed analytics facts, the shared
    /// end classifier and the typed fault) when it claims `detail` as its
    /// diagnostic and the independent rerun faulted with `rerun`.
    pub fn prove(&self, catalog: &Catalog, rerun: &RuleFault, detail: &str) -> Result<(), String> {
        let row = ResultRow {
            detail: Some(detail.into()),
            ..self.row.clone()
        };
        prove_replay(
            self.prepared.clone(),
            &self.game,
            Some(rerun),
            &row,
            Some(&self.facts),
            catalog,
        )
    }
}

/// The class the shared end classifier gives a claimed `outcome` and `winner`
/// on `game`, which stands at its recorded boundary. `None` when the claim is
/// unreadable or the replay contradicts it. A reproduced fault is installed in
/// `game`.
pub fn verify_claim(
    game: &mut Game,
    outcome: &str,
    winner: Option<PlayerId>,
) -> Option<OutcomeClass> {
    verify_end(game, ClaimedEnd::read(outcome, winner)?, None)
}
