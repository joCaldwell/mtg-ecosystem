//! Test-only staged pods and the COR-5 capacity witness. Four mirrored decks of
//! Krenko, Mob Boss and 99 Mountains, compiled from the pinned fixture cut
//! (`archive-manifest-r7-candidate-e68e2fbd…`), play Develop decisions except
//! that every attack declaration is empty. Krenko's "{T}: Create X 1/1 red
//! Goblin creature tokens, where X is the number of Goblins you control." then
//! doubles each board until the engine's 256 live-token capacity truncates the
//! game. That capacity is a finite engine resource, not a rules outcome. These
//! full games run in the slow tier (`npm run check:engine:slow`); the per-PR
//! typed-fault witness is mtg-witness `token_creation`'s small Krenko board.
use super::*;
use crate::events::EventSink;
use mtg_contracts::{
    CURRENT_IR_VERSION, JsonByteProof, RULES_EDITION, RULES_SHA256, accepted_archives,
    bulk_catalog::{
        BULK_FORMAT_VERSION, BulkArtifact, BulkCardFacts, BulkIndex, BulkIndexRow, BulkManifest,
        BulkStatus,
    },
    canonical,
};
use mtg_core::{Answer, DeckRole, DynamicDeckEntry, Reason, Shape};
use std::collections::BTreeMap;

const KRENKO_MOB_BOSS: &str =
    include_str!("../../../../tests/fixtures/cards/68418069-f615-40ef-ae0d-764192acae00.json");
const MOUNTAIN: &str =
    include_str!("../../../../tests/fixtures/cards/a3fb7228-e76b-4e96-a40e-20b5fed75685.json");
pub(crate) const SEED_DOMAIN: &str = "cor5-krenko";

/// One deck row: a card name, its role and its quantity.
pub(crate) type DeckRow<'a> = (&'a str, DeckRole, u32);

