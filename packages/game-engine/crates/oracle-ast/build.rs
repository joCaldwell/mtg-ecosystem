// Build-time generation of the typed Oracle AST, printed evidence decoder,
// vocabulary tables, step visitor, and field inventory from TypeScript sources.
// Regenerates only when one of the 7 watched TypeScript/generator files changes.
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

const INPUTS: &[&str] = &[
    "packages/oracle-parser/src/ast.ts",
    "packages/oracle-parser/src/lexer.ts",
    "packages/oracle-parser/src/printed/schema.ts",
    "packages/oracle-parser/src/printed/vocabulary.ts",
    "scripts/generate-rust-ast.ts",
    "scripts/generate-rust-step-visitor.ts",
    "scripts/generate-rust-field-inventory.ts",
];

fn node_bin() -> PathBuf {
    if let Some(root) = env::var_os("MTG_ENGINE_TOOLCHAIN_ROOT") {
        let candidate = PathBuf::from(root).join("usr/bin/node");
        if candidate.is_file() {
            return candidate;
        }
    }
    if let Some(home) = env::var_os("HOME") {
        let candidate = PathBuf::from(home).join(
            ".local/share/mtg-ecosystem/engine-toolchains/rust1990-node26111-v1/usr/bin/node",
        );
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("node")
}

fn run(node: &Path, root: &Path, script: &str, args: &[&str]) {
    let output = Command::new(node)
        .current_dir(root)
        .arg(script)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("failed to run {} {script}: {e}", node.display()));
    if !output.status.success() {
        panic!(
            "{script} failed ({}):\n{}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../../..");
    let out_dir = env::var("OUT_DIR").unwrap();
    for rel in INPUTS {
        println!("cargo:rerun-if-changed={}", root.join(rel).display());
    }
    let node = node_bin();
    run(
        &node,
        &root,
        "scripts/generate-rust-ast.ts",
        &["--out-dir", &out_dir],
    );
    run(
        &node,
        &root,
        "scripts/generate-rust-step-visitor.ts",
        &["--dir", &out_dir],
    );
    run(
        &node,
        &root,
        "scripts/generate-rust-field-inventory.ts",
        &["--dir", &out_dir],
    );
}
