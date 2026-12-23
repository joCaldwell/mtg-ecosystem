//! The newest board a one-person board match could be taken back to, for when
//! a rule fault or a limit stops it at a state that is no board. Only a fork is held, so
//! a commit exports nothing; `FILE` is written at a fault, and with each
//! state snapshot, since recovery replays only the records after one.
use super::{Worker, private_file};
use mtg_core::Game;
use std::fs::{self, File};

/// `BoardExport` JSON in the match's private directory. It shows every hidden
/// card: owner-only, and never logged.
pub const FILE: &str = "kept-board.json";

/// Holds `game` in place of an older one if it can be exported now.
pub(super) fn hold(held: &mut Option<Game>, profile: &str, game: &Game) {
    if profile == mtg_core::BOARD_PROFILE && mtg_core::board_ready(game).is_ok() {
        *held = Some(game.fork());
    }
}

impl Worker {
    /// Whether this match began from a board and has one human seat, the only
    /// kind whose hidden cards its player may be shown.
    pub(super) fn one_persons_board(&self) -> bool {
        let people = self.automated_seats.iter().filter(|bot| !**bot).count();
        self.profile == mtg_core::BOARD_PROFILE && people == 1
    }
    /// Writes the held board to `FILE`. With none held since this
    /// recovery's snapshot, a file from before it stays: a real board, though
    /// not the newest if the worker died between a snapshot and its file. A board that can't be
    /// exported or written leaves no file: an older one would pass for it.
    pub(super) fn keep_board(&self) {
        let Some(held) = self
            .held_board
            .as_ref()
            .filter(|_| self.one_persons_board())
        else {
            return;
        };
        let directory = &self.directory;
        let written = mtg_core::export_board(held)
            .and_then(|export| export.map_err(|_| "held game is no board".into()))
            .and_then(|export| mtg_contracts::canonical(&export))
            .and_then(|body| private_file(directory, FILE, body.as_bytes()));
        if written.is_err() {
            let _ = fs::remove_file(directory.join(FILE));
        }
        let _ = File::open(directory).and_then(|directory| directory.sync_all());
    }
}
