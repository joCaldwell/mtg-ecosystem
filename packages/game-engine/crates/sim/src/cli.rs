use crate::{play, pod_cli, policy::Policy};
use mtg_contracts::{canonical, strict_read};
use mtg_core::PlayerId;
use std::{fs, path::Path, time::Instant};

const USAGE: &str = "usage: mtg-sim COMMAND
  catalog SUBCOMMAND [ARGS...]  (delegates to mtg-catalog; run `mtg-catalog --help`)
  schema
  deck-inspect --artifact DIR --manifest-sha SHA --decks JSON
  pod-match --bulk-artifact DIR --manifest-sha SHA --pod-decks JSON COMMAND
  match-game PROFILE INDEX --journal-dir ABSOLUTE_DIR
  match-replay PROFILE EVIDENCE
  match-replay-live PROFILE JOURNAL
  bench-pair --help
  bench-pods (PROFILE | --bulk-artifact DIR --manifest-sha SHA --pod-decks JSON) [OPTIONS]";

pub(crate) fn recorded_game<C: serde::Serialize>(
    directory: &Path,
    run: impl FnOnce(
        &mut dyn FnMut(&serde_json::Value) -> Result<(), String>,
    ) -> Result<play::Evidence<C>, String>,
) -> Result<(), String> {
    let start = Instant::now();
    let mut journal: Option<LiveJournal> = None;
    let mut evidence = run(&mut |record| match &mut journal {
        Some(journal) => journal.append(record),
        None => {
            journal = Some(LiveJournal::new(directory, record)?);
            Ok(())
        }
    })?;
    journal
        .ok_or("missing live journal")?
        .file
        .sync_data()
        .map_err(|e| e.to_string())?;
    evidence.elapsed_millis = start.elapsed().as_millis();
    println!("{}", canonical(&evidence)?);
    Ok(())
}

struct LiveJournal {
    file: fs::File,
}

impl LiveJournal {
    /// Live journals are the only record of an interrupted match. The caller
    /// names their directory explicitly; nothing defaults into a checkout.
    fn new(parent: &Path, header: &serde_json::Value) -> Result<Self, String> {
        if !parent.is_absolute() {
            return Err("live journal directory must be an absolute path".into());
        }
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        for index in 0..1000 {
            let path = parent.join(format!("run-{}-{index}.jsonl", std::process::id()));
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => {
                    let mut out = Self { file };
                    out.append(header)?;
                    eprintln!("streaming accepted inputs to {}", path.display());
                    return Ok(out);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("no fresh live journal path".into())
    }

    fn append(&mut self, value: &serde_json::Value) -> Result<(), String> {
        use std::io::Write;
        let mut line = serde_json::to_vec(value).map_err(|e| e.to_string())?;
        line.push(b'\n');
        self.file.write_all(&line).map_err(|e| e.to_string())
    }
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let build = *crate::SIM_BUILD;
    crate::install_catalog_provider();
    mtg_core::install_build_identity(build)?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("catalog") => mtg_catalog::run(Some(build.id), &args[1..])?,
        Some("schema") if args.len() == 1 => println!(
            "{}",
            serde_json::to_string_pretty(&mtg_contracts::catalog_schema())?
        ),
        Some("deck-inspect") => pod_cli::inspect(build, &args)?,
        Some("pod-match") => pod_cli::match_command(build, &args[1..])?,
        Some("bench-pair") => pod_cli::pair(build, &args[1..])?,
        Some("bench-pods") => pod_cli::bench(build, &args[1..])?,
        Some("match-game") if args.len() == 5 && args[3] == "--journal-dir" => {
            let index: u32 = args[2].parse()?;
            let mut config = mtg_core::MatchConfig::for_profile(
                &args[1],
                play::seed_for(&args[1], index),
                PlayerId(0),
            )?;
            config.starting_player = config.decks.seating().nth(index as usize);
            let mulligans = crate::pod_cli::planned_mulligans(config.decks.seating(), index);
            let profile = mtg_core::match_profile(&args[1]).ok_or("unknown match profile")?;
            recorded_game(Path::new(&args[4]), |record| {
                play::run(
                    build,
                    profile.catalog(),
                    config,
                    Policy::Develop,
                    mulligans,
                    1024,
                    None,
                    record,
                )
            })?;
        }
        Some("match-replay") if args.len() == 3 => {
            let profile = mtg_core::match_profile(&args[1]).ok_or("unknown match profile")?;
            let e: play::Evidence = strict_read(&fs::read_to_string(&args[2])?)?;
            if e.config.profile != args[1] {
                return Err("replay profile mismatch".into());
            }
            let mut report = play::verify(profile.catalog(), &e)?.report(&e.final_state_sha256);
            report["profile"] = args[1].clone().into();
            println!("{}", canonical(&report)?);
        }
        Some("match-replay-live") if args.len() == 3 => {
            println!(
                "{}",
                canonical(&play::replay_live(
                    build,
                    &args[1],
                    mtg_core::match_profile(&args[1])
                        .ok_or("unknown match profile")?
                        .catalog(),
                    std::io::BufReader::new(fs::File::open(&args[2])?)
                )?)?
            );
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}
