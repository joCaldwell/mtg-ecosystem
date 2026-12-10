//! Upkeep keywords (echo): triggers on controller's first upkeep, offers payment, skips next
//! upkeep once paid, and sacrifices (firing dies trigger) if declined. CR 118.12, 603.4, 702.30a.
use super::*;
use mtg_witness::{check, exec, record, setup};

const MOGG_WAR_MARSHAL: &str = record!("7b8f4879-578e-40e4-863a-41d0c32c6bdd");

#[test]
fn mogg_war_marshal_echo_is_paid_once_or_sacrificed() {
    for pay in [true, false] {
        let mut g = setup(
            &[MOGG_WAR_MARSHAL],
            "0B Mogg War Marshal; 0B Mountain*2; libs Island*6",
        );
        let marshal = g.obj(0);
        g.pass_until(|_, d| d.reason == Reason::OptionalEffect);
        check(&g, "turn=5; step=Upkeep");
        assert_eq!(intervening(&g, marshal), [(true, true), (false, true)]);
        exec(
            &mut g,
            if pay {
                "restore; opt y; pay 1,2; settle"
            } else {
                "restore; opt n; settle"
            },
        );
        if !pay {
            assert_eq!(g.zone(marshal), None);
            check(&g, "zone 0=G0; tok 0=1");
        } else {
            check(&g, "zone 0=B; tok 0=0");
            g.pass_until(|g, d| {
                d.reason == Reason::Priority
                    && g.turn().number == 9
                    && g.state.rules.active == Some(PlayerId(0))
                    && g.turn().step == TurnStep::Draw
            });
            assert_eq!(
                intervening(&g, marshal),
                [(true, true), (false, true), (true, false)]
            );
            check(&g, "zone 0=B");
        }
    }
}
