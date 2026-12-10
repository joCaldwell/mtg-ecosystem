//! Drive public-API adversarial witnesses through player projections and validated receipts.
#![allow(dead_code)]
use mtg_contracts::Catalog;
use mtg_core::{
    Advance, Answer, Budget, Candidate, Decision, Flag, Game, Observation, PlayerId, QueryResult,
    QueryValue, Reason, ValidatedResponse, Viewer,
};
use std::sync::OnceLock;

/// Embedded frozen fixture catalogs for public-API tests.
#[derive(Clone, Copy)]
pub enum Fixture {
    Base,
    Action,
    Match,
}

/// Borrow a lazily parsed frozen fixture catalog.
pub fn fixture_catalog(kind: Fixture) -> &'static Catalog {
    macro_rules! load {
        ($file:literal) => {{
            static CATALOG: OnceLock<Catalog> = OnceLock::new();
            CATALOG.get_or_init(|| {
                Catalog::read(include_str!(concat!("../../../../tests/fixtures/", $file))).unwrap()
            })
        }};
    }
    match kind {
        Fixture::Base => load!("expected-ir.json"),
        Fixture::Action => load!("expected-action-ir.json"),
        Fixture::Match => load!("expected-match-ir.json"),
    }
}

/// Drive an incremental public query to completion.
pub fn complete(game: &Game, mut result: QueryResult) -> QueryValue {
    for _ in 0..100_000 {
        match result {
            QueryResult::Complete(value) => return value,
            QueryResult::Incomplete { work, .. } => {
                result = game.resume_work(work, Budget::new(1));
            }
            QueryResult::Rejected(reason) => panic!("query rejected {reason:?}"),
        }
    }
    panic!("query did not complete")
}

/// Find the acting seat and its current public viewer decision.
pub fn request(game: &Game) -> (PlayerId, Decision<Viewer>) {
    game.live_players()
        .into_iter()
        .find_map(
            |player| match complete(game, game.player_decision_for(player, Budget::new(0))) {
                QueryValue::Decision(Some(req)) => Some((player, req)),
                QueryValue::Decision(None) => None,
                _ => panic!("decision"),
            },
        )
        .expect("missing decision")
}

/// Read `player`'s permitted observation through the incremental public query.
pub fn observe(game: &Game, player: PlayerId) -> Observation {
    let QueryValue::Observation(view) = complete(game, game.observe(player, Budget::new(0))) else {
        panic!("observation")
    };
    view
}

fn receipt(game: &Game, response: Answer) -> ValidatedResponse {
    let (actor, req) = request(game);
    let QueryValue::Validated(receipt) = complete(
        game,
        game.check_player_response(actor, req.id.clone(), response, Budget::new(0)),
    ) else {
        panic!("validated")
    };
    receipt
}

/// Validate and submit `response` for the current acting seat without advancing.
pub fn submit(game: &mut Game, response: Answer) {
    let checked = receipt(game, response);
    game.submit(checked).unwrap();
}

/// Advance `game` in `units`-sized budget steps until a non-suspended boundary.
pub fn settle_budget(game: &mut Game, units: u64) -> Advance {
    for _ in 0..100_000 {
        let result = game.advance(Budget::new(units));
        match result {
            Advance::Suspended { .. } => {}
            Advance::Fault(ref reason) => panic!("unexpected engine fault: {reason}"),
            _ => return result,
        }
    }
    panic!("automatic work failed to settle")
}

/// Default passive answer for routine opening, priority, combat, and discard decisions.
pub fn pass_default(req: &Decision<Viewer>) -> Answer {
    match req.reason {
        Reason::OpeningHandAction => Answer::Pick {
            picks: vec![vec![]],
        },
        Reason::OpeningHand { .. } => req.select(Candidate::Flag { flag: Flag::Keep }),
        Reason::Priority => Answer::Pick {
            picks: vec![vec![0]],
        },
        Reason::Attackers => req.attack(vec![]),
        Reason::Blockers => req.block(vec![]),
        Reason::Discard => {
            let count = req.required_count();
            let candidates = req.objects_offered();
            req.pick_objects(candidates.into_iter().take(count).collect())
        }
        _ => panic!("unexpected passive viewer request: {:?}", req.reason),
    }
}
