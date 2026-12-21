//! Diagnostic: print compile results of named records from the current cut.
//!
//! `inspect ARCHIVE 'Exact Name'...` prints one line per record with its
//! Oracle text and compile result (provenance elided for readability).
//! `inspect --catalog ARCHIVE 'Exact Name'...` prints one executable catalog
//! of the records that lowered, for schema validation.
//! `inspect --schema` prints the executable catalog JSON Schema.
use mtg_compiler::CompileResult;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--schema"] {
        #[cfg(feature = "schema")]
        {
            println!(
                "{}",
                serde_json::to_string(&mtg_contracts::catalog_schema())?
            );
            return Ok(());
        }
        #[cfg(not(feature = "schema"))]
        return Err(
            "inspect built without `schema` feature; rebuild with `--features schema`".into(),
        );
    }
    let catalog = args.first().is_some_and(|a| a == "--catalog");
    if catalog {
        args.remove(0);
    }
    let [archive, names @ ..] = args.as_slice() else {
        return Err("usage: inspect [--catalog] ARCHIVE NAME... | inspect --schema".into());
    };
    if names.is_empty() {
        return Err("inspect requires at least one exact card name".into());
    }
    let records = mtg_compiler::coverage::inspect_records(Path::new(archive), names)?;
    if records.is_empty() {
        return Err("no requested card names found in the archive".into());
    }
    let mut definitions = vec![];
    for record in records {
        if catalog {
            if let CompileResult::Lowered { definition } = record.result {
                definitions.push(*definition);
            }
            continue;
        }
        let mut result = serde_json::to_value(record.result)?;
        if let Some(provenance) = result["definition"].get_mut("provenance") {
            *provenance = serde_json::Value::Null;
        }
        println!(
            "{}",
            serde_json::to_string(&serde_json::json!({
                "name": record.name,
                "oracle_text": record.oracle_text,
                "result": result,
            }))?
        );
    }
    if catalog {
        definitions.sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
        let catalog = mtg_contracts::Catalog {
            schema_version: mtg_contracts::CURRENT_IR_VERSION,
            rules_edition: mtg_contracts::RULES_EDITION.into(),
            rules_sha256: mtg_contracts::RULES_SHA256.into(),
            definitions,
        };
        catalog.validate()?;
        println!("{}", serde_json::to_string(&catalog)?);
    }
    Ok(())
}
