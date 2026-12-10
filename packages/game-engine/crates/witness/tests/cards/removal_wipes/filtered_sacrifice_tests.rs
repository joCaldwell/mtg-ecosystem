//! Filtered APNAP forced sacrifice: suspend before batch move, commander return, death/sacrifice
//! triggers, and per-opponent greatest-power comparison. CR 101.4, 603.10a, 701.21a, 903.9a.
use super::*;
use mtg_witness::{check, exec, record, setup};

const TRIBUTE: &str = record!("ba0fc2ca-7084-454a-9d4e-5cbca945a7ca");
const SHARUUM: &str = record!("037e7fc9-3aa6-484c-a2c8-43009e45f1d8");
const BARTER: &str = record!("9167998d-5cac-47d7-99f2-f38122f7b8e7");
const KORVOLD: &str = record!("9ae669dd-7e60-4649-b96e-35da28be641a");
const CRACKLING_DOOM: &str = record!("ee81f37b-2a81-46d7-8d2f-9091123846c4");

/// CR 101.4, 603.10a, 701.21a, 903.9a: Tribute to the Wild (APNAP suspend + commander return),
/// Barter in Blood (fixed count 2 + simultaneous Highborn/Korvold triggers), and Crackling Doom
/// (per-opponent greatest power).
#[test]
fn apnap_filtered_fixed_count_and_greatest_power_sacrifices() {
    // Tribute to the Wild: P1 chooses artifact (Myr), P3 chooses borrowed commander Sharuum while
    // Myr is still on battlefield, restore preserves pending state, P2 returns Sharuum to Command.
    let mut g = setup(
        &[TRIBUTE, SHARUUM],
        "any; 0H Tribute to the Wild; 0B Forest*2; 1B Darksteel Myr; 1B Grizzly Bears; 2>3B! Sharuum the Hegemon",
    );
    exec(&mut g, "play 0 pay=1,2 prio; pass 4");
    let first = g.req();
    let myr = g.obj(3);
    assert_eq!(first.player, PlayerId(1));
    assert!(matches!(&first.reason, Reason::ForcedSacrifice { previous } if previous.is_empty()));
    assert_eq!(first.objects_offered(), [myr]);
    exec(&mut g, "pickc 3");
    let second = g.req();
    let sharuum = g.obj(5);
    assert_eq!(second.player, PlayerId(3));
    assert!(
        matches!(&second.reason, Reason::ForcedSacrifice { previous } if previous == &[(PlayerId(1), myr)])
    );
    assert_eq!(second.objects_offered(), [sharuum]);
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

    // Barter in Blood: P0 (1), P1 (2 of 4), P3 (1) choose before any move; Highborn & Korvold get 4 triggers.
    let mut g = setup(
        &[BARTER, KORVOLD],
        "any; 0H Barter in Blood; 0B Swamp*4; 0B Grizzly Bears; 1B Kalastria Highborn; \
         1B Vampire Nighthawk; 1B Grizzly Bears; 3B Grizzly Bears; 1B Korvold, Fae-Cursed King",
    );
    exec(&mut g, "play 0 pay=1,2,3,4 prio; pass 4");
    let a = g.req();
    let first = g.obj(5);
    assert_eq!(
        (a.player, a.required_count(), a.objects_offered()),
        (PlayerId(0), 1, vec![first])
    );
    exec(&mut g, "pickc 5");
    let b = g.req();
    let offers = [6, 7, 8, 10].map(|c| g.obj(c));
    assert_eq!(
        (b.player, b.required_count(), b.objects_offered()),
        (PlayerId(1), 2, offers.to_vec())
    );
    exec(&mut g, "pickc 6,7");
    let c = g.req();
    let last = g.obj(9);
    let prev = [
        (PlayerId(0), first),
        (PlayerId(1), offers[0]),
        (PlayerId(1), offers[1]),
    ];
    assert_eq!((c.player, c.objects_offered()), (PlayerId(3), vec![last]));
    assert!(matches!(&c.reason, Reason::ForcedSacrifice { previous } if previous == &prev));
    exec(&mut g, "recover");
    let mut restored = restore_snapshot(&g, &g.snapshot().unwrap());
    assert_eq!(restored.req(), c);
    check(&restored, "zone 5=B; zone 6=B; zone 7=B");
    exec(&mut restored, "pickc 9");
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

    // Crackling Doom: each opponent compares own greatest power; P3 (Sol Ring only) skipped.
    let mut g = setup(
        &[CRACKLING_DOOM],
        "any; 0H Crackling Doom; 0B Mountain; 0B Plains; 0B Swamp; 1B Grizzly Bears; 1B Llanowar Elves; 2B Llanowar Elves; 3B Sol Ring",
    );
    exec(&mut g, "play 0 pay=1,2,3 prio; pass 4");
    let (bear, elf) = (g.obj(4), g.obj(6));
    let d1 = g.req();
    assert_eq!((d1.player, d1.objects_offered()), (PlayerId(1), vec![bear]));
    exec(&mut g, "pickc 4");
    let d2 = g.req();
    assert_eq!((d2.player, d2.objects_offered()), (PlayerId(2), vec![elf]));
    check(&g, "zone 4=B");
    exec(&mut g, "recover; pickc 6; req");
    check(&g, "zone 4=G1; zone 6=G2; zone 5=B; zone 7=B");
}
