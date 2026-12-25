//! Offline, source-backed permitted opening fixture. No credentials/private state
//! enter the export. Output and scratch directory must both be new.
use mtg_server::{
    printed::PrintedCards,
    start::MatchStart,
    worker::{Worker, WorkerPhase},
};
use std::{fs::OpenOptions, io::Write, path::Path, time::Instant};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    mtg_core::install_build_identity(*mtg_server::ENGINE_BUILD)?;
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        return Err("usage: client_fixture NEW_SCRATCH NEW_OUTPUT".into());
    }
    let catalog = mtg_contracts::Catalog::read(include_str!(
        "../../game-engine/tests/fixtures/expected-match-ir.json"
    ))?;
    let config: MatchStart = mtg_core::MatchConfig::for_profile(
        "commander-foundations-v1",
        [3; 32],
        mtg_core::PlayerId(0),
    )?
    .into();
    let (profile, printed) = (config.profile().to_owned(), PrintedCards::new(&catalog)?);
    let now = Instant::now();
    let mut worker = Worker::create(Path::new(&args[0]), catalog, config, "a1", now)?;
    for _ in 0..1000 {
        if !matches!(worker.host_state().phase, WorkerPhase::Running) {
            break;
        }
        worker.advance(Instant::now())?;
    }
    if !matches!(worker.host_state().phase, WorkerPhase::Waiting) {
        return Err("fixture did not reach opening decision".into());
    }
    // Seat zero only, with the cards it names, as the host answers it.
    let resume = printed.attach(serde_json::to_string(&worker.resume(0)?)?)?;
    let resume: serde_json::Value = serde_json::from_str(&resume)?;
    let fixture = serde_json::json!({
        "fixture_version":1,"scenario":"foundations-opening-seat-0",
        "catalog_fixture":"packages/game-engine/tests/fixtures/expected-match-ir.json",
        "profile":profile,"resume":resume
    });
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&args[1])?;
    output.write_all(mtg_contracts::canonical(&fixture)?.as_bytes())?;
    output.sync_all()?;
    Ok(())
}
