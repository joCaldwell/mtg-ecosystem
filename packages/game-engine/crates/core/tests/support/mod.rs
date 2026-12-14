//! Drive public-API adversarial witnesses through player projections and validated receipts.
#![allow(dead_code)]
use mtg_contracts::{Catalog, Quantity, canonical, digest, strict_read};
use mtg_core::{
    AcceptedInput, Advance, Answer, Budget, Candidate, Decision, Flag, Game, Observation,
    PayAnswer, PlayerId, QueryResult, QueryValue, Reason, Snapshot, ValidatedResponse, Viewer,
    Zone,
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

/// Quantity shorthand.
pub fn q(n: i64) -> Quantity {
    n.into()
}
/// Seat `s`'s hand.
pub fn hand(s: u8) -> Zone {
    Zone::Hand { owner: PlayerId(s) }
}
/// Seat `s`'s graveyard.
pub fn gy(s: u8) -> Zone {
    Zone::Graveyard { owner: PlayerId(s) }
}
/// Seat `s`'s library.
pub fn lib(s: u8) -> Zone {
    Zone::Library { owner: PlayerId(s) }
}
/// Seat `s`'s command zone.
pub fn cmd(s: u8) -> Zone {
    Zone::Command { owner: PlayerId(s) }
}
/// Pick row `i` of a single-choice decision (`pick(0)` passes priority).
pub fn pick(i: u32) -> Answer {
    Answer::Pick {
        picks: vec![vec![i]],
    }
}
/// Finish the mana window, undoing the announcement on failure when asked.
pub fn finish_pay(undo_on_failure: bool) -> Answer {
    Answer::Pay {
        pay: PayAnswer::Finish { undo_on_failure },
    }
}
/// Answer the pending rules decision with `flag`.
pub fn pick_flag(g: &mut Game, flag: Flag) {
    let r = g.req();
    g.reply(&r, r.select(Candidate::Flag { flag }));
}
/// Edit a typed snapshot and re-hash its state so only semantic checks can reject it.
pub fn rehash_snap(raw: &str, f: impl FnOnce(&mut Snapshot)) -> String {
    let mut forged: Snapshot = strict_read(raw).unwrap();
    f(&mut forged);
    forged.state_sha256 = digest(&forged.state).unwrap();
    canonical(&forged).unwrap()
}
/// Edit snapshot JSON, then re-hash its typed state so only semantic checks can reject it.
pub fn rehash_json(raw: &str, f: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut v: serde_json::Value = serde_json::from_str(raw).unwrap();
    f(&mut v);
    let mut forged: Snapshot = serde_json::from_value(v).unwrap();
    forged.state_sha256 = digest(&forged.state).unwrap();
    canonical(&forged).unwrap()
}
/// Accepted inputs of the frozen land-return payment script.
pub fn payment_inputs() -> Vec<AcceptedInput> {
    let raw: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/payment-inputs.json"
    ))
    .unwrap();
    serde_json::from_value(raw["accepted_inputs"].clone()).unwrap()
}
