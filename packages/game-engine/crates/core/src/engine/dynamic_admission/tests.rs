//! Dynamic admission witnesses; test-only, outside the engine build identity.
use super::*;

fn facts(types: &str, text: &str, kws: &[&str]) -> BulkCardFacts {
    named("Fixture", types, text, kws)
}
fn named(name: &str, types: &str, text: &str, kws: &[&str]) -> BulkCardFacts {
    let j = serde_json::json!({
        "name": name, "layout": "normal", "type_line": types, "oracle_text": text,
        "keywords": kws, "color_identity": ["W"], "legalities": {"commander": "legal"},
    });
    BulkCardFacts::from_source(&j).unwrap()
}
fn foundations_rows() -> Seats<Vec<DynamicDeckEntry>> {
    let cfg = MatchConfig::for_profile("commander-foundations-v1", [0; 32], PlayerId(0)).unwrap();
    DynamicMatchConfig::from_match_config(&cfg).decks
}
fn foundations_artifact() -> BulkArtifact {
    use mtg_contracts::{JsonByteProof, accepted_archives, bulk_catalog::*, canonical};
    let mut cat = match_profile("commander-foundations-v1")
        .unwrap()
        .catalog()
        .clone();
    let proof = |b: &str| JsonByteProof {
        bytes: b.len() as u64,
        sha256: sha256(b.as_bytes()),
    };
    let rows: Vec<_> = cat.definitions.iter().enumerate().map(|(i, d)| {
        let p = &d.provenance;
        let f = BulkCardFacts::from_source(&serde_json::from_str(&p.source_json).unwrap()).unwrap();
        let raw = format!(
            r#"{{"oracle_id":"{}","facts":{},"archive_line":{},"raw_row_sha256":"{}","record_sha256":"{}","source_index":{},"source_sha256":"{}","ast_sha256":"{}","status":"lowered_validated","reason_code":null}}"#,
            d.oracle_id, serde_json::to_string(&f).unwrap(), i + 2, p.source_sha256,
            p.source_sha256, p.source_index, p.source_sha256, p.ast_sha256
        );
        serde_json::from_str::<BulkIndexRow>(&raw).unwrap()
    }).collect();
    let mid = &cat.definitions[0].provenance.archive_manifest_sha256;
    let arch = accepted_archives()
        .unwrap()
        .iter()
        .find(|a| a.manifest_sha256 == *mid)
        .unwrap();
    let prov = BulkProvenance::detach(&mut cat);
    let (cb, idx) = (canonical(&cat).unwrap(), BulkIndex { rows });
    let (ib, prod) = (canonical(&idx).unwrap(), "b".repeat(64));
    let (cp, ip) = (proof(&cb), proof(&ib));
    let pps = serde_json::to_string(&proof(&canonical(&prov).unwrap())).unwrap();
    let (cps, ips) = (
        serde_json::to_string(&cp).unwrap(),
        serde_json::to_string(&ip).unwrap(),
    );
    let (af, am, pr, ps) = (
        &arch.file_sha256,
        &arch.manifest_sha256,
        &arch.parser_revision,
        &arch.parser_source_sha256,
    );
    let mraw = format!(
        r#"{{"format_version":{BULK_FORMAT_VERSION},"ir_version":{CURRENT_IR_VERSION},"rules_edition":"{RULES_EDITION}","rules_sha256":"{RULES_SHA256}","producer_build_id":"{prod}","archive_sha256":"{af}","archive_manifest_sha256":"{am}","parser_revision":"{pr}","parser_source_sha256":"{ps}","catalog":{cps},"index":{ips},"provenance":{pps},"names":{pps},"catalog_digest":"{}","outcome_counts":{{"lowered_validated":{}}}}}"#,
        cp.sha256,
        idx.rows.len()
    );
    let m: BulkManifest = serde_json::from_str(&mraw).unwrap();
    let mp = proof(&canonical(&m).unwrap());
    let pin = mp.sha256.clone();
    BulkArtifact::verify((m, mp), &pin, &prod, (cat, cp), (idx, ip)).unwrap()
}
fn mixed_roster() -> DynamicPodTemplate<'static> {
    static ART: LazyLock<BulkArtifact> = LazyLock::new(foundations_artifact);
    let prof = match_profile("commander-foundations-v1").unwrap();
    let cfg = MatchConfig::for_profile(&prof.name, [19; 32], PlayerId(0)).unwrap();
    let mut rows = DynamicMatchConfig::from_match_config(&cfg).decks;
    let second = prof
        .commanders
        .iter()
        .find(|id| !cfg.decks[0].commanders.contains(id))
        .unwrap();
    rows[0]
        .iter_mut()
        .find(|r| r.quantity > 1)
        .unwrap()
        .quantity -= 1;
    rows[0].push(DynamicDeckEntry {
        oracle_id: second.clone(),
        quantity: 1,
        role: DeckRole::Commander,
    });
    let decks = rows.map_ref(|r| NormalizedDeck::new(r));
    let mut proj = prof.catalog().clone();
    proj.definitions
        .retain(|d| rows.iter().flatten().any(|r| r.oracle_id == d.oracle_id));
    DynamicPodTemplate::new_for_test(
        &ART,
        decks,
        ValidatedCatalog::new(proj).unwrap(),
        "test-bulk".into(),
        policy().unwrap().digest.clone(),
    )
}

