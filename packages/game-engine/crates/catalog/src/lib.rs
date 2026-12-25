//! Compiler-only catalog, coverage, and card-compile CLI.
//!
//! Owns the single implementation of every catalog command; `mtg-sim catalog`
//! delegates directly to [`run`]. Commands that need the engine build identity
//! (`build-ir`, `identity`, `compile`) require either `mtg-sim catalog` or
//! `mtg-catalog --features build-id`.
// Doctests belong to mtg-core alone; rustdoc's collection pass skips this crate.
#![cfg(not(doctest))]

mod coverage_cli;
mod query;

use mtg_contracts::canonical;
use std::path::{Path, PathBuf};

pub const USAGE: &str = "usage: mtg-catalog COMMAND
  coverage ARCHIVE [--out DIR] [--only-oracle-ids FILE | --only-deck-snapshot FILE]
  build-ir ARCHIVE --out NEW_DIR                     (requires build-id feature or mtg-sim catalog)
  identity --inputs FROZEN_MANIFEST --cache DIR      (requires build-id feature or mtg-sim catalog)
  compile --inputs FROZEN_MANIFEST --cache DIR --out NEW_DIR [--fresh-reader ROOT | --reader-if-missing ROOT]
  stages [PARENT]
  stages --remove STAGE
  build MANIFEST [--write]
  build --promotion MANIFEST
  extract [--promotion] ARCHIVE PROVENANCE EXACT_NAME_OR_ORACLE_ID...
  verify [--promotion] ARCHIVE PROVENANCE
  try [--archive ARCHIVE] [--names-file FILE] [--oracle-ids FILE] [--blockers] [--all-legalities] [--limit N | --all] [NAME_OR_ID...]
  inspect [--archive ARCHIVE] [--catalog | --compact] NAME_OR_ID... | inspect --schema";

/// Default current archive path from the pinned header and input store.
pub(crate) fn default_archive() -> Result<PathBuf, String> {
    let accepted = mtg_contracts::accepted_manifest(mtg_compiler::fixtures::CURRENT_HEADER)?;
    let store = match std::env::var_os("MTG_INPUT_STORE") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => {
            let home = std::env::var_os("HOME")
                .ok_or("HOME is unset; pass --archive PATH or set MTG_INPUT_STORE")?;
            PathBuf::from(home).join(".local/share/mtg-ecosystem/inputs")
        }
    };
    let path = store.join("sha256").join(&accepted.file_sha256);
    if !path.is_file() {
        return Err(format!(
            "pinned archive {} is missing from {}; pass --archive PATH or run scripts/inputs.py import",
            accepted.file_sha256,
            path.parent().unwrap_or(&store).display()
        ));
    }
    Ok(path)
}

fn require_build_id<'a>(build_id: Option<&'a str>, command: &str) -> Result<&'a str, String> {
    build_id.ok_or_else(|| {
        format!(
            "`{command}` requires engine build identity; use `mtg-sim catalog {command}` or build `mtg-catalog --features build-id`"
        )
    })
}

/// `identity|compile`: exact named options, each once. Usage errors exit 2;
/// located compile failures print `KIND: REASON` and exit 1.
fn frozen_compile(build_id: &str, args: &[String]) -> ! {
    let compile = args[0] == "compile";
    let names: &[&str] = if compile {
        &["--inputs", "--cache", "--out"]
    } else {
        &["--inputs", "--cache"]
    };
    let mut options = std::collections::BTreeMap::new();
    let parsed = args[1..].chunks(2).all(|pair| {
        matches!(pair, [name, value] if (names.contains(&name.as_str())
            || compile && matches!(name.as_str(), "--fresh-reader" | "--reader-if-missing"))
            && options.insert(name.as_str(), Path::new(value)).is_none())
    }) && names.iter().all(|name| options.contains_key(name));
    use mtg_compiler::compile::ReaderMode;
    let reader = match (
        options.get("--fresh-reader"),
        options.get("--reader-if-missing"),
    ) {
        (Some(root), None) => Some(ReaderMode::Fresh(root)),
        (None, Some(root)) => Some(ReaderMode::Auto(root)),
        (None, None) => Some(ReaderMode::Cached),
        (Some(_), Some(_)) => None,
    };
    let Some(reader) = reader.filter(|_| parsed) else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };
    let (inputs, cache) = (options["--inputs"], options["--cache"]);
    let result = if compile {
        mtg_compiler::compile::compile_with_reader(
            inputs,
            cache,
            options["--out"],
            build_id,
            reader,
        )
        .map(|report| canonical(&report))
    } else {
        mtg_compiler::compile::identity(inputs, cache, build_id).map(|report| canonical(&report))
    };
    match result {
        Ok(Ok(report)) => {
            println!("{report}");
            std::process::exit(0)
        }
        Ok(Err(error)) => eprintln!("compiler: {error}"),
        Err(error) => eprintln!("{error}"),
    }
    std::process::exit(1)
}

