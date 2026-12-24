//! A saved match as test material: a board and every answer in words. Both show
//! all four hands, libraries and decks, so only one person's match is read, the
//! output is private, and no error here names a card, deck, seed or match.
use super::{Action, CoreOperation, ReplayCursor, Worker, WorkerRecord, observe_rules};
use super::{HostState, private_file, strict_read, valid_match_id};
use crate::{file_lock::FileLock, lifecycle, policy::SeatMode, store::DurableRecord};
use mtg_contracts::{Catalog, canonical};
use mtg_core::{Answer, BoardExport, Game, PayAnswer, PlayerId, Shape, VisibleObject};
use serde_json::{Value, json};
use std::{
    fs::{self, DirBuilder, File},
    io::{self, ErrorKind},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    time::Instant,
};

/// The output folder, whose `COPY` of the match goes on every way out, a panic
/// included, and which goes too if nothing was written.
struct Output(PathBuf);
const COPY: &str = ".match";
impl Drop for Output {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.0.join(COPY));
        let _ = fs::remove_dir(&self.0);
    }
}

/// Writes `board.json` and `answers.txt` of the match in `game` to the new
/// folder `out`, and returns their counts. The board is the last one before
/// answer `before`.
pub fn case(game: &Path, out: &Path, before: usize) -> Result<String, String> {
    let out = new_folder(game, out)?;
    let lock = |directory: &Path| {
        let file = File::open(directory.join("owner.lock")).map_err(|_| "no saved game here")?;
        FileLock::try_lock(file).map_err(|_| "the game is still open")
    };
    let game_lock = lock(game)?;
    let id = one_persons_match(&game.join("binding.json"))?;
    let saved = game.join("registry/matches").join(&id);
    let worker_lock = lock(&saved.join("worker"))?;
    let made = DirBuilder::new().mode(0o700).create(&out);
    made.map_err(|_| "the output folder must be new, in a folder you can write to")?;
    let out = Output(out);
    remove_on_signal(out.0.clone()).map_err(|_| "signals could not be handled")?;
    let copy = out.0.join(COPY);
    let catalog = copy_match(&saved, &copy).map_err(|_| "the match could not be copied")?;
    drop((worker_lock, game_lock));

    let write = |name, body: &str| {
        private_file(&out.0, name, body.as_bytes()).map_err(|_| "an output file was not written")
    };
    let mut told = Told::default();
    let counts = match told.replay(&copy, &catalog, &id, before) {
        Ok((count, None)) => Ok(format!("{count} answers; no board")),
        Ok((count, Some((at, board)))) => {
            let body = canonical(&board).map_err(|_| "the board was not written")?;
            write("board.json", &body)?;
            told.lines.insert(at, "---- board.json is here ----".into());
            let (at, dropped) = (at + 1, board.dropped.len());
            let board = format!("board before answer {at}, {dropped} facts dropped");
            Ok(format!("{count} answers; {board}"))
        }
        Err(reason) => {
            told.lines.push(format!("The replay failed: {reason}"));
            let record = told.sequence;
            Err(format!("failed by record {record}; answers.txt says why"))
        }
    };
    write("answers.txt", &(told.lines.join("\n") + "\n"))?;
    counts
}

/// SIGINT, SIGTERM, SIGHUP and SIGQUIT remove `out`, then end the process.
fn remove_on_signal(out: PathBuf) -> io::Result<()> {
    use tokio::{runtime::Builder, signal::unix};
    type On = unix::SignalKind;
    for kind in [On::interrupt(), On::terminate(), On::hangup(), On::quit()] {
        let runtime = Builder::new_current_thread().enable_all().build()?;
        let mut signal = runtime.block_on(async { unix::signal(kind) })?;
        let out = out.clone();
        std::thread::spawn(move || {
            runtime.block_on(signal.recv());
            // The replay may still add a file while this runs.
            while fs::remove_dir_all(&out).is_err() && out.exists() {}
            std::process::exit(130);
        });
    }
    Ok(())
}