#[test]
fn dynamic_pairing_and_headless_tier_policy() {
    let cr = "Legendary Creature — Human";
    let p = facts(
        cr,
        "Flying\nPartner (You can have two commanders if both have partner.)",
        &["Partner"],
    );
    assert_eq!(
        pairing(&p, &facts(cr, "Partner", &["Partner"])),
        Some(CommanderPairing::Partner)
    );
    let veh = facts("Legendary Artifact — Vehicle", "Partner", &["Partner"]);
    assert_eq!(
        commander_pair(&p, &veh),
        Ok(Some(CommanderPairing::Partner))
    );
    // CR 702.124f/i: abilities never combine; any "partner—[text]" pairs by text.
    let survivors = facts(cr, "Partner—Survivors (You can have two commanders.)", &[]);
    assert_eq!(
        pairing(&survivors, &facts(cr, "Partner—Survivors", &[])),
        Some(CommanderPairing::Partner)
    );
    for t in [
        "Partner with Fixture",
        "Partner—Friends forever",
        "Choose a Background",
        "Create a token with partner.",
    ] {
        assert_eq!(pairing(&p, &facts(cr, t, &["Partner"])), None);
        assert_eq!(pairing(&survivors, &facts(cr, t, &[])), None);
    }
    // CR 702.124j/k, 903.3a: named partners, a Background, a permitted planeswalker.
    let okaun = named("Okaun", cr, "Partner with Zndrsplt", &[]);
    for (other, paired) in [("Zndrsplt", true), ("Krark", false)] {
        let them = named(other, cr, "Partner with Okaun (When this enters.)", &[]);
        assert_eq!(
            commander_pair(&okaun, &them).is_ok_and(|p| p.is_some()),
            paired
        );
    }
    let background = facts("Legendary Enchantment — Background", "", &[]);
    assert_eq!(
        commander_pair(&facts(cr, "Choose a Background", &[]), &background),
        Ok(Some(CommanderPairing::Background))
    );
    assert!(
        facts(
            "Legendary Planeswalker — Ashiok",
            "Ashiok can be your commander.",
            &[]
        )
        .commander
    );
    let comp = facts(
        cr,
        "Doctor's companion (You can have two commanders if the other is the Doctor.)",
        &["Doctor's companion"],
    );
    let doc = facts("Legendary Creature — Time Lord Doctor", "Flying", &[]);
    assert_eq!(
        commander_pair(&doc, &comp),
        Ok(Some(CommanderPairing::DoctorsCompanion))
    );
    let bad = [
        comp.clone(),
        p,
        facts("Legendary Creature — Time Lord Doctor Elf", "", &[]),
        facts(
            "Legendary Creature — Time Lord Doctor",
            "Changeling",
            &["Changeling"],
        ),
        facts("Creature — Time Lord Doctor", "", &[]),
    ];
    assert!(bad.iter().all(|b| pairing(&comp, b).is_none()));
    let dig = policy().unwrap().digest.clone();
    assert_eq!(
        dig,
        digest(&(ADMISSION_DOMAIN, POLICY_SHA256, HEADLESS_TIER)).unwrap()
    );
    assert_ne!(
        dig,
        digest(&(
            "commander-dynamic-pair-admission-v3",
            POLICY_SHA256,
            HEADLESS_TIER
        ))
        .unwrap()
    );
    let cat = Catalog::read(include_str!(
        "../../../../../tests/fixtures/expected-composition-ir.json"
    ))
    .unwrap();
    let (names, mut below) = (BTreeMap::new(), 0);
    for def in &cat.definitions {
        let tiers = mtg_contracts::kir::definition_tiers(def).unwrap();
        assert!(tiers.admits(HEADLESS_TIER));
        below += usize::from(!tiers.admits(mtg_contracts::kir::ExecutionTier::HeadlessQualified));
        let mut issues = vec![];
        inspect_definition(def, None, 1, &names, &mut issues);
        assert!(
            issues
                .iter()
                .all(|i| i.code == CardGapCode::CopyCapacityUnreviewed)
        );
    }
    assert!(below > 0);
}

