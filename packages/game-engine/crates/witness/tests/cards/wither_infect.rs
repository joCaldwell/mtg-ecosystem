//! CR 120.3-4, 614.16, 616.1, 702.80, 702.90, 704.5c: wither, infect, poison loss, replacement ordering.
use super::*;
use crate::costs::add_creature_counter_replacement;
use mtg_core::SnapshotVerifier;
use mtg_witness::{check, exec, reject_forged, setup};
use serde_json::{Value, json};

const BLAST: &str = record!("e296581d-01ac-43bf-898c-2edb4c81bcbe");
const RAM_GANG: &str = record!("30d2437a-87c9-4f88-8fb8-b686d6522677");
const ELF: &str = record!("9d95d173-5c7f-4e0c-bcdc-9b90fcd7339b");
const FLENSERMITE: &str = record!("4b63bf36-cd0e-41d8-b0ca-aac459d91f3f");
const STRIKE: &str = record!("95a53dd7-76dc-46f1-8833-fafd02ba49c4");
const VIZIER: &str = record!("79770e65-740a-44c7-bea2-a24e6a722c22");
const SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
const DEFENSES: &str = record!("f1b26eb1-6337-42d6-a475-53ad6427f00f");
const PARIAH: &str = record!("2c5c8250-1860-42a1-a335-071f54830d37");
const PYROMANCER: &str = record!("29b3cb3e-aeb1-43eb-8095-9f7881aa34bd");
const TURN_TO_FROG: &str = record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");
const OX: &str = record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");
const SCRAPPER: &str = record!("508c673c-2b11-4b7d-8f4b-ff3a364eb4fe");
const NEST: &str = record!("1f21cf59-6390-44b4-ab2e-ef290dfd8c85");
const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
const COATING: &str = record!("f4bdc551-c2eb-4a34-a3e3-b4a017c925af");
const ENSOUL: &str = record!("02628058-c9d8-4265-afd1-3fb697ec89f7");
const WORD: &str = record!("b80d2841-03b0-42d3-ac9b-51e793b1dc24");

fn damage_receipt(
    g: &mut Game,
    attacks: &[(ObjectId, PlayerId)],
    blocks: &[(ObjectId, ObjectId)],
) -> OccurrenceResult {
    let batch = g.state.rules.next_batch_id;
    for _ in 0..1_000 {
        let adv = g.advance(Budget::new(1));
        if let Some(row) = g
            .trace()
            .occurrences()
            .rev()
            .find(|r| r.id.batch >= batch && r.actual.damage.is_some())
        {
            return row.clone();
        }
        match adv {
            Advance::Suspended { .. } => {}
            Advance::AwaitingDecision(r) => {
                let ans = match r.reason {
                    Reason::Attackers => r.attack(attacks.to_vec()),
                    Reason::Blockers => r.block(
                        blocks
                            .iter()
                            .copied()
                            .filter(|(b, _)| g.current(*b).unwrap().controller == r.player)
                            .collect(),
                    ),
                    _ => default_answer(&r),
                };
                g.reply(&r, ans);
            }
            o => panic!("expected damage, got {o:?}"),
        }
    }
    panic!("no damage settlement")
}

