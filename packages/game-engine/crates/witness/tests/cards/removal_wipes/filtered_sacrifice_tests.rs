//! Filtered APNAP forced sacrifice: suspend before batch move, commander return, death/sacrifice
//! triggers, and per-opponent greatest-power comparison. CR 101.4, 603.10a, 701.21a, 903.9a.
use super::*;
use mtg_witness::{check, exec, record, setup};

const TRIBUTE: &str = record!("ba0fc2ca-7084-454a-9d4e-5cbca945a7ca");
const SHARUUM: &str = record!("037e7fc9-3aa6-484c-a2c8-43009e45f1d8");
const BARTER: &str = record!("9167998d-5cac-47d7-99f2-f38122f7b8e7");
const KORVOLD: &str = record!("9ae669dd-7e60-4649-b96e-35da28be641a");
const CRACKLING_DOOM: &str = record!("ee81f37b-2a81-46d7-8d2f-9091123846c4");
const SOUL_SHATTER: &str = record!("615927c2-3fb0-4e64-a1a7-55fb56de1423");

/// CR 101.4, 603.10a, 701.21a, 903.9a: Tribute to the Wild (APNAP suspend + commander return),
/// Barter in Blood (fixed count 2 + simultaneous Highborn/Korvold triggers), and Crackling Doom
/// (per-opponent greatest power).
#[test]
fn apnap_filtered_fixed_count_and_greatest_power_sacrifices() {
    // Tribute to the Wild: P1's only artifact (Myr) is taken unasked (CR 608.2d), P3 chooses
    // borrowed commander Sharuum while Myr is still on battlefield, restore preserves pending
    // state, P2 returns Sharuum to Command.
    let mut g = setup(
        &[TRIBUTE, SHARUUM],
        "any; 0H Tribute to the Wild; 0B Forest*2; 1B Darksteel Myr; 1B Grizzly Bears; 2>3B! Sharuum the Hegemon; 3B Sol Ring",
    );
    exec(&mut g, "play 0 pay=1,2 prio; pass 4");
    let second = g.req();
    let sharuum = g.obj(5);
    assert_eq!(second.player, PlayerId(3));
    check(&g, "choosing 0=3,3,1,s");
    assert_eq!(second.reason, Reason::ForcedSacrifice);
    assert_eq!(second.objects_offered(), [sharuum, g.obj(6)]);
    check(&g, "zone 3=B");
    let mut restored = restore_snapshot(&g, &g.snapshot().unwrap());
    assert_eq!(restored.req(), second);
    exec(&mut restored, "pickc 5");
    let cmd = restored.req();
    assert_eq!(cmd.player, PlayerId(2));
    assert!(matches!(cmd.reason, Reason::CommanderReturn { .. }));
    check(&restored, "zone 3=G1; zone 5=G2");
    exec(&mut restored, "flag cmd; req");
    check(&restored, "zone 5=C2");

    // Barter in Blood: P0 (1) and P3 (1) unasked, P1 (2 of 4) chooses before any move; Highborn & Korvold get 4 triggers.
    let mut g = setup(
        &[BARTER, KORVOLD],
        "any; 0H Barter in Blood; 0B Swamp*4; 0B Grizzly Bears; 1B Kalastria Highborn; \
         1B Vampire Nighthawk; 1B Grizzly Bears; 3B Grizzly Bears; 1B Korvold, Fae-Cursed King",
    );
    exec(&mut g, "play 0 pay=1,2,3,4 prio; pass 4");
    let b = g.req();
    let offers = [6, 7, 8, 10].map(|c| g.obj(c));
    assert_eq!(
        (b.player, b.required_count(), b.objects_offered()),
        (PlayerId(1), 2, offers.to_vec())
    );
    assert_eq!(b.reason, Reason::ForcedSacrifice);
    check(&g, "choosing 2=1,1,1,s");
    exec(&mut g, "recover");
    let mut restored = restore_snapshot(&g, &g.snapshot().unwrap());
    assert_eq!(restored.req(), b);
    check(&restored, "zone 5=B; zone 9=B");
    exec(&mut restored, "pickc 6,7");
    let trigs = restored.req();
    assert_eq!(
        (trigs.player, &trigs.reason, trigs.required_count()),
        (PlayerId(1), &Reason::OrderTriggers, 4)
    );
    let mut witnessed: Vec<_> = restored
        .state
        .rules
        .pending_triggers
        .iter()
        .map(|t| match &t.witness {
            TriggerEventWitness::ZoneChange { change, .. } => {
                (t.source.unwrap().card, change.previous)
            }
            TriggerEventWitness::Sacrificed { object, .. } => {
                (t.source.unwrap().card, object.object)
            }
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    witnessed.sort();
    assert_eq!(
        witnessed,
        [
            (CardId(6), offers[0]),
            (CardId(6), offers[1]),
            (CardId(10), offers[0]),
            (CardId(10), offers[1])
        ]
    );
    check(
        &restored,
        "zone 5=G0; zone 6=G1; zone 7=G1; zone 8=B; zone 9=G3",
    );
    // Korvold's own sacrifice asks for another permanent (CR 109.1).
    mtg_witness::run(
        &[KORVOLD],
        "0H Korvold, Fae-Cursed King; 0B Swamp; 0B Mountain; 0B Forest*3; 0B Grizzly Bears",
        "play 0 pay=1..=5 prio; choice; chk prompt 0=Sacrifice another permanent",
        "",
    );

    // Crackling Doom: each opponent compares own greatest power; P1's unique Bears go unasked
    // (CR 608.2d), P2's tied Elves still ask, P3 (Sol Ring only) skipped.
    let mut g = setup(
        &[CRACKLING_DOOM],
        "any; 0H Crackling Doom; 0B Mountain; 0B Plains; 0B Swamp; 1B Grizzly Bears; 1B Llanowar Elves; 2B Llanowar Elves*2; 3B Sol Ring",
    );
    exec(&mut g, "play 0 pay=1,2,3 prio; pass 4");
    let d2 = g.req();
    assert_eq!(
        (d2.player, d2.objects_offered()),
        (PlayerId(2), vec![g.obj(6), g.obj(7)])
    );
    check(&g, "zone 4=B");
    exec(&mut g, "recover; pickc 6; req");
    check(&g, "zone 4=G1; zone 6=G2; zone 5=B; zone 7=B");

    // Soul Shatter: each opponent's own greatest mana value; only P2's tie is a choice.
    mtg_witness::run(
        &[SOUL_SHATTER],
        "any; 0H Soul Shatter; 0B Swamp*3; 0B Colossal Dreadmaw; 1B Grizzly Bears; 1B Llanowar Elves; 1B Glorious Anthem; 2B Grizzly Bears*2; 2B Llanowar Elves; 3B Llanowar Elves",
        "play 0 pay=1,2,3 prio; choice; chk offer_objs=8,9; recover; pickc 8; settle",
        "zone 4=B; zone 5=G1; zone 6=B; zone 7=B; zone 8=G2; zone 9=B; zone 10=B; zone 11=G3",
    );
}
