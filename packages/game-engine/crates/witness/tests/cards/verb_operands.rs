//! Verb operands: last-known controller on destroy/exile, temporary keyword grants & hexproof
//! recheck, APNAP draw order & simultaneous failed-draw losses, greatest-stat, X<=MV, and
//! member-relative damage recipients. CR 107.1b, 111.2, 120.2-3, 121.2, 608.2b/c/h, 611.2c, 704.5b, 800.4a.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, run_cases, setup};

mod batch_two;

const SOFIA: &str = record!("a3fdb633-7fe9-4e72-a3a3-aa17b6f17864");
const PRIMAL_MIGHT: &str = record!("58d7b8b3-ac47-4805-8259-4ba8e70d7dc3");
const BEAST_WITHIN: &str = record!("7735eeba-693b-47e2-bd51-414379cf1016");
const SWORDS: &str = record!("b1544f21-7e98-461b-aed5-e748b0168c52");
const HEROIC_INTERVENTION: &str = record!("24882fa2-3fe9-4c1b-aa3d-0e6488b9db27");
const VISION_SKEINS: &str = record!("6d42dff5-97ec-4768-b112-84a3584d0b87");
const ONE_WITH_THE_MACHINE: &str = record!("757eadac-dd29-4a7f-8683-5bc823168326");
const TORRENT_OF_FIRE: &str = record!("00181784-9213-492a-ba8c-2028969b049e");
const GAZE_OF_GRANITE: &str = record!("103d9ad0-d655-4bd5-a899-e9f8869e333d");
const DISPLACEMENT_WAVE: &str = record!("2b3fc609-7b19-441a-ab7e-58ccd70d955b");
const TECTONIC_HAZARD: &str = record!("9097243a-39fa-4e18-8316-c0e57699c783");
const END_THE_FESTIVITIES: &str = record!("09618da4-6e2d-4047-96d7-0576c0754e7d");

