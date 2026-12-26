//! Per-player amounts: simultaneous damage/life-loss, departed players, lifelink, and APNAP draws.
//! CR 119.3, 120.3-4, 121.2c, 608.2c/h, 702.15b, 708.2a, 800.4a.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const ACIDIC_SOIL: &str = record!("4ccc1ac5-db90-4fc9-9795-7afaf7466c3e");
const STRONGHOLD_DISCIPLINE: &str = record!("90e46d04-9d53-4a24-aff0-f8c61e1db97d");
const PRICE_OF_PROGRESS: &str = record!("e9da499c-fa43-4e94-8395-5c030ff39502");
const HIDETSUGU: &str = record!("b68e965a-96f4-447a-99be-35dbd27846e9");
const BLESSED_DEFIANCE: &str = record!("04e3d36f-5dec-422c-a371-15e135fdface");
const THELONITE_HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const NATURES_RESURGENCE: &str = record!("276f49ee-7cf3-4a4d-9b14-74aedcbef69f");
const ARBITER: &str = record!(witness_only "62705a41-7c4d-4e6c-85b0-36a9d27ab5ae");
pub(super) const SPHINX: &str = record!(witness_only "1d86ae29-4705-4bbc-8922-9b4e031df5b1");
const RAVAGER: &str = record!(witness_only "b83080af-9616-4dc3-bc47-6ef84b9ccc1b");