/// A verified staged artifact holding `catalog`, and four decks of its cards
/// by name.
pub(crate) fn bulk_artifact(
    catalog: Catalog,
    decks: [&[DeckRow<'_>]; 4],
) -> (BulkArtifact, [Vec<DynamicDeckEntry>; 4]) {
    let index = BulkIndex {
        rows: catalog
            .definitions
            .iter()
            .enumerate()
            .map(|(line, definition)| {
                let p = &definition.provenance;
                let source = serde_json::from_str(&p.source_json).unwrap();
                BulkIndexRow {
                    oracle_id: definition.oracle_id.clone(),
                    facts: BulkCardFacts::from_source(&source).unwrap(),
                    archive_line: line + 2,
                    raw_row_sha256: p.source_sha256.clone(),
                    record_sha256: p.source_sha256.clone(),
                    source_index: p.source_index,
                    source_sha256: p.source_sha256.clone(),
                    ast_sha256: Some(p.ast_sha256.clone()),
                    status: BulkStatus::LoweredValidated,
                    reason_code: None,
                }
            })
            .collect(),
    };
    let archive = accepted_archives()
        .unwrap()
        .iter()
        .find(|archive| {
            archive.manifest_sha256 == catalog.definitions[0].provenance.archive_manifest_sha256
        })
        .unwrap();
    let proof = |bytes: String| JsonByteProof {
        bytes: bytes.len() as u64,
        sha256: sha256(bytes.as_bytes()),
    };
    let catalog_proof = proof(canonical(&catalog).unwrap());
    let index_proof = proof(canonical(&index).unwrap());
    let manifest = BulkManifest {
        format_version: BULK_FORMAT_VERSION,
        ir_version: CURRENT_IR_VERSION,
        rules_edition: RULES_EDITION.into(),
        rules_sha256: RULES_SHA256.into(),
        producer_build_id: crate::BUILD.id.into(),
        archive_sha256: archive.file_sha256.clone(),
        archive_manifest_sha256: archive.manifest_sha256.clone(),
        parser_revision: archive.parser_revision.clone(),
        parser_source_sha256: archive.parser_source_sha256.clone(),
        catalog: catalog_proof.clone(),
        index: index_proof.clone(),
        catalog_digest: catalog_proof.sha256.clone(),
        outcome_counts: BTreeMap::from([(BulkStatus::LoweredValidated, index.rows.len())]),
    };
    let manifest_proof = proof(canonical(&manifest).unwrap());
    let pin = manifest_proof.sha256.clone();
    let artifact = BulkArtifact::verify(
        (manifest, manifest_proof),
        &pin,
        crate::BUILD.id,
        (catalog, catalog_proof),
        (index, index_proof),
    )
    .unwrap();
    let decks = decks.map(|rows| {
        rows.iter()
            .map(|&(name, role, quantity)| DynamicDeckEntry {
                oracle_id: artifact
                    .catalog()
                    .catalog()
                    .definitions
                    .iter()
                    .find(|definition| definition.name == name)
                    .unwrap_or_else(|| panic!("{name} is not in the staged catalog"))
                    .oracle_id
                    .clone(),
                quantity,
                role,
            })
            .collect()
    });
    (artifact, decks)
}

/// Exact pinned card source lowered whole into one catalog.
pub(crate) fn witness_catalog(raws: &[&str]) -> Catalog {
    let mut definitions: Vec<_> = raws
        .iter()
        .map(|raw| {
            match mtg_compiler::catalog::compile_frozen_witness(
                mtg_compiler::fixtures::CURRENT_HEADER,
                raw,
            ) {
                mtg_compiler::CompileResult::Lowered { definition } => *definition,
                other => panic!("pinned witness card failed to lower: {other:?}"),
            }
        })
        .collect();
    definitions.sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Catalog {
        schema_version: CURRENT_IR_VERSION,
        rules_edition: RULES_EDITION.into(),
        rules_sha256: RULES_SHA256.into(),
        definitions,
    }
}

/// The Krenko mirror, lowered from exact pinned source.
pub(crate) fn krenko_artifact() -> (BulkArtifact, [Vec<DynamicDeckEntry>; 4]) {
    let catalog = witness_catalog(&[KRENKO_MOB_BOSS, MOUNTAIN]);
    let deck: &[DeckRow] = &[
        ("Krenko, Mob Boss", DeckRole::Commander, 1),
        ("Mountain", DeckRole::Main, 99),
    ];
    bulk_artifact(catalog, [deck; 4])
}

/// One driven witness game: the game at its end, its retained evidence and its
/// newline-delimited live journal, in the formats `run_prepared` writes.
pub(crate) struct Driven<C> {
    pub game: Game,
    pub evidence: Evidence<C>,
    pub live: Vec<u8>,
}

/// Drive `prepared` from the opening with accepted inputs only: Develop
/// decisions with zero mulligans, except legal empty attack declarations.
pub(crate) fn drive<C: Serialize + Clone>(
    catalog: &Catalog,
    prepared: Prepared,
    config: C,
    mode: TraceMode,
    mut sink: Option<&mut dyn EventSink>,
) -> Driven<C> {
    const QUANTUM: u64 = 1024;
    let mut live = Vec::new();
    let mut record = |value: serde_json::Value| {
        serde_json::to_writer(&mut live, &value).unwrap();
        live.push(b'\n');
    };
    record(
        serde_json::json!({"kind":"header","build_id":crate::BUILD.id,"config":config,"policy":Policy::Develop,"mulligans":[0, 0, 0, 0]}),
    );
    let mut strategy = Strategy::new(catalog, Policy::Develop, [0; 4]);
    let mut game = Game::with_trace(prepared, mode);
    let (mut advances, mut work, mut queries) = (0, 0, 0);
    let mut stream_losses = vec![];
    let mut survivor_counts = vec![4];
    let outcome = loop {
        advances += 1;
        work += 1;
        let next = game.advance(Budget::new(QUANTUM));
        if let Some(sink) = sink.as_deref_mut() {
            game.drain_trace(&mut |record| {
                if let mtg_core::EvidenceRecord::Batch { batch } = &record.record {
                    stream_losses.extend(batch.player_losses());
                }
                sink.record(record).unwrap();
            });
        }
        let living = game.live_players().len();
        if survivor_counts.last() != Some(&living) {
            survivor_counts.push(living);
        }
        let request = match next {
            Advance::Suspended { .. } => continue,
            Advance::AwaitingDecision(request) => request,
            Advance::Fault(error) if game.typed_fault().is_some() => {
                break format!("resource_truncation: {error}");
            }
            other => panic!("capacity witness ended before truncation: {other:?}"),
        };
        assert!(
            game.turn().number <= 80,
            "capacity witness did not truncate"
        );
        let observation = observe(&game, request.player, QUANTUM, &mut work, &mut queries).unwrap();
        let answer = match (&request.reason, &request.shape) {
            (Reason::Attackers, Shape::Pick { slots, .. }) => Answer::Pick {
                picks: vec![vec![]; slots.len()],
            },
            _ => strategy.choose_with_game(&observation, &game).unwrap(),
        };
        game.respond(request.player, request.id, answer.clone())
            .unwrap();
        if let Some(sink) = sink.as_deref_mut() {
            sink.decision(&observation, &answer).unwrap();
        }
        record(serde_json::json!({"kind":"accepted","input":game.journal().last().unwrap()}));
    };
    let final_state_sha256 = game.state_digest().unwrap();
    record(
        serde_json::json!({"kind":"footer","outcome":outcome,"winner":null,"state_sha256":final_state_sha256,"rule_boundary":game.rule_boundary()}),
    );
    let evidence = Evidence {
        config,
        policy: Policy::Develop,
        mulligans: [0; 4],
        journal: game.replay_journal(),
        trace_mode: mode,
        losses: if mode == TraceMode::Stream {
            stream_losses
        } else {
            losses(&game)
        },
        checkpoints: vec![],
        outcome,
        winner: None,
        decisions: game.journal().len(),
        advances,
        rule_steps: game.rule_boundary(),
        query_calls: queries,
        work_limit: WORK_LIMIT,
        quantum: QUANTUM,
        turns: game.turn().number,
        final_state_sha256,
        surviving_seats: game.live_players(),
        survivor_counts,
        elapsed_millis: 0,
    };
    Driven {
        game,
        evidence,
        live,
    }
}

/// The witness pod: `seed_for("cor5-krenko", 0)`, seat 0 starts, no rotation.
pub(crate) fn krenko_pod(template: &mtg_core::DynamicPodTemplate<'_>) -> mtg_core::DynamicPod {
    template
        .prepare(PlayerId(0), seed_for(SEED_DOMAIN, 0), 0)
        .unwrap()
}

/// The witness's typed capacity fault.
pub(crate) const FAULT: &str = "token capacity exceeded";

#[cfg(test)]
mod tests {
    use super::*;
    use mtg_core::{DynamicMatchConfig, DynamicPodTemplate};
    use std::io::Cursor;

    // The separate activation payment step advances the replay boundary.
    const KRENKO_BOUNDARY: u64 = 4446;

    fn live_journal(records: &[serde_json::Value]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for record in records {
            serde_json::to_writer(&mut bytes, record).unwrap();
            bytes.push(b'\n');
        }
        bytes
    }

    #[test]
    #[ignore = "slow tier"]
    fn capacity_truncation_verifies_from_evidence_and_live_journal() {
        let (artifact, decks) = krenko_artifact();
        let template = DynamicPodTemplate::admit(&artifact, &decks).unwrap();
        mtg_core::install_build_identity(*crate::BUILD).unwrap();
        let pod = krenko_pod(&template);
        let config = pod.normalized_config().clone();
        let admit = |c: DynamicMatchConfig| {
            let pod = template.prepare(c.starting_player, c.seed, 0).unwrap();
            assert_eq!(pod.normalized_config(), &c);
            Ok::<_, String>(pod.prepared)
        };
        let Driven {
            game,
            evidence,
            live,
        } = drive(
            template.catalog().catalog(),
            pod.prepared,
            config,
            TraceMode::Off,
            None,
        );
        assert_eq!(
            game.typed_fault()
                .map(|fault| serde_json::to_value(fault).unwrap()),
            Some(
                serde_json::json!({"fault":"token_capacity_exceeded","capacity":256,"created":252,"requested":64})
            )
        );
        assert_eq!(evidence.outcome, format!("resource_truncation: {FAULT}"));
        assert_eq!(
            (evidence.turns, evidence.rule_steps, evidence.decisions),
            (41, KRENKO_BOUNDARY, 1546)
        );
        assert_eq!(evidence.winner, None);
        let evidence: Evidence<DynamicMatchConfig> =
            strict_read(&canonical(&evidence).unwrap()).unwrap();
        let records: Vec<serde_json::Value> = live
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).unwrap())
            .collect();
        let (footer, inputs) = records.split_last().unwrap();
        let resource_fault = serde_json::to_value(game.typed_fault()).unwrap();
        let verify =
            |e: &Evidence<DynamicMatchConfig>| verify_prepared(admit(e.config.clone()).unwrap(), e);
        let replay_live = |footer: &serde_json::Value| {
            let mut records = inputs.to_vec();
            records.push(footer.clone());
            replay_live_admitted(*crate::BUILD, Cursor::new(live_journal(&records)), admit)
        };
        let forged = |field: &str, value: serde_json::Value| {
            let mut evidence: Evidence<DynamicMatchConfig> =
                strict_read(&canonical(&evidence).unwrap()).unwrap();
            let mut footer = footer.clone();
            match field {
                "outcome" => {
                    evidence.outcome = value.as_str().unwrap().into();
                }
                "winner" => evidence.winner = serde_json::from_value(value.clone()).unwrap(),
                "rule_boundary" => evidence.rule_steps = value.as_u64().unwrap(),
                "state_sha256" => evidence.final_state_sha256 = value.as_str().unwrap().into(),
                _ => unreachable!(),
            }
            footer[field] = value;
            (evidence, footer)
        };
        std::thread::scope(|scope| {
            // Both verifiers reproduce the typed fault at the recorded boundary.
            let positive = scope.spawn(|| {
                let verified = verify(&evidence).unwrap();
                assert_eq!(verified.outcome, OutcomeClass::ResourceTruncation);
                assert_eq!(
                    verified.report(&evidence.final_state_sha256),
                    serde_json::json!({
                        "status": "match_replay_verified",
                        "state_sha256": evidence.final_state_sha256,
                        "outcome_verification": "resource_truncation",
                        "resource_fault": resource_fault,
                        "losses": [],
                    })
                );
            });
            let live_positive = scope.spawn(|| {
                let report = replay_live(footer).unwrap();
                assert_eq!(report["status"], "live_journal_footer_verified");
                assert_eq!(report["outcome_verification"], "resource_truncation");
                assert_eq!(report["resource_fault"], resource_fault);
                assert_eq!(report["diagnostic_stop_reason_verified"], true);
                assert_eq!(report["accepted_inputs"], 1546);
                assert_eq!(report["rule_boundary"], KRENKO_BOUNDARY);
                assert_eq!(report["state_sha256"], evidence.final_state_sha256);
            });
            // A typed fault cannot be relabelled an untyped rules fault, and a
            // wrong boundary or digest fails, in either verifier.
            let rejected = [
                ("outcome", serde_json::json!(format!("fault: {FAULT}"))),
                ("rule_boundary", serde_json::json!(KRENKO_BOUNDARY + 1)),
                ("state_sha256", serde_json::json!("0".repeat(64))),
            ]
            .map(|(field, value)| {
                let (e, footer) = forged(field, value);
                (
                    scope.spawn(move || verify(&e)),
                    scope.spawn(move || replay_live(&footer)),
                )
            });
            // The shared classifier rejects every other claim on the replay that
            // stands at the recorded boundary, and one step short of it.
            let claims = scope.spawn(|| {
                let base = Game::replay_to_boundary(
                    admit(evidence.config.clone()).unwrap(),
                    &evidence.journal,
                    KRENKO_BOUNDARY,
                    TraceMode::Off,
                )
                .unwrap();
                let mut end = base.fork();
                assert_eq!(
                    verify_end(&mut end, ClaimedEnd::Truncation(FAULT), None),
                    Some(OutcomeClass::ResourceTruncation)
                );
                assert_eq!(end.state_digest().unwrap(), evidence.final_state_sha256);
                for claim in [
                    ClaimedEnd::Fault(FAULT),
                    ClaimedEnd::Truncation("stack capacity exceeded"),
                    ClaimedEnd::Stop,
                    ClaimedEnd::Draw,
                    ClaimedEnd::Finished(PlayerId(0)),
                ] {
                    assert_eq!(verify_end(&mut base.fork(), claim, None), None, "{claim:?}");
                }
                for (outcome, winner) in [("advance_limit", None), ("finished", Some(PlayerId(0)))]
                {
                    assert_eq!(
                        ClaimedEnd::read(outcome, winner).and_then(|claim| verify_end(
                            &mut base.fork(),
                            claim,
                            None
                        )),
                        None
                    );
                }
                assert_eq!(
                    ClaimedEnd::read(&format!("resource_truncation: {FAULT}"), Some(PlayerId(0))),
                    None
                );
            });
            let short = scope.spawn(|| {
                let short = Game::replay_to_boundary(
                    admit(evidence.config.clone()).unwrap(),
                    &evidence.journal,
                    KRENKO_BOUNDARY - 1,
                    TraceMode::Off,
                )
                .unwrap();
                assert_eq!(
                    verify_end(&mut short.fork(), ClaimedEnd::Truncation(FAULT), None),
                    None
                );
            });
            // A host budget stop at the last decision stays a nonterminal stop
            // whose stated reason is unproved, and cannot claim truncation.
            let host_stop = scope.spawn(|| {
                let (_, prefix) = inputs.split_last().unwrap();
                let mut journal = evidence.journal.clone();
                journal.decisions.pop();
                let stopped = Game::replay_with_trace(
                    admit(evidence.config.clone()).unwrap(),
                    &journal,
                    TraceMode::Off,
                )
                .unwrap();
                let mut footer = footer.clone();
                footer["outcome"] = "host_limit".into();
                footer["state_sha256"] = stopped.state_digest().unwrap().into();
                footer["rule_boundary"] = stopped.rule_boundary().into();
                let replay = |footer: &serde_json::Value| {
                    let mut records = prefix.to_vec();
                    records.push(footer.clone());
                    replay_live_admitted(*crate::BUILD, Cursor::new(live_journal(&records)), admit)
                };
                let report = replay(&footer).unwrap();
                assert_eq!(report["outcome_verification"], "nonterminal_stop_only");
                assert_eq!(report["diagnostic_stop_reason_verified"], false);
                assert_eq!(report["resource_fault"], serde_json::Value::Null);
                assert_eq!(report["accepted_inputs"], 1545);
                footer["outcome"] = format!("resource_truncation: {FAULT}").into();
                assert!(replay(&footer).is_err());
            });
            positive.join().unwrap();
            live_positive.join().unwrap();
            for (evidence, live) in rejected {
                assert!(evidence.join().unwrap().is_err());
                assert!(live.join().unwrap().is_err());
            }
            claims.join().unwrap();
            short.join().unwrap();
            host_stop.join().unwrap();
        });
    }
}

