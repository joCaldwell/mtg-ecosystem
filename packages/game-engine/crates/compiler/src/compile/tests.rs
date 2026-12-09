use super::*;

const PRODUCER: &str = "0000000000000000000000000000000000000000000000000000000000000001";
const OTHER: &str = "0000000000000000000000000000000000000000000000000000000000000002";

fn newest() -> &'static AcceptedArchive {
    mtg_contracts::accepted_archives().unwrap().first().unwrap()
}

fn current() -> Value {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let mut hits = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy();
            n.starts_with("compile-inputs-") && n.ends_with(".json")
        })
        .map(|p| strict_read::<Value>(&fs::read_to_string(p).unwrap()).unwrap())
        .filter(|v| v["archive"]["headerSha256"] == newest().manifest_sha256);
    let found = hits.next().expect("R7 compile inputs");
    assert!(hits.next().is_none());
    found
}

fn read(m: &Value) -> Result<FrozenInputs, CompileError> {
    FrozenInputs::read(&m.to_string())
}

fn local_manifest(dir: &Path, edit: impl FnOnce(&mut Value)) -> PathBuf {
    let mut m = current();
    for (k, body) in [("oracle", "oracle bytes"), ("paperEvidence", "paper bytes")] {
        fs::write(dir.join(k), body).unwrap();
        (m[k]["path"], m[k]["bytes"], m[k]["sha256"]) =
            (k.into(), body.len().into(), sha256(body.as_bytes()).into());
    }
    edit(&mut m);
    let path = dir.join("inputs.json");
    fs::write(&path, m.to_string()).unwrap();
    path
}

#[test]
fn frozen_inputs_pins_logical_identity_and_checks() {
    let r7 = current();
    let inputs = read(&r7).unwrap();
    assert!(
        (
            inputs.archive.sha256.as_str(),
            inputs.compiler.build_id.as_deref()
        ) == (newest().file_sha256.as_str(), None)
    );
    let logical = inputs.logical();
    for p in "/oracle/path /paperEvidence/path /archive/file /r6/archiveManifest /r6/legacyArchive /r6/rulesPath /compiler/buildId".split(' ') {
        assert!(logical.pointer(p).is_none(), "{p}");
    }
    assert!(
        (&logical["r6"]["printed"], &logical["r6"]["nameCatalog"])
            == (&r7["r6"]["printed"], &r7["r6"]["nameCatalog"])
    );

    let mut moved = r7.clone();
    (
        moved["oracle"]["path"],
        moved["archive"]["file"],
        moved["r6"]["rulesPath"],
        moved["compiler"]["buildId"],
    ) = (
        "elsewhere/oracle.json".into(),
        "renamed.jsonl".into(),
        "elsewhere/rules.txt".into(),
        PRODUCER.into(),
    );
    assert!(
        read(&moved).unwrap().logical() == logical
            && check_compiler(&inputs, PRODUCER).is_ok()
            && check_registration(&inputs).unwrap().cut == ArchiveCut::R7
    );

    let mut m = r7.clone();
    m["schemaVersion"] = 1.into();
    assert!(matches!(read(&m), Err(CompileError::Input(e)) if e.contains("schemaVersion")));
    let mut m = r7.clone();
    m["r6"]["nameCatalog"]["path"] = "unpinned.json".into();
    assert!(matches!(read(&m), Err(CompileError::Input(e)) if e.contains("/r6/nameCatalog/path")));

    for p in "/r6 /r6/printed/recordsSha256 /oracle/sha256 /paperEvidence/path /scope /rules/sha256 /reader/sourceSha256 /archive/sha256 /archive/headerSha256 /compiler/irVersion /r6/rulesPath /r6/nameCatalog/names".split(' ') {
        let mut m = r7.clone();
        let (par, key) = p.rsplit_once('/').unwrap();
        m.pointer_mut(par).unwrap().as_object_mut().unwrap().remove(key);
        assert!(matches!(read(&m), Err(CompileError::Input(e)) if e.contains(p)), "{p}");
    }
    for (k1, k2, msg) in [
        ("archive", "bytes", "missing pin `/archive/bytes`"),
        ("compiler", "buildId", "null pin `/compiler/buildId`"),
    ] {
        let mut m = r7.clone();
        m[k1][k2] = Value::Null;
        assert!(read(&m).unwrap_err() == CompileError::Input(msg.into()));
    }
    for p in "/r6/printed/schemaSha256 /r6/printed/vocabularySha256 /r6/printed/generatorSha256 /r6/printed/recordsSha256 /r6/nameCatalog/sha256".split(' ') {
        let mut m = r7.clone();
        *m.pointer_mut(p).unwrap() = PRODUCER.into();
        assert!(matches!(check_registration(&read(&m).unwrap()), Err(CompileError::Registration(_))));
    }

    let dir = std::env::temp_dir().join(format!("mtg-compile-id-{}", process::id()));
    let _ = fs::remove_dir_all(&dir);
    let cache = dir.join("cache");
    fs::create_dir_all(&cache).unwrap();
    let run = |edit: fn(&mut Value)| {
        format!(
            "{:?}",
            identity(&local_manifest(&dir, edit), &cache, PRODUCER).unwrap_err()
        )
    };
    for (edit, needle) in [
        (
            (|m: &mut Value| m["paperEvidence"]["sha256"] = sha256(b"other").into())
                as fn(&mut Value),
            "paperEvidence sha256 mismatch",
        ),
        (
            |m| m["oracle"]["bytes"] = 99.into(),
            "oracle byte length mismatch",
        ),
        (|_| {}, "differs from the registered archive"),
        (
            |m| m["archive"]["headerSha256"] = PRODUCER.into(),
            "is not registered",
        ),
        (
            |m| m["archive"]["sha256"] = PRODUCER.into(),
            "registered full-file pin",
        ),
        (|m| m["compiler"]["buildId"] = OTHER.into(), OTHER),
        (|m| m["rules"]["edition"] = "2020-01-01".into(), "Compiler("),
    ] {
        assert!(run(edit).contains(needle), "{needle}");
    }

    let manifest = local_manifest(&dir, |_| {});
    fs::remove_file(dir.join("oracle")).unwrap();
    std::os::unix::fs::symlink(dir.join("paperEvidence"), dir.join("oracle")).unwrap();
    assert!(
        matches!(identity(&manifest, &cache, PRODUCER), Err(CompileError::Input(e)) if e.contains("is not a regular file"))
    );
    fs::remove_dir_all(dir).unwrap();
}
