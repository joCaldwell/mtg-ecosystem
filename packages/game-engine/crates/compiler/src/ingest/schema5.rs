use super::{Failure, RawValue, RecordSource, decode, invalid, printed};
use mtg_contracts::{AcceptedArchive, ArchivePins, Sha256Sink, sha256};
use mtg_oracle_ast::{printed::*, vocab::PRINTED_VOCABULARY_SHA256};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Status {
    Parsed,
    Unsupported,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Schema5Record {
    pub(super) record_type: String,
    pub(super) source_index: u32,
    pub(super) oracle_identity: String,
    pub(super) source_sha256: String,
    pub(super) source: Box<RawValue>,
    pub(super) status: Status,
    pub(super) faces: Vec<Schema5Face>,
    #[serde(default, deserialize_with = "present")]
    pub(super) ast_sha256: Option<String>,
    pub(super) printed: Box<RawValue>,
    pub(super) printed_sha256: String,
}

// A present hash must be a string. Unsupported cards omit the AST hash.
pub(super) fn present<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

fn raw_present<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Box<RawValue>>, D::Error> {
    Box::<RawValue>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub(super) enum FaceStatus {
    Attempted,
    MissingOracleText,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Schema5Face {
    pub status: FaceStatus,
    pub source_face_index: u32,
    #[serde(default, deserialize_with = "raw_present")]
    pub result: Option<Box<RawValue>>,
    #[serde(default, deserialize_with = "present")]
    pub name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Excluded {
    record_type: String,
    source_index: u32,
    oracle_identity: String,
    source_sha256: String,
    source: Box<RawValue>,
    status: String,
    reason: String,
}

impl Schema5Record {
    fn read(raw: &str) -> Result<Self, Failure> {
        decode(raw, "printed.P1")
    }
}

fn failure(error: Failure) -> String {
    format!("{}: {}", error.path, error.reason)
}

pub(crate) struct Schema5Evidence<'a> {
    pins: &'a ArchivePins,
    source_hash: Sha256Sink,
    evidence_hash: Sha256Sink,
    names: printed::NameCatalog,
    claims: printed::NameClaims,
    input_records: u32,
    bytes: u64,
    max_line: usize,
}

/// Whole-archive intake accepts only the current registered header.
pub(crate) fn current_manifest(header: &str) -> Result<&'static AcceptedArchive, String> {
    mtg_contracts::accepted_manifest(header)
}

/// Whole-archive evidence of the current cut: every row is a verified
/// schema-5 row, and the population and digests are checked at the end.
pub(crate) struct CurrentEvidence<'a>(Schema5Evidence<'a>);

impl<'a> CurrentEvidence<'a> {
    pub(crate) fn new(archive: &'a AcceptedArchive, header_bytes: usize) -> Result<Self, String> {
        Schema5Evidence::new(archive, header_bytes).map(Self)
    }

    pub(crate) fn record(
        &mut self,
        raw: &str,
        line_bytes: usize,
        line: usize,
    ) -> Result<VerifiedRow, String> {
        self.0.record(raw, line_bytes, line)
    }

    pub(super) fn admit(&mut self, checked: CheckedRow) -> Result<VerifiedRow, String> {
        self.0.admit(checked)
    }

    pub(crate) fn finish(self) -> Result<(), String> {
        self.0.finish()
    }

    /// Verify a single archive row after the archive file's SHA-256 has been
    /// checked against its registered manifest.
    pub(crate) fn verify_one(
        archive: &'a AcceptedArchive,
        raw: &str,
        line_bytes: usize,
        line: usize,
    ) -> Result<VerifiedRow, String> {
        checked_pins(archive)?;
        verify(raw, line_bytes, line).map(|checked| checked.row)
    }
}

impl<'a> Schema5Evidence<'a> {
    pub(crate) fn new(archive: &'a AcceptedArchive, header_bytes: usize) -> Result<Self, String> {
        Ok(Self {
            pins: checked_pins(archive)?,
            source_hash: Sha256Sink::new(),
            evidence_hash: Sha256Sink::new(),
            names: printed::NameCatalog::default(),
            claims: printed::NameClaims::default(),
            input_records: 0,
            bytes: header_bytes as u64,
            max_line: header_bytes,
        })
    }

    pub(crate) fn record(
        &mut self,
        raw: &str,
        line_bytes: usize,
        line: usize,
    ) -> Result<VerifiedRow, String> {
        self.admit(verify(raw, line_bytes, line)?)
    }

    /// Add the next row in archive order to the archive's ordered evidence.
    fn admit(&mut self, checked: CheckedRow) -> Result<VerifiedRow, String> {
        let CheckedRow {
            row,
            claims,
            line_bytes,
            line,
        } = checked;
        self.admit_row(&row, line_bytes)
            .map_err(|err| located(line, err))?;
        self.claims.append(claims);
        Ok(row)
    }

    pub(crate) fn finish(self) -> Result<(), String> {
        if self.input_records != self.pins.input_records
            || self.bytes != self.pins.file_bytes
            || self.max_line != self.pins.max_line_bytes
            || self.source_hash.finalize_hex() != self.pins.canonical_records_sha256
            || self.evidence_hash.finalize_hex() != self.pins.printed_records_sha256
        {
            return Err("schema-5 archive population, size or ordered digest mismatch".into());
        }
        self.names.verify(&self.claims, self.pins)
    }
}

fn checked_pins(archive: &AcceptedArchive) -> Result<&ArchivePins, String> {
    let pins = &archive.pins;
    if pins.printed_schema_sha256 != PRINTED_SCHEMA_SHA256
        || pins.printed_vocabulary_sha256 != PRINTED_VOCABULARY_SHA256
        || pins.printed_generator_sha256 != PRINTED_GENERATOR_SHA256
    {
        return Err("schema-5 printed decoder identity mismatch".into());
    }
    Ok(pins)
}

pub(crate) fn verify_current_fixture(
    archive: &AcceptedArchive,
    raw: &str,
) -> Result<VerifiedRow, Failure> {
    let pins = crate::catalog::REVIEWED
        .as_ref()
        .map_err(|e| invalid("manifest", e))?;
    verify_pinned_fixture(archive, raw, pins)
}

pub(crate) fn verify_pinned_fixture(
    archive: &AcceptedArchive,
    raw: &str,
    pins: &crate::catalog::Reviewed,
) -> Result<VerifiedRow, Failure> {
    checked_pins(archive).map_err(|e| invalid("manifest", e))?;
    let raw = raw.strip_suffix('\n').unwrap_or(raw);
    if !pins.contains(archive, &sha256(raw.as_bytes())) {
        return Err(invalid(
            "record",
            "schema-5 fixture is not a reviewed row of its archive",
        ));
    }
    // A reviewed row carries the corpus-wide name catalog check.
    verify_schema5_row(raw, &mut printed::NameClaims::default())
}

/// The exact source payload and checked results of a schema-5 row. Only the
/// printed verifier can construct this handoff. A valid row can still be
/// excluded, unparsed or outside the compiler's supported card layouts.
#[derive(Debug)]
pub(crate) struct VerifiedRow {
    pub(crate) origin: RecordSource,
    pub(crate) source: Value,
    pub(crate) ast_sha256: Option<String>,
    pub(crate) exclusion: Option<String>,
    pub(super) faces: Vec<Option<printed::ArchivedResult>>,
    printed_sha256: String,
}

impl VerifiedRow {
    pub(crate) fn failed_face_location(&self) -> Option<String> {
        self.faces.iter().enumerate().find_map(|(i, face)| {
            let Some(result) = face else {
                return Some(format!("/faces/{i}"));
            };
            result
                .lines
                .iter()
                .position(|line| !line.ok)
                .map(|j| format!("/faces/{i}/result/lines/{j}"))
                .or_else(|| (!result.ok).then(|| format!("/faces/{i}/result")))
        })
    }

    /// `(face, line, code)` for each failed line, `unparsed:<construct>`,
    /// and each face without oracle text, `unparsed:missing-text`.
    pub(crate) fn unparsed_lines(&self) -> Vec<(usize, Option<usize>, String)> {
        let mut out = vec![];
        for (i, face) in self.faces.iter().enumerate() {
            let Some(result) = face else {
                out.push((i, None, "unparsed:missing-text".into()));
                continue;
            };
            for (j, line) in result.lines.iter().enumerate().filter(|(_, line)| !line.ok) {
                let code = line
                    .construct
                    .as_deref()
                    .map_or("unparsed".into(), |c| format!("unparsed:{c}"));
                out.push((i, Some(j), code));
            }
        }
        out
    }

    pub(crate) fn blocks(&self) -> impl Iterator<Item = &Value> {
        self.faces
            .iter()
            .flatten()
            .filter(|result| result.ok)
            .flat_map(|result| result.lines.iter().filter_map(|line| line.ability.as_ref()))
    }
}

/// A row that passed every check that needs no other row. Only
/// [`Schema5Evidence::admit`] makes it part of the archive's evidence.
pub(super) struct CheckedRow {
    pub(super) row: VerifiedRow,
    claims: printed::NameClaims,
    line_bytes: usize,
    line: usize,
}

fn located(line: usize, error: Failure) -> String {
    format!("archive line {line}: {}", failure(error))
}

/// Check one row by itself, in any order and on any thread.
pub(super) fn verify(raw: &str, line_bytes: usize, line: usize) -> Result<CheckedRow, String> {
    let mut claims = printed::NameClaims::default();
    let row = if line_bytes != raw.len() + 1 || !raw.starts_with('{') || !raw.ends_with('}') {
        Err(invalid(
            "record",
            "schema-5 archive requires an exact JSON object followed by LF",
        ))
    } else {
        verify_schema5_row(raw, &mut claims)
    }
    .map_err(|err| located(line, err))?;
    Ok(CheckedRow {
        row,
        claims,
        line_bytes,
        line,
    })
}

impl Schema5Evidence<'_> {
    fn admit_row(&mut self, row: &VerifiedRow, line_bytes: usize) -> Result<(), Failure> {
        if row.origin.source_index != self.input_records
            || self.input_records >= self.pins.input_records
        {
            return Err(invalid(
                "record",
                "schema-5 source index is out of sequence",
            ));
        }
        self.input_records += 1;
        self.bytes += line_bytes as u64;
        self.max_line = self.max_line.max(line_bytes);
        self.source_hash.update(row.origin.source.get().as_bytes());
        self.source_hash.update(b"\n");
        self.evidence_hash.update(
            format!(
                "{}\t{}\t{}\n",
                row.origin.source_index, row.origin.oracle_identity, row.printed_sha256
            )
            .as_bytes(),
        );
        self.names
            .add_source(&row.source)
            .map_err(|e| invalid("source", e))
    }
}

