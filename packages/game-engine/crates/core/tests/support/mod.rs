//! Drive public-API adversarial witnesses through player projections and validated receipts.
#![allow(dead_code)]
use mtg_contracts::{Catalog, Quantity};
use mtg_core::{
    Advance, Answer, Budget, Candidate, Decision, DecisionToken, Flag, Game, ManaPool, Observation,
    PayAnswer, PlayerId, Prepared, QueryResult, QueryValue, Reason, ScenarioConfig, Shape,
    TraceMode, ValidatedResponse, Viewer, VisibleObject,
};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Read the controller field of a public `VisibleObject`.
pub fn visible_controller(object: &VisibleObject) -> PlayerId {
    let VisibleObject { controller, .. } = object;
    *controller
}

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

/// Admit `config` against the frozen action fixture catalog.
pub fn action_scenario(config: ScenarioConfig) -> Prepared {
    Prepared::admit(fixture_catalog(Fixture::Action).clone(), config).unwrap()
}

/// Drive an incremental public query to completion.
pub fn complete(game: &Game, mut result: QueryResult) -> QueryValue {
    for _ in 0..100_000 {
        match result {
            QueryResult::Complete(value) => return value,
            QueryResult::Incomplete { work, .. } => {
                result = game.resume_work(work, Budget::new(16));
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

fn complete_mana(game: &mut Game) {
    let Advance::AwaitingDecision(r) = game.advance(Budget::unlimited()) else {
        return;
    };
    let QueryResult::Complete(QueryValue::Decision(Some(Decision {
        id: token,
        shape:
            Shape::Pay {
                cost,
                pool:
                    ManaPool {
                        unrestricted: available,
                        ..
                    },
                ..
            },
        reason: Reason::SpendMana { .. },
        ..
    }))) = game.player_decision_for(r.player, Budget::unlimited())
    else {
        return;
    };
    let mut pool = available;
    let mut spending = BTreeMap::<_, Quantity>::new();
    for color in cost.colored {
        pool.get_mut(&color).unwrap().subtract(&1.into());
        spending.entry(color).or_default().add(&1.into());
    }
    let mut generic = cost.generic;
    for (color, n) in pool {
        let amount = std::cmp::min(n, generic.clone());
        if amount > Quantity::zero() {
            spending.entry(color).or_default().add(&amount);
            generic.subtract(&amount);
        }
    }
    assert_eq!(generic, Quantity::zero());
    let QueryResult::Complete(QueryValue::Validated(receipt)) = game.check_player_response(
        r.player,
        token,
        Answer::Pay {
            pay: PayAnswer::Spend {
                unrestricted: spending,
            },
        },
        Budget::unlimited(),
    ) else {
        panic!("explicit spending rejected")
    };
    game.submit(receipt).unwrap();
}

/// Validate and submit `response` for the current acting seat without advancing.
pub fn submit(game: &mut Game, response: Answer) {
    let checked = receipt(game, response);
    game.submit(checked).unwrap();
}

/// Advance `game` to a boundary with unlimited budget.
pub fn settle(game: &mut Game) -> Advance {
    game.advance(Budget::unlimited())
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

/// Submit `response` (auto-completing mana spend on `Finish`) and settle to the next decision.
pub fn input(game: &mut Game, response: Answer) {
    let finish = matches!(
        response,
        Answer::Pay {
            pay: PayAnswer::Finish { .. }
        }
    );
    submit(game, response);
    if finish {
        complete_mana(game);
    }
    assert!(matches!(settle(game), Advance::AwaitingDecision(_)));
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

/// Assert replaying `game`'s journal from `prepared` with `mode` matches `game`'s state digest.
pub fn replay_equal(game: &Game, prepared: &Prepared, mode: TraceMode) {
    let replay = Game::replay_with_trace(prepared.clone(), &game.replay_journal(), mode).unwrap();
    assert_eq!(replay.state_digest().unwrap(), game.state_digest().unwrap());
}

/// Assert `check_player_response` rejects `response` without mutating `game`.
pub fn reject(game: &Game, actor: PlayerId, token: DecisionToken, response: Answer) {
    let before = game.snapshot().unwrap();
    let mut result = game.check_player_response(actor, token, response, Budget::new(0));
    for _ in 0..2000 {
        match result {
            QueryResult::Rejected(_) => {
                assert_eq!(before, game.snapshot().unwrap());
                return;
            }
            QueryResult::Incomplete { work, .. } => result = game.resume_work(work, Budget::new(1)),
            QueryResult::Complete(_) => panic!("illegal response accepted"),
        }
    }
    panic!("rejection did not finish")
}
