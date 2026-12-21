//! CR 305.2–3, 400.7, 406.3, 514.2, 608.2c, 611.2a–b: impulse-draw exile play permissions and expiry.
use mtg_core::testkit::*;
use mtg_witness::{exec, record as r7, setup};

const RECKLESS_IMPULSE: &str = r7!("584cf0fd-112a-4ca6-9c0e-1f3228a7d325");
const ABBOT: &str = r7!("09be0f69-9c7f-491f-964d-bfbbc2d4251f");
const RUNDVELT_HORDEMASTER: &str = r7!("1e080c7d-102c-4d28-bcb9-62b36d400d13");
const GOBLIN_DARK_DWELLERS: &str = r7!("bab0ab8d-74d2-49a3-b258-b93d19925d99");

fn perms(g: &Game) -> usize {
    g.state
        .rules
        .effects
        .iter()
        .filter(|e| matches!(e.kind, ResolvedEffectKind::PlayPermission { .. }))
        .count()
}

#[test]
fn impulse_draw_permissions_land_plays_filters_and_expiry() {
    // Reckless Impulse: land played this turn, creature cast next turn, permission ends on next turn's cleanup.
    let mut g = setup(
        &[RECKLESS_IMPULSE],
        "profile=impulse-draw; seed=11; unstarted; 0H Reckless Impulse; 0B Mountain*2; 0L Forest; 0L Grizzly Bears; libs Island*6",
    );
    exec(
        &mut g,
        "play 0 pay=1..=2 prio; settle; chk zone 3=E; chk zone 4=E; req; chk can_land 3=y; land 3; req; chk zone 3=B; restore",
    );
    exec(&mut g, "to_main 0; req; chk can_cast 4=y");
    exec(
        &mut g,
        "cast 4; pay 3,1; req; chk stack=1; restore; settle; chk zone 4=B",
    );
    exec(&mut g, "to_main 1");
    assert_eq!(perms(&g), 0);

    // Abbot of Keral Keep: exiled land consumes the turn's land play; permission ends this turn.
    let mut g = setup(
        &[ABBOT],
        "profile=impulse-draw; seed=11; unstarted; 0H Abbot of Keral Keep; 0B Mountain*2; 0H Forest; 0L Forest; libs Island*6",
    );
    exec(
        &mut g,
        "play 0 pay=1..=2 prio; settle; chk zone 0=B; chk zone 4=E; req; chk can_land 4=y; chk can_land 3=y; land 4; req; chk can_land 3=n",
    );
    // CR 400.7: with its one card played, the permission is shown to no seat.
    let shown = |seat| !g.observe_seat(seat).view.effects.is_empty();
    assert!(perms(&g) == 1 && !(0..4).any(shown));
    exec(&mut g, "restore; recover; to_main 0");
    assert_eq!(perms(&g), 0);

    // Rundvelt Hordemaster: always exiles, grants permission only to a Goblin creature card.
    for (top, gob) in [("Goblin Dark-Dwellers", true), ("Grizzly Bears", false)] {
        let mut g = setup(
            &[RUNDVELT_HORDEMASTER, GOBLIN_DARK_DWELLERS],
            &format!(
                "profile=impulse-draw; seed=11; unstarted; 0B Rundvelt Hordemaster; 0H Lightning Bolt; 0B Mountain*6; 0L {top}; libs Island*6"
            ),
        );
        exec(
            &mut g,
            &format!(
                "play 1 t=0 pay=2 check; chk zone 0=G0; chk zone 8=E; req; chk can_cast 8={}",
                if gob { "y" } else { "n" }
            ),
        );
        if gob {
            exec(
                &mut g,
                "cast 8; pay 3..=7; req; chk zone 8=S; restore; recover",
            );
        }
    }
}
