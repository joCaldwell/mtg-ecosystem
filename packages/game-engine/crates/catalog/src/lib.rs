//! Compiler-only catalog, coverage, and card-compile CLI.
//!
//! Owns the single implementation of every catalog command; `mtg-sim catalog`
//! delegates directly to [`run`]. Commands that need the engine build identity
//! (`build-ir`) require either `mtg-sim catalog` or `mtg-catalog --features build-id`.
// Doctests belong to mtg-core alone; rustdoc's collection pass skips this crate.
#![cfg(not(doctest))]

mod coverage_cli;
mod query;

use mtg_contracts::canonical;
use std::path::{Path, PathBuf};

pub const USAGE: &str = "usage: mtg-catalog COMMAND
  coverage ARCHIVE [--out DIR] [--only-oracle-ids FILE | --only-deck-snapshot FILE]
  build-ir ARCHIVE --out NEW_DIR                     (requires build-id feature or mtg-sim catalog)
  stages [PARENT]
  stages --remove STAGE
  build MANIFEST [--write]
  build --all --out DIR
  try [--archive ARCHIVE] [--names-file FILE] [--oracle-ids FILE] [--blockers] [--all-legalities] [--limit N | --all] [NAME_OR_ID...]
  inspect [--archive ARCHIVE] [--catalog | --compact] NAME_OR_ID... | inspect --schema";

/// Default current archive path from `inputs.lock.json` and the local input store.
pub(crate) fn default_archive() -> Result<PathBuf, String> {
    let lock_path = [
        PathBuf::from("inputs.lock.json"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../inputs.lock.json"),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .ok_or("cannot locate inputs.lock.json; pass --archive PATH")?;
    let raw =
        std::fs::read_to_string(&lock_path).map_err(|e| format!("{}: {e}", lock_path.display()))?;
    let lock: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("{}: {e}", lock_path.display()))?;
    let sha = lock["inputs"]
        .as_object()
        .and_then(|inputs| {
            inputs
                .iter()
                .find(|(name, _)| name.starts_with("oracle-ast-") && name.ends_with(".jsonl"))
                .and_then(|(_, entry)| entry["sha256"].as_str())
        })
        .ok_or("no oracle-ast-*.jsonl entry in inputs.lock.json; pass --archive PATH")?;
    let store = match std::env::var_os("MTG_INPUT_STORE") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => {
            let home = std::env::var_os("HOME")
                .ok_or("HOME is unset; pass --archive PATH or set MTG_INPUT_STORE")?;
            PathBuf::from(home).join(".local/share/mtg-ecosystem/inputs")
        }
    };
    let path = store.join("sha256").join(sha);
    if !path.is_file() {
        return Err(format!(
            "pinned archive {sha} is missing from {}; pass --archive PATH or run scripts/inputs.py import",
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
        Some("build") => match &args[1..] {
            [flag, out_flag, dir] if flag == "--all" && out_flag == "--out" => {
                let out_dir = Path::new(dir);
                std::fs::create_dir_all(out_dir)?;
                let mut written = serde_json::Map::new();
                for name in ["base", "action", "composition", "match", "witness"] {
                    let catalog = mtg_compiler::embedded_catalog(name)?;
                    let bytes = format!("{}\n", canonical(&catalog)?);
                    let target = out_dir.join(format!("{name}.json"));
                    let tmp = out_dir.join(format!(".{name}.{}.tmp", std::process::id()));
                    std::fs::write(&tmp, &bytes)?;
                    std::fs::rename(&tmp, &target)?;
                    written.insert(name.into(), catalog.definitions.len().into());
                }
                serde_json::json!({"out": out_dir, "catalogs": written})
            }
            [path] | [path, _] => {
                let write = args.get(2).is_some_and(|f| f == "--write");
                if args.len() == 3 && !write {
                    return Err(USAGE.into());
                }
                match mtg_compiler::generate_catalog(Path::new(path), write) {
                    Ok(report) => report,
                    Err(error) => {
                        eprintln!("{}", canonical(&error)?);
                        std::process::exit(1);
                    }
                }
            }
            _ => return Err(USAGE.into()),
        },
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
        Some("try") => query::cmd_try(&args[1..]),
        Some("inspect") => query::cmd_inspect(&args[1..]),
        _ => {
            println!("{}", canonical(&json_command(build_id, args)?)?);
            Ok(())
        }
    }
}