fn verify_schema5_row(raw: &str, claims: &mut printed::NameClaims) -> Result<VerifiedRow, Failure> {
    // Choose the exclusion envelope within the cut, never the wire schema.
    #[derive(Deserialize)]
    struct RowStatus {
        status: String,
    }
    let status: RowStatus =
        serde_json::from_str(raw).map_err(|e| invalid("printed.P1", e.to_string()))?;
    let (record_type, row) = if status.status == "excluded" {
        let r: Excluded = decode(raw, "printed.P1")?;
        if r.status != "excluded" || r.reason.is_empty() {
            return Err(invalid("printed.P1", "invalid exclusion"));
        }
        let origin = RecordSource {
            source_index: r.source_index,
            oracle_identity: r.oracle_identity,
            source_sha256: r.source_sha256,
            source: r.source,
        };
        let source = origin.checked_json("record", "invalid schema-5 source identity or hash")?;
        (
            r.record_type,
            VerifiedRow {
                origin,
                source,
                ast_sha256: None,
                exclusion: Some(r.reason),
                faces: vec![],
                printed_sha256: "excluded".into(),
            },
        )
    } else {
        let r = Schema5Record::read(raw)?;
        let origin = RecordSource {
            source_index: r.source_index,
            oracle_identity: r.oracle_identity,
            source_sha256: r.source_sha256,
            source: r.source,
        };
        let source = origin.checked_json("printed.P2/source", "source SHA-256 mismatch")?;
        if sha256(r.printed.get().as_bytes()) != r.printed_sha256 {
            return Err(invalid("printed.P1", "printed SHA-256 mismatch"));
        }
        let evidence = PrintedCard::decode(r.printed.get())
            .map_err(|e| invalid("printed.P1", e.to_string()))?;
        let (ast_sha256, faces) = printed::verify(&source, &r.faces, &evidence, claims)?;
        if ast_sha256.is_some() != matches!(r.status, Status::Parsed) || ast_sha256 != r.ast_sha256
        {
            return Err(invalid(
                "printed.P1",
                "legacy AST hash or card status differs",
            ));
        }
        (
            r.record_type,
            VerifiedRow {
                origin,
                source,
                ast_sha256,
                exclusion: None,
                faces,
                printed_sha256: r.printed_sha256,
            },
        )
    };
    if record_type != "card"
        || !mtg_contracts::bulk_catalog::is_oracle_id(&row.origin.oracle_identity)
        || row.source["oracle_id"] != row.origin.oracle_identity
    {
        return Err(invalid(
            "record",
            "invalid schema-5 source identity or hash",
        ));
    }
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ID: &str = "12345678-1234-1234-1234-123456789abc";

    fn print_row(orig: &str, norm: &str) -> Value {
        let ab = json!({"kind":"spell","effects":[{"effect":"draw","count":{"amount":"fixed","value":3},"target":{"selectionId":"line:0:1"}}]});
        let tokens: Vec<_> = norm.split_ascii_whitespace().enumerate().scan(0, |st, (i, w)| {
            let n = [*st, *st + w.len()];
            *st = n[1] + 1;
            let o = if i == 0 { [0, 7] } else { n.map(|x| x + 6) };
            Some(json!({"t": if i == 0 { "selfref" } else { "word" }, "n": n, "o": o, "grammarIndex": i}))
        }).collect();
        let src = json!({"oracle_id":ID,"name":"Example","layout":"normal","oracle_text":orig,"type_line":"Sorcery"});
        let blocks = json!([{"status":"read","lines":[0,1],"n":[0,norm.len()],
            "nodes":[{"path":"","basis":"hull","span":[[0,0,3]]},{"path":"/effects/0","basis":"recorded","span":[[0,0,3]]},{"path":"/effects/0/count","basis":"recorded","span":[[0,2,3]]},{"path":"/effects/0/target","basis":"recorded","span":[[0,1,2]]}],
            "facts":[{"fact":"target","at":"/effects/0/target","tok":[0,1,2],"field":"/effects/0/target/selectionId","targetIndex":0,"scope":"","selectionId":"line:0:1"},
                {"fact":"quantity","at":"/effects/0/count","tok":[0,2,3],"field":"/effects/0/count/value","form":"word","value":3}]}]);
        json!({
            "recordType":"card","sourceIndex":0,"oracleIdentity":ID,"sourceSha256":sha256(src.to_string().as_bytes()),"source":src,"status":"parsed",
            "faces":[{"status":"attempted","sourceFaceIndex":0,"result":{"name":"Example","ok":true,"lines":[{"text":norm,"ok":true,"ability":ab}],"abilities":[ab]}}],
            "astSha256":sha256(json!([[ab]]).to_string().as_bytes()),
            "printed":{"artifactKind":"oracle-printed-evidence","schemaVersion":1,"faces":[{"sourceFaceIndex":0,"status":"read",
                "original":{"bytes":orig.len(),"sha256":sha256(orig.as_bytes())},
                "normalized":{"bytes":norm.len(),"sha256":sha256(norm.as_bytes())},
                "edits":[{"edit":"self-name","form":"full","o":[0,7],"n":[0,1]}],
                "lines":[{"status":"lexed","sourceId":"line:0","n":[0,norm.len()],"tokens":tokens}],
                "removedReminders":[],"blocks":blocks}]}
        })
    }

    #[test]
    fn schema5_cut_registration_and_printed_integrity_checks() {
        let reg = mtg_contracts::accepted_archives().unwrap();
        assert!(reg.iter().all(
            |a| a.pins.printed_generator_sha256 == PRINTED_GENERATOR_SHA256
                && Schema5Evidence::new(a, 0).is_ok()
        ));
        let mut other = reg[0].clone();
        other.pins.printed_generator_sha256 = sha256(b"other");
        assert!(
            Schema5Evidence::new(&other, 0).err().as_deref()
                == Some("schema-5 printed decoder identity mismatch")
        );

        let mut base = print_row("Example target three", "~ target three");
        base["printedSha256"] = sha256(base["printed"].to_string().as_bytes()).into();
        let verify =
            |r: &Value| verify_schema5_row(&r.to_string(), &mut printed::NameClaims::default());
        verify(&base).unwrap();
        for spec in [
            r#"P1|/printedSha256|"stale""#,
            "P2|/printed/faces/0/original/bytes|2",
            r#"P3|/printed/faces/0/edits/0/form|"first-word""#,
            "P4|/printed/faces/0/lines/0/tokens/1/o|[7,13]",
            "P6|/printed/faces/0/blocks/0/lines|[0,0]",
            "P6|/printed/faces/0/blocks/0/nodes/0/span|[[0,0,4]]",
            "P6|/faces/0/result/abilities/0/effects/0/count/value|2",
            r#"P7|/printed/faces/0/blocks/0/facts/1/at|"/effects/0""#,
            "P7|/printed/faces/0/blocks/0/facts/1/tok|[0,2,4]",
        ] {
            let p: Vec<_> = spec.split('|').collect();
            let mut row = base.clone();
            *row.pointer_mut(p[1]).unwrap() = serde_json::from_str(p[2]).unwrap();
            if p[0] != "P1" {
                row["printedSha256"] = sha256(row["printed"].to_string().as_bytes()).into();
            }
            assert!(
                verify(&row).err().unwrap().path.rsplit(['.', '/']).next() == Some(p[0]),
                "{spec}"
            );
        }
        base["source"]["oracle_text"] = "Example target twice".into();
        base["sourceSha256"] = sha256(base["source"].to_string().as_bytes()).into();
        assert!(verify(&base).err().unwrap().path.ends_with("/P2"));
    }
}
