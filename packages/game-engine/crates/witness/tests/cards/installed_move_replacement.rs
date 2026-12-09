//! CR 400.7, 514.2, 614.4–6, 616.1, 700.4, 903.9a: installed die-exile move replacements, blink, commander, sacrifice.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const MAGMA_SPRAY: &str = record!("fe16f1ab-58b4-4452-abe4-cbd9addd348f");
const DRAGONFIRE: &str = record!("d14f313c-fea6-49c4-8197-5b74ee584a6b");
const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
const FLICKER: &str = record!("ad0070db-6454-41cb-861f-8f5b8fc2a3b8");
const LIFES_LEGACY: &str = record!("cb7baa46-7963-4d45-9a6e-e3c34db3c0e6");
const MAYHEM_DEVIL: &str = record!("4709f11c-aef8-45ac-b2bf-e640c568dfac");
const BLOOD_ARTIST: &str = record!("310f141c-7f37-4729-aed6-dd9c09db448d");

fn replacement(g: &Game) -> VisibleEffect {
    let rows: Vec<_> = g
        .observe_seat(0)
        .view
        .effects
        .into_iter()
        .filter(|r| matches!(r, VisibleEffect::MoveReplacement { .. }))
        .collect();
    let [row] = rows.try_into().expect("one move replacement");
    row
}

#[test]
fn installed_move_replacements_exile_lethal_commander_sacrifice_and_track_incarnation() {
    // Lethal creature (Magma Spray) & zero-loyalty planeswalker (Scorching Dragonfire) are exiled with exact handle provenance.
    for (cards, board, script, name) in [
        (
            &[MAGMA_SPRAY][..],
            "any; 0H Magma Spray; 1B Grizzly Bears; 0B Mountain",
            "play 0 t=1 pay=2 check",
            "Grizzly Bears",
        ),
        (
            &[DRAGONFIRE, JACE],
            "any; 0H Scorching Dragonfire; 1B Jace Beleren; 0B Mountain*2",
            "play 0 t=1 pay=2..=3 check",
            "Jace Beleren",
        ),
    ] {
        let mut g = setup(cards, board);
        let announced = g
            .observe_seat(0)
            .view
            .objects
            .into_iter()
            .find(|r| {
                r.names
                    .as_ref()
                    .is_some_and(|n| n.iter().any(|s| s == name))
            })
            .unwrap()
            .handle;
        exec(&mut g, script);
        check(&g, "zone 1=E");
        let VisibleEffect::MoveReplacement { target, origin, .. } = replacement(&g) else {
            unreachable!()
        };
        assert!(
            target.announced == announced
                && target.current.is_none()
                && origin.source.current.is_none()
        );
    }

    // Commander exiled by Magma Spray prompts CommanderReturn with destination Exile -> returns to Command zone.
    let mut g = setup(
        &[MAGMA_SPRAY],
        "any; 0H Magma Spray; 1B! Isamaru, Hound of Konda; 0B Mountain",
    );
    exec(&mut g, "play 0 t=1 pay=2 prio; choice");
    assert!(matches!(
        g.req(),
        Decision {
            player: PlayerId(1),
            reason: Reason::CommanderReturn {
                destination: Zone::Exile,
                ..
            },
            ..
        }
    ));
    exec(
        &mut g,
        "chk zone 1=E; recover; flag cmd; req; recover; chk zone 1=C1",
    );

    // Blink breaks link: replacement remembers old incarnation (current=None).
    let mut g = setup(
        &[MAGMA_SPRAY, FLICKER],
        "any; 0H Magma Spray; 0H Ghostly Flicker; 0B Colossal Dreadmaw; 0B Sol Ring; 0B Mountain; 0B Island*3",
    );
    let old = g.obj(2);
    exec(&mut g, "play 0 t=2 pay=4");
    let VisibleEffect::MoveReplacement { target: live, .. } = replacement(&g) else {
        unreachable!()
    };
    exec(&mut g, "cast 1; t 2,3; pay 5..=7; settle; chk zone 2=B");
    assert!(
        g.obj(2) != old
            && matches!(replacement(&g), VisibleEffect::MoveReplacement { target, .. } if target.announced == live.announced && target.current.is_none())
    );

    // Sacrifice cost redirected to exile: Mayhem Devil triggers, Blood Artist does not.
    let mut g = setup(
        &[MAGMA_SPRAY, LIFES_LEGACY, MAYHEM_DEVIL, BLOOD_ARTIST],
        "any; 0H Magma Spray; 0H Life's Legacy; 0B Colossal Dreadmaw; 0B Mayhem Devil; 0B Blood Artist; 0B Mountain; 0B Forest*2; libs Island*10",
    );
    exec(
        &mut g,
        "play 0 t=2 pay=5; cast 1; pay 6..=7; req; chk reason=0:SacrificeCost; recover; pickc 2; req; chk reason=Targets; chk zone 2=E; recover; t p1; settle",
    );
    let trigs: Vec<_> = g
        .trace()
        .diagnostics()
        .filter_map(|e| match e {
            Event::TriggerCollected { source, .. } => *source,
            _ => None,
        })
        .collect();
    assert!(
        trigs == [g.obj(3)]
            && matches!(replacement(&g), VisibleEffect::MoveReplacement { target, .. } if target.current.is_none())
    );
}