#[test]
fn dynamic_pair_runtime_order_invariance_and_substitution() {
    let tpl = mixed_roster();
    let (pod, same) = (
        tpl.prepare(PlayerId(0), [19; 32], 0).unwrap(),
        tpl.prepare(PlayerId(0), [19; 32], 0).unwrap(),
    );
    assert!(
        pod.identity == same.identity && Arc::ptr_eq(&pod.prepared.catalog, &same.prepared.catalog)
    );
    assert!(
        pod.prepared.match_config().is_none() && tpl.prepare(PlayerId(0), [19; 32], 4).is_err()
    );
    assert_eq!(
        pod.prepared.config.commanders,
        [0, 1, 100, 200, 300].map(CardId)
    );
    let rot = tpl.prepare(PlayerId(1), [19; 32], 1).unwrap();
    assert!(
        rot.prepared.config.commanders == [0, 100, 101, 200, 300].map(CardId)
            && rot.identity != pod.identity
    );

    let prep = pod.prepared;
    let mut g = Game::with_trace(prep.clone(), TraceMode::Off);
    assert_eq!(g.opening_library_sizes, [98, 99, 99, 99]);
    let commander = ManaProduction::of([mtg_contracts::ManaOutput {
        colors: mtg_contracts::ManaColors::Commander {},
        amount: mtg_contracts::kir::Amount::fixed(1),
        split: mtg_contracts::ManaSplit::One,
    }]);
    let cols = g.mana_colors(PlayerId(0), &commander, None).unwrap();
    assert_eq!(cols, [Color::W, Color::B, Color::G]);
    assert!(matches!(
        g.observe(PlayerId(1), Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::UnavailableDuringSetup)
    ));

    let mut led = g.commander_ledger().clone();
    let (c0, p1) = (PlayerId(0), PlayerId(1));
    led.record_cast(CardId(0), c0, Zone::Command { owner: c0 })
        .unwrap();
    assert!(
        led.tax(CardId(0), c0).unwrap() == 2.into()
            && led.tax(CardId(1), c0).unwrap() == Quantity::zero()
    );
    led.record_damage(CardId(0), p1, true, &11.into()).unwrap();
    led.record_damage(CardId(1), p1, true, &10.into()).unwrap();
    assert!(led.combat_loss_candidates().is_empty());
    led.record_damage(CardId(0), p1, true, &10.into()).unwrap();
    assert_eq!(led.combat_loss_candidates(), [p1]);

    assert!(matches!(
        g.advance(Budget::new(1)),
        Advance::Suspended { .. }
    ));
    let r = Game::restore(prep.clone(), &g.snapshot().unwrap()).unwrap();
    assert_eq!(r.state_digest().unwrap(), g.state_digest().unwrap());
    let run_open = |g: &mut Game, mull0: bool| loop {
        let Advance::AwaitingDecision(req) = g.advance(Budget::new(100_000)) else {
            panic!()
        };
        if req.reason == Reason::Priority
            && req.player == c0
            && g.turn().step == TurnStep::PrecombatMain
        {
            break;
        }
        let ans = match req.reason {
            Reason::OpeningHandAction => Answer::Pick {
                picks: vec![vec![]],
            },
            Reason::OpeningHand {
                mulligans_taken, ..
            } => Answer::Pick {
                picks: vec![vec![u32::from(
                    mull0 && req.player == c0 && mulligans_taken == 0,
                )]],
            },
            Reason::Priority => Answer::Pick {
                picks: vec![vec![0]],
            },
            other => panic!("{other:?}"),
        };
        g.respond(req.player, req.id, ans).unwrap();
    };
    run_open(&mut g, true);
    let QueryResult::Complete(QueryValue::Observation(obs)) = g.observe(p1, Budget::unlimited())
    else {
        panic!()
    };
    let cs: Vec<_> = obs
        .view
        .commanders
        .iter()
        .filter(|c| c.history.owner == c0)
        .collect();
    assert!(cs.len() == 2 && cs[0].designation != cs[1].designation);
    let j = g.replay_journal();
    assert!(j.decisions.len() > 4);
    assert_eq!(
        Game::replay_with_trace(prep, &j, TraceMode::Off)
            .unwrap()
            .state_digest()
            .unwrap(),
        g.state_digest().unwrap()
    );

    let (art, rows) = (foundations_artifact(), foundations_rows());
    let mut rev = rows.clone();
    rev.iter_mut().for_each(|d| d.reverse());
    let open = |r: &Seats<Vec<DynamicDeckEntry>>| {
        let pod = DynamicPodTemplate::admit(&art, r)
            .unwrap()
            .prepare(c0, [0; 32], 0)
            .unwrap();
        let (id, norm) = (pod.identity.clone(), pod.normalized_config().clone());
        let mut g = Game::with_trace(pod.prepared, TraceMode::Off);
        run_open(&mut g, false);
        (id, norm, g.replay_journal(), g.state_digest().unwrap())
    };
    let (a, b) = (open(&rows), open(&rev));
    assert!(!a.2.decisions.is_empty() && a == b);
    let mut gap = rows.clone();
    gap[3][1].oracle_id = "00000000-0000-0000-0000-000000000000".into();
    assert!(matches!(
        DynamicPodTemplate::admit(&art, &gap),
        Err(DynamicAdmissionError::DeckGaps { .. })
    ));

    let base = DynamicPodTemplate::admit(&art, &rows).unwrap();
    let rm = &rows[0]
        .iter()
        .find(|r| r.role == DeckRole::Main && r.quantity == 1)
        .unwrap()
        .oracle_id;
    let add = &rows[0].iter().find(|r| r.quantity > 1).unwrap().oracle_id;
    let prime = base.substitute(0, rm, add).unwrap();
    for idx in [0u8, 5] {
        let (seed, rot, start) = ([idx; 32], idx as usize % 4, PlayerId(idx / 4 % 4));
        let [a, b] = [&base, &prime].map(|t| {
            let mut g = Game::with_trace(
                t.prepare(start, seed, rot).unwrap().prepared,
                TraceMode::Off,
            );
            g.advance(Budget::new(4 * 98));
            while matches!(
                g.state
                    .rules
                    .match_state
                    .as_ref()
                    .unwrap()
                    .setup
                    .as_ref()
                    .unwrap()
                    .phase,
                SetupPhase::Shuffle { .. }
            ) {
                assert!(matches!(
                    g.advance(Budget::new(1)),
                    Advance::Suspended { .. }
                ));
            }
            g
        });
        let mut changes = 0;
        for seat in (0..4).map(PlayerId) {
            let (l, r) = (
                &a.state.rules.libraries[&seat],
                &b.state.rules.libraries[&seat],
            );
            assert!(l.len() == 99 && l == r);
            for id in l {
                let (o, n) = (
                    &a.state.rules.cards[id].oracle_id,
                    &b.state.rules.cards[id].oracle_id,
                );
                if o != n {
                    assert_eq!((seat.0 as usize, o, n), (rot, rm, add));
                    changes += 1;
                }
            }
            let (mut x, mut y) = (
                a.state.rules.match_state.as_ref().unwrap().clone(),
                b.state.rules.match_state.as_ref().unwrap().clone(),
            );
            for _ in 0..3 {
                for dom in [1, 2] {
                    let s = setup::stream_id(
                        y.library_shuffles.seating(),
                        dom,
                        PlayerId((seat.0 + 1) % 4),
                        y.library_shuffles[seat.0 as usize],
                    )
                    .unwrap();
                    for _ in 0..17 {
                        y.random.word(s).unwrap();
                    }
                }
                let ss = [&mut x, &mut y].map(|ms| {
                    let seating = ms.library_shuffles.seating();
                    let ord = &mut ms.library_shuffles[seat.0 as usize];
                    let s = setup::stream_id(seating, 1, seat, *ord).unwrap();
                    *ord += 1;
                    (0..98)
                        .map(|_| ms.random.word(s).unwrap())
                        .collect::<Vec<_>>()
                });
                assert_eq!(ss[0], ss[1]);
            }
        }
        assert_eq!(changes, 1);
    }
}

