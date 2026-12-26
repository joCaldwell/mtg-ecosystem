//! CR 305.2–3, 400.7, 406.3, 514.2, 608.2c, 609.4b, 611.2a–b: impulse-draw exile play permissions and expiry.
use mtg_core::testkit::*;
use mtg_witness::{exec, record as r7, run_cases, setup};

const RECKLESS_IMPULSE: &str = r7!("584cf0fd-112a-4ca6-9c0e-1f3228a7d325");
const ABBOT: &str = r7!("09be0f69-9c7f-491f-964d-bfbbc2d4251f");
const RUNDVELT_HORDEMASTER: &str = r7!("1e080c7d-102c-4d28-bcb9-62b36d400d13");
const GOBLIN_DARK_DWELLERS: &str = r7!("bab0ab8d-74d2-49a3-b258-b93d19925d99");

fn perms(g: &Game) -> usize {
    g.state
        .rules
        .effects
        .iter()
        .filter(|e| matches!(e.kind, ResolvedEffectKind::Permit { .. }))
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

#[test]
fn exiled_cards_of_any_owner_are_played_with_mana_of_any_kind() {
    const HORN: &str = mtg_witness::record!("b8181d53-1954-4f46-8670-8696440208e8");
    const GAZE: &str = r7!("287aae84-b098-456e-b9cb-8eac51c36360");
    const BEHEMOTH: &str = r7!("fedcb737-723b-4a38-b86c-dad6ac7bec7b");
    const PILLAGER: &str = r7!("504cc26d-3fd5-4391-9d30-f0614e5c8bbc");
    const STRATEGY: &str = r7!("6807167a-e290-4259-940e-3cbbfa75d0a1");
    const TRADER: &str = r7!("c1aba8c7-d940-4d5d-a176-68cc226906de");
    const CONCEALMENT: &str = r7!("42bb7ea9-f6e4-4551-8d93-3b1eae84b865");
    const PIKER: &str = r7!("50608184-90d3-43d2-a221-deb186c78323");
    const HERON: &str = r7!("1cadb1e1-19b6-4ce5-8eb5-7851cec7dfa3");
    const BORROWER: &str = r7!("c7b044c3-3cfa-407e-bf20-2875e8e04b7b");
    const DISENCHANT: &str = r7!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
    const HURL: &str = r7!("4254c048-7207-4ca0-bd20-ebb418d9ed1a");
    const ALARM: &str = r7!("5b2364d7-a811-4595-a1b4-224c70555ffa");
    const TAKER: &str = r7!("c5c2d209-e3ef-4b0d-85f5-e7402dcf09eb");
    const SHINOBI: &str = r7!("4fc5f871-a809-4a4a-adfb-eb4cd52837c8");
    const CHALICE: &str = r7!("236f318e-9bd1-4eb0-8b19-af015b3a74ea");
    const RHETORIC: &str = r7!("e7eb7ac8-08ab-419b-8508-987afd0bb93b");
    let taker = "any; 0H Hostage Taker; 0H Lightning Bolt; 0B Island*3; 0B Swamp*4; 0B Mountain; 1B Marble Chalice; libs Island*6";
    run_cases(&[
        (
            // CR 111.7: an exiled token ceases to exist, so there is nothing to permit.
            "Hurl Through Hell recasts an opponent's creature but not a token",
            &[HURL, ALARM],
            "any; 0H Hurl Through Hell*2; 0H Raise the Alarm; 1B Grizzly Bears; 0B Mountain*8; 0B Swamp*2; 0B Plains*2; libs Island*6",
            "play 0 t=3 pay=4,5,6,12; restore; cast 3; pay 7,8; settle; play 2 pay=14,15; play 1 t=T0 pay=9,10,11,13; restore; recover",
            "zone 3=B; ctrl 3=0; exile=0",
        ),
        (
            // CR 800.4a: one permitted card leaves the game with its owner.
            "Lidless Gaze plays an opponent's land and pays {C}{C} with colors",
            &[GAZE, BEHEMOTH, HORN],
            "0H Lidless Gaze; 0B Swamp*2; 0B Mountain*2; 1L Forest; 2L Inversion Behemoth; 3L Grizzly Bears; 1B Horn of Greed; libs Island*6",
            "play 0 pay=1..=4; req; chk can_land 5=y; chk can_cast 7=y; land 5; req; chk stack=1; restore; concede 3; req; restore; \
             to_main 0; cast 6; pay 1..=4; restore; settle; recover",
            "zone 6=B; ctrl 6=0; ctrl 5=0",
        ),
        (
            "Dream Pillager casts spells, never lands, from among the exiled cards",
            &[PILLAGER],
            "0B Dream Pillager; 0B Forest*2; 0L Grizzly Bears; 0L Forest; libs Island*6",
            "atk 0->1; blk -; to PostcombatMain; chk exile=4; chk can_land 4=n; chk can_cast 3=y; restore; \
             cast 3; pay 1,2; settle; recover",
            "zone 3=B",
        ),
        (
            // CR 609.4b, 702.51a: only mana is spent as though of any color.
            "a white creature convokes for {W}{W}, a red one can't, and red mana pays the rest",
            &[STRATEGY, TRADER, CONCEALMENT, PIKER],
            "any; step=Untap; 0B Stolen Strategy; 0B Savvy Trader*2; 0B Leonin Snarecaster; 0B Goblin Piker; 0B Mountain; \
             1L Clever Concealment; libs Island*6",
            "to Upkeep; settle; chk zone 6=E; cast 6; t -; chk cost=0+W,W; chk offer_objs=3; reserve 3; restore; pay 5; settle; recover",
            "zone 6=G1; tap 3=y",
        ),
        (
            // CR 702.140a: "target non-Human creature with the same owner as this spell".
            "a mutating spell targets its owner's creature, not its controller's",
            &[STRATEGY, HERON],
            "any; step=Untap; 0B Stolen Strategy; 0B Grizzly Bears; 1B Grizzly Bears; 0B Mountain*4; \
             1L Dreamtail Heron; libs Island*6",
            "to Main; cast 7; add_cost mutate; chk offer_objs=2; t 2; pay 3..=6; choice; inst 0; settle; recover",
            "pt 2=3/4; ctrl 2=1",
        ),
        (
            // CR 716.3d: "that player may play it" outlasts every effect.
            "an opponent's card cast as an Adventure is its caster's to play later",
            &[STRATEGY, BORROWER, DISENCHANT],
            "any; step=Untap; 0B Stolen Strategy; 0B Island*6; 0B Plains*2; 0H Disenchant; 1B Grizzly Bears; \
             1L Brazen Borrower; libs Island*6",
            "to Upkeep; settle; cast_back 11; t 10; pay 1,2; settle; play 9 t=0 pay=7,8; to_main 1; chk can_cast 11=n; \
             to_main 0; chk can_cast 11=y; cast 11; pay 1,2,3; restore; settle; recover",
            "zone 11=B; ctrl 11=0",
        ),
        (
            // CR 610.3: the card stays its caster's after the exiling creature leaves.
            "Hostage Taker's caster keeps the artifact it took and cast with off-color mana",
            &[TAKER, CHALICE],
            taker,
            "cast 0; pay 2,5,3,6; choice; t 10; settle; chk zone 10=E; restore; cast 10; pay 7,8,4; settle; chk zone 10=B; play 1 t=0 pay=9; recover",
            "zone 0=G0; zone 10=B; ctrl 10=0",
        ),
        (
            // CR 400.7: the returned permanent is a new object, so the permission ends.
            // CR 610.3, 734.1: a cancelled cast leaves it exiled until then.
            "a card returned by Hostage Taker leaving can't be cast",
            &[TAKER, CHALICE],
            taker,
            "cast 0; pay 2,5,3,6; choice; t 10; settle; chk zone 10=E; cast 10; recover; cancel; recover; play 1 t=0 pay=9; chk can_cast 10=n; recover",
            "zone 10=B; ctrl 10=1; exile=0",
        ),
        (
            "Cunning Rhetoric plays an attacker's exiled land on a later turn",
            &[RHETORIC],
            "any; 0B Cunning Rhetoric; 1B Grizzly Bears; 1L Forest*2; libs Island*6",
            "to_main 1; atk 1->0; settle; chk exile=1; blk -; to_main 0; restore; chk can_land 3=y; land 3; req; recover",
            "zone 3=B; ctrl 3=0",
        ),
        (
            // CR 118.9: played for no mana, and only until end of turn.
            "Fallen Shinobi plays the exiled cards free this turn only",
            &[SHINOBI, PIKER],
            "any; 0B Fallen Shinobi*2; 1L Forest; 1L Grizzly Bears; 1L Goblin Piker; 1L Lightning Bolt; libs Island*6",
            "atk 0->1,1->1; blk -; to PostcombatMain; chk exile=4; restore; land 2; cast 3; settle; chk can_cast 4=y; \
             to_main 1; to_main 0; chk can_cast 4=n; chk can_cast 5=n; recover",
            "ctrl 2=0; ctrl 3=0; exile=2",
        ),
    ]);
}
