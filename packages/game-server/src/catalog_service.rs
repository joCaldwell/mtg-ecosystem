//! Resident per-build bulk catalog service (`mtg-server catalog-service`).
//!
//! Loads the shipped bulk catalog and streaming provenance byte-offset index
//! once at server boot, then answers `admit`, `check_board` and
//! `prepare_match` NDJSON requests over stdin/stdout until stdin EOF (parent exit or self-update).
//! Bound strictly to this executable's `ENGINE_BUILD`, `SERVER_BUILD_ID` and
//! `manifest.json` SHA-256; never serves a catalog from another build.
use crate::{
    admission::{self, OpPeek},
    bulk::{self, ProvenanceIndex},
    lifecycle::{self, Binding},
    start::MAX_BOARD_REQUEST_BYTES,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PrepareMatchRequest {
    version: u32,
    operation: String,
    directory: String,
    binding: Binding,
}

#[derive(Serialize)]
struct ReadyMessage<'a> {
    version: u32,
    status: &'static str,
    profile: &'static str,
    engine_build_id: &'a str,
    server_build_id: &'a str,
    catalog_sha256: &'a str,
    provenance_entries: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    rss_kb: Option<u64>,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum PrepareMatchResponse {
    Prepared {
        version: u32,
        catalog_sha256: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        rss_kb: Option<u64>,
    },
    Error {
        version: u32,
        detail: String,
    },
}

/// Current process resident set size in KiB from `/proc/self/status`, when available.
pub fn rss_kb() -> Option<u64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            return rest.split_whitespace().next()?.parse().ok();
        }
    }
    None
}

fn write_line(stdout: &mut impl Write, value: &impl Serialize) -> Result<(), String> {
    let encoded = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    stdout.write_all(&encoded).map_err(|e| e.to_string())?;
    stdout.write_all(b"\n").map_err(|e| e.to_string())?;
    stdout.flush().map_err(|e| e.to_string())
}

pub fn run() -> Result<(), String> {
    let catalog_dir = bulk::directory()?;
    let manifest_sha256 = bulk::manifest_sha256(&catalog_dir)?;
    let artifact = bulk::load(&catalog_dir, Some(&manifest_sha256))?;
    let provenance = ProvenanceIndex::build(&catalog_dir, &artifact)?;

    let mut stdout = std::io::stdout().lock();
    write_line(
        &mut stdout,
        &ReadyMessage {
            version: 1,
            status: "ready",
            profile: mtg_core::HOSTED_DYNAMIC_PROFILE,
            engine_build_id: crate::ENGINE_BUILD.id,
            server_build_id: crate::SERVER_BUILD_ID.as_str(),
            catalog_sha256: artifact.manifest_sha256(),
            provenance_entries: provenance.entry_count(),
            rss_kb: rss_kb(),
        },
    )?;

    let mut stdin = BufReader::new(std::io::stdin().lock());
    let mut line = String::new();
    loop {
        line.clear();
        let read = stdin
            .by_ref()
            .take((MAX_BOARD_REQUEST_BYTES + 1) as u64)
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        if read == 0 {
            return Ok(());
        }
        if read > MAX_BOARD_REQUEST_BYTES || !line.ends_with('\n') {
            return Err("catalog service request exceeds bound".into());
        }
        if bulk::manifest_sha256(&catalog_dir).ok().as_deref() != Some(artifact.manifest_sha256()) {
            return Err("bulk catalog manifest changed on disk".into());
        }
        let op = match serde_json::from_str::<OpPeek>(&line) {
            Ok(peek) => peek.operation,
            Err(_) => {
                write_line(
                    &mut stdout,
                    &PrepareMatchResponse::Error {
                        version: 1,
                        detail: "invalid catalog service request".into(),
                    },
                )?;
                continue;
            }
        };
        match op.as_str() {
            "admit" | "check_board" => match admission::answer(&op, &line, Some(&artifact)) {
                Ok(response) => write_line(&mut stdout, &response)?,
                Err(_) => {
                    write_line(
                        &mut stdout,
                        &PrepareMatchResponse::Error {
                            version: 1,
                            detail: "invalid admission request".into(),
                        },
                    )?;
                }
            },
            // Not `exact`: a board may leave out its optional fields.
            "prepare_match" => match mtg_contracts::strict_read::<PrepareMatchRequest>(&line) {
                Ok(request)
                    if request.version == 1
                        && read <= request.binding.start.max_request_bytes()
                        && request.operation == "prepare_match"
                        && Path::new(&request.directory).is_absolute() =>
                {
                    let reply = match lifecycle::prepare_match(
                        Path::new(&request.directory),
                        &request.binding,
                        &artifact,
                        &provenance,
                        &catalog_dir,
                    ) {
                        Ok(catalog_sha256) => PrepareMatchResponse::Prepared {
                            version: 1,
                            catalog_sha256,
                            rss_kb: rss_kb(),
                        },
                        Err(detail) => PrepareMatchResponse::Error { version: 1, detail },
                    };
                    write_line(&mut stdout, &reply)?;
                }
                _ => {
                    write_line(
                        &mut stdout,
                        &PrepareMatchResponse::Error {
                            version: 1,
                            detail: "invalid prepare_match request".into(),
                        },
                    )?;
                }
            },
            _ => {
                write_line(
                    &mut stdout,
                    &PrepareMatchResponse::Error {
                        version: 1,
                        detail: "unsupported catalog service operation".into(),
                    },
                )?;
            }
        }
    }
}