/// CR 903.3, 903.4: a legendary Vehicle is a commander, and its colour
/// identity binds its deck; a legendary artifact that is no Vehicle is not.
#[test]
fn a_legendary_vehicle_commands_a_deck_of_its_colour_identity() {
    let catalog = witness_catalog(&[
        include_str!("../../../../tests/fixtures/cards/73b3682f-396a-4ebe-aaac-6ce3ee36283a.json"), // Weatherlight
        include_str!("../../../../tests/fixtures/cards/de2440de-e948-4811-903c-0bbe376ff64d.json"), // Mox Opal
        include_str!("../../../../tests/fixtures/cards/05d24b0c-904a-46b6-b42a-96a4d91a0dd4.json"), // Wastes
        include_str!("../../../../tests/fixtures/cards/bc71ebf6-2056-41f7-be35-b2e5c34afa99.json"), // Plains
    ]);
    let vehicle: &[DeckRow] = &[
        ("Weatherlight", DeckRole::Commander, 1),
        ("Wastes", DeckRole::Main, 99),
    ];
    let coloured: &[DeckRow] = &[
        ("Weatherlight", DeckRole::Commander, 1),
        ("Wastes", DeckRole::Main, 98),
        ("Plains", DeckRole::Main, 1),
    ];
    let artifact_commander: &[DeckRow] = &[
        ("Mox Opal", DeckRole::Commander, 1),
        ("Wastes", DeckRole::Main, 99),
    ];
    let (artifact, [vehicle, coloured, artifact_commander, _]) =
        bulk_artifact(catalog, [vehicle, coloured, artifact_commander, vehicle]);
    let issues = |rows: &[DynamicDeckEntry]| {
        let inspection = mtg_core::inspect_dynamic_deck(&artifact, rows).unwrap();
        assert!(inspection.deck_issues.is_empty());
        inspection
            .card_gaps
            .into_iter()
            .flat_map(|gap| gap.issues.into_iter().map(|issue| issue.code))
            .collect::<Vec<_>>()
    };
    assert_eq!(issues(&vehicle), []);
    assert!(issues(&coloured).contains(&mtg_core::CardGapCode::ColorIdentity));
    assert_eq!(
        issues(&artifact_commander),
        [mtg_core::CardGapCode::UnsupportedCommanderType]
    );
}