fn json_command(
    build_id: Option<&str>,
    args: &[String],
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    Ok(match args.first().map(String::as_str) {
        Some("coverage") => {
            let cli = coverage_cli::parse(&args[1..])?;
            let only = cli
                .selection
                .as_ref()
                .map(coverage_cli::Selection::load)
                .transpose()?;
            serde_json::to_value(mtg_compiler::coverage::coverage_selected(
                &cli.archive,
                &cli.out,
                only.as_ref(),
            )?)?
        }
        Some("build-ir") if args.len() == 4 && args[2] == "--out" => {
            let build_id = require_build_id(build_id, "build-ir")?;
            serde_json::to_value(mtg_compiler::bulk::build_ir(
                Path::new(&args[1]),
                Path::new(&args[3]),
                build_id,
            )?)?
        }
        Some("stages") => match &args[1..] {
            [] => serde_json::to_value(mtg_compiler::bulk::list_stages(Path::new("."))?)?,
            [parent] if !parent.starts_with("--") => {
                serde_json::to_value(mtg_compiler::bulk::list_stages(Path::new(parent))?)?
            }
            [flag, path] if flag == "--remove" => {
                mtg_compiler::bulk::remove_stage(Path::new(path))
                    .map_err(|e| format!("cannot remove stage {path}: {e}"))?;
                serde_json::json!({"removed": path})
            }
            _ => return Err(USAGE.into()),
        },
        Some("build") if matches!(args.len(), 2 | 3) => {
            let result = match &args[1..] {
                [flag, path] if flag == "--promotion" => {
                    mtg_compiler::generate_promotion_catalog(Path::new(path))
                }
                [path] => mtg_compiler::generate_catalog(Path::new(path), false),
                [path, flag] if flag == "--write" => {
                    mtg_compiler::generate_catalog(Path::new(path), true)
                }
                _ => return Err(USAGE.into()),
            };
            match result {
                Ok(report) => report,
                // The typed compiler diagnostic is the only error format.
                Err(error) => {
                    eprintln!("{}", canonical(&error)?);
                    std::process::exit(1);
                }
            }
        }
        Some("verify" | "extract") => {
            let (promotion, operands) = match &args[1..] {
                [flag, rest @ ..] if flag == "--promotion" => (true, rest),
                rest => (false, rest),
            };
            match (args[0].as_str(), operands) {
                ("verify", [archive, provenance]) => mtg_compiler::catalog::verify_fixture_archive(
                    Path::new(archive),
                    Path::new(provenance),
                    promotion,
                )?,
                ("extract", [archive, provenance, selectors @ ..]) if !selectors.is_empty() => {
                    mtg_compiler::catalog::extract_fixture_records(
                        Path::new(archive),
                        Path::new(provenance),
                        selectors,
                        promotion,
                    )?
                }
                _ => return Err(USAGE.into()),
            }
        }
        _ => return Err(USAGE.into()),
    })
}

/// Dispatch one catalog subcommand (args start with the subcommand name).
pub fn run(build_id: Option<&str>, args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    match args.first().map(String::as_str) {
        Some("-h" | "--help" | "help") => {
            println!("{USAGE}");
            Ok(())
        }
        Some(cmd @ ("identity" | "compile")) => {
            let build_id = require_build_id(build_id, cmd)?;
            frozen_compile(build_id, args)
        }
        Some("try") => query::cmd_try(&args[1..]),
        Some("inspect") => query::cmd_inspect(&args[1..]),
        _ => {
            println!("{}", canonical(&json_command(build_id, args)?)?);
            Ok(())
        }
    }
}
