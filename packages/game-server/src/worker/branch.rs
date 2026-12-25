//! Offline creation of an isolated practice match branched from a verified
//! human decision of a finished single-human match. Source storage is copied
//! read-only and never mutated; errors never expose cards, decks or seeds.
use super::{
    Action, CoreOperation, ReplayCursor, Worker, WorkerPhase, WorkerRecord, autopilot_command_id,
    observe_rules, strict_read, valid_match_id,
};
use crate::{
    file_lock::FileLock,
    lifecycle,
    policy::SeatMode,
    protocol::Counter,
    registry::{MAX_REGISTRY_FILE_BYTES, MatchRegistry},
    start::{MAX_START_BYTES, MatchStart},
    store::DurableRecord,
};
use mtg_contracts::{Catalog, canonical};
use mtg_core::{Answer, Decision, DecisionToken, Game, PlayerId, Reason, Shape, Viewer};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, ErrorKind},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Instant,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchRequest {
    pub version: u32,
    pub target_id: String,
    pub human_origin: String,
    pub cursor: Counter,
    pub decision_token: DecisionToken,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchOutput {
    pub version: u32,
    pub catalog_sha256: String,
    pub initial_boundary: u64,
}

const COPY: &str = ".source-copy";

/// Cleans up the temporary source copy unconditionally and removes all target
/// artifacts if branching fails before final commit.
struct TargetGuard {
    target_root: PathBuf,
    committed: bool,
}
impl Drop for TargetGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.target_root.join(COPY));
        if !self.committed {
            for file in [
                "binding.json",
                "config.json",
                "operator.json",
                "generation.json",
                "status.json",
                "wait.json",
                "owner.lock",
            ] {
                let _ = fs::remove_file(self.target_root.join(file));
            }
            let _ = fs::remove_dir_all(self.target_root.join("registry"));
            let _ = fs::remove_dir(&self.target_root);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Disposition {
    Pending,
    HumanDecision,
    HumanConcede,
    Ineligible,
}

struct Capture {
    source_id: String,
    target_cursor: u64,
    target_token: String,
    captured: Option<(Game, DecisionToken, Disposition)>,
    rejected: Option<&'static str>,
}

/// Real human decisions only: exclude payment steps and payment bookkeeping.
fn eligible_decision(decision: &Decision<Viewer>) -> bool {
    if decision.player != PlayerId(0) || matches!(decision.shape, Shape::Pay { .. }) {
        return false;
    }
    !matches!(
        decision.reason,
        Reason::Mana { .. }
            | Reason::SpendMana { .. }
            | Reason::ManaAbility { .. }
            | Reason::ManaColor { .. }
            | Reason::OrderCosts
    )
}

impl Capture {
    fn visit(&mut self, at: &ReplayCursor, next: &DurableRecord) -> Result<(), String> {
        if self.rejected.is_some() {
            return Ok(());
        }
        if self.captured.is_none()
            && matches!(at.host.phase, WorkerPhase::Waiting)
            && at.host.ready[0]
            && at.host.decisions[0].as_deref() == Some(self.target_token.as_str())
            && at.recent.view_cursor(0).is_some_and(|view_cursor| {
                view_cursor <= self.target_cursor && self.target_cursor <= at.host.viewer_cursors[0]
            })
        {
            let seen = observe_rules(&at.game, 0)?;
            let Some(decision) = seen.decision else {
                self.rejected = Some("no human decision at cursor");
                return Ok(());
            };
            if decision.player != PlayerId(0) || decision.id.0 != self.target_token {
                self.rejected = Some("decision token differs at cursor");
                return Ok(());
            }
            if !eligible_decision(&decision) {
                self.rejected = Some("payment decision is not eligible for practice");
                return Ok(());
            }
            if at.game.rule_boundary() == 0 {
                self.rejected = Some("decision is not at a playable boundary");
                return Ok(());
            }
            self.captured = Some((at.game.fork(), decision.id, Disposition::Pending));
        }

        let Some((_, token, disposition)) = &mut self.captured else {
            return Ok(());
        };
        if *disposition != Disposition::Pending {
            return Ok(());
        }
        let record: WorkerRecord = strict_read(&canonical(&next.record)?)?;
        match record.action {
            Action::Core {
                operation:
                    CoreOperation::Decision {
                        seat,
                        token: answered,
                        answer,
                    },
                command,
            } if seat == PlayerId(0) && answered == *token => {
                let Some(stamp) = command else {
                    *disposition = Disposition::Ineligible;
                    return Ok(());
                };
                let auto_id = autopilot_command_id(&self.source_id, 0, token)?;
                if stamp.command_id == auto_id
                    || matches!(answer, Answer::Pay { .. } | Answer::Back | Answer::Cancel)
                {
                    *disposition = Disposition::Ineligible;
                } else {
                    *disposition = Disposition::HumanDecision;
                }
            }
            Action::Core {
                operation: CoreOperation::Concede { seat: PlayerId(0) },
                ..
            } => {
                *disposition = Disposition::HumanConcede;
            }
            _ => {}
        }
        Ok(())
    }
}

/// Validates an existing private directory (`0700`, host-owned, no symlinks)
/// without creating or modifying it.
fn existing_private_dir(path: &Path) -> Result<(), String> {
    if path.as_os_str().is_empty()
        || path.components().any(|part| {
            matches!(
                part,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        })
    {
        return Err("invalid source directory".into());
    }
    let mut prefix = PathBuf::new();
    for part in path.components() {
        prefix.push(part.as_os_str());
        let meta = fs::symlink_metadata(&prefix).map_err(|_| "source directory unavailable")?;
        if meta.file_type().is_symlink() {
            return Err("symlink source directory".into());
        }
    }
    let meta = fs::symlink_metadata(path).map_err(|_| "source directory unavailable")?;
    let uid = fs::metadata("/proc/self")
        .map_err(|_| "process uid unavailable")?
        .uid();
    if meta.uid() != uid || !meta.is_dir() || meta.permissions().mode() & 0o777 != 0o700 {
        return Err("source directory must be private".into());
    }
    Ok(())
}

fn read_private_bounded(path: &Path, limit: u64) -> Result<String, String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "private file unavailable")?;
    let uid = fs::metadata("/proc/self")
        .map_err(|_| "process uid unavailable")?
        .uid();
    if !meta.is_file()
        || meta.uid() != uid
        || meta.permissions().mode() & 0o777 != 0o600
        || meta.len() > limit
    {
        return Err("invalid private file".into());
    }
    fs::read_to_string(path).map_err(|_| "private file unreadable".into())
}