#[test]
fn wither_infect_replacements_poison_loss_planeswalker_and_granted_infect() {
    // Wither spell & combat creature share identical counter replacements (Season, Vizier, both).
    for (src, combat) in [("0H Puncture Blast", false), ("0B Boggart Ram-Gang", true)] {
        for (repl, placed) in [
            ("1B Doubling Season", 3),
            ("1B Vizier of Remedies", 2),
            ("1B Doubling Season; 1B Vizier of Remedies", 4),
        ] {
            let mut g = setup(
                &[BLAST, RAM_GANG, VIZIER, SEASON, DEFENSES],
                &format!(
                    "any; profile=damage-placements; unstarted; {src}; 0B Mountain*3; 1B Colossal Dreadmaw; 0B Flourishing Defenses; {repl}; libs Forest*3"
                ),
            );
            let [dealer, holder] = [0, 4].map(|i| g.obj(i));
            let row = if combat {
                damage_receipt(&mut g, &[(dealer, PlayerId(1))], &[(holder, dealer)])
            } else {
                exec(&mut g, "play 0 t=4 pay=1..=3 prio");
                damage_receipt(&mut g, &[], &[])
            };
            check(&g, &format!("ctr 4:-1={placed}; dmg 4=0"));
            g.checked_recoverable();
            let s = row.actual.damage.unwrap();
            assert!(
                s.placements.len() == 1
                    && s.placements[0].placer == PlayerId(0)
                    && row.quantities[0].original == 3.into()
                    && row.quantities[0].amount == placed.into()
                    && g.state.rules.pending_triggers.len() == placed as usize
            );
        }
    }

    // 10th poison counter from infect causes PlayerLossReason::Poison on SBA.
    let mut g = setup(
        &[ELF],
        "any; profile=damage-placements; unstarted; 0B Glistener Elf*10; libs Forest*3",
    );
    let atks: Vec<_> = (0..10).map(|i| (g.obj(i), PlayerId(1))).collect();
    assert_eq!(
        damage_receipt(&mut g, &atks, &[])
            .actual
            .damage
            .unwrap()
            .placements
            .len(),
        10
    );
    check(&g, "poison 1=10; life 1=40; live 1=y");
    exec(&mut g, "req; chk live 1=n");
    assert_eq!(
        g.trace()
            .batches()
            .flat_map(CommittedBatch::player_losses)
            .collect::<Vec<_>>(),
        [(PlayerId(1), PlayerLossReason::Poison)]
    );

    // Wither removes loyalty from planeswalker and adds -1/-1 counters only if also a creature.
    for creature in [false, true] {
        let mut g = setup(
            &[BLAST, JACE, COATING, ENSOUL],
            "any; profile=damage-placements; unstarted; 0H Puncture Blast; 1B Jace Beleren; 0B Liquimetal Coating; 0H Ensoul Artifact; 0B Island*2; 0B Mountain*3; libs Forest*3",
        );
        if creature {
            exec(&mut g, "use 2 t=1 check; play 3 t=1 pay=4,5 check");
        }
        exec(&mut g, "play 0 t=1 pay=6..=8 prio");
        let row = damage_receipt(&mut g, &[], &[]);
        check(
            &g,
            &format!(
                "ctr 1:loyalty=0; dmg 1=0; ctr 1:-1={}",
                if creature { 3 } else { 0 }
            ),
        );
        g.checked_recoverable();
        assert_eq!(
            row.actual.damage.unwrap().placements.len(),
            usize::from(creature)
        );
    }

    // Granted infect reads control change (Word of Seizing -> P1), departure (Unsummon -> P0), ability loss (Turn to Frog -> None).
    for (resp, pay, placer) in [
        ("Word of Seizing", "4..=8", Some(PlayerId(1))),
        ("Unsummon", "9", Some(PlayerId(0))),
        ("Turn to Frog", "4,9", None),
    ] {
        let mut g = setup(
            &[STRIKE, PYROMANCER, WORD, TURN_TO_FROG],
            &format!(
                "any; profile=damage-placements; unstarted; 0B Prodigal Pyromancer; 0H Tainted Strike; 0B Swamp; 1H {resp}; 1B Mountain*5; 1B Island; libs Forest*2"
            ),
        );
        let dealer = g.obj(0);
        exec(
            &mut g,
            &format!("play 1 t=0 pay=2; act 0; t p3; pass; play 3 t=0 pay={pay} prio"),
        );
        let s = damage_receipt(&mut g, &[], &[]).actual.damage.unwrap();
        assert!(
            s.hits[0].source.object == dealer
                && s.hits[0].controller == PlayerId(0)
                && s.placements.first().map(|p| p.placer) == placer
        );
        check(
            &g,
            if placer.is_some() {
                "life 3=40; poison 3=1"
            } else {
                "life 3=39; poison 3=0"
            },
        );
        g.checked_recoverable();
    }
}

