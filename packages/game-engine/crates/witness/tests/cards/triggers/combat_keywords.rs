//! Combat-triggered keywords (exalted, vigilance+lifelink actuals, dethrone, afflict, melee,
//! flanking, "whenever you attack") and forged event-object-handles snapshot rejection.
//! CR 506.2, 508.1f, 508.3d, 702.15e, 702.20b, 702.25a, 702.83a-b, 702.105a, 702.121a, 702.130a.
use super::*;
use mtg_contracts::KeywordList;
use mtg_witness::{check, exec, record, run_cases, setup};

const IGNOBLE_HIERARCH: &str = record!("c8de43a3-ebd3-4000-b343-a6ffed11d34d");
const CATHEDRAL_OF_WAR: &str = record!("5ff647e4-730a-498f-8f2c-5bd64d5a9780");
const GRENZOS_CUTTHROAT: &str = record!("9a133991-8a7a-4bfd-b0ae-d76433450c03");
const KHENRA_ETERNAL: &str = record!("91b46b22-8062-434b-8432-5ed1062ccaf9");
const DEPUTIZED_PROTESTER: &str = record!("09947592-1730-4c1c-bfa5-be53a68d6919");
const BENALISH_CAVALRY: &str = record!("0bf619f9-4b19-404c-995f-f23a4b859dd4");
const SPEAKER_OF_THE_HEAVENS: &str = record!("e4bacf1b-0a45-4c73-857d-dffadb7e6fa5");
const CAT_COLLECTOR: &str = record!("52f1b5a4-62ff-44de-80da-503d4e52d312");
const BAST: &str = record!("e3233686-7703-460c-80ee-8cd37b3014ff");

