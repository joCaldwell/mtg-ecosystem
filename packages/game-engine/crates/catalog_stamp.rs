//! Deterministic content-hash stamp for fixture catalogs and `mtg-catalog`.
//!
//! Pure `std` so both `crates/catalog/build.rs` and `crates/core/src/fixture_catalogs.rs`
//! can include this file via `#[path]` without extra crate dependencies.
use std::{
    fs,
    path::{Path, PathBuf},
};

const ROOT_FILES: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "package-lock.json",
    "packages/oracle-parser/src/ast.ts",
    "packages/oracle-parser/src/lexer.ts",
    "packages/oracle-parser/src/printed/schema.ts",
    "packages/oracle-parser/src/printed/vocabulary.ts",
    "scripts/generate-rust-ast.ts",
    "scripts/generate-rust-step-visitor.ts",
    "scripts/generate-rust-field-inventory.ts",
];

const CRATE_DIRS: &[&str] = &[
    "packages/game-engine/crates/de",
    "packages/game-engine/crates/oracle-ast",
    "packages/game-engine/crates/contracts",
    "packages/game-engine/crates/compiler",
    "packages/game-engine/crates/catalog",
];

pub const FIXTURE_DIRS: &[&str] = &[
    "packages/game-engine/tests/fixtures/catalogs",
    "packages/game-engine/tests/fixtures/cards",
];

fn collect_crate_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| {
                matches!(
                    n.to_str(),
                    Some(
                        "generated"
                            | "target"
                            | "node_modules"
                            | ".git"
                            | "tests"
                            | "examples"
                            | "benches"
                    )
                )
            }) {
                continue;
            }
            collect_crate_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs")
            || p.file_name().is_some_and(|n| n == "Cargo.toml")
        {
            out.push(p);
        }
    }
}

fn collect_json_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_json_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "json") {
            out.push(p);
        }
    }
}

/// Collect every input file that determines `mtg-catalog`'s embedded fixture output.
pub fn input_files(root: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = ROOT_FILES.iter().map(|rel| root.join(rel)).collect();
    files.push(root.join("packages/game-engine/crates/catalog_stamp.rs"));
    for rel in CRATE_DIRS {
        collect_crate_files(&root.join(rel), &mut files);
    }
    for rel in FIXTURE_DIRS {
        collect_json_files(&root.join(rel), &mut files);
    }
    files.sort_by(|a, b| {
        let ra = a.strip_prefix(root).unwrap_or(a).to_string_lossy();
        let rb = b.strip_prefix(root).unwrap_or(b).to_string_lossy();
        ra.as_bytes().cmp(rb.as_bytes())
    });
    files.dedup();
    files
}

/// Compute the SHA-256 content stamp of all `mtg-catalog` code + fixture inputs.
pub fn compute(root: &Path) -> (String, Vec<PathBuf>) {
    let files = input_files(root);
    let mut sha = Sha256::new();
    for path in &files {
        let rel = path.strip_prefix(root).unwrap_or(path).to_string_lossy();
        sha.update(rel.as_bytes());
        sha.update(&[0]);
        let bytes = fs::read(path)
            .unwrap_or_else(|e| panic!("catalog_stamp: failed to read {}: {e}", path.display()));
        sha.update(&bytes);
        sha.update(&[0]);
    }
    (sha.finalize_hex(), files)
}

// Minimal FIPS 180-4 SHA-256 so build.rs needs zero external dependencies.
struct Sha256 {
    h: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

impl Sha256 {
    fn new() -> Self {
        Self {
            h: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buf: [0; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[4 * i],
                block[4 * i + 1],
                block[4 * i + 2],
                block[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (dst, add) in self.h.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *dst = dst.wrapping_add(add);
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_len += data.len() as u64;
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let block: [u8; 64] = data[..64].try_into().unwrap();
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finalize_hex(mut self) -> String {
        let bits = self.total_len * 8;
        self.update(&[0x80]);
        if self.buf_len > 56 {
            let pad = 64 - self.buf_len;
            self.update(&vec![0u8; pad]);
        }
        let pad = 56 - self.buf_len;
        if pad > 0 {
            self.update(&vec![0u8; pad]);
        }
        self.update(&bits.to_be_bytes());
        let mut out = String::with_capacity(64);
        for word in self.h {
            use std::fmt::Write;
            let _ = write!(out, "{word:08x}");
        }
        out
    }
}