/// CR 702.124b-c: a hosted pod seats two partners; without the ability, no pair.
#[test]
fn hosted_pod_seats_a_partner_pair() {
    let prof = match_profile("commander-foundations-v1").unwrap();
    let mut cfg = MatchConfig::for_profile(&prof.name, [3; 32], PlayerId(0)).unwrap();
    cfg.profile = HOSTED_DYNAMIC_PROFILE.into();
    let deck = &mut cfg.decks[0];
    let second = prof
        .commanders
        .iter()
        .find(|id| !deck.commanders.contains(id))
        .unwrap();
    deck.cards.iter_mut().find(|r| r.count > 1).unwrap().count -= 1;
    deck.cards.push(DeckEntry {
        oracle_id: second.clone(),
        count: 1,
    });
    deck.commanders.push(second.clone());
    let pair = deck.commanders.clone();
    let mut cat = prof.catalog().clone();
    let held = |id: &String| {
        cfg.decks
            .iter()
            .flat_map(|d| &d.cards)
            .any(|r| r.oracle_id == *id)
    };
    cat.definitions.retain(|d| held(&d.oracle_id));
    let unpaired = validate_pod(&cat, &cfg);
    for d in cat
        .definitions
        .iter_mut()
        .filter(|d| pair.contains(&d.oracle_id))
    {
        let mut source: serde_json::Value =
            serde_json::from_str(&d.provenance.source_json).unwrap();
        let text = format!("{}\nPartner", source["oracle_text"].as_str().unwrap());
        source["oracle_text"] = text.clone().into();
        d.provenance.source_json = source.to_string();
        if let Some(labels) = &mut d.source_labels {
            labels.text = text;
        }
        d.provenance.source_sha256 = sha256(d.provenance.source_json.as_bytes());
    }
    let pod = validate_pod(&cat, &cfg).unwrap();
    assert!(matches!(
        unpaired,
        Err(MatchAdmissionError::UnsupportedCommander { .. })
    ));
    assert_eq!(pod.physical_config().commanders.len(), 5);
}

