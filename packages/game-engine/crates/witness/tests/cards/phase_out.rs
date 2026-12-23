//! Phasing out: direct & indirect (attached Aura), visibility, non-departure, and departed thief.
//! CR 608.2b, 702.26b/d/g/h/k/n, 708.5, 800.4a/c.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const REALITY_RIPPLE: &str = record!("504d5c29-7c37-4c31-8549-2a49eeef74c8");
const TIME_BOMB: &str = record!("29062094-594d-4557-9496-11a15d7e3bb0");
const SLIP_OUT_THE_BACK: &str = record!("82506e51-3fe1-446f-83c9-69e67583cefc");
const CLEVER_CONCEALMENT: &str = record!("42bb7ea9-f6e4-4551-8d93-3b1eae84b865");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const SUPER_SHREDDER: &str = record!("b7ee76bf-d15a-489e-8f05-414788f8f649");
const THELONITE_HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const BLIND_WITH_ANGER: &str = record!("97913c3c-eec0-4510-921a-d70c022f7961");

fn status(g: &Game, card: u32) -> Option<PhaseReturn> {
    g.state.rules.objects[&CardId(card)].phased_out
}

/// CR 702.26b/d/g/n: Reality Ripple phases out opponent's Sol Ring & Forest until P1's untap
/// (same incarnation, hidden from mana offers, marked in view); Slip Out the Back puts +1/+1
/// counter and phases out host + Aura without triggering Super Shredder.
#[test]
fn reality_ripple_and_slip_out_the_back_phasing_lifecycle() {
    for target in [3u32, 4] {
        let mut g = setup(
            &[REALITY_RIPPLE, TIME_BOMB],
            "seed=46; 0H Reality Ripple; 0B Island*2; 1B Sol Ring; 1B Forest; 1B Time Bomb; libs Island*8",
        );
        let id = g.obj(target);
        exec(&mut g, &format!("play 0 t={target} pay=1,2 check"));
        assert_eq!(
            status(&g, target),
            Some(PhaseReturn::Direct {
                controller_at_phase_out: PlayerId(1),
                due: false,
            })
        );
        assert_eq!(g.obj(target), id);
        check(&g, &format!("zone {target}=B"));
        let view = g
            .observe_seat(1)
            .view
            .objects
            .into_iter()
            .find(|o| o.phased_out)
            .unwrap();
        assert_eq!(view.zone, Zone::Battlefield);
        exec(&mut g, "pass");
        check(&g, &format!("can_mana {target}=n"));
        // CR 500.1, 502.1, 503.1a, 504.1: every seat reads the turn begin once, before
        // its phase-in, its upkeep trigger and its draw.
        for seat in g.capture_table_events(|g| exec(g, "to_main 1; recover")) {
            use VisibleTableEvent::{Drawn, PhasedIn, Pushed, TurnBegan};
            let told: Vec<_> = (seat.iter())
                .filter_map(|e| match e {
                    TurnBegan {
                        player,
                        number,
                        round,
                        ..
                    } => Some(format!("turn {number}/{round} of {}", player.0)),
                    PhasedIn { .. } => Some("in".into()),
                    Pushed { .. } => Some("pushed".into()),
                    Drawn { .. } => Some("drawn".into()),
                    _ => None,
                })
                .collect();
            let turn = &g.state.rules.turn;
            let began = format!("turn {}/{} of 1", turn.number, turn.round);
            assert_eq!(told, [began.as_str(), "in", "pushed", "drawn"]);
        }
        assert_eq!((status(&g, target), g.obj(target)), (None, id));
    }

    let mut g = setup(
        &[SLIP_OUT_THE_BACK, PACIFISM, SUPER_SHREDDER],
        "seed=46; 0H Slip Out the Back; 0H Pacifism; 0B Island; 0B Plains*2; 0B Grizzly Bears; 1B Super Shredder; libs Island*8",
    );
    let cast =
        g.capture_table_events(|g| exec(g, "play 1 t=5 pay=3,4 check; play 0 t=5 pay=2 check"));
    check(
        &g,
        "ctr 5:+1=1; ctr 6:+1=0; stack=0; phased 5=y; phased 1=y",
    );
    let back = g.capture_table_events(|g| exec(g, "to_main 0; recover"));
    check(
        &g,
        "phased 5=n; phased 1=n; attach 1=5; ctr 5:+1=1; ctr 6:+1=0",
    );
    // CR 702.26g, 502.1: every seat reads Bears and its Aura phase out together
    // before the spell resolves, and the same two phase in at P0's untap.
    for (cast, back) in cast.iter().zip(&back) {
        let out = cast.iter().position(
            |e| matches!(e, VisibleTableEvent::PhasedOut { objects } if objects.len() == 2),
        );
        let resolved = cast
            .iter()
            .rposition(|e| matches!(e, VisibleTableEvent::Departed { .. }));
        assert!(
            matches!((out, resolved), (Some(o), Some(r)) if o < r),
            "{cast:?}"
        );
        let ins: Vec<_> = back
            .iter()
            .filter_map(|e| match e {
                VisibleTableEvent::PhasedIn { objects } => Some(objects),
                _ => None,
            })
            .collect();
        assert!(
            matches!((&cast[out.unwrap()], &ins[..]), (VisibleTableEvent::PhasedOut { objects }, [i]) if *i == objects),
            "{back:?}"
        );
    }
}

