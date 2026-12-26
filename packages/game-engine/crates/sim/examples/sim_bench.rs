//! Repeatable headless 4-player Commander throughput benchmark.
//!
//! Reports games/sec, actions/sec, rule steps/sec, and (with `--probe-enum`)
//! uncached time per legal-action enumeration and per state transition.
use mtg_contracts::Catalog;
use mtg_core::{
    Advance, Budget, DynamicPodTemplate, Game, MatchConfig, MatchProfile, PlayerId, Prepared,
    PublicViewCache, QueryValue, TraceMode,
};
use mtg_sim::{
    SIM_BUILD,
    play::{DECISION_LIMIT, TURN_LIMIT, WORK_LIMIT, complete, observe_cached, seed_for},
    pods::{QUANTUM, bulk_input},
    policy::{Policy, Strategy},
};
use std::{
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

#[derive(Clone, Copy)]
enum Source<'a> {
    Embedded(&'a MatchProfile),
    Dynamic(&'a DynamicPodTemplate<'a>),
}

impl<'a> Source<'a> {
    fn catalog(self) -> &'a Catalog {
        match self {
            Self::Embedded(profile) => profile.catalog(),
            Self::Dynamic(template) => template.catalog().catalog(),
        }
    }

    fn seating(self) -> mtg_core::Seating {
        match self {
            Self::Embedded(profile) => profile.decks.seating(),
            Self::Dynamic(template) => template.seating(),
        }
    }

    fn prepare(self, seed_index: u32) -> Result<Prepared, String> {
        let seed = seed_for("bench-pods-v1", seed_index);
        let starting = self.seating().nth(seed_index as usize);
        match self {
            Self::Embedded(profile) => {
                let config = MatchConfig::for_profile(&profile.name, seed, starting)
                    .map_err(|e| e.to_string())?;
                Prepared::admit_pod(profile.catalog().clone(), config).map_err(|e| e.to_string())
            }
            Self::Dynamic(template) => template
                .prepare(starting, seed, 0)
                .map(|pod| pod.prepared)
                .map_err(|e| e.to_string()),
        }
    }
}

#[derive(Default)]
struct GameStats {
    completed: bool,
    faulted: bool,
    winner: Option<PlayerId>,
    turns: u64,
    decisions: usize,
    rule_steps: u64,
    admit_ns: u128,
    rules_ns: u128,
    observe_ns: u128,
    policy_ns: u128,
    validate_ns: u128,
    submit_ns: u128,
    enum_calls: usize,
    enum_ns: u128,
    priority_enum_calls: usize,
    priority_enum_ns: u128,
    state_sha256: Option<String>,
    journal_sha256: Option<String>,
    views_sha256: Option<mtg_core::Seats<String>>,
}

fn timed<T>(acc: &mut u128, f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let out = f();
    *acc += start.elapsed().as_nanos();
    out
}

