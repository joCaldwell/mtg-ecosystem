use super::*;
use serde_json::json;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};

const RETURN: &str = "/effects/0/steps/0";
const COUNT: &str = "/effects/0/steps/0/what/count";
const FILTER: &str = "/effects/0/steps/0/what/filter";
const RESTRICTION: &str = "/effects/0/steps/0/restriction";
const RIDER: &str = "/effects/0/steps/0/riders/0";
const ITERATION: &str = "/effects/1/steps/0/each/filter/relation";
const CREATE: &str = "/effects/1/steps/0/effects/0/steps/0";

const SAHEELI: usize = 35;
const SPARA: usize = 406;
const ERTHA: usize = 1589;
const JUNK: usize = 1344;
const TERA: usize = 3602;
const SECRET: usize = 7870;
const BOSEIJU: usize = 8135;
const SHELKIN: usize = 12096;
const MIRROR_GALLERY: usize = 18777;
const HALL_OF_ECHOES: usize = 33217;
const HALFLING: usize = 37759;

fn verified(raw: &str) -> Result<(), Failure> {
    verify_schema5_row(raw, &mut printed::NameClaims::default()).map(drop)
}

fn block_mut(row: &mut Value, index: usize) -> &mut Value {
    &mut row["printed"]["faces"][0]["blocks"][index]
}

fn ability(row: &Value, index: usize) -> &Value {
    &row["faces"][0]["result"]["lines"][index]["ability"]
}

fn fact_mut<'a>(row: &'a mut Value, index: usize, key: &str, value: &str) -> &'a mut Value {
    block_mut(row, index)["facts"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|fact| fact[key] == value)
        .unwrap()
}

