use mtg_core::testkit::*;

/// Pass priority until a non-priority decision (`Some`) or an empty, recovered stack (`None`).
pub(super) fn next_choice(g: &mut Game, q: u64) -> Option<Decision<Rules>> {
    for _ in 0..16 {
        let d = Driver::request(g, q);
        if d.reason != Reason::Priority {
            return Some(d);
        }
        if g.state.rules.stack.is_empty() {
            g.checked_recoverable();
            return None;
        }
        g.reply(
            &d,
            d.pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap(),
        );
    }
    panic!("no boundary within 16 passes")
}

mod instead_tests;
mod instruction_choice_tests;
mod lane2_tests;
mod modal_ability_tests;
mod modal_tests;
mod resolution_count_tests;
mod value_choice_tests;
mod w5_control_tests;
