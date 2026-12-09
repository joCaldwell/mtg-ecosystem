//! Typed validation of every embedded match profile and archive record legality.
use super::*;
use std::{fs, path::Path};

fn fixtures() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures"))
}

#[test]
fn every_profile_file_is_embedded_and_strictly_valid() {
    let dir = fs::read_dir(fixtures().join("profiles")).unwrap();
    let mut names: Vec<_> = dir
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .map(|p| {
            strict_read::<MatchProfile>(&fs::read_to_string(&p).unwrap())
                .unwrap()
                .name
        })
        .collect();
    names.sort();
    let embedded: Vec<_> = MATCH_PROFILES.iter().map(|p| p.name.clone()).collect();
    assert_eq!(embedded, names);
}

#[test]
fn embedded_profiles_select_only_legal_unbanned_archive_records() {
    for p in MATCH_PROFILES.iter() {
        let mp = fixtures().join("profiles").join(&p.catalog_manifest);
        let man: serde_json::Value = j(&fs::read_to_string(&mp).unwrap());
        let ban: serde_json::Value = j(&p.banned_list_raw);
        let nb = ban["named_bans"].as_array().unwrap();
        let ob = ban["offensive_policy"]["records"].as_array().unwrap();
        for rec in man["records"].as_array().unwrap() {
            let cp = mp.parent().unwrap().join(rec.as_str().unwrap());
            let card: serde_json::Value = j(&fs::read_to_string(cp).unwrap());
            let (src, id) = (&card["source"], card["oracleIdentity"].as_str().unwrap());
            assert_eq!(src["legalities"]["commander"], "legal", "{}: {id}", p.name);
            let tl = src["type_line"].as_str().unwrap();
            assert!(!tl.split_whitespace().any(|x| x == "Conspiracy"), "{id}");
            let ot = src["oracle_text"].as_str().unwrap_or("");
            let ante = ot
                .split(|c: char| !c.is_alphabetic())
                .any(|x| x.eq_ignore_ascii_case("ante"));
            assert!(!ante, "{id}");
            assert!(
                !nb.iter().chain(ob).any(|b| b["oracle_id"] == id),
                "{}: {id}",
                p.name
            );
        }
    }
}