#[test]
fn a_board_is_inspected_against_the_compiled_archive() {
    let art = foundations_artifact();
    let known = &art.catalog().catalog().definitions[0].oracle_id;
    let unknown = "00000000-0000-4000-8000-000000000000";
    let none = serde_json::json!([]);
    let zero = Quantity::zero();
    let board = |top: &str| -> BoardStart {
        let seat = serde_json::json!({
            "life": Quantity::from(40), "starting_life": Quantity::from(40),
            "counters": {}, "mana": {}, "citys_blessing": false,
            "ring_temptations": zero, "commanders": none, "hand": none,
            "library": [], "graveyard": none, "exile": none, "command": none, "unexplained": none,
        });
        let mut seats = vec![seat; 4];
        for (n, seat) in seats.iter_mut().enumerate() {
            seat["library"] = serde_json::json!([{
                "handle": format!("top {n}"), "oracle_id": if n == 1 { top } else { known },
                "counters": none, "exiled": null, "unexplained": none,
            }]);
        }
        serde_json::from_value(serde_json::json!({
            "seats": seats, "active": 0, "turn": 1, "round": 1, "step": TurnStep::PrecombatMain,
            "lands_played": 0, "monarch": null, "battlefield": none, "unexplained": none,
        }))
        .unwrap()
    };
    assert_eq!(inspect_board(&art, &board(known), None), Ok(vec![]));
    let refusal = BoardRefusal {
        at: BoardSubject::Card(BoardHandle("top 1".into())),
        code: BoardRefusalCode::CardNotSupported {
            issue: serde_json::from_value(serde_json::json!({
                "code": CardGapCode::ArchiveMissing,
            }))
            .unwrap(),
        },
    };
    assert_eq!(
        inspect_board(&art, &board(unknown), None),
        Ok(vec![refusal])
    );
}