#[test]
fn verb_operands_controllers_grants_draws_stats_and_damage() {
    run_cases(&[
        (
            "Sofia gives Junk only to the destroyed permanent's last controller",
            &[SOFIA],
            "0H Commander Sofia Daguerre; 1>2B Isamaru, Hound of Konda; 0B Plains*4",
            "play 0 pay=2..=5 prio; to_choice; t 1; settle",
            "zone 1=G1; tok 2=1; subtypes T0=Junk; tok 0=0; tok 1=0; tok 3=0",
        ),
        (
            "Primal Might without the second fighter keeps the bonus and deals no damage",
            &[PRIMAL_MIGHT],
            "0H Primal Might; 0B Grizzly Bears; 1B Grizzly Bears; 0B Forest*3",
            "cast 0; x 2; t 1|-; pay 3..=5; settle",
            "pt 1=4/4; dmg 1=0; pt 2=2/2; dmg 2=0",
        ),
    ]);

    // Beast Within mid-resolution concession (CR 800.4a) vs 3/3 Beast owned/controlled by seat 2.
    let mut g = setup(
        &[BEAST_WITHIN],
        "0H Beast Within; 1>2B Grizzly Bears; 0B Forest*3; libs Forest*4",
    );
    exec(&mut g, "play 0 t=1 pay=2,3,4 prio");
    while !matches!(&g.state.rules.frame, Frame::Resolve { frame } if frame.cursor == 1) {
        match g.advance(Budget::new(1)) {
            Advance::Suspended { .. } => {}
            Advance::AwaitingDecision(d) if d.reason == Reason::Priority => {
                g.reply(&d, default_answer(&d))
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    let mut dep = g.fork();
    exec(&mut dep, "concede 2; settle");
    check(&dep, "live 2=n; zone 1=G1; tok 2=0");
    assert!(dep.state.rules.tokens.is_empty());
    exec(&mut g, "settle");
    check(&g, "zone 1=G1; tok 2=1");
    let tok = *g.state.rules.tokens.keys().next().unwrap();
    assert_eq!(g.state.rules.cards[&tok].owner, PlayerId(2));
    check(
        &g,
        &format!("ctrl {0}=2; subtypes {0}=Beast; pt {0}=3/3", tok.0),
    );

    // Swords to Plowshares, Heroic Intervention (cleanup expiry + Bolt fizzle), Vision Skeins (APNAP + SBA loss).
    run(
        &[SWORDS],
        "0H Swords to Plowshares; 1>2B Grizzly Bears; 0B Plains; libs Forest*4",
        "play 0 t=1 pay=2 check",
        "zone 1=E; life 2=42",
    );

    let mut g = run(
        &[HEROIC_INTERVENTION],
        "0H Heroic Intervention; 0B Grizzly Bears; 1B Grizzly Bears; 0B Forest*2; libs Forest*4",
        "play 0 pay=3,4 check",
        "has_kw 1=hexproof; has_kw 1=indestructible; has_kw 3=hexproof; has_kw 3=indestructible; no_kw 2=hexproof; no_kw 2=indestructible",
    );
    g.pass_until(|g, _| g.state.rules.effects.is_empty());
    check(&g, "no_kw 1=indestructible");
    g.validate_state().unwrap();

    let g = run(
        &[HEROIC_INTERVENTION],
        "0H Lightning Bolt; 1H Heroic Intervention; 1B Grizzly Bears; 0B Mountain; 1B Forest*2; libs Forest*4",
        "play 0 t=2 pay=3 prio; pass; play 1 pay=4,5 prio; settle",
        "zone 2=B; dmg 2=0; has_kw 2=hexproof",
    );
    assert!(g.trace().diagnostics().any(|e| matches!(
        e,
        Event::SpellCompleted {
            resolved: false,
            ..
        }
    )));

    let g = run(
        &[VISION_SKEINS],
        "0H Vision Skeins; 0B Island*2; libs Forest*4",
        "play 0 pay=1,2 check",
        "hand 0=2; hand 1=2; hand 2=2; hand 3=2",
    );
    let drawn: Vec<_> = g
        .trace()
        .occurrences()
        .filter_map(|e| match e.actual.movement.as_ref() {
            Some(m) if matches!(m.from, Zone::Library { .. }) => match m.destination {
                Zone::Hand { owner } => Some(owner.0),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(drawn, [0, 0, 1, 1, 2, 2, 3, 3]);

    let g = run(
        &[VISION_SKEINS],
        "empty; 0H Vision Skeins; 0B Island*2; 0L Forest*2; 1L Forest*2",
        "play 0 pay=1,2 check",
        "live 0=y; live 1=y; live 2=n; live 3=n",
    );
    let waves: Vec<_> = g
        .trace()
        .batches()
        .filter(|b| b.player_losses().next().is_some())
        .collect();
    assert!(
        waves.len() == 1
            && waves[0].cause == BatchCause::StateBased
            && waves[0].player_losses().eq([
                (PlayerId(2), PlayerLossReason::FailedDraw),
                (PlayerId(3), PlayerLossReason::FailedDraw)
            ])
    );

    // Greatest-stat, X<=MV destroy/bounce, and member-relative damage (with/without planeswalker).
    run(
        &[ONE_WITH_THE_MACHINE, TORRENT_OF_FIRE],
        "0H One with the Machine; 0H Torrent of Fire; 0B Sol Ring*2; 0B Grizzly Bears; 1B Sol Ring; 0B Island*4; 0B Mountain*5; libs Forest*4",
        "play 0 pay=6,7,8,9 check; play 1 t=p1 pay=10,11,12,13,14 check",
        "hand 0=1; life 1=38",
    );
    for (raw, name, lands, pay, zone) in [
        (
            GAZE_OF_GRANITE,
            "Gaze of Granite",
            "0B Swamp*2",
            "3,4,5,6",
            "G0",
        ),
        (
            DISPLACEMENT_WAVE,
            "Displacement Wave",
            "0B Island*2",
            "3,4,5",
            "H0",
        ),
    ] {
        run(
            &[raw],
            &format!(
                "0H {name}; 0B Sol Ring; 1B Grizzly Bears; {lands}; 0B Forest*2; libs Forest*4"
            ),
            &format!("cast 0; x 1; pay {pay}; settle"),
            &format!("zone 1={zone}; zone 2=B; zone 3=B"),
        );
    }
    let jace = mtg_witness::lower(super::planeswalker::JACE);
    for (name, raw, loy) in [
        ("Tectonic Hazard", TECTONIC_HAZARD, 3),
        ("End the Festivities", END_THE_FESTIVITIES, 2),
    ] {
        let mut g = Board::from_catalog(
            mtg_witness::catalog_defs([jace.clone(), mtg_witness::lower(raw)]),
            "member-rel",
        )
        .hand(0, name)
        .battlefield(0, "Mountain")
        .battlefield(1, "Jace Beleren")
        .permanent_or_hand("Grizzly Bears", 0, 2, false)
        .permanent_or_hand("Grizzly Bears", 3, 0, false)
        .libraries("Forest", 4)
        .start();
        exec(&mut g, "play 0 pay=1 check");
        check(
            &g,
            &format!(
                "life 0=40; life 1=39; life 2=39; life 3=39; ctr 2:loyalty={loy}; dmg 3=1; dmg 4=0"
            ),
        );
    }
}
