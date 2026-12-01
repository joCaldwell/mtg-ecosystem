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

fn block(row: &Value, index: usize) -> &Value {
    &row["printed"]["faces"][0]["blocks"][index]
}

fn block_mut(row: &mut Value, index: usize) -> &mut Value {
    &mut row["printed"]["faces"][0]["blocks"][index]
}

fn node_mut<'a>(row: &'a mut Value, index: usize, path: &str) -> &'a mut Value {
    block_mut(row, index)["nodes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|node| node["path"] == path)
        .unwrap()
}

fn ability(row: &Value, index: usize) -> &Value {
    &row["faces"][0]["result"]["lines"][index]["ability"]
}

fn ast_mut(row: &mut Value, index: usize) -> &mut Value {
    &mut row["faces"][0]["result"]["lines"][index]["ability"]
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

fn change_field(row: &mut Value, index: usize, path: &str, value: Value) {
    *ast_mut(row, index).pointer_mut(path).unwrap() = value;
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

    let mut row = get(JUNK);
    let field = format!("{RETURN}/what/selectionId");
    change_field(&mut row, 1, &field, json!("line:1:6"));
    fact_mut(&mut row, 1, "fact", "target")["selectionId"] = json!("line:1:6");
    expect_check("change Junk Diver selectionId", &mut row, "P9");
    let mut row = get(SAHEELI);
    for fact in block_mut(&mut row, 0)["facts"].as_array_mut().unwrap() {
        if let Some(index) = fact["targetIndex"].as_u64() {
            fact["targetIndex"] = json!(1 - index);
        }
    }
    expect_check("swap target indices", &mut row, "P9");
    let mut row = get(JUNK);
    fact_mut(&mut row, 1, "fact", "target")["scope"] = json!(RETURN);
    expect_check("move target to nested scope", &mut row, "P9");
    let mut row = get(TERA);
    fact_mut(&mut row, 0, "form", "this-way")["at"] = json!("/effects/0");
    expect_check("reassign this way", &mut row, "P7");
    let mut row = get(TERA);
    change_field(&mut row, 0, &format!("{COUNT}/value"), json!(2));
    expect_check("change Terastodon AST three to two", &mut row, "P10");
    let mut row = get(TERA);
    fact_mut(&mut row, 0, "form", "word")["value"] = json!(2);
    expect_check("change Terastodon fact three to two", &mut row, "P8");
    let mut row = get(BOSEIJU);
    change_field(&mut row, 1, "/costs/1/amount/value", json!(3));
    expect_check("change Boseiju life to three", &mut row, "P10");
    let mut row = get(TERA);
    let filter = ast_mut(&mut row, 0)
        .pointer_mut(FILTER)
        .unwrap()
        .as_object_mut()
        .unwrap();
    let types = filter.remove("nonTypes").unwrap();
    filter.insert("types".into(), types);
    expect_check("invert noncreature polarity", &mut row, "P10");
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
    let mut row = get(HALFLING);
    ast_mut(&mut row, 1)
        .pointer_mut(&format!("{RIDER}/effects/0/steps/0"))
        .unwrap()["effect"] = json!("counter");
    expect_check("clear can't polarity", &mut row, "P10");

    let mut row = get(JUNK);
    let keyword = ability(&row, 0)["keywords"][0].clone();
    ast_mut(&mut row, 0)["keywords"]
        .as_array_mut()
        .unwrap()
        .push(keyword);
    block_mut(&mut row, 0)["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"basis":"alias","path":"/keywords/1","of":"/keywords/0"}));
    assert_eq!(self::block(&row, 0)["nodes"][1]["span"], json!([[0, 0, 1]]));
    assert_eq!(
        row["printed"]["faces"][0]["lines"][0]["tokens"][0]["o"],
        json!([0, 6])
    );
    expect_check("duplicate Flying with same token", &mut row, "P6");
    let mut row = get(HALFLING);
    let rider = ability(&row, 1).pointer(RIDER).unwrap().clone();
    ast_mut(&mut row, 1).pointer_mut(RETURN).unwrap()["riders"]
        .as_array_mut()
        .unwrap()
        .push(rider);
    expect_check("duplicate Halfling rider", &mut row, "P6");
    let mut row = get(HALFLING);
    change_field(
        &mut row,
        1,
        &format!("{RIDER}/spentOn/0/filter/supertypes"),
        json!(["snow"]),
    );
    expect_check("diverge Halfling alias", &mut row, "P6");
}

fn check_quoted_punctuation(rows: &BTreeMap<usize, String>) {
    for (row_number, name, block_index, line, index) in [
        (ERTHA, "Ertha Jo, Frontier Mentor", 0, 0, 31),
        (SPARA, "Spara's Adjudicators", 1, 1, 14),
    ] {
        let raw = &rows[&row_number];
        let mut row: Value = serde_json::from_str(raw).unwrap();
        assert_eq!(row["source"]["name"], name);
        let source = row["source"].clone();
        let legacy = row["faces"].clone();
        let printed = block_mut(&mut row, block_index);
        let mut outer_owner = "/effects/0";
        for node in printed["nodes"].as_array_mut().unwrap() {
            let path = node["path"].as_str().unwrap();
            if row_number == ERTHA {
                if path == "/effects/0" {
                    node["span"] = json!([[0, 4, 32]]);
                    node["folds"] = json!([[0, 32, 39]]);
                } else if path.starts_with("/effects/0/")
                    && let Some(runs) = node.get_mut("span").and_then(Value::as_array_mut)
                {
                    let mut clipped = Vec::new();
                    for run in runs.iter() {
                        let start = run[1].as_u64().unwrap();
                        let end = run[2].as_u64().unwrap();
                        if !(start <= 31 && 31 < end) {
                            clipped.push(run.clone());
                            continue;
                        }
                        if start < 31 {
                            clipped.push(json!([0, start, 31]));
                        }
                        if 32 < end {
                            clipped.push(json!([0, 32, end]));
                        }
                    }
                    *runs = clipped;
                }
            } else {
                const GRANT: &str = "/effects/0/steps/0/abilities/0";
                outer_owner = "";
                match path {
                    "/costs/1" => node["span"] = json!([[1, 2, 14]]),
                    "/effects/0" => node["span"] = json!([[1, 15, 31]]),
                    "/effects/0/steps/0" | GRANT => node["span"] = json!([[1, 15, 23]]),
                    "/effects/0/steps/0/abilities/0/ability" => {
                        node["span"] = json!([[1, 15, 22]]);
                    }
                    "/effects/0/steps/0/abilities/0/ability/costs/0"
                    | "/effects/0/steps/0/what"
                    | "/effects/0/steps/0/what/filter" => {
                        *node = json!({"path": path, "basis": "unlocated"});
                    }
                    _ => {}
                }
            }
        }
        for fact in printed["facts"].as_array_mut().unwrap() {
            if fact["tok"] == json!([line, index, index + 1]) {
                fact["at"] = json!(outer_owner);
            } else if row_number == SPARA
                && (fact["tok"] == json!([1, 8, 9])
                    || fact["tok"] == json!([1, 9, 10])
                    || fact["tok"] == json!([1, 12, 13]))
            {
                fact["at"] = json!("/costs/1");
            }
        }
        let mutated = rehash(&mut row);
        assert_eq!(row["source"], source);
        assert_eq!(row["faces"], legacy);
        let error = verified(&mutated).expect_err("an outer owner cannot claim a quoted delimiter");
        assert!(
            !error.unsupported && error.path.ends_with("P6"),
            "{name}: {error:?}"
        );
    }
}

#[test]
fn frozen_quote_rejects_swapped_target_linkage() {
    // Retraction Helix exchanges its inner and outer selection IDs and
    // the field and scope links, keeping the fact owners and tokens fixed.
    let raw = include_str!("fixtures/retraction-helix-swapped-targets.jsonl");
    let failure = verified(raw).expect_err("swapped target linkage passed intake");
    assert!(
        !failure.unsupported && failure.path.ends_with("P9"),
        "{failure:?}"
    );
}

#[test]
fn frozen_quote_accepts_period_before_its_closing_mark() {
    const RAW: &str = include_str!("fixtures/kiora-quoted-period.jsonl");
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

fn check_quoted_terms(rows: &BTreeMap<usize, String>) {
    const REMOVAL: &str = "/effects/0/steps/0/removal";
    let gallery: Value = serde_json::from_str(&rows[&MIRROR_GALLERY]).unwrap();
    let mut hull = gallery.clone();
    *node_mut(&mut hull, 0, "/effect") =
        json!({"path":"/effect", "basis":"hull", "span":[[0,0,8]], "clauses":[[0,0,8]]});
    assert!(verified(&rehash(&mut hull)).is_ok());
    println!("quoted term in hull clause\taccepted\t/effect clauses");

    let mut split = gallery.clone();
    let effect = node_mut(&mut split, 0, "/effect");
    effect["span"] = json!([[0, 0, 4], [0, 5, 8]]);
    effect["folds"] = json!([[0, 4, 5]]);
    expect_check("split term delimiter into fold", &mut split, "P6");

    let mut wrong_owner = gallery.clone();
    change_field(&mut wrong_owner, 0, "/effect/static", json!("cast-limit"));
    expect_check(
        "legend rule with different AST owner",
        &mut wrong_owner,
        "P6",
    );

    let mut grant = gallery.clone();
    change_field(
        &mut grant,
        0,
        "/effect",
        json!({"gained":"quoted", "ability":{"kind":"static"}}),
    );
    block_mut(&mut grant, 0)["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"path":"/effect/ability", "basis":"recorded", "span":[[0,2,4]]}));
    expect_check("quoted term claimed as an ability", &mut grant, "P6");

    for (label, from, to) in [
        ("different quoted phrase", "legend rule", "legend role"),
        ("legend rule with different clause shape", "apply", "exist"),
    ] {
        let mut row = gallery.clone();
        // Equal-width substitutions on this unedited face keep every token
        // range valid. Rehash both text bases and retain the claimed AST.
        assert_eq!(from.len(), to.len());
        let original = row["source"]["oracle_text"].as_str().unwrap();
        let text = original.replace(from, to);
        assert_ne!(text, original);
        assert_eq!(row["printed"]["faces"][0]["edits"], json!([]));
        for basis in ["original", "normalized"] {
            row["printed"]["faces"][0][basis]["sha256"] = json!(sha256(text.as_bytes()));
        }
        row["source"]["oracle_text"] = json!(text);
        row["faces"][0]["result"]["lines"][0]["text"] = json!(text);
        expect_check(label, &mut row, "P6");
    }

    let shelkin: Value = serde_json::from_str(&rows[&SHELKIN]).unwrap();
    let mut cross = shelkin.clone();
    fact_mut(&mut cross, 0, "form", "other")["tok"] = json!([0, 9, 11]);
    expect_check("term fact spans closing delimiter", &mut cross, "P7");
    let mut wrong_owner = shelkin.clone();
    fact_mut(&mut wrong_owner, 0, "form", "other")["at"] = json!("");
    expect_check("term fact assigned to ancestor", &mut wrong_owner, "P7");
    let mut wrong_family = shelkin;
    change_field(
        &mut wrong_family,
        0,
        &format!("{REMOVAL}/abilities/0/keyword/keyword"),
        json!("landwalk"),
    );
    expect_check(
        "quoted keyword with different family",
        &mut wrong_family,
        "P6",
    );

    // Remove the grant's AST and all claims on the quoted activation. The
    // replayed quote pair must still have an owner in a successfully read block.
    const GRANT: &str = "/effects/0/steps/0/abilities/0";
    let mut unowned: Value = serde_json::from_str(&rows[&SPARA]).unwrap();
    change_field(&mut unowned, 1, "/effects/0/steps/0/abilities", json!([]));
    node_mut(&mut unowned, 1, "")["span"] = json!([[1, 0, 12], [1, 23, 44]]);
    node_mut(&mut unowned, 1, "/effects/0")["span"] = json!([[1, 9, 12], [1, 23, 31]]);
    node_mut(&mut unowned, 1, "/effects/0/steps/0")["span"] = json!([[1, 9, 12]]);
    let printed = block_mut(&mut unowned, 1);
    printed["nodes"].as_array_mut().unwrap().retain(|node| {
        let path = node["path"].as_str().unwrap();
        path != GRANT && !path.starts_with(&format!("{GRANT}/"))
    });
    printed["facts"].as_array_mut().unwrap().retain(|fact| {
        let start = fact["tok"][1].as_u64().unwrap();
        !(12..23).contains(&start)
    });
    expect_check(
        "unowned ability quote without span or facts",
        &mut unowned,
        "P6",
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
    check_quoted_punctuation(&rows);
    check_quoted_terms(&rows);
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