/// Where `out` will be: outside any git checkout and outside `game`.
fn new_folder(game: &Path, out: &Path) -> Result<PathBuf, String> {
    let out = std::path::absolute(out).map_err(|_| "invalid output folder")?;
    let parent = out.parent().and_then(|parent| parent.canonicalize().ok());
    let parent = parent.ok_or("the output folder needs a parent")?;
    let name = out.file_name().ok_or("invalid output folder")?;
    let game = game.canonicalize().map_err(|_| "no saved game here")?;
    let outside = |folder: &Path| {
        let git = fs::symlink_metadata(folder.join(".git"));
        folder != game && git.is_err_and(|error| error.kind() == ErrorKind::NotFound)
    };
    if !parent.ancestors().all(outside) {
        return Err("the output folder must be outside the game and any git checkout".into());
    }
    Ok(parent.join(name))
}

/// The match ID, once this build wrote the match and one person played it.
fn one_persons_match(path: &Path) -> Result<String, String> {
    const UNREADABLE: &str = "binding.json is missing or unreadable";
    // Another build's binding may have other fields, so its IDs are read first.
    let binding: Value = lifecycle::read(path).map_err(|_| UNREADABLE)?;
    let build = |field: &str| {
        let id = binding[field].as_str().unwrap_or_default();
        let valid = id.len() == 64 && valid_match_id(id);
        valid.then_some(id).ok_or(UNREADABLE)
    };
    let (engine, server) = (build("engine_build_id")?, build("server_build_id")?);
    if engine != crate::ENGINE_BUILD.id || server != *crate::SERVER_BUILD_ID {
        let builds = format!("engine build {engine}, server build {server}");
        return Err(format!("this match needs {builds}"));
    }
    let binding: lifecycle::Binding = lifecycle::read(path).map_err(|_| UNREADABLE)?;
    let seats = binding.start.seats().into_iter();
    if seats.filter(|seat| *seat == SeatMode::Person).count() != 1 || !valid_match_id(&binding.id) {
        return Err("not one person's match".into());
    }
    Ok(binding.id)
}

/// Copies what recovery reads into the new folder `to`; returns the catalog.
fn copy_match(saved: &Path, to: &Path) -> io::Result<String> {
    DirBuilder::new().mode(0o700).create(to)?;
    let files = "bootstrap.json checkpoint0.json match.sqlite3 match.sqlite3-wal";
    for name in files.split(' ') {
        match fs::copy(saved.join("worker").join(name), to.join(name)) {
            Err(error) if error.kind() == ErrorKind::NotFound && name.ends_with("-wal") => {}
            copied => drop(copied?),
        }
    }
    fs::read_to_string(saved.join("catalog.json"))
}

/// Why the match stands still for good or until Go on, if it does.
fn stopped(host: &HostState) -> Option<String> {
    let limit = host.limit_stop.as_ref().map(|stop| &stop.diagnostic);
    (host.rule_fault.as_ref().or(limit)).map(|fault| fault.reason.clone())
}

/// The number of answers, and the board with the answers given before it.
type Replayed = Result<(usize, Option<(usize, BoardExport)>), String>;
/// What a replay has shown so far.
#[derive(Default)]
struct Told {
    /// The newest board wanted, and the answers given before it.
    held: Option<(usize, Game)>,
    lines: Vec<String>,
    /// The record last begun.
    sequence: u64,
}
impl Told {
    fn replay(&mut self, copy: &Path, catalog: &str, id: &str, before: usize) -> Replayed {
        let visit = &mut |at: &ReplayCursor, next: &DurableRecord| {
            self.sequence = next.head.sequence;
            self.hold(&at.game, before);
            self.record(at, next)
        };
        let catalog = Catalog::read(catalog)?;
        let worker = Worker::replay(copy, catalog, id, Instant::now(), None, Some(visit))?;
        self.hold(&worker.game, before);
        let count = self.lines.len();
        self.lines.extend(stopped(&worker.host));
        let Some((at, held)) = self.held.take() else {
            return Ok((count, None));
        };
        let board = mtg_core::export_board(&held)?.ok();
        Ok((count, board.map(|board| (at, board))))
    }
    fn hold(&mut self, game: &Game, before: usize) {
        let given = self.lines.len();
        if given < before && mtg_core::board_ready(game).is_ok() {
            self.held = Some((given, game.fork()));
        }
    }
    fn record(&mut self, at: &ReplayCursor, next: &DurableRecord) -> Result<(), String> {
        let record: WorkerRecord = strict_read(&canonical(&next.record)?)?;
        let Action::Core { operation, .. } = record.action else {
            return Ok(());
        };
        let (seat, words) = match operation {
            CoreOperation::Advance { .. } => return Ok(()),
            CoreOperation::Decision { seat, answer, .. } => (seat, in_words(at, seat, &answer)?),
            CoreOperation::Concede { seat } => (seat, "Concede".into()),
            CoreOperation::GoOn { seat, to } => {
                let limit = stopped(&at.host).unwrap_or_default();
                (seat, format!("{limit} -> Go on, with room {to}"))
            }
        };
        let turn = observe_rules(&at.game, seat.0)?.view.turn;
        let (step, seat) = (plain(&turn.step), seat.0 + 1);
        let when = format!("{}. Turn {}, {step}", self.lines.len() + 1, turn.number);
        let line = format!("{when}, Seat {seat}: {words}");
        self.lines.push(line.replace('\n', " / "));
        Ok(())
    }
}

