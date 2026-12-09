use super::*;
use serde_json::json;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn verified(raw: &str) -> Result<(), Failure> {
    verify_schema5_row(raw, &mut printed::NameClaims::default()).map(drop)
}

fn fact_mut<'a>(row: &'a mut Value, blk: usize, k: &str, v: &str) -> &'a mut Value {
    let facts = row["printed"]["faces"][0]["blocks"][blk]["facts"]
        .as_array_mut()
        .unwrap();
    facts.iter_mut().find(|f| f[k] == v).unwrap()
}

fn rehash(row: &mut Value) -> String {
    let res = &mut row["faces"][0]["result"];
    if res["ok"] == true {
        let ast: Vec<_> = res["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["ability"].clone())
            .collect();
        res["abilities"] = json!(ast);
        row["astSha256"] = sha256(json!([ast]).to_string().as_bytes()).into();
    }
    for (v, h) in [("source", "sourceSha256"), ("printed", "printedSha256")] {
        row[h] = sha256(row[v].to_string().as_bytes()).into();
    }
    row.to_string()
}

fn expect_err(label: &str, row: &mut Value, suffix: &str) {
    let f = verified(&rehash(row)).expect_err(label);
    assert!(!f.unsupported && f.path.ends_with(suffix), "{label}: {f:?}");
}

#[test]
#[ignore = "opt-in frozen R7 candidate; set MTG_PRINTED_VERIFIER_ROWS"]
fn frozen_printed_verifier() {
    let path =
        std::env::var_os("MTG_PRINTED_VERIFIER_ROWS").expect("set MTG_PRINTED_VERIFIER_ROWS");
    let mut reader = BufReader::new(std::fs::File::open(path).unwrap());
    let mut header = String::new();
    reader.read_line(&mut header).unwrap();
    assert!(
        mtg_contracts::accepted_manifest(header.trim_end())
            .unwrap()
            .cut
            == mtg_contracts::ArchiveCut::R7
    );
    let wanted = [
        35, 406, 1589, 1344, 3602, 7870, 8135, 12096, 18777, 33217, 37759,
    ];
    let rows: BTreeMap<usize, String> = reader
        .lines()
        .enumerate()
        .take(37758)
        .filter_map(|(i, l)| wanted.contains(&(i + 2)).then(|| (i + 2, l.unwrap())))
        .collect();
    for raw in rows.values() {
        verified(raw).unwrap();
    }

    let get = |n: usize| serde_json::from_str::<Value>(&rows[&n]).unwrap();
    let mut r = get(1344);
    r["printed"]["faces"][0]["lines"][1]["tokens"][7]["o"] = json!([48, 54]);
    expect_err("shift token O", &mut r, "P4");
    let mut r = get(8135);
    r["printed"]["faces"][0]["edits"][0]["o"] = json!([0, 6]);
    expect_err("shrink Boseiju name edit", &mut r, "P3");
    for (id, blk, k, v, fld, val) in [
        (3602, 0, "form", "this-way", "at", json!("/effects/0")),
        (37759, 1, "form", "this", "tok", json!([0, 3, 4])),
        (1344, 1, "fact", "exception", "at", json!("/trigger/what")),
        (
            37759,
            1,
            "form",
            "only",
            "at",
            json!("/effects/0/steps/0/restriction/uses/0"),
        ),
    ] {
        let mut r = get(id);
        fact_mut(&mut r, blk, k, v)[fld] = val;
        expect_err(v, &mut r, "P7");
    }

    // Format: row|blk|from|to|pointer|expected_json_or_empty (escaped \n decoded)
    const EDITS: &[&str] = &[
        r#"1344|1|Flying\n|Flying (Reminder text.)\n|/effects/0/steps/0/what/selectionId|"line:1:7""#,
        r#"8135|0|Boseiju enters|Boseij enters|/effect/what/ref|"#,
        r#"1344|1|another target|target|/effects/0/steps/0/what/selectionId|"line:1:6""#,
        r#"35|0|target artifact.\n• Create a token that's a copy of target creature|target creature.\n• Create a token that's a copy of target artifact|/effects/0/steps/0/options/0/effects/0/steps/0/token/copyOf/filter/types|["creature"]"#,
        r#"1344|1|another target artifact card from your graveyard to your hand.|another artifact card from your graveyard to your hand if you control target artifact.|/effects/0/condition/what/selectionId|"line:1:18""#,
        r#"3602|0|permanents. For each permanent put into a graveyard this way,|permanents this way. For each permanent put into a graveyard,|/effects/1/steps/0/each/filter/relation/scope|"#,
        r#"3602|0|up to three|up to two|/effects/0/steps/0/what/count/value|2"#,
        r#"8135|1|Pay 2 life|Pay 3 life|/costs/1/amount/value|3"#,
        r#"1344|1|another target artifact card|two target artifact cards|/effects/0/steps/0/what/count/value|2"#,
        r#"3602|0|noncreature permanents|creature permanents|/effects/0/steps/0/what/filter/types|["creature"]"#,
        r#"37759|1|only to cast|to cast|/effects/0/steps/0/restriction/restriction|"#,
        r#"8135|1|If that mana is spent on an instant or sorcery spell, that spell can't be countered.|Spend this mana only to cast an instant or sorcery spell, and that spell can't be countered.|/effects/0/steps/0/restriction/restriction|"only""#,
        r#"3602|0|you may destroy|destroy|/effects/0/steps/0/optional|"#,
        r#"1344|1|dies, return|dies, you may return|/effects/0/steps/0/optional|true"#,
        r#"1344|1|another target|target|/effects/0/steps/0/what/filter/other|"#,
        r#"3602|0|three target|three other target|/effects/0/steps/0/what/filter/other|true"#,
        r#"37759|0|Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast a legendary spell, and that spell can't be countered.|Add {C}. Spend this mana only to cast a legendary spell, and that spell can't be countered.\n{T}: Add one mana of any color.|/effects/0/steps/0/restriction/restriction|"only""#,
        r#"1344|1|this creature dies, return another target|another creature dies, return target|/trigger/what/filter/other|true"#,
        r#"37759|1|only to cast a legendary spell, and that spell|to cast a legendary spell, and only that spell|/effects/0/steps/0/restriction/restriction|"#,
        r#"37759|1|can't be countered|can be countered|/effects/0/steps/0/riders/0/effects/0/steps/0/effect|"#,
        r#"3602|0|its controller creates|each target's controller creates|/effects/1/steps/0/effects/0/steps/0/who/player|"#,
        r#"3602|0|its controller creates|its controller in that graveyard creates|/effects/1/steps/0/effects/0/steps/0/who/player|"#,
        r#"1344|0|Flying\n|Flying, flying\n|/keywords/1/keyword|"flying""#,
        r#"37759|1|and that spell can't be countered.|and that spell can't be countered. That spell can't be countered.|/effects/1/steps/0/effect|"cant""#,
        r#"37759|1|legendary spell|snow spell|/effects/0/steps/0/restriction/uses/0/filter/supertypes|["snow"]"#,
        r#"406|1|{T}: Add {G}, {W}, or {U}|The 'legend rule' doesn't apply.|/effects/0/steps/0/abilities/0/ability/effect/static|"legend-rule-exemption""#,
    ];
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reread-printed-evidence.ts");
    for spec in EDITS {
        let p: Vec<_> = spec.splitn(6, '|').collect();
        let (id, blk): (usize, usize) = (p[0].parse().unwrap(), p[1].parse().unwrap());
        let (from, to) = (p[2].replace("\\n", "\n"), p[3].replace("\\n", "\n"));
        let mut child = Command::new("node")
            .arg(&script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(
            child.stdin.take().unwrap(),
            "{}",
            json!({"row": get(id), "from": from, "to": to})
        )
        .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{from} -> {to}");
        let raw = std::str::from_utf8(&out.stdout)
            .unwrap()
            .trim_end_matches('\n');
        verified(raw).unwrap();
        let altered: Value = serde_json::from_str(raw).unwrap();
        let exp = (!p[5].is_empty()).then(|| serde_json::from_str::<Value>(p[5]).unwrap());
        assert_eq!(
            altered["faces"][0]["result"]["lines"][blk]["ability"].pointer(p[4]),
            exp.as_ref()
        );
    }
}