#[test]
fn combat_keyword_triggers_exalted_dethrone_afflict_melee_flanking_and_actuals() {
    use VisibleTableEvent::{AttackersDeclared, Pushed};
    let mut g = setup(
        &[IGNOBLE_HIERARCH, CATHEDRAL_OF_WAR],
        "step=BeginCombat; 0B Grizzly Bears; 0B Ignoble Hierarch; 0B Cathedral of War; 1B Ignoble Hierarch; libs Island*6",
    );
    let (bears, ign, cat, opp) = (g.obj(0), g.obj(1), g.obj(2), g.obj(3));
    let events = g.capture_table_events(|g| exec(g, "atk 0->2; order 0,1; req"));
    // CR 508.1, 508.2: every seat reads the declaration before its triggers.
    for (player, seat) in events.iter().enumerate() {
        let declared = seat.iter().position(|e| {
            matches!(e, AttackersDeclared { attacks, .. }
                if matches!(attacks[..], [VisibleAttack { defender: PlayerId(2), planeswalker: None, .. }]))
        });
        let pushed = seat.iter().position(|e| {
            matches!(
                e,
                Pushed {
                    triggered: Some(_),
                    ..
                }
            )
        });
        assert!(
            matches!((declared, pushed), (Some(d), Some(p)) if d < p),
            "{seat:?}"
        );
        // CR 603.2: each push reads its event as that seat's stack row does.
        let view = g.observe_seat(player as u8).view;
        for e in seat {
            if let Pushed {
                handle,
                event_reads,
                ..
            } = e
            {
                let row = view
                    .stack
                    .iter()
                    .find(|r| r.handle.as_ref() == Some(handle));
                assert!(!event_reads.is_empty());
                assert_eq!(*event_reads, row.unwrap().event_reads);
            }
        }
    }
    let cnt = |src| {
        g.state
            .rules
            .stack
            .iter()
            .filter(|s| s.source == Some(src))
            .count()
    };
    assert!(cnt(ign) == 1 && cnt(cat) == 1 && cnt(opp) == 0);
    let mut f: serde_json::Value = strict_read(&g.snapshot().unwrap()).unwrap();
    let b = &mut f["state"]["stack"][0]["kind"]["binding"]["objects"]["attacked"];
    assert_eq!(b["facts"]["object"], serde_json::to_value(bears).unwrap());
    assert_eq!(
        b.as_object_mut()
            .unwrap()
            .remove("handles")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let mut br = g.fork();
    br.state = serde_json::from_value::<Snapshot>(f).unwrap().state;
    assert_eq!(
        br.validate_state().unwrap_err(),
        "snapshot event object handles invariant"
    );
    exec(&mut g, "restore; settle");
    check(&g, "pt 0=4/4; pt 1=0/1");

    assert!(
        mtg_witness::lower(BENALISH_CAVALRY)
            .keywords
            .has(KeywordAbility::Flanking)
    );
    run_cases(&[
        (
            "dethrone tied most life",
            &[GRENZOS_CUTTHROAT],
            "step=BeginCombat; life 2=30; 0B Grenzo's Cutthroat; libs Island*6",
            "atk 0->1; settle",
            "ctr 0:+1=1",
        ),
        (
            "dethrone lower life",
            &[GRENZOS_CUTTHROAT],
            "step=BeginCombat; life 2=30; 0B Grenzo's Cutthroat; libs Island*6",
            "atk 0->2; settle",
            "ctr 0:+1=0",
        ),
        (
            "afflict blocked only",
            &[KHENRA_ETERNAL],
            "step=BeginCombat; 0B Khenra Eternal*2; 2B Grizzly Bears; libs Island*6",
            "atk 0->1,1->2; blk -; blk 2->1; settle",
            "life 1=40; life 2=39",
        ),
        (
            "melee two opponents",
            &[DEPUTIZED_PROTESTER],
            "step=BeginCombat; 0B Deputized Protester; 0B Grizzly Bears; libs Island*6",
            "atk 0->1,1->2; settle",
            "pt 0=4/3",
        ),
        (
            "melee one opponent",
            &[DEPUTIZED_PROTESTER],
            "step=BeginCombat; 0B Deputized Protester; 0B Grizzly Bears; libs Island*6",
            "atk 0->1; settle",
            "pt 0=3/2",
        ),
        (
            "you attack: one trigger per declaration, X counts creatures you control",
            &[BAST],
            "step=BeginCombat; 0B Bast, Panther Goddess; 0B Grizzly Bears*2; 1B Grizzly Bears; libs Island*6",
            "atk 1->1,2->1; t 1; settle",
            "pt 1=5/5; pt 2=2/2",
        ),
        (
            "flanking non-flanking only",
            &[BENALISH_CAVALRY],
            "step=BeginCombat; 0B Benalish Cavalry; 1B Grizzly Bears; 1B Benalish Cavalry; libs Island*6",
            "atk 0->1; blk 1->0,2->0; settle",
            "pt 1=1/1; pt 2=2/2; pt 0=2/2",
        ),
    ]);

    // Combat actuals: vigilance untap, per-source lifelink gains in one group, Cat Collector triggers once.
    let mut g = setup(
        &[SPEAKER_OF_THE_HEAVENS, CAT_COLLECTOR],
        "any; step=BeginCombat; 0B Speaker of the Heavens; 0B Vampire Nighthawk; 0B Cat Collector; 0B Grizzly Bears; libs Island*6",
    );
    let (sp, nh, col) = (g.obj(0), g.obj(1), g.obj(2));
    g.actual_journal = Some(Box::default());
    let events = g.capture_table_events(|g| exec(g, "atk 0->1,1->1; blk -; to EndCombat"));
    let j = g.actual_journal.take().unwrap();

    // CR 120.4b-c, 510.2: every seat reads both hits, then one life loss for them.
    for seat in &events {
        let rows: Vec<_> = seat
            .iter()
            .filter_map(|e| match e {
                VisibleTableEvent::DamageDealt {
                    source: Some(_),
                    oracle_id: Some(_),
                    controller: PlayerId(0),
                    recipient:
                        PlayerTargetEntity::Player {
                            player: PlayerId(1),
                        },
                    amount,
                    combat: true,
                } => Some(vec![amount.clone()]),
                VisibleTableEvent::LifeChanged {
                    player: PlayerId(1),
                    previous,
                    current,
                    ..
                } => Some(vec![previous.clone(), current.clone()]),
                _ => None,
            })
            .collect();
        let q = |n: i64| Quantity::from(n);
        assert_eq!(
            rows,
            [vec![q(1)], vec![q(2)], vec![q(40), q(37)]],
            "{seat:?}"
        );
    }
    let dmgs: std::collections::BTreeSet<_> = turn_history(&g, 1)
        .filter_map(|f| match f {
            HistoryFact::Damaged {
                combat: true,
                source,
                ..
            } => Some(source.object),
            _ => None,
        })
        .collect();
    assert_eq!(dmgs, std::collections::BTreeSet::from([Some(sp), Some(nh)]));
    let taps: Vec<_> = j
        .actuals
        .iter()
        .filter_map(|m| match m.facet(FacetKind::TapStatus) {
            Some(Facet::TapStatus { object, tapped, .. }) => Some((*object, *tapped)),
            _ => None,
        })
        .collect();
    assert_eq!(taps, [(nh, true)]);
    check(&g, "tap 0=n");

    let gains: Vec<_> = j
        .actuals
        .iter()
        .filter_map(|m| match m.facet(FacetKind::Life) {
            Some(Facet::Life(c)) if c.current > c.previous => Some((m, c)),
            _ => None,
        })
        .collect();
    let [(m0, c0), (m1, c1)] = gains.as_slice() else {
        panic!()
    };
    assert!(
        m0.group.is_some() && m0.group == m1.group && m0.lineage.is_none() && m1.lineage.is_none()
    );
    assert!(c0.player == PlayerId(0) && c0.source == Some(sp) && c0.amount() == 1.into());
    assert!(c1.player == PlayerId(0) && c1.source == Some(nh) && c1.amount() == 2.into());
    let lg: Vec<_> = j
        .ledger
        .records
        .iter()
        .filter_map(|r| match &r.fact {
            HistoryFact::Life { gain: true, amount } if r.player == PlayerId(0) => {
                Some(amount.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(lg, [1.into(), 2.into()]);
    assert_eq!(
        g.trace()
            .diagnostics()
            .filter(|e| matches!(e, Event::TriggerCollected { source, .. } if *source == Some(col)))
            .count(),
        1
    );
    g.checked_recoverable();
}

#[test]
fn decayed() {
    run_cases(&[
        (
            "Jadar checks for decayed each end step",
            &[record!(witness_only "fb3defc0-c93a-4423-9ff9-c399f8a8ef1f")],
            "any; 0B Jadar, Ghoulcaller of Nephalia; libs Island*6",
            "to End; settle; chk pt T0=2/2; chk subtypes T0=Zombie; chk kw T0=decayed; to_main 0; to End; settle",
            "tok 0=1",
        ),
        (
            "Crowded Crypt's Zombie can't block and is sacrificed after attacking",
            &[record!(witness_only "25712827-626a-484d-bc52-f3bd6087857f")],
            "any; 0B Crowded Crypt; 0B Grizzly Bears*2; 1B Grizzly Bears; 0H Murder; 0B Swamp*9; libs Island*6",
            "play 4 t=1 pay=5..=7; use 0 pay=8..=13; chk kw T0=decayed; to_main 1; atk 3->0; to Blockers; chk has_offer=2; chk no_offer=T0; blk -; to_main 0; atk T0->1; settle; blk -; to EndCombat; chk life 1=38; chk tok 0=1; chk stack=1; recover; settle",
            "tok 0=0",
        ),
        (
            "Wilhelt reads the dying Zombie's last known keywords",
            &[
                record!(witness_only "eada96a1-4964-4ad0-b0e3-2df08d6ae188"),
                record!("09ff28b1-b6c9-48e6-b12e-2f0e644f709f"),
            ],
            "any; 0B Wilhelt, the Rotcleaver; 0B Gravecrawler; 0H Murder*2; 0B Swamp*6",
            "play 2 t=1 pay=4..=6; chk kw T0=decayed; play 3 t=T0 pay=7..=9",
            "tok 0=0",
        ),
    ]);
}