/// A value's JSON without its punctuation.
fn plain(value: &impl serde::Serialize) -> String {
    let text = json!(value).to_string().replace('_', " ");
    text.replace(['"', '{', '}'], "").replace(',', ", ")
}

/// What `seat` was asked and what it answered, as its own view words them.
fn in_words(at: &ReplayCursor, seat: PlayerId, answer: &Answer) -> Result<String, String> {
    let seen = observe_rules(&at.game, seat.0)?;
    let decision = seen.decision.ok_or("an answer without a decision")?;
    let context = seen.decision_context.unwrap_or_default();
    // Candidates with one text are told apart by whose object each is.
    let name = |index: &u32| {
        let candidate = json!(decision.candidates.get(*index as usize)).to_string();
        let label = context.candidates.get(*index as usize);
        let text = label.map_or(&candidate, |label| &label.text);
        let twins = context.candidates.iter().filter(|c| c.text == *text);
        let offered = |o: &&VisibleObject| candidate.contains(&json!(o.handle).to_string());
        match seen.view.objects.iter().find(offered) {
            Some(object) if twins.count() > 1 => {
                let (seat, handle) = (object.controller.0 + 1, &object.handle.0);
                format!("{text} [Seat {seat}, {handle}]")
            }
            _ => text.clone(),
        }
    };
    let list = |indices: &[u32]| indices.iter().map(name).collect::<Vec<_>>().join(", ");
    let headings: Vec<_> = match &decision.shape {
        Shape::Declare(declare) => declare.rows.iter().map(|row| name(&row.subject)).collect(),
        Shape::Distribute { buckets, .. } => buckets.iter().map(|b| name(&b.candidate)).collect(),
        Shape::CombatDistribute { groups, .. } => (groups.iter())
            .flat_map(|group| group.recipients.iter().map(|to| (&group.source, to)))
            .map(|(source, to)| format!("{} to {}", name(source), name(to)))
            .collect(),
        _ => context.slots.iter().map(|slot| slot.name.clone()).collect(),
    };
    let parts: Vec<_> = match answer {
        Answer::Pick { picks } => picks.iter().map(|picks| list(picks)).collect(),
        Answer::Order { order } => vec![list(order)],
        Answer::Distribute { amounts } => amounts.iter().map(ToString::to_string).collect(),
        Answer::Number { value } => vec![value.to_string()],
        Answer::Name { name } => vec![name.clone()],
        Answer::Pay { pay } => match pay {
            PayAnswer::Activate { source, .. } => vec![name(source) + " " + &plain(pay)],
            PayAnswer::Tap { picks } => (picks.iter())
                .map(|pick| format!("tap {} for {}", name(&pick.candidate), plain(&pick.pay)))
                .collect(),
            PayAnswer::Spend { units } => (units.iter())
                .map(|unit| {
                    let mana = match &decision.shape {
                        Shape::Pay { pool, .. } => pool.0.get(unit.group as usize),
                        _ => None,
                    };
                    let color = mana.map_or(String::new(), |mana| format!(" {:?}", mana.color));
                    format!("spend {}{color}", unit.amount)
                })
                .collect(),
            _ => vec![plain(pay)],
        },
        Answer::Cancel | Answer::Back => vec![plain(answer)],
    };
    let picked = parts.iter().enumerate().map(|(at, part)| {
        let heading = headings.get(at).map(|heading| format!("{heading}: "));
        heading.unwrap_or_default() + if part.is_empty() { "nothing" } else { part }
    });
    let picked = picked.collect::<Vec<_>>().join("; ");
    Ok(format!("{} -> {picked}", context.prompt))
}
