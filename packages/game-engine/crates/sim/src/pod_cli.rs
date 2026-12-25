use crate::{
    play,
    pods::{Options, PodSource, USAGE, bulk_input, run},
    policy::Policy,
};
use mtg_contracts::{canonical, strict_read};
use mtg_core::{
    BuildIdentity, DynamicAdmissionIdentity, DynamicMatchConfig, DynamicPodTemplate, PlayerId,
    Seating, Seats,
};
use serde::{Deserialize, Serialize};
use std::{fs::File, io::BufReader, path::Path, time::Instant};

#[cfg(test)]
mod tests;

fn bulk_args<'a>(
    args: &'a [String],
    usage: &str,
) -> Result<(&'a Path, &'a str, &'a Path, &'a [String]), String> {
    match args {
        [
            artifact,
            directory,
            manifest_flag,
            pin,
            decks_flag,
            decks,
            rest @ ..,
        ] if artifact == "--bulk-artifact"
            && manifest_flag == "--manifest-sha"
            && decks_flag == "--pod-decks" =>
        {
            Ok((Path::new(directory), pin, Path::new(decks), rest))
        }
        _ => Err(usage.into()),
    }
}

pub fn bench(build: BuildIdentity, args: &[String]) -> Result<(), String> {
    if args == ["--help"] {
        println!("{USAGE}");
        return Ok(());
    }
    let (report, verified) = if args.first().is_some_and(|arg| arg == "--bulk-artifact") {
        let (directory, pin, decks_path, options) = bulk_args(args, USAGE)?;
        let options = Options::parse(options)?;
        options.ensure_new_analytics_out()?;
        let pod = bulk_input::read_pod_decks(decks_path)?;
        let start = Instant::now();
        let artifact = bulk_input::load(build, directory, pin)?;
        let load_ns = start.elapsed().as_nanos();
        let start = Instant::now();
        let template = DynamicPodTemplate::admit(&artifact, pod.format, &pod.decks)
            .map_err(|error| serde_json::to_string(&error).unwrap_or_else(|_| error.to_string()))?;
        let projection_ns = start.elapsed().as_nanos();
        let source = PodSource::Dynamic(&template);
        let (mut report, verified) = run(build, source, &options)?;
        report["bulk"] = serde_json::json!({
            "manifest_sha256": artifact.manifest_sha256(),
            "catalog_sha256": artifact.catalog().digest(),
            "policy_sha256": template.policy_digest(),
            "load_ns": load_ns,
            "projection_ns": projection_ns,
        });
        (report, verified)
    } else {
        let name = args.first().ok_or(USAGE)?;
        let options = Options::parse(&args[1..])?;
        options.ensure_new_analytics_out()?;
        let profile =
            mtg_core::match_profile(name).ok_or_else(|| format!("unknown match profile {name}"))?;
        run(build, PodSource::Embedded(profile), &options)?
    };
    publish(report, verified)
}

const MATCH_USAGE: &str = "mtg-sim pod-match --bulk-artifact DIR --manifest-sha SHA --pod-decks JSON
  admit SEED_DOMAIN | game SEED_DOMAIN INDEX --journal-dir ABSOLUTE_DIR | replay EVIDENCE | replay-live JOURNAL";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PodMatchConfig {
    pod: DynamicMatchConfig,
    admission: DynamicAdmissionIdentity,
}

impl PodMatchConfig {
    fn prepare(&self, template: &DynamicPodTemplate<'_>) -> Result<mtg_core::Prepared, String> {
        let pod = template
            .prepare(self.pod.starting_player, self.pod.seed, 0)
            .map_err(|e| e.to_string())?;
        if pod.normalized_config() != &self.pod || pod.identity != self.admission {
            return Err("pod replay admission differs from staged inputs".into());
        }
        Ok(pod.prepared)
    }
}

/// How many hands each seat of recorded game `index` throws back: none to two.
pub(crate) fn planned_mulligans(seating: Seating, index: u32) -> Seats<u8> {
    seating.seats(|seat| ((index as usize + usize::from(seat.0)) % 3) as u8)
}

pub fn match_command(build: BuildIdentity, args: &[String]) -> Result<(), String> {
    if args == ["--help"] {
        println!("{MATCH_USAGE}");
        return Ok(());
    }
    let (directory, pin, decks_path, command) = bulk_args(args, MATCH_USAGE)?;
    let pod = bulk_input::read_pod_decks(decks_path)?;
    let artifact = bulk_input::load(build, directory, pin)?;
    let template = DynamicPodTemplate::admit(&artifact, pod.format, &pod.decks)
        .map_err(|error| serde_json::to_string(&error).unwrap_or_else(|_| error.to_string()))?;
    match command {
        [mode, domain] if mode == "admit" => {
            let pod = template
                .prepare(PlayerId(0), play::seed_for(domain, 0), 0)
                .map_err(|e| e.to_string())?;
            println!("{}", canonical(&pod.identity)?);
        }
        [mode, domain, index, journal_flag, journal_dir]
            if mode == "game" && journal_flag == "--journal-dir" =>
        {
            let index: u32 = index.parse().map_err(|_| "expected a u32 seed index")?;
            let seating = template.seating();
            let starting_player = seating.nth(index as usize);
            let pod = template
                .prepare(starting_player, play::seed_for(domain, index), 0)
                .map_err(|e| e.to_string())?;
            let config = PodMatchConfig {
                pod: pod.normalized_config().clone(),
                admission: pod.identity,
            };
            crate::cli::recorded_game(Path::new(journal_dir), |record| {
                play::run_prepared(
                    build,
                    template.catalog().catalog(),
                    pod.prepared,
                    config,
                    starting_player,
                    index == 0,
                    Policy::Develop,
                    planned_mulligans(seating, index),
                    1024,
                    None,
                    record,
                )
            })?;
        }
        [mode, evidence] if mode == "replay" => {
            let text = std::fs::read_to_string(evidence).map_err(|e| e.to_string())?;
            let evidence: play::Evidence<PodMatchConfig> = strict_read(&text)?;
            let prepared = evidence.config.prepare(&template)?;
            let verified = play::verify_prepared(prepared, &evidence)?;
            println!(
                "{}",
                canonical(&verified.report(&evidence.final_state_sha256))?
            );
        }
        [mode, journal] if mode == "replay-live" => {
            let reader = BufReader::new(File::open(journal).map_err(|e| e.to_string())?);
            let report = play::replay_live_admitted(build, reader, |config: PodMatchConfig| {
                config.prepare(&template)
            })?;
            println!("{}", canonical(&report)?);
        }
        _ => return Err(MATCH_USAGE.into()),
    }
    Ok(())
}

