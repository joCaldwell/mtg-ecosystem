//! A deliberately fixed, tiny smoke scenario run as a unit test: source rows,
//! public decisions, outcomes and replay agreement. Not a player API.
use crate::BUILD;
use mtg_compiler::fixtures;
use mtg_contracts::{Color, Quantity, accepted_archives, canonical, digest, sha256};
use mtg_core::{
    Action, Advance, Answer, Budget, Candidate, Decision, Game, Observation, PlayerId, Prepared,
    QueryRejection, QueryResult, QueryValue, Reason, ReplayJournal, ScenarioConfig, TraceMode,
    Viewer,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const MAX_BYTES: usize = 65_536;
const WORK: u64 = 1_024;
const SOURCES: [(&str, &str); 5] = [
    ("forest", "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6"),
    ("grizzly-bears", "14c8f55d-d177-4c25-a931-ebeb9e6062a0"),
    ("isamaru", "cfb756dd-6fe1-430a-8f04-8b10cac62a86"),
    ("island", "b2c6aa39-2d2a-459c-a555-fb48ba993373"),
    ("unsummon", "837182db-1bf3-4a2c-bd01-1af9d9873561"),
];
const SCENARIO: &str = "land-return-mana-priority-smoke-v1";
const CLASSIFICATION: &str = "trusted_host_diagnostic_not_player_payload";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    after_inputs: usize,
    priority: Option<PlayerId>,
    island_tapped: bool,
    blue_mana: Quantity,
    state_sha256: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Artifact {
    format_version: u32,
    classification: String,
    scenario: String,
    seed: Option<String>,
    identity: Value,
    journal: ReplayJournal,
    checkpoints: Vec<Checkpoint>,
    failure: Option<String>,
}
fn short(text: &str) -> String {
    let mut out: String = text.chars().take(240).collect();
    if text.chars().count() > 240 {
        out.push('…');
    }
    out
}
fn embedded_file(path: &str) -> Result<&'static str, String> {
    fixtures::FILES
        .iter()
        .find_map(|&(name, raw)| (name == path).then_some(raw))
        .ok_or_else(|| format!("missing embedded smoke input {path}"))
}
fn identity() -> Value {
    json!({
        "core_build_id": BUILD.id, "rustc": BUILD.rustc, "profile": BUILD.profile,
        "opt_level": BUILD.opt_level, "debug_assertions": BUILD.debug_assertions,
        "target": BUILD.target,
        "smoke_source_sha256": sha256(include_str!("smoke.rs").as_bytes()),
        "cli_source_sha256": sha256(include_str!("main.rs").as_bytes())
    })
}
fn prepare(identity: &mut Value) -> Result<Prepared, String> {
    // Compile the pinned smoke sources before admitting the scenario.
    let catalog = mtg_compiler::catalog::embedded_catalog("base")
        .map_err(|e| format!("base catalog: {}", short(&e.to_string())))?;
    let expected: std::collections::BTreeSet<_> = SOURCES.into_iter().map(|(_, id)| id).collect();
    let actual: std::collections::BTreeSet<_> = catalog
        .definitions
        .iter()
        .map(|d| d.oracle_id.as_str())
        .collect();
    if actual != expected {
        return Err("base catalog is not the five smoke sources".into());
    }
    let header = &catalog.definitions[0].provenance.archive_manifest_sha256;
    if catalog
        .definitions
        .iter()
        .any(|d| &d.provenance.archive_manifest_sha256 != header)
    {
        return Err("smoke sources come from different archives".into());
    }
    let archive = accepted_archives()?
        .iter()
        .find(|archive| &archive.manifest_sha256 == header)
        .ok_or("smoke archive is missing from the registry")?;
    identity["manifest_sha256"] = sha256(embedded_file(&archive.manifest_file)?.as_bytes()).into();
    let records = SOURCES
        .into_iter()
        .map(|(name, id)| {
            let raw = embedded_file(&format!("cards/{id}.json"))?;
            Ok(json!({"fixture": name, "sha256": sha256(raw.as_bytes())}))
        })
        .collect::<Result<Vec<_>, String>>()?;
    identity["records"] = records.into();
    Prepared::admit(catalog, ScenarioConfig::land_return())
}
fn observe(game: &Game) -> Result<Observation, String> {
    match game.observe(PlayerId(0), Budget::new(WORK)) {
        QueryResult::Complete(QueryValue::Observation(value)) => Ok(value),
        _ => Err("public observation did not complete within smoke budget".into()),
    }
}
fn advance(game: &mut Game) -> Result<(), String> {
    match game.advance(Budget::new(WORK)) {
        Advance::AwaitingDecision(_) => Ok(()),
        Advance::Fault(reason) => Err(format!("advance fault: {}", short(&reason))),
        _ => Err("advance did not reach the expected decision within smoke budget".into()),
    }
}
fn submit(game: &mut Game, action: Action<Viewer>) -> Result<(), String> {
    let observation = observe(game)?;
    let Some(
        d @ Decision {
            reason: Reason::Priority,
            ..
        },
    ) = observation.decision.as_ref()
    else {
        return Err("expected player 0 public priority request".into());
    };
    match game.check_player_response(
        PlayerId(0),
        d.id.clone(),
        d.pick_one(&Candidate::Action { action })?,
        Budget::new(WORK),
    ) {
        QueryResult::Complete(QueryValue::Validated(receipt)) => game.submit(receipt),
        _ => Err("public response validation did not complete successfully".into()),
    }
}
fn checkpoint(game: &Game) -> Result<Checkpoint, String> {
    let observation = observe(game)?;
    let island_id = &game.config().cards[0].oracle_id;
    let island = observation
        .view
        .objects
        .iter()
        .find(|o| &o.oracle_id == island_id)
        .ok_or("missing visible Island")?;
    let player = observation
        .view
        .players
        .iter()
        .find(|p| p.player == PlayerId(0))
        .ok_or("missing visible player 0")?;
    Ok(Checkpoint {
        after_inputs: game.replay_journal().decisions.len(),
        priority: observation.view.priority,
        island_tapped: island.tapped,
        blue_mana: player.mana.get(&Color::U).cloned().unwrap_or_default(),
        state_sha256: game.state_digest()?,
    })
}
fn assert_outcome(point: &Checkpoint, index: usize) -> Result<(), String> {
    let expected = json!({"priority":if index == 2 {1} else {0},
        "island_tapped":index > 0,"blue_mana":if index > 0 {"1"} else {"0"}});
    let actual = json!({"priority":point.priority,"island_tapped":point.island_tapped,
        "blue_mana":point.blue_mana});
    if let Some(difference) = first_difference(&expected, &actual, "") {
        return Err(format!(
            "checkpoint {index} outcome: {}",
            canonical(&difference)?
        ));
    }
    Ok(())
}
fn execute(artifact: &mut Artifact) -> Result<(), String> {
    let prepared = prepare(&mut artifact.identity)?;
    artifact.identity["catalog_sha256"] = prepared.catalog_digest().into();
    artifact.identity["config_sha256"] = digest(prepared.config())?.into();
    let mut game = Game::with_trace(prepared.clone(), TraceMode::Off);
    advance(&mut game)?;
    let initial = checkpoint(&game)?;
    artifact.checkpoints.push(initial.clone());
    assert_outcome(&initial, 0)?;
    let observation = observe(&game)?;
    let token = observation
        .decision
        .as_ref()
        .ok_or("missing decision")?
        .id
        .clone();
    let land = observation
        .view
        .objects
        .iter()
        .find(|o| o.oracle_id == game.config().cards[0].oracle_id)
        .ok_or("missing Island handle")?
        .handle
        .clone();
    for (index, response) in [Action::ActivateMana { object: land }, Action::Pass]
        .into_iter()
        .enumerate()
    {
        submit(&mut game, response)?;
        artifact.journal = game.replay_journal();
        advance(&mut game)?;
        let point = checkpoint(&game)?;
        artifact.checkpoints.push(point.clone());
        assert_outcome(&point, index + 1)?;
        // A rejected stale public token must neither mutate state nor enter the journal.
        let before = game.state_digest()?;
        if !matches!(
            game.check_player_response(
                PlayerId(0),
                token.clone(),
                Answer::Pick {
                    picks: vec![vec![0]]
                },
                Budget::new(WORK)
            ),
            QueryResult::Rejected(QueryRejection::InvalidResponse)
        ) || game.state_digest()? != before
        {
            return Err("stale public decision token was accepted or mutated state".into());
        }
        // Only two fixed, locally generated inputs enter the existing replay API.
        let replay = Game::replay_with_trace(prepared.clone(), &artifact.journal, TraceMode::Off)?;
        if replay.state_digest()? != point.state_sha256 {
            return Err(format!(
                "replay after input {index} differs at state_sha256; internal field unknown"
            ));
        }
    }
    Ok(())
}
fn run() -> Artifact {
    let mut artifact = Artifact {
        format_version: 1,
        classification: CLASSIFICATION.into(),
        scenario: SCENARIO.into(),
        seed: None,
        identity: identity(),
        journal: ReplayJournal {
            decisions: vec![],
            concessions: vec![],
        },
        checkpoints: vec![],
        failure: None,
    };
    if let Err(error) = execute(&mut artifact) {
        artifact.failure = Some(short(&error));
    }
    artifact
}
// Stable traversal returns one JSON pointer, never dumps entire states or traces.
fn first_difference(expected: &Value, actual: &Value, path: &str) -> Option<Value> {
    if expected == actual {
        return None;
    }
    match (expected, actual) {
        (Value::Object(a), Value::Object(b)) => {
            let keys: std::collections::BTreeSet<_> = a.keys().chain(b.keys()).collect();
            for key in keys {
                let pointer = format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"));
                if let (Some(x), Some(y)) = (a.get(key), b.get(key)) {
                    if let Some(d) = first_difference(x, y, &pointer) {
                        return Some(d);
                    }
                } else {
                    return Some(
                        json!({"field":short(&pointer),"field_truncated":pointer.chars().count() > 240,"expected_present":a.contains_key(key),"actual_present":b.contains_key(key)}),
                    );
                }
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (index, (x, y)) in a.iter().zip(b).enumerate() {
                if let Some(d) = first_difference(x, y, &format!("{path}/{index}")) {
                    return Some(d);
                }
            }
        }
        _ => {}
    }
    Some(
        json!({"field":short(path),"field_truncated":path.chars().count() > 240,"expected":short(&expected.to_string()),"actual":short(&actual.to_string())}),
    )
}
fn compare(saved: &Artifact, current: &Artifact) -> Result<(), Value> {
    // Identities first: comparing different builds is not a replay correctness claim.
    for (field, expected, actual) in [
        ("format_version", json!(1), json!(saved.format_version)),
        (
            "classification",
            json!(CLASSIFICATION),
            json!(saved.classification),
        ),
        ("scenario", json!(SCENARIO), json!(saved.scenario)),
        ("seed", Value::Null, json!(saved.seed)),
        ("identity", current.identity.clone(), saved.identity.clone()),
        ("journal", json!(current.journal), json!(saved.journal)),
        (
            "checkpoints",
            json!(current.checkpoints),
            json!(saved.checkpoints),
        ),
        ("failure", json!(current.failure), json!(saved.failure)),
    ] {
        if let Some(difference) = first_difference(&expected, &actual, &format!("/{field}")) {
            return Err(difference);
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn smoke_source_public_decisions_outcomes_and_replay() {
        let artifact = run();
        assert_eq!(artifact.failure, None);
        assert_eq!(artifact.journal.decisions.len(), 2);
        assert_eq!(artifact.checkpoints.len(), 3);
        assert!(canonical(&artifact).unwrap().len() < MAX_BYTES);
        assert!(compare(&artifact, &run()).is_ok());
    }
    #[test]
    fn smoke_reports_first_input_or_checkpoint_difference_and_build_mismatch() {
        let current = run();
        assert_eq!(current.failure, None);
        let mut saved = current.clone();
        saved.journal.decisions[1].decision_id += 1;
        assert_eq!(
            compare(&saved, &current).unwrap_err()["field"],
            "/journal/decisions/1/decision_id"
        );
        let mut saved = current.clone();
        saved.checkpoints[1].island_tapped = false;
        assert!(assert_outcome(&saved.checkpoints[1], 1).is_err());
        assert_eq!(
            compare(&saved, &current).unwrap_err()["field"],
            "/checkpoints/1/island_tapped"
        );
        let mut saved = current.clone();
        saved.identity["core_build_id"] = "another-build".into();
        assert_eq!(
            compare(&saved, &current).unwrap_err()["field"],
            "/identity/core_build_id"
        );
        let mut saved = current.clone();
        saved.failure = Some("retained failure".into());
        assert!(compare(&saved, &current).is_err());
    }
}
