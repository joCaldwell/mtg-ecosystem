use super::*;

const PRODUCER: &str = "0000000000000000000000000000000000000000000000000000000000000001";

/// The newest registered R7 header, the only whole-archive compile input.
/// `scripts/archive-cut.py register` replaces its row and compile inputs.
fn newest() -> &'static AcceptedArchive {
    mtg_contracts::accepted_archives().unwrap().first().unwrap()
}

/// The compile inputs of the newest registered R7 header.
fn current_text() -> String {
    let newest = newest();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let mut matches = fs::read_dir(&fixtures)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy();
            name.starts_with("compile-inputs-") && name.ends_with(".json")
        })
        .map(|path| fs::read_to_string(path).unwrap())
        .filter(|text| {
            strict_read::<Value>(text).unwrap()["archive"]["headerSha256"] == newest.manifest_sha256
        });
    let text = matches.next().expect("newest R7 header has compile inputs");
    assert!(
        matches.next().is_none(),
        "newest R7 header has one compile inputs file"
    );
    text
}

fn current() -> Value {
    strict_read(&current_text()).unwrap()
}

fn read(manifest: &Value) -> Result<FrozenInputs, CompileError> {
    FrozenInputs::read(&manifest.to_string())
}

fn scratch(label: &str) -> PathBuf {
    for attempt in 0.. {
        let dir =
            std::env::temp_dir().join(format!("mtg-compile-{label}-{}-{attempt}", process::id()));
        match fs::create_dir(&dir) {
            Ok(()) => {
                fs::create_dir(dir.join("cache")).unwrap();
                return dir;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("cannot create {}: {e}", dir.display()),
        }
    }
    unreachable!()
}

/// A manifest in `dir` whose Oracle and paper-evidence pins name small local
/// files with their real lengths and digests.
fn local_manifest(dir: &Path, edit: impl FnOnce(&mut Value)) -> PathBuf {
    let mut manifest = current();
    for (key, body) in [("oracle", "oracle bytes"), ("paperEvidence", "paper bytes")] {
        fs::write(dir.join(key), body).unwrap();
        manifest[key]["path"] = key.into();
        manifest[key]["bytes"] = body.len().into();
        manifest[key]["sha256"] = sha256(body.as_bytes()).into();
    }
    edit(&mut manifest);
    let path = dir.join("inputs.json");
    fs::write(&path, manifest.to_string()).unwrap();
    path
}

#[test]
fn current_manifest_pins_everything_and_logical_identity_drops_locations() {
    let r7 = current();
    let inputs = read(&r7).unwrap();
    assert_eq!(inputs.archive.sha256, newest().file_sha256);
    assert_eq!(inputs.compiler.build_id, None);
    let logical = inputs.logical();
    for pointer in [
        "/oracle/path",
        "/paperEvidence/path",
        "/archive/file",
        "/r6/archiveManifest",
        "/r6/legacyArchive",
        "/r6/rulesPath",
        "/compiler/buildId",
    ] {
        assert_eq!(logical.pointer(pointer), None, "{pointer}");
    }
    assert_eq!(logical["r6"]["printed"], r7["r6"]["printed"]);
    assert_eq!(logical["r6"]["nameCatalog"], r7["r6"]["nameCatalog"]);
    // Relocating every file leaves the logical identity unchanged.
    let mut moved = r7.clone();
    moved["oracle"]["path"] = "elsewhere/oracle.json".into();
    moved["archive"]["file"] = "renamed.jsonl".into();
    moved["r6"]["rulesPath"] = "elsewhere/rules.txt".into();
    moved["compiler"]["buildId"] = PRODUCER.into();
    assert_eq!(read(&moved).unwrap().logical(), logical);
    // The tracked manifest is the promoted current-cut registration.
    check_compiler(&inputs, PRODUCER).unwrap();
    let registration = check_registration(&inputs).unwrap();
    assert_eq!(registration.cut, ArchiveCut::R7);
}

#[test]
fn r7_requires_its_versioned_pins() {
    let r7 = current();
    let mut downgraded = r7.clone();
    downgraded["schemaVersion"] = 1.into();
    assert!(
        matches!(read(&downgraded), Err(CompileError::Input(e)) if e.contains("schemaVersion"))
    );
    let mut unpinned = r7.clone();
    unpinned.as_object_mut().unwrap().remove("r6");
    assert!(matches!(read(&unpinned), Err(CompileError::Input(e)) if e.contains("`/r6`")));
    let mut missing = r7.clone();
    missing["r6"]["printed"]
        .as_object_mut()
        .unwrap()
        .remove("recordsSha256");
    assert!(
        matches!(read(&missing), Err(CompileError::Input(e)) if e.contains("/r6/printed/recordsSha256"))
    );
    let mut extra = r7.clone();
    extra["r6"]["nameCatalog"]["path"] = "unpinned.json".into();
    assert!(
        matches!(read(&extra), Err(CompileError::Input(e)) if e.contains("/r6/nameCatalog/path"))
    );
    for pointer in [
        "/r6/printed/schemaSha256",
        "/r6/printed/vocabularySha256",
        "/r6/printed/generatorSha256",
        "/r6/printed/recordsSha256",
        "/r6/nameCatalog/sha256",
    ] {
        let mut changed = r7.clone();
        *changed.pointer_mut(pointer).unwrap() = PRODUCER.into();
        assert!(matches!(
            check_registration(&read(&changed).unwrap()),
            Err(CompileError::Registration(_))
        ));
    }
}

#[test]
fn every_pin_except_build_id_is_mandatory() {
    for pointer in [
        "/oracle/sha256",
        "/paperEvidence/path",
        "/scope",
        "/rules/sha256",
        "/reader/sourceSha256",
        "/archive/sha256",
        "/archive/headerSha256",
        "/compiler/irVersion",
        "/r6/rulesPath",
        "/r6/nameCatalog/names",
    ] {
        let mut manifest = current();
        let (parent, key) = pointer.rsplit_once('/').unwrap();
        manifest
            .pointer_mut(parent)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(key);
        assert_eq!(
            read(&manifest).unwrap_err(),
            CompileError::Input(format!("missing pin `{pointer}`"))
        );
    }
    let mut manifest = current();
    manifest["archive"]["bytes"] = Value::Null;
    assert_eq!(
        read(&manifest).unwrap_err(),
        CompileError::Input("missing pin `/archive/bytes`".into())
    );
    // The optional producer pin may be absent but never null.
    manifest = current();
    manifest["compiler"]["buildId"] = Value::Null;
    assert_eq!(
        read(&manifest).unwrap_err(),
        CompileError::Input("null pin `/compiler/buildId`".into())
    );
}

#[test]
fn source_digest_mismatch_and_symlinks_reject_as_inputs() {
    let dir = scratch("digest");
    let cache = dir.join("cache");
    let manifest = local_manifest(&dir, |m| {
        m["paperEvidence"]["sha256"] = sha256(b"other bytes").into();
    });
    let error = identity(&manifest, &cache, PRODUCER).unwrap_err();
    assert_eq!(
        error,
        CompileError::Input(format!(
            "paperEvidence sha256 mismatch: pinned {}, found {}",
            sha256(b"other bytes"),
            sha256(b"paper bytes")
        ))
    );
    let manifest = local_manifest(&dir, |m| m["oracle"]["bytes"] = 99.into());
    assert!(matches!(
        identity(&manifest, &cache, PRODUCER),
        Err(CompileError::Input(e)) if e.starts_with("oracle byte length mismatch")
    ));
    let manifest = local_manifest(&dir, |_| {});
    fs::remove_file(dir.join("oracle")).unwrap();
    std::os::unix::fs::symlink(dir.join("paperEvidence"), dir.join("oracle")).unwrap();
    assert!(matches!(
        identity(&manifest, &cache, PRODUCER),
        Err(CompileError::Input(e)) if e.contains("is not a regular file")
    ));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn verified_sources_still_need_the_registered_archive_and_this_compiler() {
    let dir = scratch("registration");
    let cache = dir.join("cache");
    // Small local sources verify, but the R7 registration binds the real corpus.
    let manifest = local_manifest(&dir, |_| {});
    assert_eq!(
        identity(&manifest, &cache, PRODUCER).unwrap_err(),
        CompileError::Registration(
            "pinned reader or Oracle identity differs from the registered archive".into()
        )
    );
    let manifest = local_manifest(&dir, |m| m["archive"]["headerSha256"] = PRODUCER.into());
    assert!(matches!(
        identity(&manifest, &cache, PRODUCER),
        Err(CompileError::Registration(e)) if e.contains("is not registered")
    ));
    let manifest = local_manifest(&dir, |m| m["archive"]["sha256"] = PRODUCER.into());
    assert!(matches!(
        identity(&manifest, &cache, PRODUCER),
        Err(CompileError::Registration(e)) if e.contains("registered full-file pin")
    ));
    let other = "0000000000000000000000000000000000000000000000000000000000000002";
    let manifest = local_manifest(&dir, |m| m["compiler"]["buildId"] = other.into());
    assert_eq!(
        identity(&manifest, &cache, PRODUCER).unwrap_err(),
        CompileError::Compiler(format!(
            "pinned build {other} differs from this binary's {PRODUCER}"
        ))
    );
    let manifest = local_manifest(&dir, |m| m["rules"]["edition"] = "2020-01-01".into());
    assert!(matches!(
        identity(&manifest, &cache, PRODUCER),
        Err(CompileError::Compiler(_))
    ));
    fs::remove_dir_all(dir).unwrap();
}
