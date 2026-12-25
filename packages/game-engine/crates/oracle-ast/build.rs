// Rewrite `src/generated.rs` into `$OUT_DIR/generated.rs` so non-Copy types
// use `#[::mtg_de::outline]` (compiling `PartialEq`, `Clone`, `Debug`, and
// `Serialize` once inside `mtg-oracle-ast` instead of copying `#[inline]`
// derived bodies into `mtg-compiler` CGUs) while leaving `src/generated.rs`
// and `scripts/generate-rust-ast.ts` (and its pinned archive hash) untouched.
use std::{env, fs, path::PathBuf};

const STRUCT_DERIVE: &str = "#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]";
const ENUM_DERIVE: &str = "#[derive(Debug, Clone, PartialEq, Eq)]";
const INNER_ALLOW: &str = "#![allow(clippy::all, dead_code, non_camel_case_types)]";

fn transform_generated(src: &str) -> String {
    let mut out = String::with_capacity(src.len() + src.len() / 6);
    let mut lines = src.lines().peekable();
    let mut saw_inner_allow = false;
    let mut saw_tagged_import = false;
    let mut outlined_structs = 0usize;
    let mut outlined_enums = 0usize;
    let mut outlined_enum_sers = 0usize;

    while let Some(line) = lines.next() {
        if line == INNER_ALLOW {
            saw_inner_allow = true;
            continue;
        }
        if line.starts_with("use super::{strict, tag, tagged,") {
            saw_tagged_import = true;
            out.push_str(&line.replacen(
                "use super::{strict, tag, tagged,",
                "use super::{strict, tag, tagged_value,",
                1,
            ));
            out.push('\n');
            continue;
        }
        if line == STRUCT_DERIVE {
            outlined_structs += 1;
            out.push_str("#[::mtg_de::outline(serialize)]\n");
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if line == ENUM_DERIVE {
            outlined_enums += 1;
            out.push_str("#[::mtg_de::outline]\n");
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if let Some(name) = line
            .strip_prefix("impl Serialize for ")
            .and_then(|rest| rest.strip_suffix(" {"))
        {
            outlined_enum_sers += 1;
            let fn_sig = lines.next().expect("impl Serialize fn signature");
            assert!(
                fn_sig.contains("fn serialize<S: Serializer>"),
                "unexpected impl Serialize signature for {name}: {fn_sig}"
            );
            let match_line = lines.next().expect("impl Serialize match line");
            assert_eq!(
                match_line.trim(),
                "match self {",
                "unexpected impl Serialize body for {name}: {match_line}"
            );

            out.push_str(&format!(
                "impl {name} {{\n\
                    #[inline(never)]\n\
                    fn __mtg_outline_to_value(&self) -> Result<Value, String> {{\n\
                        match self {{\n"
            ));
            for arm in lines.by_ref() {
                if arm.trim() == "}" {
                    break;
                }
                let (lhs, rhs) = arm
                    .split_once(" => ")
                    .unwrap_or_else(|| panic!("unexpected Serialize arm for {name}: {arm}"));
                let new_rhs = if let Some(lit) = rhs
                    .strip_prefix("serializer.serialize_str(")
                    .and_then(|s| s.strip_suffix("),"))
                {
                    format!("Ok(Value::String(::std::string::String::from({lit}))),")
                } else if let Some(num) = rhs
                    .strip_prefix("serializer.serialize_i64(")
                    .and_then(|s| s.strip_suffix("),"))
                {
                    format!("Ok(Value::Number(({num}i64).into())),")
                } else if let Some(inner) = rhs
                    .strip_prefix("tagged(")
                    .and_then(|s| s.strip_suffix(", serializer),"))
                {
                    format!("tagged_value({inner}),")
                } else if rhs == "member.serialize(serializer)," {
                    "serde_json::to_value(member).map_err(|e| e.to_string()),".to_owned()
                } else {
                    panic!("unexpected Serialize arm rhs for {name}: {rhs}");
                };
                out.push_str(lhs);
                out.push_str(" => ");
                out.push_str(&new_rhs);
                out.push('\n');
            }
            let fn_end = lines.next().expect("impl Serialize fn closing brace");
            assert_eq!(fn_end.trim(), "}", "unexpected fn end for {name}: {fn_end}");
            let impl_end = lines.next().expect("impl Serialize closing brace");
            assert_eq!(
                impl_end.trim(),
                "}",
                "unexpected impl end for {name}: {impl_end}"
            );
            out.push_str(&format!(
                "        }}\n\
                    }}\n\
                }}\n\
                impl Serialize for {name} {{\n\
                    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {{\n\
                        self.__mtg_outline_to_value()\n\
                            .map_err(serde::ser::Error::custom)?\n\
                            .serialize(serializer)\n\
                    }}\n\
                }}\n"
            ));
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }

    assert!(
        saw_inner_allow,
        "missing expected inner allow in generated.rs"
    );
    assert!(
        saw_tagged_import,
        "missing expected tagged import in generated.rs"
    );
    assert!(
        outlined_structs > 0 && outlined_enums > 0 && outlined_enum_sers == outlined_enums,
        "unexpected outline counts: structs={outlined_structs}, enums={outlined_enums}, sers={outlined_enum_sers}"
    );
    out
}

fn main() {
    println!("cargo:rerun-if-changed=src/generated.rs");
    println!("cargo:rerun-if-changed=build.rs");
    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let src = fs::read_to_string(manifest_dir.join("src/generated.rs")).expect("read generated.rs");
    let transformed = transform_generated(&src);
    let dst = out_dir.join("generated.rs");
    if fs::read_to_string(&dst).ok().as_deref() != Some(transformed.as_str()) {
        fs::write(&dst, transformed).expect("write transformed generated.rs");
    }
}