fn publish(report: serde_json::Value, verified: bool) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?
    );
    if !verified {
        return Err("bench-pods sampled replay verification failed".into());
    }
    Ok(())
}

pub fn inspect(build: BuildIdentity, args: &[String]) -> Result<(), String> {
    let [command, flag1, directory, flag2, pin, flag3, file] = args else {
        return Err("usage: deck-inspect --artifact DIR --manifest-sha SHA --decks JSON".into());
    };
    if command != "deck-inspect"
        || flag1 != "--artifact"
        || flag2 != "--manifest-sha"
        || flag3 != "--decks"
    {
        return Err("invalid bulk artifact command flags".into());
    }
    let run = || -> Result<(), String> {
        let start = Instant::now();
        let artifact = bulk_input::load(build, Path::new(directory), pin)?;
        let load_micros = start.elapsed().as_micros();
        let start = Instant::now();
        let report = bulk_input::inspect_snapshot(&artifact, Path::new(file))?;
        let batch_inspection_micros = start.elapsed().as_micros();
        println!("{}", canonical(&report)?);
        eprintln!(
            "{}",
            serde_json::json!({
                "catalog_loads": 1, "load_micros": load_micros,
                "batch_inspection_micros": batch_inspection_micros,
                "decks": report.decks.len(),
            })
        );
        Ok(())
    };
    if let Err(detail) = run() {
        println!(
            "{}",
            serde_json::json!({"format_version":2,"status":"unavailable","detail":detail})
        );
        return Err(detail);
    }
    Ok(())
}

pub fn pair(build: BuildIdentity, args: &[String]) -> Result<(), String> {
    const HELP: &str = "mtg-sim bench-pair --bulk-artifact DIR --manifest-sha SHA --pod-decks A.json --swap SLOT:REMOVE:ADD [--swap ...] --blocks N [--seed-start S] [--threads T] [--decision-limit D] --out NEW_DIR";
    if args == ["--help"] {
        println!("{HELP}");
        return Ok(());
    }
    let mut options = std::collections::BTreeMap::new();
    let mut swaps = Vec::new();
    for chunk in args.chunks(2) {
        let [flag, value] = chunk else {
            return Err(HELP.into());
        };
        match flag.as_str() {
            "--swap" => {
                let parts: Vec<_> = value.split(':').collect();
                let [slot, remove, add] = parts.as_slice() else {
                    return Err(HELP.into());
                };
                swaps.push((slot.parse::<usize>().map_err(|_| HELP)?, *remove, *add));
            }
            "--bulk-artifact" | "--manifest-sha" | "--pod-decks" | "--blocks" | "--out"
            | "--threads" | "--decision-limit" | "--seed-start"
                if options.insert(flag.as_str(), value.as_str()).is_none() => {}
            _ => return Err(HELP.into()),
        }
    }
    let get = |key: &str| options.get(key).copied().ok_or(HELP);
    let focal = swaps.first().ok_or(HELP)?.0;
    if swaps.iter().any(|s| s.0 != focal) {
        return Err("all substitutions must share one deck slot".into());
    }
    let pin = get("--manifest-sha")?;
    let artifact = bulk_input::load(build, Path::new(get("--bulk-artifact")?), pin)?;
    let pod = bulk_input::read_pod_decks(Path::new(get("--pod-decks")?))?;
    let base =
        DynamicPodTemplate::admit(&artifact, pod.format, &pod.decks).map_err(|e| e.to_string())?;
    let replacements: Vec<_> = swaps
        .into_iter()
        .map(|(_, remove, add)| (remove, add))
        .collect();
    let number = |s: &str| {
        s.parse::<usize>()
            .map_err(|_| format!("invalid unsigned number {s}"))
    };
    let threads = options
        .get("--threads")
        .map(|s| number(s))
        .transpose()?
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get().min(32)));
    let report = crate::paired::run(
        build,
        &base,
        focal,
        &replacements,
        number(get("--blocks")?)?,
        get("--seed-start")
            .unwrap_or("0")
            .parse()
            .map_err(|_| HELP)?,
        threads,
        number(get("--decision-limit").unwrap_or("100000"))?,
        Path::new(get("--out")?),
    )?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
    );
    Ok(())
}
