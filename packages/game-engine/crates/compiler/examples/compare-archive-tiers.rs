//! Direct decisions for each lowered definition in an archive comparison.
//! Reads the bulk `catalog.json` with its sibling `manifest.json`,
//! `index.json` and `provenance.json`, and verifies the whole artifact
//! against its source text before scanning it.
use mtg_contracts::{
    Catalog, JsonByteProof,
    bulk_catalog::{BulkIndex, BulkManifest, BulkProvenance, validate_index},
    kir::{ExecutionTier, definition_tiers},
    strict_read_seekable_verified,
};
use serde::de::DeserializeOwned;
use std::{env, fs::File, path::Path};

fn read<T: DeserializeOwned>(path: &Path) -> Result<(T, JsonByteProof), String> {
    let mut file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    strict_read_seekable_verified(&mut file, 1 << 30)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let file = env::args_os().nth(1).ok_or("supply bulk catalog.json")?;
    let file = Path::new(&file);
    let bulk = file.parent().ok_or("catalog.json has no directory")?;
    let (manifest, _): (BulkManifest, _) = read(&bulk.join("manifest.json"))?;
    manifest.validate(&manifest.producer_build_id)?;
    let (mut catalog, catalog_proof): (Catalog, _) = read(file)?;
    let (index, index_proof): (BulkIndex, _) = read(&bulk.join("index.json"))?;
    let (provenance, provenance_proof): (BulkProvenance, _) = read(&bulk.join("provenance.json"))?;
    if catalog_proof != manifest.catalog
        || index_proof != manifest.index
        || provenance_proof != manifest.provenance
    {
        return Err("bulk payload differs from its manifest".into());
    }
    provenance.attach(&mut catalog)?;
    catalog.validate()?;
    validate_index(&manifest, &catalog, &index)?;
    let tiers = catalog
        .definitions
        .iter()
        .map(|definition| {
            let tiers = definition_tiers(definition)
                .map_err(|error| format!("{}: {error:?}", definition.oracle_id))?;
            Ok::<_, String>((
                &definition.oracle_id,
                [
                    ExecutionTier::Executes,
                    ExecutionTier::HeadlessQualified,
                    ExecutionTier::Search,
                    ExecutionTier::Hosting,
                ]
                .map(|tier| tiers.admits(tier)),
            ))
        })
        .collect::<Result<Vec<_>, _>>()?;
    serde_json::to_writer(std::io::stdout().lock(), &tiers)?;
    Ok(())
}
