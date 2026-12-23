//! Diagnostic: what each referring word of every compiled card was read as.
//!
//! `meanings ARCHIVE` prints one JSON line per card: its name, its text and
//! the account's answer for each "it", "that creature" and "them", with the
//! nearest earlier mention that fits and every mention that competed
//! (`compose/meanings.rs`).
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [archive] = args.as_slice() else {
        return Err("usage: meanings ARCHIVE".into());
    };
    mtg_compiler::coverage::meanings(Path::new(archive), |card| {
        println!(
            "{}",
            serde_json::to_string(&card).expect("a card's meanings")
        );
    })?;
    Ok(())
}