fn rehash(row: &mut Value) -> String {
    let result = &mut row["faces"][0]["result"];
    if result["ok"] == true {
        let ast: Vec<_> = result["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|line| line["ability"].clone())
            .collect();
        result["abilities"] = json!(ast);
        row["astSha256"] = sha256(json!([ast]).to_string().as_bytes()).into();
    }
    for (value, hash) in [("source", "sourceSha256"), ("printed", "printedSha256")] {
        row[hash] = sha256(row[value].to_string().as_bytes()).into();
    }
    row.to_string()
}

fn expect_check(label: &str, row: &mut Value, expected: &str) {
    let raw = rehash(row);
    let failure = verified(&raw).expect_err("mutation passed the verifier");
    assert!(
        !failure.unsupported && failure.path.ends_with(expected),
        "{label}: {failure:?}"
    );
    println!("{label}\t{expected}\t{}", super::failure(failure));
}

#[test]
fn relexes_the_question_mark_in_the_frozen_flavor_label() {
    let raw = include_str!(
        "../../../../../tests/fixtures/cards/80312910-5d53-44f1-9982-e46dc7532abb.json"
    );
    verified(raw.trim_end()).unwrap();
    let mut row = serde_json::from_str::<Value>(raw).unwrap();
    assert_eq!(ability(&row, 0)["abilityWord"], "Do You Like Squirrels?");
    let original = row["source"]["oracle_text"].as_str().unwrap();
    let question = original.find('?').unwrap();
    let question_span = json!([question, question + 1]);
    let token = row["printed"]["faces"][0]["lines"][0]["tokens"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|token| token["o"] == question_span)
        .unwrap();
    assert_eq!(token["t"], "punct");
    token["o"] = json!([question - 1, question]);
    expect_check(
        "shift the question mark's original byte span",
        &mut row,
        "P4",
    );
}

fn check_mutations(rows: &BTreeMap<usize, String>) {
    let get = |line: usize| serde_json::from_str::<Value>(&rows[&line]).unwrap();
    let mut row = get(JUNK);
    row["printed"]["faces"][0]["lines"][1]["tokens"][7]["o"] = json!([48, 54]);
    expect_check("shift token O", &mut row, "P4");
    let mut row = get(BOSEIJU);
    row["printed"]["faces"][0]["edits"][0]["o"] = json!([0, 6]);
    expect_check("shrink Boseiju name edit", &mut row, "P3");

    let mut row = get(TERA);
    fact_mut(&mut row, 0, "form", "this-way")["at"] = json!("/effects/0");
    expect_check("reassign this way", &mut row, "P7");
    let mut row = get(HALFLING);
    fact_mut(&mut row, 1, "form", "this")["tok"] = json!([0, 3, 4]);
    expect_check(
        "cross Halfling mana mention into first activation",
        &mut row,
        "P7",
    );
    let mut row = get(JUNK);
    fact_mut(&mut row, 1, "fact", "exception")["at"] = json!("/trigger/what");
    expect_check("attach another to wrong child", &mut row, "P7");
    let mut row = get(HALFLING);
    fact_mut(&mut row, 1, "form", "only")["at"] = json!(format!("{RESTRICTION}/uses/0"));
    expect_check("attach only to wrong child", &mut row, "P7");
}

#[test]
fn frozen_quote_accepts_period_before_its_closing_mark() {
    const RAW: &str =
        include_str!("../../../../../../oracle-parser/test/fixtures/kiora-quoted-period.jsonl");
    const INNER: &str = "/effects/0/steps/0/abilities/0/ability/effects/0";
    verified(RAW).unwrap();
    let mut row: Value = serde_json::from_str(RAW).unwrap();
    let fact = block_mut(&mut row, 2)["facts"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|fact| fact["tok"] == json!([2, 23, 24]))
        .unwrap();
    assert_eq!(fact["at"], INNER);
    fact["at"] = json!("/effects/0");
    let error = verified(&rehash(&mut row)).unwrap_err();
    assert!(
        !error.unsupported && error.path.ends_with("P7"),
        "{error:?}"
    );
}

#[test]
#[ignore = "opt-in frozen R7 candidate; set MTG_PRINTED_VERIFIER_ROWS"]
fn frozen_printed_verifier() {
    let archive =
        std::env::var_os("MTG_PRINTED_VERIFIER_ROWS").expect("set MTG_PRINTED_VERIFIER_ROWS");
    let mut reader = BufReader::new(std::fs::File::open(archive).unwrap());
    let mut header = String::new();
    reader.read_line(&mut header).unwrap();
    assert_eq!(
        mtg_contracts::accepted_manifest(header.trim_end())
            .unwrap()
            .cut,
        mtg_contracts::ArchiveCut::R7
    );
    let rows: BTreeMap<_, _> = reader
        .lines()
        .enumerate()
        .take(HALFLING - 1)
        .filter_map(|(index, line)| {
            let number = index + 2;
            let line = line.unwrap();
            [
                SAHEELI,
                SPARA,
                ERTHA,
                JUNK,
                TERA,
                SECRET,
                BOSEIJU,
                SHELKIN,
                MIRROR_GALLERY,
                HALL_OF_ECHOES,
                HALFLING,
            ]
            .contains(&number)
            .then_some((number, line))
        })
        .collect();
    for raw in rows.values() {
        verified(raw).unwrap();
    }
    check_mutations(&rows);
    check_source_edits(&rows);
}

struct SourceEdit {
    label: &'static str,
    row: usize,
    block: usize,
    from: &'static str,
    to: &'static str,
    field: String,
    expected: Option<Value>,
}

/// Exercise real text changes separately from fixed-O verifier mutations. A
/// failed block must still pass the intake verifier's located failure checks.
fn check_source_edits(rows: &BTreeMap<usize, String>) {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let read = |label, row, block, from, to, field, expected| SourceEdit {
        label,
        row,
        block,
        from,
        to,
        field,
        expected,
    };
    let edits = [
        read(
            "shift token O",
            JUNK,
            1,
            "Flying\n",
            "Flying (Reminder text.)\n",
            format!("{RETURN}/what/selectionId"),
            Some(json!("line:1:7")),
        ),
        read(
            "shrink Boseiju name edit",
            BOSEIJU,
            0,
            "Boseiju enters",
            "Boseij enters",
            "/effect/what/ref".into(),
            None,
        ),
        read(
            "change Junk Diver selectionId",
            JUNK,
            1,
            "another target",
            "target",
            format!("{RETURN}/what/selectionId"),
            Some(json!("line:1:6")),
        ),
        read(
            "swap target indices",
            SAHEELI,
            0,
            "target artifact.\n• Create a token that's a copy of target creature",
            "target creature.\n• Create a token that's a copy of target artifact",
            "/effects/0/steps/0/options/0/effects/0/steps/0/token/copyOf/filter/types".into(),
            Some(json!(["creature"])),
        ),
        read(
            "move target to nested scope",
            JUNK,
            1,
            "another target artifact card from your graveyard to your hand.",
            "another artifact card from your graveyard to your hand if you control target artifact.",
            "/effects/0/condition/what/selectionId".into(),
            Some(json!("line:1:18")),
        ),
        read(
            "reassign this way",
            TERA,
            0,
            "permanents. For each permanent put into a graveyard this way,",
            "permanents this way. For each permanent put into a graveyard,",
            format!("{ITERATION}/scope"),
            None,
        ),
        read(
            "change Terastodon AST three to two",
            TERA,
            0,
            "up to three",
            "up to two",
            format!("{COUNT}/value"),
            Some(json!(2)),
        ),
        read(
            "change Terastodon fact three to two",
            TERA,
            0,
            "up to three",
            "up to two",
            format!("{COUNT}/value"),
            Some(json!(2)),
        ),
        read(
            "change Boseiju life to three",
            BOSEIJU,
            1,
            "Pay 2 life",
            "Pay 3 life",
            "/costs/1/amount/value".into(),
            Some(json!(3)),
        ),
        read(
            "invent Junk Diver count two",
            JUNK,
            1,
            "another target artifact card",
            "two target artifact cards",
            format!("{COUNT}/value"),
            Some(json!(2)),
        ),
        read(
            "invert noncreature polarity",
            TERA,
            0,
            "noncreature permanents",
            "creature permanents",
            format!("{FILTER}/types"),
            Some(json!(["creature"])),
        ),
        read(
            "omit Halfling restriction",
            HALFLING,
            1,
            "only to cast",
            "to cast",
            format!("{RESTRICTION}/restriction"),
            None,
        ),
        read(
            "invent Boseiju restriction",
            BOSEIJU,
            1,
            "If that mana is spent on an instant or sorcery spell, that spell can't be countered.",
            "Spend this mana only to cast an instant or sorcery spell, and that spell can't be countered.",
            format!("{RESTRICTION}/restriction"),
            Some(json!("only")),
        ),
        read(
            "omit Terastodon may",
            TERA,
            0,
            "you may destroy",
            "destroy",
            format!("{RETURN}/optional"),
            None,
        ),
        read(
            "omit Terastodon may and delete fact",
            TERA,
            0,
            "you may destroy",
            "destroy",
            format!("{RETURN}/optional"),
            None,
        ),
        read(
            "invent Junk Diver may",
            JUNK,
            1,
            "dies, return",
            "dies, you may return",
            format!("{RETURN}/optional"),
            Some(json!(true)),
        ),
        read(
            "omit Junk Diver another",
            JUNK,
            1,
            "another target",
            "target",
            format!("{FILTER}/other"),
            None,
        ),
        read(
            "invent Terastodon other",
            TERA,
            0,
            "three target",
            "three other target",
            format!("{FILTER}/other"),
            Some(json!(true)),
        ),
        read(
            "cross Halfling mana mention into first activation",
            HALFLING,
            0,
            "Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast a legendary spell, and that spell can't be countered.",
            "Add {C}. Spend this mana only to cast a legendary spell, and that spell can't be countered.\n{T}: Add one mana of any color.",
            format!("{RESTRICTION}/restriction"),
            Some(json!("only")),
        ),
        read(
            "attach another to wrong child",
            JUNK,
            1,
            "this creature dies, return another target",
            "another creature dies, return target",
            "/trigger/what/filter/other".into(),
            Some(json!(true)),
        ),
        read(
            "attach only to wrong child",
            HALFLING,
            1,
            "only to cast a legendary spell, and that spell",
            "to cast a legendary spell, and only that spell",
            format!("{RESTRICTION}/restriction"),
            None,
        ),
        read(
            "clear can't polarity",
            HALFLING,
            1,
            "can't be countered",
            "can be countered",
            format!("{RIDER}/effects/0/steps/0/effect"),
            None,
        ),
        read(
            "use announced target controller",
            TERA,
            0,
            "its controller creates",
            "each target's controller creates",
            format!("{CREATE}/who/player"),
            None,
        ),
        read(
            "use graveyard object controller",
            TERA,
            0,
            "its controller creates",
            "its controller in that graveyard creates",
            format!("{CREATE}/who/player"),
            None,
        ),
        read(
            "duplicate Flying with same token",
            JUNK,
            0,
            "Flying\n",
            "Flying, flying\n",
            "/keywords/1/keyword".into(),
            Some(json!("flying")),
        ),
        read(
            "duplicate Halfling rider",
            HALFLING,
            1,
            "and that spell can't be countered.",
            "and that spell can't be countered. That spell can't be countered.",
            "/effects/1/steps/0/effect".into(),
            Some(json!("cant")),
        ),
        read(
            "diverge Halfling alias",
            HALFLING,
            1,
            "legendary spell",
            "snow spell",
            format!("{RESTRICTION}/uses/0/filter/supertypes"),
            Some(json!(["snow"])),
        ),
        read(
            "legend rule inside an ability quote",
            SPARA,
            1,
            "{T}: Add {G}, {W}, or {U}",
            "The 'legend rule' doesn't apply.",
            "/effects/0/steps/0/abilities/0/ability/effect/static".into(),
            Some(json!("legend-rule-exemption")),
        ),
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    // Spawn once per edit, with small detached inputs. The archive is
    // never opened for writing and verifier-only corruptions never reach TS.
    for edit in edits {
        let mut child = Command::new("node")
            .arg(root.join("../../tests/reread-printed-evidence.ts"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let row: Value = serde_json::from_str(&rows[&edit.row]).unwrap();
        let mut input = child.stdin.take().unwrap();
        writeln!(
            input,
            "{}",
            json!({"row":row, "from":edit.from, "to":edit.to})
        )
        .unwrap();
        drop(input);
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "{}", edit.label);
        let raw = std::str::from_utf8(&output.stdout)
            .unwrap()
            .trim_end_matches('\n');
        let altered: Value = serde_json::from_str(raw).unwrap();
        verified(raw).unwrap_or_else(|error| panic!("{}: {error:?}", edit.label));
        let actual = ability(&altered, edit.block);
        assert_eq!(
            actual.pointer(&edit.field),
            edit.expected.as_ref(),
            "{}: {actual}",
            edit.label
        );
    }
}