#[test]
fn nest_of_scarabs_per_controller_share_and_apnap_replacement_ordering() {
    // Nest of Scarabs binds only its controller's counter share; forged smaller share rejected on replay.
    let mut g = setup(
        &[FLENSERMITE, RAM_GANG, PARIAH, OX, NEST],
        "any; profile=damage-placements; unstarted; 0B Flensermite; 0B Grizzly Bears; 0B Yoked Ox; 1B Boggart Ram-Gang; 1H Pariah; 1B Plains*3; 0B Nest of Scarabs; 1B Nest of Scarabs; libs Forest*3",
    );
    exec(&mut g, "to_main 1; play 4 t=2 pay=5..=7 check; to_main 0");
    let [flenser, bears, holder, ram] = [0, 1, 2, 3].map(|i| g.obj(i));
    let receipt = damage_receipt(
        &mut g,
        &[
            (flenser, PlayerId(1)),
            (bears, PlayerId(1)),
            (holder, PlayerId(1)),
        ],
        &[(ram, holder)],
    );
    check(&g, "ctr 2:-1=4");
    g.checked_recoverable();
    assert_eq!(
        receipt
            .counter_changes
            .iter()
            .find(|r| r.counter == CounterKind::MinusOneMinusOne)
            .unwrap()
            .placed_by,
        [PlayerId(0), PlayerId(1)]
    );
    reject_forged(
        &g,
        |s| {
            let row = s["pending_triggers"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|r| r["controller"] == json!(PlayerId(1)))
                .unwrap();
            assert_eq!(
                row["binding"]["amounts"]["occurrence"],
                json!(Quantity::from(3))
            );
            row["binding"]["amounts"]["occurrence"] = json!(Quantity::from(1));
            row["order_reads"]["event"]["amount"]["value"] = json!(Quantity::from(1));
        },
        "snapshot is not reachable",
    );
    let [first, second] = [8, 9].map(|i| g.obj(i));
    settle(&mut g);
    let mut insects: Vec<_> = g
        .trace()
        .occurrences()
        .filter_map(|r| match r.proposed {
            ProposedEvent::CreateTokens { source, count, .. } => Some((source, count)),
            _ => None,
        })
        .collect();
    insects.sort_unstable();
    assert_eq!(insects, [(first, 1), (second, 3)]);

    // APNAP then source damage-counter replacement ordering + SnapshotVerifier forged-order rejections.
    let mut cat = mtg_witness::catalog(&[SCRAPPER, OX, PARIAH, VIZIER]);
    add_creature_counter_replacement(&mut cat);
    let mut b =
        Board::from_catalog(cat, "damage-counter-apnap").battlefield_n(2, "Scuzzback Scrapper", 4);
    for s in [3, 1] {
        b = b
            .battlefield(s, "Yoked Ox")
            .battlefield(s, "Vizier of Remedies")
            .battlefield(s, "Sol Ring")
            .hand(s, "Pariah")
            .battlefield_n(s, "Plains", 3);
    }
    let mut g = Game::with_trace(b.libraries("Forest", 3).prepare(), TraceMode::Detailed);
    let [a, b_src, c, d_src, left, sub_l, add_l, right, add_r] =
        [0, 1, 2, 3, 4, 5, 6, 11, 13].map(|i| g.obj(i));
    exec(
        &mut g,
        "to_main 1; play 14 t=11 pay=15..=17 check; to_main 3; play 7 t=4 pay=8..=10 check; to_main 2; atk 0->1,1->3,2->1,3->3; blk -; blk -",
    );
    let ask_order = |g: &mut Game, seat: u8, holder: ObjectId, src: ObjectId| -> Decision<Rules> {
        let req = g.next_choice();
        assert_eq!(
            (req.player, &req.reason),
            (
                PlayerId(seat),
                &Reason::Replacement {
                    affected: Some(TargetEntity::Object { object: holder })
                }
            )
        );
        assert_eq!(
            serde_json::to_value(&g.state.rules.frame).unwrap()["order"]["request"]["choice"]["detail"]
                ["damage_source"],
            json!(src)
        );
        assert_eq!(
            req.candidates
                .iter()
                .filter(|r| matches!(r, Candidate::Replacement { .. }))
                .count(),
            2
        );
        req
    };
    let pick_repl = |g: &mut Game, req: &Decision<Rules>, src: ObjectId| {
        let ans = req
            .pick_one(&Candidate::Replacement {
                choice: ReplacementOption::Source { object: src },
            })
            .unwrap();
        g.reply(req, ans);
    };
    let r1 = ask_order(&mut g, 3, left, b_src);
    pick_repl(&mut g, &r1, sub_l);
    let r2 = ask_order(&mut g, 3, left, d_src);
    for (patch, msg) in [
        (
            Box::new(move |s: &mut Value| {
                *s.pointer_mut("/frame/order/request/choice/detail/damage_source")
                    .unwrap() = json!(a);
            }) as Box<dyn FnOnce(&mut Value)>,
            "snapshot is not reachable",
        ),
        (
            Box::new(move |s: &mut Value| {
                s["frame"]["order"]["request"]["choice"]["detail"]["damage_source"] = json!(b_src);
            }),
            "duplicate replacement request",
        ),
    ] {
        let mut snap: Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
        patch(&mut snap["state"]);
        snap["state_sha256"] = mtg_contracts::digest(&snap["state"]).unwrap().into();
        let raw = snap.to_string();
        for res in [
            Game::restore(g.prepared.as_ref().clone(), &raw),
            SnapshotVerifier::new(g.prepared.as_ref().clone(), TraceMode::Detailed).verify(&raw),
        ] {
            assert!(res.err().unwrap().contains(msg));
        }
    }
    let mut both_sub = g.fork();
    pick_repl(&mut g, &r2, add_l);
    pick_repl(&mut both_sub, &r2, sub_l);
    for (idx, (mut br, want)) in [(g, 1), (both_sub, 0)].into_iter().enumerate() {
        for src in [a, c] {
            let r = ask_order(&mut br, 1, right, src);
            pick_repl(&mut br, &r, add_r);
        }
        exec(
            &mut br,
            &format!("req; chk reason=Priority; chk ctr 4:-1={want}; chk ctr 11:-1=2"),
        );
        if idx == 0 {
            assert_recoverable((&br).into());
        }
    }
}
