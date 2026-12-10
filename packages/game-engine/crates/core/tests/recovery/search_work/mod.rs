//! Search contexts and saved query Work through the public testkit surface.
pub(super) use crate::state_recovery::{edit_def, pass_pick, view_chain};
use mtg_core::testkit::*;
use std::sync::Arc;
pub(crate) mod search {
    use super::*;
    pub(crate) mod shared_history_tests;
    mod tests;
}
mod work {
    use super::*;
    mod initialization_tests;
    mod saved_work_tests;
}

pub(crate) fn advance_opening_to_main(g: &mut Game, takes: u8, rev_bottom: bool) {
    for _ in 0..100 {
        let req = g.req();
        let at_main = req.player == PlayerId(0)
            && req.reason == Reason::Priority
            && g.turn().step == TurnStep::PrecombatMain
            && g.state.rules.passes.is_empty();
        if at_main {
            return;
        }
        let ans = match &req.reason {
            Reason::OpeningHandAction => Answer::Pick {
                picks: vec![vec![]],
            },
            Reason::OpeningHand {
                mulligans_taken: m, ..
            } => {
                let flag = if req.player.0 == 0 && *m < takes {
                    Flag::Mulligan
                } else {
                    Flag::Keep
                };
                req.select(Candidate::Flag { flag })
            }
            Reason::BottomOpening => {
                let (n, c) = (req.required_count(), req.objects_offered());
                let p = if rev_bottom {
                    c.iter().rev().take(n).copied().collect()
                } else {
                    c.iter().take(n).copied().collect()
                };
                req.order_objects(p)
            }
            Reason::Priority => req.pass(),
            _ => panic!("unexpected opening request {req:?}"),
        };
        g.reply(&req, ans);
    }
    panic!("opening did not finish")
}

pub(super) fn opening_root(takes: u8, rev_bottom: bool) -> Game {
    let cfg = MatchConfig::for_profile("commander-foundations-v1", [0; 32], PlayerId(0)).unwrap();
    let prep = Prepared::admit_pod(FixtureCatalog::Match.get().clone(), cfg).unwrap();
    let mut g = Game::with_trace(prep, TraceMode::Off);
    advance_opening_to_main(&mut g, takes, rev_bottom);
    g
}

pub(super) fn capture(g: &Game) -> SearchCapture {
    let CaptureOutcome::Complete(c) = g.capture_search(PlayerId(0), Budget::unlimited()) else {
        panic!("cap")
    };
    c
}
