//! Test-only staged pods (`bulk_artifact`, `witness_catalog`, `fixture_cards`).
use super::*;
use mtg_contracts::{
    CURRENT_IR_VERSION, JsonByteProof, RULES_EDITION, RULES_SHA256, accepted_archives,
    bulk_catalog::{
        BULK_FORMAT_VERSION, BulkArtifact, BulkCardFacts, BulkIndex, BulkIndexRow, BulkManifest,
        BulkProvenance, BulkStatus,
    },
    canonical,
};
use mtg_core::{DeckRole, DynamicDeckEntry};
use std::collections::BTreeMap;

/// One deck row: a card name, its role and its quantity.
pub(crate) type DeckRow<'a> = (&'a str, DeckRole, u32);

/// A verified staged artifact holding `catalog`, and four decks of its cards
/// by name.
pub(crate) fn bulk_artifact(
    mut catalog: Catalog,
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
    let provenance = proof(canonical(&BulkProvenance::detach(&mut catalog)).unwrap());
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
        provenance,
        names: proof("[]".into()),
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

/// The pinned fixture source of each Oracle ID, for `witness_catalog`.
macro_rules! fixture_cards {
    ($($id:literal),* $(,)?) => {
        &[$(include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))),*]
    };
}
pub(super) use fixture_cards;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_legendary_vehicle_commands_a_deck_of_its_colour_identity() {
        let cat = witness_catalog(fixture_cards![
            "73b3682f-396a-4ebe-aaac-6ce3ee36283a",
            "de2440de-e948-4811-903c-0bbe376ff64d",
            "05d24b0c-904a-46b6-b42a-96a4d91a0dd4",
            "bc71ebf6-2056-41f7-be35-b2e5c34afa99"
        ]);
        let v: &[DeckRow] = &[
            ("Weatherlight", DeckRole::Commander, 1),
            ("Wastes", DeckRole::Main, 99),
        ];
        let c: &[DeckRow] = &[
            ("Weatherlight", DeckRole::Commander, 1),
            ("Wastes", DeckRole::Main, 98),
            ("Plains", DeckRole::Main, 1),
        ];
        let a: &[DeckRow] = &[
            ("Mox Opal", DeckRole::Commander, 1),
            ("Wastes", DeckRole::Main, 99),
        ];
        let (art, [v, c, a, _]) = bulk_artifact(cat, [v, c, a, v]);
        let issues = |rows: &[DynamicDeckEntry]| -> Vec<_> {
            let i = mtg_core::inspect_dynamic_deck(
                &art,
                mtg_contracts::format::FormatId::of_fixed_profiles(),
                rows,
            );
            assert!(i.deck_issues.is_empty());
            i.card_gaps
                .into_iter()
                .flat_map(|g| g.issues.into_iter().map(|x| x.code))
                .collect()
        };
        assert!(
            issues(&v).is_empty() && issues(&c).contains(&mtg_core::CardGapCode::ColorIdentity)
        );
        assert_eq!(
            issues(&a),
            [mtg_core::CardGapCode::UnsupportedCommanderType]
        );
    }
}