fn dmg_hits(actuals: &[Actual]) -> Vec<(u8, Quantity, Option<GroupId>)> {
    actuals
        .iter()
        .filter_map(|m| match m.facet(FacetKind::Damage) {
            Some(Facet::Damage { hit, .. }) => match hit.recipient {
                DamageRecipient::Player { player } => {
                    Some((player.0, hit.amount.clone(), m.group.clone()))
                }
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn dmg_events(g: &Game) -> usize {
    g.trace()
        .batches()
        .flat_map(|b| &b.occurrences)
        .filter(|r| matches!(r.proposed, ProposedEvent::Damage { .. }))
        .count()
}

/// CR 119.3, 120.3-4, 608.2c, 702.15b, 708.2a, 800.4a: Acidic Soil, Stronghold Discipline,
/// Price of Progress (skipping face-down morph & departed seat), and Hidetsugu with lifelink.
#[test]
fn per_player_damage_life_loss_departed_and_lifelink() {
    let mut g = setup(
        &[ACIDIC_SOIL],
        "0H Acidic Soil; 0B Mountain*3; 0B Command Tower; 1B Forest*2; 2B Grizzly Bears; 3B Swamp; libs Forest*6",
    );
    g.actual_journal = Some(Box::default());
    exec(&mut g, "play 0 pay=1,2,3 prio; recover; settle");
    assert_eq!(
        dmg_hits(&g.actual_journal.take().unwrap().actuals)
            .into_iter()
            .map(|(p, n, _)| (p, n))
            .collect::<Vec<_>>(),
        [(0, 4.into()), (1, 2.into()), (3, 1.into())]
    );
    assert_eq!(dmg_events(&g), 1);
    check(
        &g,
        "life 0=36; life 1=38; life 2=40; life 3=39; turn=1; step=Main",
    );

    let mut g = setup(
        &[STRONGHOLD_DISCIPLINE],
        "0H Stronghold Discipline; 0B Swamp*4; 0B Grizzly Bears; 1B Grizzly Bears*2; 2B Sol Ring; 3B Grizzly Bears*3; libs Forest*6",
    );
    g.actual_journal = Some(Box::default());
    exec(&mut g, "play 0 pay=1,2,3,4 prio; recover; settle");
    check(
        &g,
        "life 0=39; life 1=38; life 2=40; life 3=37; turn=1; step=Main",
    );
    let losses: Vec<_> = g
        .actual_journal
        .take()
        .unwrap()
        .actuals
        .into_iter()
        .filter_map(|m| match m.facet(FacetKind::Life) {
            Some(Facet::Life(c)) => Some((c.player.0, m.group)),
            _ => None,
        })
        .collect();
    assert!(
        losses.iter().map(|&(p, _)| p).collect::<Vec<_>>() == [0, 1, 3]
            && losses[0].1.is_some()
            && losses.iter().all(|(_, grp)| *grp == losses[0].1)
    );

    let mut g = setup(
        &[PRICE_OF_PROGRESS, THELONITE_HERMIT],
        "0H Price of Progress; 0H Thelonite Hermit; 0B Forest*3; 0B Mountain*2; 1B Command Tower; 2B Command Tower; 2B Exotic Orchard; 3B Exotic Orchard; libs Forest*6",
    );
    g.actual_journal = Some(Box::default());
    exec(&mut g, "cast_down 1; pay 2,3,4; settle_stack");
    check(&g, "face_down 1=y");
    g.actual_journal.replace(Box::default());
    exec(&mut g, "play 0 pay=5,6 prio; concede 3; recover; settle");
    assert_eq!(
        dmg_hits(&g.actual_journal.take().unwrap().actuals)
            .into_iter()
            .map(|(p, n, _)| (p, n))
            .collect::<Vec<_>>(),
        [(1, 2.into()), (2, 4.into())]
    );
    assert_eq!(dmg_events(&g), 1);
    check(
        &g,
        "live 3=n; life 0=40; life 1=38; life 2=36; turn=1; step=Main",
    );

    let mut g = setup(
        &[HIDETSUGU, BLESSED_DEFIANCE],
        "life 0=40; life 1=18; life 2=31; life 3=7; 2B Heartless Hidetsugu; 2H Blessed Defiance; 2B Plains; libs Forest*6",
    );
    let hid = g.obj(0);
    exec(&mut g, "pass 2; play 1 t=0 pay=2 check");
    g.actual_journal = Some(Box::default());
    exec(&mut g, "pass 2; act 0; recover; settle");
    let actuals = g.actual_journal.take().unwrap().actuals;
    let hits = dmg_hits(&actuals);
    assert_eq!(
        hits.iter()
            .map(|(p, n, _)| (*p, n.clone()))
            .collect::<Vec<_>>(),
        [(0, 20.into()), (1, 9.into()), (2, 15.into()), (3, 3.into())]
    );
    let grp = hits[0].2.clone();
    assert!(grp.is_some() && hits.iter().all(|(_, _, x)| *x == grp));
    let gains: Vec<_> = actuals
        .iter()
        .filter_map(|m| match m.facet(FacetKind::Life) {
            Some(Facet::Life(c)) if c.source == Some(hid) => {
                let mut d = c.current.clone();
                d.subtract(&c.previous);
                Some((m.group.clone(), c.player.0, d))
            }
            _ => None,
        })
        .collect();
    assert!(gains == [(grp, 2, 47.into())] && dmg_events(&g) == 1);
    check(
        &g,
        "life 0=20; life 1=9; life 2=63; life 3=4; turn=1; step=Main",
    );
}

/// CR 121.2c, 608.2h: Nature's Resurgence fixes every player's draw count before the first draw,
/// rejects 4 forged pending frames, and finishes in APNAP order.
#[test]
fn natures_resurgence_fixes_every_count_before_the_first_draw() {
    let mut g = setup(
        &[NATURES_RESURGENCE],
        "0H Nature's Resurgence; 0B Forest*4; 0G Grizzly Bears*3; 0G Forest; 1G Forest*2; 2G Grizzly Bears; 3G Grizzly Bears*2; 3G Forest; libs Forest*6",
    );
    exec(&mut g, "play 0 pay=1,2,3,4 prio; recover; pass 4");
    for _ in 0..200 {
        if !g.hand_cards(0).is_empty() {
            break;
        }
        assert!(matches!(
            g.advance(Budget::new(1)),
            Advance::Suspended { .. }
        ));
    }
    check(&g, "hand 0=1; hand 1=0; hand 2=0; hand 3=0");
    let saved: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    assert_eq!(saved["state"]["frame"]["task"]["stage"]["total"], "3");
    let pending: Vec<_> = saved["state"]["frames"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| {
            let s = &f.get("task")?["stage"];
            (s["progress"] == "sequence").then(|| {
                (
                    s["players"][0]["player"].as_u64().unwrap(),
                    s["total"].as_str().unwrap(),
                )
            })
        })
        .collect();
    assert_eq!(pending, [(3, "2"), (2, "1"), (1, "0")]);
    let flen = saved["state"]["frames"].as_array().unwrap().len();
    for lie in ["dropped", "reordered", "row", "started"] {
        let mut json = saved.clone();
        let st = &mut json["state"];
        match lie {
            "dropped" => {
                st["frames"].as_array_mut().unwrap().pop();
                st["frame"]["task"]["resume"] = (flen - 2).into();
            }
            "reordered" => {
                let fs = st["frames"].as_array_mut().unwrap();
                let (a, b) = (fs[2]["task"].clone(), fs[3]["task"].clone());
                for (i, src) in [(2, &b), (3, &a)] {
                    for k in ["bindings", "iterations", "stage"] {
                        fs[i]["task"][k] = src[k].clone();
                    }
                }
            }
            "row" => st["frames"][2]["task"]["stage"]["players"][0]["player"] = 2.into(),
            _ => st["frames"][2]["task"]["stage"]["players"][0]["attempted"] = "1".into(),
        }
        let mut br = g.fork();
        br.state = serde_json::from_value::<Snapshot>(json).unwrap().state;
        assert!(br.validate_state().is_err(), "{lie}");
    }
    g.state = serde_json::from_value::<Snapshot>(saved).unwrap().state;
    exec(&mut g, "recover; settle");
    check(
        &g,
        "hand 0=3; hand 1=0; hand 2=1; hand 3=2; turn=1; step=Main",
    );
    let drawers: Vec<u8> = g
        .trace()
        .batches()
        .filter_map(|b| match b.cause {
            BatchCause::InstructionDraw { player, .. }
                if b.occurrences
                    .iter()
                    .any(|r| matches!(r.proposed, ProposedEvent::DrawAttempt { .. })) =>
            {
                Some(player.0)
            }
            _ => None,
        })
        .collect();
    assert_eq!(drawers, [0, 0, 0, 2, 3, 3]);
}

/// CR 107.1a, 119.5: every life total is read before any changes, and setting
/// one is a gain or a loss of the difference.
#[test]
fn life_totals_set_and_lost_in_thirds() {
    run_cases(&[
        (
            "CR 107.1b, 701.10d: doubling a negative total loses life",
            &[
                record!(witness_only "7417bc73-a75a-4c3a-88d2-17b43e225c2c"),
                record!("b148578c-c0bf-4785-b97c-4b6f83028008"),
            ],
            "any; life 0=-3; 0H Celestial Mantle; 0B Grizzly Bears; 0B Platinum Angel; 0B Plains*6; libs Plains*6",
            "play 0 t=1 pay=3..=8; settle; atk 1->1; blk -; to Main2",
            "life 0=-6",
        ),
        (
            "each player reaches the highest total",
            &[ARBITER],
            "life 0=12; life 1=31; life 2=52; life 3=7; 0H Arbiter of Knollridge; 0B Plains*7; libs Forest*6",
            "play 0 pay=1..=7 prio; settle",
            "life 0=52; life 1=52; life 2=52; life 3=52",
        ),
        (
            "each player loses a third, rounded up",
            &[RAVAGER],
            "life 1=10; life 2=9; life 3=1; 0H Dire Fleet Ravager; 0B Swamp*5; libs Forest*6",
            "play 0 pay=1..=5 prio; settle",
            "life 0=26; life 1=6; life 2=6; live 3=n",
        ),
        (
            "a player above 10 loses the difference and one below gains it",
            &[SPHINX],
            "life 2=4; 0H Magister Sphinx*2; 0B Plains*6; 0B Island*6; 0B Swamp*2; libs Forest*6",
            "play 0 pay=2,3,4,5,6,8,14 prio; choice; t p1; settle; play 1 pay=7,9,10,11,12,13,15 prio; choice; t p2; settle",
            "life 0=40; life 1=10; life 2=10; life 3=40",
        ),
    ]);
}

/// CR 101.4, 608.2c, 608.2h: each player's own number is read once, before
/// anyone chooses; the cards and permanents then leave together.
#[test]
fn a_number_for_each_player() {
    const POX_PLAGUE: &str = record!("c505d304-9428-4532-87a2-167c69f16969");
    run_cases(&[
        (
            "half of the life, the hand and the permanents, rounded down",
            &[POX_PLAGUE],
            "life 1=7; 0H Pox Plague; 0H Grizzly Bears*3; 1H Grizzly Bears*2; 2H Grizzly Bears; 0B Swamp*5; 1B Grizzly Bears*3; 3B Grizzly Bears; libs Forest*6",
            "play 0 pay=7..=11 prio; to_choice; recover; pickc 1; to_choice; recover; pickc 4; to_choice; pickc 7,8; to_choice; recover; pickc 12; settle",
            "life 0=20; life 1=4; hand 0=2; hand 1=1; hand 2=1; zone 1=G0; zone 4=G1; zone 9=B; zone 12=G1; zone 13=B; zone 15=B",
        ),
        (
            "each opponent mills as many as they have in hand",
            &[record!("9030d508-5cfe-46ed-954b-21d970bc3b5a")],
            "0B Folio of Fancies; 1H Grizzly Bears*2; 3H Grizzly Bears; 0B Island*3; libs Forest*6",
            "act 0.1; pay 4..=6; settle_stack",
            "gy 0=0; gy 1=2; gy 2=0; gy 3=1",
        ),
        (
            "inside an instruction that replaces another",
            &[record!("da522912-1bc2-4d70-b426-94d10edb2afe")],
            "0H Vona's Hunger; 0B Swamp*10; 1B Grizzly Bears*3; 2B Grizzly Bears; 0B Grizzly Bears; libs Forest*6",
            "play 0 pay=1,2,3 prio; to_choice; pickc 11,12; settle",
            "zone 11=G1; zone 12=G1; zone 13=B; zone 14=G2; zone 15=B",
        ),
    ]);
}
