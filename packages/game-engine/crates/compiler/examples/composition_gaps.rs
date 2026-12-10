//! Diagnostic: rank what the compositional pipeline still lacks.
//! Prints `oracle_id<TAB>name<TAB>commander_legal<TAB>kind<TAB>block<TAB>code`,
//! one line per blocker of every record block-by-block composition does not
//! lower: each card-wide binding failure (`binding`), the first failure of
//! each printed block (`block`, with its index) and any card-wide failure
//! outside the blocks (`card`). `block` is `-` when not per-block.
use std::path::Path;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 1 {
        return Err(
            "usage: cargo run -p mtg-compiler --example composition_gaps -- ARCHIVE".into(),
        );
    }
    println!("oracle_id\tname\tcommander_legal\tkind\tface\tblock\tcode\tdepth\tprimary");
    for gap in mtg_compiler::coverage::composition_gaps(Path::new(&args[0]))? {
        let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        for blocker in &gap.blockers {
            let dash = |n: Option<usize>| n.map_or("-".into(), |n| n.to_string());
            println!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                clean(&gap.oracle_id),
                clean(&gap.name),
                gap.commander_legal,
                blocker.kind.as_str(),
                dash(blocker.face),
                dash(blocker.block),
                clean(&blocker.code),
                blocker.depth,
                blocker.primary,
            );
        }
    }
    Ok(())
}
