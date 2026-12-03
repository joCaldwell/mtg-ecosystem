use super::*;
use mtg_contracts::{
    CURRENT_IR_VERSION, JsonByteProof, RULES_EDITION, RULES_SHA256, accepted_archives,
    bulk_catalog::{
        BULK_FORMAT_VERSION, BulkArtifact, BulkCardFacts, BulkIndex, BulkIndexRow, BulkManifest,
        BulkStatus,
    },
    sha256,
};
use mtg_core::{DeckRole, DynamicDeckEntry, match_profile};
use std::{collections::BTreeMap, io::Cursor};

fn mirror_artifact() -> (BulkArtifact, [Vec<DynamicDeckEntry>; 4]) {
    let mut catalog = match_profile("commander-foundations-v1")
        .unwrap()
        .catalog()
        .clone();
    catalog.definitions.retain(|definition| {
        matches!(
            definition.name.as_str(),
            "Isamaru, Hound of Konda" | "Plains"
        )
    });
    assert_eq!(catalog.definitions.len(), 2);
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
    let deck: Vec<_> = index
        .rows
        .iter()
        .map(|row| {
            let (role, quantity) = if row.facts.name == "Plains" {
                (DeckRole::Main, 99)
            } else {
                (DeckRole::Commander, 1)
            };
            DynamicDeckEntry {
                oracle_id: row.oracle_id.clone(),
                quantity,
                role,
            }
        })
        .collect();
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
    (artifact, std::array::from_fn(|_| deck.clone()))
}

#[test]
#[ignore = "slow tier"]
fn pod_replays_bind_the_staged_admission_and_seed() {
    let (artifact, decks) = mirror_artifact();
    let template = DynamicPodTemplate::admit(&artifact, &decks).unwrap();
    let build = *crate::BUILD;
    mtg_core::install_build_identity(build).unwrap();
    let starting_player = PlayerId(1);
    let seed = play::seed_for("commander-deck-isamaru-mirror-v1", 17);
    let pod = template.prepare(starting_player, seed, 0).unwrap();
    let config = PodMatchConfig {
        pod: pod.normalized_config().clone(),
        admission: pod.identity,
    };
    let mut live = Vec::new();
    let evidence = play::run_prepared(
        build,
        template.catalog().catalog(),
        pod.prepared,
        config,
        starting_player,
        false,
        Policy::Develop,
        [2, 0, 1, 2],
        1024,
        None,
        |record| {
            serde_json::to_writer(&mut live, record).unwrap();
            live.push(b'\n');
            Ok(())
        },
    )
    .unwrap();
    let mut evidence: play::Evidence<PodMatchConfig> =
        strict_read(&canonical(&evidence).unwrap()).unwrap();
    assert_eq!(evidence.outcome, "finished");
    assert!(evidence.decisions > 0);
    play::verify_prepared(evidence.config.prepare(&template).unwrap(), &evidence).unwrap();
    let replay = play::replay_live_admitted(build, Cursor::new(live), |config: PodMatchConfig| {
        config.prepare(&template)
    })
    .unwrap();
    assert_eq!(replay["status"], "live_journal_footer_verified");
    assert_eq!(replay["state_sha256"], evidence.final_state_sha256);
    assert_eq!(replay["accepted_inputs"], evidence.decisions);

    let config = &mut evidence.config;
    let digest = std::mem::replace(&mut config.admission.admission_digest, "0".repeat(64));
    let mismatch = Some("pod replay admission differs from staged inputs");
    assert_eq!(config.prepare(&template).err().as_deref(), mismatch);
    config.admission.admission_digest = digest;
    config.pod.seed[0] ^= 1;
    assert_eq!(config.prepare(&template).err().as_deref(), mismatch);
}