fn copy_private_file(from: &Path, to: &Path) -> io::Result<()> {
    let mut src = File::open(from)?;
    let mut dst = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(to)?;
    io::copy(&mut src, &mut dst)?;
    dst.sync_all()?;
    Ok(())
}

/// Copies the source worker files into `to` with private `0600` modes.
fn copy_source_worker(saved: &Path, to: &Path) -> Result<(), String> {
    DirBuilder::new()
        .mode(0o700)
        .create(to)
        .map_err(|_| "could not prepare branch workspace")?;
    for name in [
        "bootstrap.json",
        "checkpoint0.json",
        "match.sqlite3",
        "match.sqlite3-wal",
    ] {
        let from = saved.join("worker").join(name);
        match copy_private_file(&from, &to.join(name)) {
            Err(error) if error.kind() == ErrorKind::NotFound && name.ends_with("-wal") => {}
            Ok(()) => {}
            Err(_) => return Err("source match files could not be copied".into()),
        }
    }
    Ok(())
}

/// Branches a new isolated practice match in `target_root` from a verified
/// recorded seat-0 decision in the finished single-human match at `source_root`.
pub fn branch(
    source_root: &Path,
    target_root: &Path,
    request: BranchRequest,
) -> Result<BranchOutput, String> {
    if request.version != 1
        || request.target_id.len() != 32
        || !valid_match_id(&request.target_id)
        || request.cursor.get() == 0
        || request.decision_token.0.is_empty()
        || request.decision_token.0.len() > 128
    {
        return Err("invalid branch request".into());
    }
    lifecycle::valid_human_origin(&request.human_origin)?;

    // A practice game always lives alongside its source. Acquire a new
    // directory exclusively before the cleanup guard can own any files.
    existing_private_dir(source_root)?;
    if target_root.parent() != source_root.parent()
        || target_root.file_name() != Some(request.target_id.as_ref())
    {
        return Err("invalid target directory".into());
    }
    DirBuilder::new()
        .mode(0o700)
        .create(target_root)
        .map_err(|_| "target directory already exists or cannot be created")?;
    let mut guard = TargetGuard {
        target_root: target_root.to_path_buf(),
        committed: false,
    };

    lifecycle::private_dir(target_root)?;
    let target_lock_file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(target_root.join("owner.lock"))
        .map_err(|_| "target lock unavailable")?;
    let _target_lock =
        FileLock::try_lock(target_lock_file).map_err(|_| "target directory already owned")?;
    // Lock source strictly read-only, validate identity, copy durable files,
    // and release source locks before replay. Source is never mutated.
    let open_lock = |directory: &Path| {
        let file =
            File::open(directory.join("owner.lock")).map_err(|_| "source match unavailable")?;
        FileLock::try_lock(file).map_err(|_| "source match is still open")
    };
    let source_lock = open_lock(source_root)?;
    let source_binding: lifecycle::Binding = lifecycle::read(&source_root.join("binding.json"))
        .map_err(|_| "source binding unreadable")?;
    if source_binding.version != 1
        || source_binding.engine_build_id != crate::ENGINE_BUILD.id
        || source_binding.server_build_id != *crate::SERVER_BUILD_ID
        || !valid_match_id(&source_binding.id)
        || source_root.file_name() != Some(source_binding.id.as_ref())
        || source_binding.id == request.target_id
    {
        return Err("source match identity mismatch".into());
    }
    let seats = source_binding.start.seats()?;
    if seats[0] != SeatMode::Person || seats[1..].contains(&SeatMode::Person) {
        return Err("only single-human matches can branch to practice".into());
    }
    let target_binding = lifecycle::Binding {
        version: 1,
        generation: 0,
        id: request.target_id.clone(),
        human_origin: request.human_origin,
        ..source_binding.clone()
    };
    let proposed = lifecycle::check(&target_binding)?;

    let saved = source_root
        .join("registry/matches")
        .join(&source_binding.id);
    let worker_lock = open_lock(&saved.join("worker"))?;
    if Worker::initial_boundary_of(&saved.join("worker"))? != 0 {
        return Err("cannot branch from a practice match".into());
    }
    let catalog_text = read_private_bounded(&saved.join("catalog.json"), MAX_REGISTRY_FILE_BYTES)?;
    let config_text = read_private_bounded(&saved.join("config.json"), MAX_START_BYTES as u64)?;
    let catalog = Catalog::read(&catalog_text)?;
    let config: MatchStart =
        strict_read(&config_text).map_err(|_| "source match config unreadable")?;
    if !config.same_but_seed(&proposed, target_binding.start.drawn()) {
        return Err("source match config differs from binding".into());
    }

    let copy = target_root.join(COPY);
    copy_source_worker(&saved, &copy)?;
    drop((worker_lock, source_lock));

    // Full durable replay of the copied source match, capturing the exact Game
    // at the verified decision boundary while proving all prefix/suffix hashes
    // and terminal completion.
    let mut capture = Capture {
        source_id: source_binding.id.clone(),
        target_cursor: request.cursor.get(),
        target_token: request.decision_token.0,
        captured: None,
        rejected: None,
    };
    let worker = {
        let mut visit = |at: &ReplayCursor, next: &DurableRecord| capture.visit(at, next);
        Worker::replay(
            &copy,
            catalog.clone(),
            &source_binding.id,
            Instant::now(),
            None,
            Some(&mut visit),
        )?
    };
    if !matches!(worker.host_state().phase, WorkerPhase::Finished { .. }) {
        return Err("source match is not finished".into());
    }
    drop(worker);
    if let Some(reason) = capture.rejected {
        return Err(reason.into());
    }
    let Some((game, _, disposition)) = capture.captured else {
        return Err("recorded decision was not found at cursor".into());
    };
    if !matches!(
        disposition,
        Disposition::HumanDecision | Disposition::HumanConcede
    ) {
        return Err("decision is not an eligible human choice".into());
    }

    let initial_boundary = game.rule_boundary();
    lifecycle::create(
        &target_root.join("binding.json"),
        canonical(&target_binding)?.as_bytes(),
    )?;
    lifecycle::create(
        &target_root.join("config.json"),
        canonical(&config)?.as_bytes(),
    )?;
    let mut registry = MatchRegistry::open(&target_root.join("registry"))?;
    let target_id = request.target_id;
    let worker_id = target_id.clone();
    let item = registry.create_branched(
        &target_id,
        &catalog,
        &config,
        &target_root.join("operator.json"),
        move |dir, cat, cfg| {
            let worker = Worker::create_branched(
                dir,
                cat.clone(),
                cfg.clone(),
                &worker_id,
                game,
                Instant::now(),
            )?;
            drop(worker);
            Ok(())
        },
    )?;
    guard.committed = true;
    Ok(BranchOutput {
        version: 1,
        catalog_sha256: item.metadata.catalog_sha256,
        initial_boundary,
    })
}