/// CR 702.26g, 708.5, 800.4a: Clever Concealment phases out Bears with opponent's Pacifism
/// (surviving restore with identical digest); departed thief's phased-out face-down Hermit returns
/// to owner, who alone sees its face.
#[test]
fn indirect_aura_restore_and_departed_thief_face_down_phasing() {
    let mut g = setup(
        &[PACIFISM, CLEVER_CONCEALMENT],
        "seed=46; 0H Pacifism; 0B Plains*2; 1B Grizzly Bears; 1H Clever Concealment; 1B Plains*4; libs Island*8",
    );
    let bears = g.obj(3);
    exec(
        &mut g,
        // Convoke asks nothing once the pool pays (CR 702.51a).
        "play 0 t=3 pay=1,2 check; pass; cast 4; t 3; mana 5; mana 6; mana 7; mana 8; finish; settle",
    );
    assert_eq!(
        status(&g, 0),
        Some(PhaseReturn::Indirect { attached_to: bears })
    );
    let restored = restore_snapshot(&g, &g.snapshot().unwrap());
    assert_eq!(status(&restored, 0), status(&g, 0));
    assert_eq!(restored.state_digest().unwrap(), g.state_digest().unwrap());
    exec(&mut g, "to_main 1; recover");
    check(&g, "phased 0=n; phased 3=n; attach 0=3");

    let mut g = setup(
        &[THELONITE_HERMIT, REALITY_RIPPLE, BLIND_WITH_ANGER],
        "seed=46; 0H Thelonite Hermit; 0B Forest*3; 0H Reality Ripple; 0B Island*2; \
         3H Blind with Anger; 3B Mountain*4; libs Island*8",
    );
    exec(&mut g, "cast_down 0; req; pay 1,2,3; settle");
    check(&g, "face_down 0=y");
    exec(&mut g, "pass 3; play 7 t=0 pay=8,9,10,11 check");
    check(&g, "ctrl 0=3");
    exec(&mut g, "play 4 t=0 pay=5,6 check");
    assert_eq!(
        status(&g, 0),
        Some(PhaseReturn::Direct {
            controller_at_phase_out: PlayerId(3),
            due: false,
        })
    );
    exec(&mut g, "concede 3; req; recover");
    check(&g, "ctrl 0=0; phased 0=y");
    let sees = |seat| {
        !g.observe_seat(seat)
            .view
            .objects
            .iter()
            .find(|o| o.phased_out)
            .unwrap()
            .oracle_id
            .is_empty()
    };
    assert!(sees(0) && !sees(2));
}