fn run_game(
    source: Source<'_>,
    seed_index: u32,
    probe_enum: bool,
    keep_game: bool,
) -> Result<(GameStats, Option<Game>), String> {
    let mut stats = GameStats::default();
    let prepared = timed(&mut stats.admit_ns, || source.prepare(seed_index))?;
    let mut game = Game::with_trace(prepared, TraceMode::Off);
    let mut strategy = Strategy::new(source.catalog(), Policy::Develop);
    let mut view_cache = PublicViewCache::default();
    let mut work = 0usize;
    let mut query_calls = 0usize;
    loop {
        if work >= WORK_LIMIT {
            break;
        }
        work += 1;
        let next = timed(&mut stats.rules_ns, || game.advance(Budget::new(QUANTUM)));
        let request = match next {
            Advance::Suspended { .. } => continue,
            Advance::Finished { winner } => {
                stats.completed = true;
                stats.winner = Some(winner);
                break;
            }
            Advance::Draw => {
                stats.completed = true;
                break;
            }
            Advance::Fault(fault) => {
                eprintln!("fault: {fault:?}");
                stats.faulted = true;
                break;
            }
            Advance::AwaitingDecision(req) => req,
        };
        if stats.decisions >= DECISION_LIMIT || game.turn().number > TURN_LIMIT {
            break;
        }
        let player = request.player;
        if probe_enum {
            // `fork()` drops `priority_cache` so `decision_for` measures full
            // uncached legal-action enumeration at this exact boundary.
            let cold = game.fork();
            let is_priority = matches!(request.reason, mtg_core::Reason::Priority);
            let start = Instant::now();
            let _ = cold.decision_for(player)?;
            let dt = start.elapsed().as_nanos();
            stats.enum_calls += 1;
            stats.enum_ns += dt;
            if is_priority {
                stats.priority_enum_calls += 1;
                stats.priority_enum_ns += dt;
            }
        }
        let obs = timed(&mut stats.observe_ns, || {
            observe_cached(
                &game,
                player,
                QUANTUM,
                &mut work,
                &mut query_calls,
                &mut view_cache,
            )
        })?;
        let response = timed(&mut stats.policy_ns, || {
            strategy.choose_with_game(&obs, &game)
        })?;
        let token = obs
            .decision
            .as_ref()
            .ok_or("missing decision token")?
            .id
            .clone();
        let checked = timed(&mut stats.validate_ns, || {
            complete(
                &game,
                || game.check_player_response(player, token, response, Budget::new(QUANTUM)),
                QUANTUM,
                &mut work,
                &mut query_calls,
            )
        })?;
        let QueryValue::Validated(receipt) = checked else {
            return Err("unexpected validation query result".into());
        };
        timed(&mut stats.submit_ns, || game.submit(receipt))?;
        stats.decisions += 1;
    }
    stats.turns = game.turn().number;
    stats.rule_steps = game.rule_boundary();
    Ok((stats, keep_game.then_some(game)))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let build = *SIM_BUILD;
    mtg_sim::install_catalog_provider();
    mtg_core::install_build_identity(build)?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut bulk: Option<String> = None;
    let mut manifest_sha: Option<String> = None;
    let mut pod_decks: Option<String> = None;
    let mut profile_name: Option<String> = None;
    let mut games: usize = 8;
    let mut threads: usize = 1;
    let mut seed_start: u32 = 0;
    let mut probe_enum = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--bulk-artifact" => {
                bulk = Some(args[i + 1].clone());
                i += 2;
            }
            "--manifest-sha" => {
                manifest_sha = Some(args[i + 1].clone());
                i += 2;
            }
            "--pod-decks" => {
                pod_decks = Some(args[i + 1].clone());
                i += 2;
            }
            "--games" => {
                games = args[i + 1].parse()?;
                i += 2;
            }
            "--threads" => {
                threads = args[i + 1].parse()?;
                i += 2;
            }
            "--seed-start" => {
                seed_start = args[i + 1].parse()?;
                i += 2;
            }
            "--probe-enum" => {
                probe_enum = true;
                i += 1;
            }
            other if !other.starts_with("--") && profile_name.is_none() => {
                profile_name = Some(other.to_string());
                i += 1;
            }
            other => return Err(format!("unknown arg: {other}").into()),
        }
    }

    let artifact;
    let template;
    let source = if let Some(dir) = bulk {
        let pin = manifest_sha.ok_or("missing --manifest-sha")?;
        let decks_path = pod_decks.ok_or("missing --pod-decks")?;
        let pod = bulk_input::read_pod_decks(Path::new(&decks_path))?;
        artifact = bulk_input::load(build, Path::new(&dir), &pin)?;
        template = DynamicPodTemplate::admit(&artifact, pod.format, &pod.decks)
            .map_err(|e| format!("{e:?}"))?;
        Source::Dynamic(&template)
    } else {
        let name = profile_name
            .as_deref()
            .unwrap_or("commander-foundations-v1");
        let profile = mtg_core::match_profile(name).ok_or("unknown profile")?;
        Source::Embedded(profile)
    };

    let workers = threads.min(games).max(1);
    let next = AtomicUsize::new(0);
    let wall_start = Instant::now();
    let mut rows: Vec<(usize, GameStats, Option<Game>)> = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            let next = &next;
            handles.push(scope.spawn(move || {
                let mut local = Vec::new();
                loop {
                    let idx = next.fetch_add(1, Ordering::Relaxed);
                    if idx >= games {
                        break;
                    }
                    let (stats, kept) = run_game(source, seed_start + idx as u32, false, idx == 0)?;
                    local.push((idx, stats, kept));
                }
                Ok::<_, String>(local)
            }));
        }
        let mut all = Vec::with_capacity(games);
        for handle in handles {
            all.extend(handle.join().map_err(|_| "worker panicked")??);
        }
        Ok::<_, String>(all)
    })?;
    let wall_ns = wall_start.elapsed().as_nanos();
    rows.sort_unstable_by_key(|(idx, _, _)| *idx);
    if let Some((_, stats, Some(game))) = rows.first_mut() {
        stats.state_sha256 = Some(game.state_digest()?);
        stats.journal_sha256 = Some(mtg_contracts::digest(&game.replay_journal())?);
        if !stats.faulted {
            stats.views_sha256 = Some(game.view_history_sha256()?);
        }
    }

    let completed = rows.iter().filter(|(_, r, _)| r.completed).count();
    let decisions: usize = rows.iter().map(|(_, r, _)| r.decisions).sum();
    let rule_steps: u64 = rows.iter().map(|(_, r, _)| r.rule_steps).sum();
    let turns: u64 = rows.iter().map(|(_, r, _)| r.turns).sum();
    let admit_ns: u128 = rows.iter().map(|(_, r, _)| r.admit_ns).sum();
    let rules_ns: u128 = rows.iter().map(|(_, r, _)| r.rules_ns).sum();
    let observe_ns: u128 = rows.iter().map(|(_, r, _)| r.observe_ns).sum();
    let policy_ns: u128 = rows.iter().map(|(_, r, _)| r.policy_ns).sum();
    let validate_ns: u128 = rows.iter().map(|(_, r, _)| r.validate_ns).sum();
    let submit_ns: u128 = rows.iter().map(|(_, r, _)| r.submit_ns).sum();
    let wall_s = wall_ns as f64 / 1e9;

    let mut report = serde_json::json!({
        "games": games,
        "completed": completed,
        "threads": workers,
        "seed_start": seed_start,
        "turns": turns,
        "decisions": decisions,
        "rule_steps": rule_steps,
        "wall_s": wall_s,
        "games_per_sec": games as f64 / wall_s,
        "actions_per_sec": decisions as f64 / wall_s,
        "rule_steps_per_sec": rule_steps as f64 / wall_s,
        "us_per_advance_step_incl_enum": (rules_ns as f64 / rule_steps.max(1) as f64) / 1e3,
        "us_per_observe": (observe_ns as f64 / decisions.max(1) as f64) / 1e3,
        "us_per_policy": (policy_ns as f64 / decisions.max(1) as f64) / 1e3,
        "us_per_validate": (validate_ns as f64 / decisions.max(1) as f64) / 1e3,
        "us_per_submit": (submit_ns as f64 / decisions.max(1) as f64) / 1e3,
        "phase_ms": {
            "admit": admit_ns as f64 / 1e6,
            "rules": rules_ns as f64 / 1e6,
            "observe": observe_ns as f64 / 1e6,
            "policy": policy_ns as f64 / 1e6,
            "validate": validate_ns as f64 / 1e6,
            "submit": submit_ns as f64 / 1e6,
        },
        "seed0": {
            "winner": rows[0].1.winner,
            "turns": rows[0].1.turns,
            "decisions": rows[0].1.decisions,
            "rule_steps": rows[0].1.rule_steps,
            "state_sha256": rows[0].1.state_sha256,
            "journal_sha256": rows[0].1.journal_sha256,
            "views_sha256": rows[0].1.views_sha256,
        }
    });

    if probe_enum {
        let probe_games = games.min(4);
        let mut enum_calls = 0usize;
        let mut enum_ns = 0u128;
        let mut prio_calls = 0usize;
        let mut prio_ns = 0u128;
        let mut probe_rules_ns = 0u128;
        let mut probe_steps = 0u64;
        for idx in 0..probe_games {
            let (s, _) = run_game(source, seed_start + idx as u32, true, false)?;
            enum_calls += s.enum_calls;
            enum_ns += s.enum_ns;
            prio_calls += s.priority_enum_calls;
            prio_ns += s.priority_enum_ns;
            probe_rules_ns += s.rules_ns;
            probe_steps += s.rule_steps;
        }
        let transition_ns = probe_rules_ns.saturating_sub(enum_ns);
        report["probe"] = serde_json::json!({
            "games": probe_games,
            "enum_calls": enum_calls,
            "priority_enum_calls": prio_calls,
            "us_per_legal_action_enum": (enum_ns as f64 / enum_calls.max(1) as f64) / 1e3,
            "us_per_priority_enum": (prio_ns as f64 / prio_calls.max(1) as f64) / 1e3,
            "us_per_state_transition": (transition_ns as f64 / probe_steps.max(1) as f64) / 1e3,
            "enum_share_of_rules_pct": 100.0 * enum_ns as f64 / probe_rules_ns.max(1) as f64,
        });
    }

    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
