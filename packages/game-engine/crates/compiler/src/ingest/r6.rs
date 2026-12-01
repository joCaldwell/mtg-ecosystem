use super::{CardInput, Failure, RawValue, RecordSource, decode, invalid, printed};
use mtg_contracts::{AcceptedArchive, ArchiveCut, R6Pins, Sha256Sink, sha256};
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

/// Printed generators whose output this decoder is. The registered R6 v4
/// generator (`436b1b17…`) emitted this exact `printed.rs` and `vocab.rs`
/// except the `PRINTED_GENERATOR_SHA256` line; grammar batch 1 moved the
/// generator only to change the legacy AST decoder and its freeze pin.
/// The registered grammar batch 2 cut (`35757d79…`) is that generator;
/// binder registry tranche 2 moved it again only to add `Serialize` to the
/// legacy AST, and the binder's retirement only to drop the resolution types
/// from it. `v4_generator_entry_is_this_printed_decoder` proves the
/// equality; when it fails the printed decoder changed and the older entries
/// must go.
const ACCEPTED_PRINTED_GENERATORS: [&str; 3] = [
    PRINTED_GENERATOR_SHA256,
    R6_BATCH2_PRINTED_GENERATOR_SHA256,
    R6_V4_PRINTED_GENERATOR_SHA256,
];
const R6_BATCH2_PRINTED_GENERATOR_SHA256: &str =
    "35757d7908e9c00dc77ee9545057668eae970f4c92fc40d64331ae1f6f118332";
const R6_V4_PRINTED_GENERATOR_SHA256: &str =
    "436b1b172a982c79711de3e6479451431e5645a9ee897fbe45af0f216f2dfa9e";

pub(crate) struct ArchiveEvidence<'a>(Option<Schema5Evidence<'a>>);

struct Schema5Evidence<'a> {
    read_record: Schema5Reader,
    pins: &'a R6Pins,
    source_hash: Sha256Sink,
    evidence_hash: Sha256Sink,
    names: printed::NameCatalog,
    claims: printed::NameClaims,
    input_records: u32,
    bytes: u64,
    max_line: usize,
}

/// The one archive cut whole-archive compile, bulk and coverage accept, and
/// within it only the newest registered header. Older cuts and superseded
/// headers are frozen: `catalog verify` byte-checks their registered pins
/// without decoding, and no whole-archive path reads them, so a removed AST
/// variant never needs a reader for old rows. Their fixture rows lower only
/// while their AST still decodes.
pub(crate) const CURRENT_CUT: ArchiveCut = ArchiveCut::R7;

/// Reject a registered archive of a frozen cut, or a superseded header of the
/// current cut, on a whole-archive path.
pub(crate) fn current_cut(archive: &AcceptedArchive) -> Result<&AcceptedArchive, String> {
    if archive.cut != CURRENT_CUT {
        return Err(format!(
            "archive cut {:?} is frozen; whole-archive compile, bulk and coverage read only {CURRENT_CUT:?}",
            archive.cut
        ));
    }
    let newest = mtg_contracts::accepted_archives()?
        .iter()
        .rfind(|entry| entry.cut == CURRENT_CUT)
        .ok_or("no current archive cut is registered")?;
    if newest.manifest_sha256 != archive.manifest_sha256 {
        return Err(format!(
            "archive header {} is superseded by {}; whole-archive compile, bulk and coverage read only the newest {CURRENT_CUT:?} header",
            archive.manifest_sha256, newest.manifest_sha256
        ));
    }
    Ok(archive)
}

/// The registered archive named by `header`, which must be of the current cut.
pub(crate) fn current_manifest(header: &str) -> Result<&'static AcceptedArchive, String> {
    let archive = mtg_contracts::accepted_manifest(header)?;
    current_cut(archive)?;
    Ok(archive)
}

/// Whole-archive evidence of the [`CURRENT_CUT`]: every row is a verified
/// schema-5 row, and the population and digests are checked at the end.
pub(crate) struct CurrentEvidence<'a>(Schema5Evidence<'a>);

impl<'a> CurrentEvidence<'a> {
    pub(crate) fn new(archive: &'a AcceptedArchive, header_bytes: usize) -> Result<Self, String> {
        current_cut(archive)?;
        Schema5Evidence::new(archive, Schema5Record::read, header_bytes).map(Self)
    }

    pub(crate) fn record(
        &mut self,
        raw: &str,
        line_bytes: usize,
        line: usize,
    ) -> Result<VerifiedRow, String> {
        self.0
            .record(raw, line_bytes)
            .map_err(|err| format!("archive line {line}: {}", failure(err)))
    }

    pub(crate) fn finish(self) -> Result<(), String> {
        self.0.finish()
    }
}

impl<'a> Schema5Evidence<'a> {
    fn new(
        archive: &'a AcceptedArchive,
        read_record: Schema5Reader,
        header_bytes: usize,
    ) -> Result<Self, String> {
        Ok(Self {
            read_record,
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

    fn finish(self) -> Result<(), String> {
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

/// Frozen-tool evidence for every registered cut (`catalog verify` and
/// `extract`): R5 rows carry no printed evidence and pass through unread.
impl<'a> ArchiveEvidence<'a> {
    pub(crate) fn new(archive: &'a AcceptedArchive, header_bytes: usize) -> Result<Self, String> {
        frozen_schema5_reader(archive.cut)
            .map(|read_record| Schema5Evidence::new(archive, read_record, header_bytes))
            .transpose()
            .map(Self)
    }

    pub(crate) fn record(
        &mut self,
        raw: &str,
        line_bytes: usize,
        line: usize,
    ) -> Result<Option<VerifiedRow>, String> {
        let Some(state) = &mut self.0 else {
            return Ok(None);
        };
        state
            .record(raw, line_bytes)
            .map(Some)
            .map_err(|err| format!("archive line {line}: {}", failure(err)))
    }

    pub(crate) fn finish(self) -> Result<(), String> {
        self.0.map_or(Ok(()), Schema5Evidence::finish)
    }

    pub(crate) fn verify_fixture(
        archive: &'a AcceptedArchive,
        raw: &str,
    ) -> Result<Option<VerifiedRow>, Failure> {
        frozen_schema5_reader(archive.cut)
            .map(|read_record| verify_pinned_fixture(archive, raw, read_record))
            .transpose()
    }
}

type Schema5Reader = fn(&str) -> Result<Schema5Record, Failure>;

fn frozen_schema5_reader(cut: ArchiveCut) -> Option<Schema5Reader> {
    match cut {
        ArchiveCut::R5 => None,
        ArchiveCut::R6 => Some(super::frozen::read_r6),
        ArchiveCut::R7 => Some(Schema5Record::read),
    }
}

fn checked_pins(archive: &AcceptedArchive) -> Result<&R6Pins, String> {
    let pins = archive
        .r6
        .as_ref()
        .ok_or("schema-5 archive has no measured pins")?;
    if pins.printed_schema_sha256 != PRINTED_SCHEMA_SHA256
        || pins.printed_vocabulary_sha256 != PRINTED_VOCABULARY_SHA256
        || !ACCEPTED_PRINTED_GENERATORS.contains(&pins.printed_generator_sha256.as_str())
    {
        return Err("schema-5 printed decoder identity mismatch".into());
    }
    Ok(pins)
}

pub(crate) fn verify_current_fixture(
    archive: &AcceptedArchive,
    raw: &str,
) -> Result<VerifiedRow, Failure> {
    verify_pinned_fixture(archive, raw, Schema5Record::read)
}

fn verify_pinned_fixture(
    archive: &AcceptedArchive,
    raw: &str,
    read_record: Schema5Reader,
) -> Result<VerifiedRow, Failure> {
    checked_pins(archive).map_err(|e| invalid("manifest", e))?;
    let raw = raw.strip_suffix('\n').unwrap_or(raw);
    if !archive.record_sha256.contains(&sha256(raw.as_bytes())) {
        return Err(invalid(
            "record",
            "schema-5 fixture is not pinned to its archive origin",
        ));
    }
    // A reviewed raw-row pin carries the corpus-wide name catalog check.
    verify_schema5_row(raw, read_record, &mut printed::NameClaims::default())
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
    pub(crate) fn card_input(&self) -> CardInput<'_> {
        CardInput::Schema5(self)
    }

    /// Per face, every printed line: (parsed, text, grammar error).
    #[cfg(test)]
    pub(crate) fn probe_lines(&self) -> Vec<Vec<(bool, &str, Option<&str>)>> {
        (self.faces.iter())
            .map(|face| {
                face.as_ref()
                    .map_or_else(Vec::new, |result| result.probe_lines())
            })
            .collect()
    }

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

    pub(crate) fn blocks(&self) -> impl Iterator<Item = &Value> {
        self.faces
            .iter()
            .flatten()
            .filter(|result| result.ok)
            .flat_map(|result| result.lines.iter().filter_map(|line| line.ability.as_ref()))
    }
}

impl Schema5Evidence<'_> {
    fn record(&mut self, raw: &str, line_bytes: usize) -> Result<VerifiedRow, Failure> {
        if line_bytes != raw.len() + 1 || !raw.starts_with('{') || !raw.ends_with('}') {
            return Err(invalid(
                "record",
                "schema-5 archive requires an exact JSON object followed by LF",
            ));
        }
        let row = verify_schema5_row(raw, self.read_record, &mut self.claims)?;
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
            .map_err(|e| invalid("source", e))?;
        Ok(row)
    }
}

fn verify_schema5_row(
    raw: &str,
    read_record: Schema5Reader,
    claims: &mut printed::NameClaims,
) -> Result<VerifiedRow, Failure> {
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
        let r = read_record(raw)?;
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
fn verify_row(
    raw: &str,
    cut: ArchiveCut,
    claims: &mut printed::NameClaims,
) -> Result<VerifiedRow, Failure> {
    verify_schema5_row(raw, frozen_schema5_reader(cut).unwrap(), claims)
}

#[cfg(test)]
mod evidence_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ID: &str = "12345678-1234-1234-1234-123456789abc";

    fn print_row(original: &str, normalized: &str) -> Value {
        let ability = json!({
            "kind": "spell", "effects": [{
                "effect": "draw", "count": {"amount": "fixed", "value": 3},
                "target": {"selectionId": "line:0:1"}
            }]
        });
        let tokens: Vec<_> = normalized.split_ascii_whitespace().enumerate().scan(0, |start, (index, word)| {
            let n = [*start, *start + word.len()];
            *start = n[1] + 1;
            let o = if index == 0 { [0, 7] } else { n.map(|x| x + 6) };
            Some(json!({"t": if index == 0 { "selfref" } else { "word" }, "n": n, "o": o, "grammarIndex": index}))
        }).collect();
        let source = json!({"oracle_id": ID, "name": "Example", "layout": "normal",
            "oracle_text": original, "type_line": "Sorcery"});
        let empty = sha256(b"{}");
        let blocks = json!([{"status":"read","lines":[0,1],"n":[0,normalized.len()],
                    "nodes":[{"path":"","basis":"hull","span":[[0,0,3]]},
                        {"path":"/effects/0","basis":"recorded","span":[[0,0,3]]},
                        {"path":"/effects/0/count","basis":"recorded","span":[[0,2,3]]},
                        {"path":"/effects/0/target","basis":"recorded","span":[[0,1,2]]}],
                    "facts":[{"fact":"target","at":"/effects/0/target","tok":[0,1,2],
                        "field":"/effects/0/target/selectionId","targetIndex":0,"scope":"","selectionId":"line:0:1"},
                        {"fact":"quantity","at":"/effects/0/count","tok":[0,2,3],
                        "field":"/effects/0/count/value","form":"word","value":3}]}]);
        json!({
            "recordType": "card", "sourceIndex": 0, "oracleIdentity": ID,
            "sourceSha256": sha256(source.to_string().as_bytes()), "source": source,
            "status": "parsed", "faces": [{"status":"attempted", "sourceFaceIndex": 0,
                "result":{"name":"Example", "ok":true, "lines":[{"text":normalized, "ok":true, "ability":ability}],
                "abilities":[ability]}}],
            "astSha256": sha256(json!([[ability]]).to_string().as_bytes()),
            "binding": {}, "bindingSha256": empty, "resolution": {}, "resolutionSha256": empty,
            "printed": {"artifactKind":"oracle-printed-evidence", "schemaVersion":1, "faces":[{
                "sourceFaceIndex": 0, "status": "read",
                "original":{"bytes":original.len(),"sha256":sha256(original.as_bytes())},
                "normalized":{"bytes":normalized.len(),"sha256":sha256(normalized.as_bytes())},
                "edits":[{"edit":"self-name","form":"full","o":[0,7],"n":[0,1]}],
                "lines":[{"status":"lexed","sourceId":"line:0","n":[0,normalized.len()],"tokens":tokens}],
                "removedReminders":[],
                "blocks":blocks}]}

        })
    }

    /// The R6 v4 printed decoder, digested without its generator line.
    const V4_PRINTED_RS_WITHOUT_GENERATOR: &str =
        "b6af2c7ab8c85bc3f0a68cf1541a77bd7b46f2a2d1eca11060c4f2b2e77f18c0";
    const V4_VOCAB_RS: &str = "2746c9b1cbcece6286130333af480cdc9e81d1aee4caf1a8079af0ce5c8b7e94";

    #[test]
    fn v4_generator_entry_is_this_printed_decoder() {
        let printed = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../oracle-ast/src/printed.rs"
        ));
        let vocab = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../oracle-ast/src/vocab.rs"
        ));
        let generator_line = "pub const PRINTED_GENERATOR_SHA256: ";
        let (removed, kept): (Vec<_>, Vec<_>) = printed
            .split_inclusive('\n')
            .partition(|line| line.starts_with(generator_line));
        assert_eq!(removed.len(), 1);
        assert_eq!(
            sha256(kept.concat().as_bytes()),
            V4_PRINTED_RS_WITHOUT_GENERATOR
        );
        assert_eq!(sha256(vocab.as_bytes()), V4_VOCAB_RS);
        assert_eq!(
            ACCEPTED_PRINTED_GENERATORS,
            [
                PRINTED_GENERATOR_SHA256,
                R6_BATCH2_PRINTED_GENERATOR_SHA256,
                R6_V4_PRINTED_GENERATOR_SHA256
            ]
        );
    }

    #[test]
    fn reader_opens_every_registered_schema5_cut_and_no_other_generator() {
        let registered: Vec<_> = mtg_contracts::accepted_archives()
            .unwrap()
            .iter()
            .filter(|a| a.cut.is_schema5())
            .collect();
        let generators: Vec<_> = registered
            .iter()
            .map(|a| a.r6.as_ref().unwrap().printed_generator_sha256.as_str())
            .collect();
        assert_eq!(
            generators,
            [
                R6_V4_PRINTED_GENERATOR_SHA256,
                R6_BATCH2_PRINTED_GENERATOR_SHA256,
                // R7 and its grammar batches 1, 2 and 4 share the current generator.
                PRINTED_GENERATOR_SHA256,
                PRINTED_GENERATOR_SHA256,
                PRINTED_GENERATOR_SHA256,
                PRINTED_GENERATOR_SHA256
            ]
        );
        for archive in &registered {
            assert!(ArchiveEvidence::new(archive, 0).is_ok());
        }
        let mut other = registered[0].clone();
        other.r6.as_mut().unwrap().printed_generator_sha256 = sha256(b"another generator");
        assert_eq!(
            ArchiveEvidence::new(&other, 0).err().as_deref(),
            Some("schema-5 printed decoder identity mismatch")
        );
    }

    fn rehash(row: &mut Value) {
        row["printedSha256"] = sha256(row["printed"].to_string().as_bytes()).into();
    }

    #[test]
    fn successful_compiler_result_rejects_an_explicit_null_error() {
        let mut row = print_row("Example target three", "~ target three");
        row["source"]["id"] = json!(ID);
        row["source"]["color_identity"] = json!([]);
        row["source"]["mana_cost"] = json!("{U}");
        row["sourceSha256"] = sha256(row["source"].to_string().as_bytes()).into();
        rehash(&mut row);
        let verify = |row: &Value| {
            verify_row(
                &row.to_string(),
                ArchiveCut::R6,
                &mut printed::NameClaims::default(),
            )
            .unwrap()
        };
        assert!(crate::ingest::read_card(verify(&row).card_input()).is_ok());
        row["faces"][0]["result"]["lines"][0]["error"] = Value::Null;
        let verified = verify(&row);
        assert!(matches!(
            crate::ingest::read_card(verified.card_input()),
            Err(Failure { path, .. }) if path == "faces.result"
        ));
    }

    #[test]
    fn every_printed_integrity_check_rejects_its_own_mutation() {
        let mut baseline = print_row("Example target three", "~ target three");
        rehash(&mut baseline);
        verify_row(
            &baseline.to_string(),
            ArchiveCut::R6,
            &mut printed::NameClaims::default(),
        )
        .unwrap();
        let mutations = [
            ("P1", "/printedSha256".to_owned(), json!("stale")),
            ("P2", "/printed/faces/0/original/bytes".to_owned(), json!(2)),
            (
                "P3",
                "/printed/faces/0/edits/0/form".to_owned(),
                json!("first-word"),
            ),
            (
                "P4",
                "/printed/faces/0/lines/0/tokens/1/o".to_owned(),
                json!([7, 13]),
            ),
            (
                "P5",
                "/printed/faces/0/lines/0/tokens/1/grammarIndex".to_owned(),
                json!(2),
            ),
            (
                "P6",
                "/printed/faces/0/blocks/0/nodes/0/span".to_owned(),
                json!([[0, 0, 2]]),
            ),
            (
                "P7",
                "/printed/faces/0/blocks/0/facts/1/at".to_owned(),
                json!("/effects/0"),
            ),
            (
                "P8",
                "/printed/faces/0/blocks/0/facts/1/value".to_owned(),
                json!(2),
            ),
            (
                "P9",
                "/printed/faces/0/blocks/0/facts/0/targetIndex".to_owned(),
                json!(1),
            ),
            (
                "P10",
                "/printed/faces/0/blocks/0/facts/1/field".to_owned(),
                json!("/effects/0/target"),
            ),
        ];
        for (check, path, value) in mutations {
            let mut row = baseline.clone();
            *row.pointer_mut(&path).unwrap() = value;
            if check != "P1" {
                rehash(&mut row);
            }
            let err = verify_row(
                &row.to_string(),
                ArchiveCut::R6,
                &mut printed::NameClaims::default(),
            )
            .err()
            .unwrap();
            assert_eq!(
                err.path.rsplit(['.', '/']).next(),
                Some(check),
                "{path}: {err:?}"
            );
        }

        // A test that bypasses the whole-file pin still re-reads archived O.
        let mut row = baseline;
        row["source"]["oracle_text"] = "Example target twice".into();
        row["sourceSha256"] = sha256(row["source"].to_string().as_bytes()).into();
        let err = verify_row(
            &row.to_string(),
            ArchiveCut::R6,
            &mut printed::NameClaims::default(),
        )
        .err()
        .unwrap();
        assert!(err.path.ends_with("/P2"), "{err:?}");
    }

    #[test]
    fn hull_clause_runs_are_ordered_and_disjoint_from_children() {
        // Root hull: child `/effects/0` owns tokens 1..3; clauses own 0 and 3.
        let mut baseline = print_row("Example target three now", "~ target three now");
        let nodes = "/printed/faces/0/blocks/0/nodes";
        *baseline.pointer_mut(&format!("{nodes}/0")).unwrap() =
            json!({"path":"","basis":"hull","span":[[0,0,4]],"clauses":[[0,0,1],[0,3,4]]});
        *baseline.pointer_mut(&format!("{nodes}/1/span")).unwrap() = json!([[0, 1, 3]]);
        rehash(&mut baseline);
        verify_row(
            &baseline.to_string(),
            ArchiveCut::R6,
            &mut printed::NameClaims::default(),
        )
        .unwrap();
        let mutations = [
            (
                "overlap with a child",
                json!([[0, 0, 2], [0, 3, 4]]),
                "clause run overlaps a child extent",
            ),
            (
                "duplicate",
                json!([[0, 0, 1], [0, 0, 1], [0, 3, 4]]),
                "clauses: duplicate token run",
            ),
            (
                "out of order",
                json!([[0, 3, 4], [0, 0, 1]]),
                "clauses: token runs out of order",
            ),
            (
                "overlapping",
                json!([[0, 0, 2], [0, 1, 2]]),
                "clauses: overlapping token runs",
            ),
            (
                "mergeable",
                json!([[0, 0, 1], [0, 1, 2]]),
                "clauses: mergeable adjacent token runs",
            ),
            (
                "out of bounds",
                json!([[0, 0, 1], [0, 3, 5]]),
                "clauses: token run out of bounds",
            ),
            (
                "empty",
                json!([[0, 0, 0], [0, 3, 4]]),
                "clauses: empty token run",
            ),
        ];
        for (name, clauses, reason) in mutations {
            let mut row = baseline.clone();
            *row.pointer_mut(&format!("{nodes}/0/clauses")).unwrap() = clauses;
            rehash(&mut row);
            let err = verify_row(
                &row.to_string(),
                ArchiveCut::R6,
                &mut printed::NameClaims::default(),
            )
            .err()
            .unwrap();
            assert!(
                err.path.ends_with("P6") && err.reason.contains(reason),
                "{name}: {err:?}"
            );
        }
        // A clause outside the hull span fails before the union comparison.
        let mut row = baseline.clone();
        *row.pointer_mut(&format!("{nodes}/0/span")).unwrap() = json!([[0, 0, 3]]);
        rehash(&mut row);
        let err = verify_row(
            &row.to_string(),
            ArchiveCut::R6,
            &mut printed::NameClaims::default(),
        )
        .err()
        .unwrap();
        assert!(
            err.path.ends_with("P6") && err.reason.contains("clause run outside the hull span"),
            "{err:?}"
        );
        // A clause run that misses a hull token fails the union comparison.
        let mut row = baseline;
        *row.pointer_mut(&format!("{nodes}/0/clauses")).unwrap() = json!([[0, 0, 1]]);
        rehash(&mut row);
        let err = verify_row(
            &row.to_string(),
            ArchiveCut::R6,
            &mut printed::NameClaims::default(),
        )
        .err()
        .unwrap();
        assert!(
            err.path.ends_with("P6") && err.reason.contains("hull differs"),
            "{err:?}"
        );
    }

    #[test]
    fn r7_rows_are_r6_rows_without_any_binder_field() {
        let mut row = print_row("Example target three", "~ target three");
        rehash(&mut row);
        let read = |row: &Value, cut| {
            verify_row(&row.to_string(), cut, &mut printed::NameClaims::default()).map(|_| ())
        };
        assert!(read(&row, ArchiveCut::R6).is_ok());
        assert!(
            read(&row, ArchiveCut::R7)
                .unwrap_err()
                .reason
                .contains("unknown field")
        );
        let map = row.as_object_mut().unwrap();
        for key in ["binding", "bindingSha256", "resolution", "resolutionSha256"] {
            map.remove(key);
        }
        assert!(read(&row, ArchiveCut::R7).is_ok());
        assert!(read(&row, ArchiveCut::R6).is_ok());
        for key in ["binding", "bindingSha256", "resolution", "resolutionSha256"] {
            let mut stale = row.clone();
            stale[key] = Value::Null;
            assert!(read(&stale, ArchiveCut::R7).is_err(), "{key}");
        }
    }

    #[test]
    fn verified_missing_oracle_text_is_reported_as_an_unparsed_face() {
        use crate::{bulk::OutcomePhase, coverage::RecordAssessment};
        use mtg_contracts::bulk_catalog::BulkStatus;

        let mut row = print_row("Example target three", "~ target three");
        row["source"].as_object_mut().unwrap().remove("oracle_text");
        row["sourceSha256"] = sha256(row["source"].to_string().as_bytes()).into();
        row["status"] = json!("unsupported");
        row.as_object_mut().unwrap().remove("astSha256");
        row["faces"] = json!([{
            "status": "missing-oracle-text", "sourceFaceIndex": 0, "name": "Example"
        }]);
        row["printed"]["faces"] = json!([{
            "status": "missing-oracle-text", "sourceFaceIndex": 0, "field": "absent"
        }]);
        rehash(&mut row);

        for cut in [ArchiveCut::R6, ArchiveCut::R7] {
            if cut == ArchiveCut::R7 {
                let map = row.as_object_mut().unwrap();
                for key in ["binding", "bindingSha256", "resolution", "resolutionSha256"] {
                    map.remove(key);
                }
            }
            let raw = row.to_string();
            let verified = verify_row(&raw, cut, &mut printed::NameClaims::default()).unwrap();
            let archive = mtg_contracts::accepted_archives()
                .unwrap()
                .iter()
                .find(|archive| archive.cut == cut)
                .unwrap();
            assert!(matches!(
                crate::coverage::assess_record(archive, &verified),
                RecordAssessment::Gap {
                    status: BulkStatus::Unparsed,
                    phase: OutcomePhase::Read,
                    reason,
                    location: Some(location),
                } if reason == "status:unparsed" && location == "/faces/0"
            ));
        }
    }

    #[test]
    fn envelopes_are_cut_specific_and_exclusion_has_no_sidecar() {
        let mut row = print_row("Example target three", "~ target three");
        rehash(&mut row);
        assert!(super::super::frozen::read_r5(&row.to_string()).is_err());
        let map = row.as_object_mut().unwrap();
        map.remove("printed");
        map.remove("printedSha256");
        assert!(super::super::frozen::read_r5(&row.to_string()).is_ok());
        assert!(super::super::frozen::read_r6(&row.to_string()).is_err());
        let mut excluded = json!({
            "recordType": "card", "status":"excluded","reason":"layout:token",
            "sourceIndex":0,"oracleIdentity":ID,"source":row["source"],"sourceSha256":row["sourceSha256"],
        });
        let verify = |value: &Value| {
            verify_row(
                &value.to_string(),
                ArchiveCut::R6,
                &mut printed::NameClaims::default(),
            )
        };
        assert!(verify(&excluded).is_ok());
        excluded["printed"] = Value::Null;
        assert_eq!(verify(&excluded).err().unwrap().path, "printed.P1");
    }

    #[test]
    #[ignore = "opt-in full-archive row diagnostic"]
    fn verify_candidate_rows() {
        use std::collections::BTreeMap;
        use std::io::BufRead;
        let path =
            std::env::var_os("MTG_PRINTED_VERIFIER_ROWS").expect("set MTG_PRINTED_VERIFIER_ROWS");
        let mut lines = std::io::BufReader::new(std::fs::File::open(path).unwrap()).lines();
        let header = lines.next().expect("archive header").unwrap();
        let cut = mtg_contracts::accepted_manifest(&header).unwrap().cut;
        assert!(cut.is_schema5());
        let mut claims = printed::NameClaims::default();
        let mut failures = BTreeMap::<String, usize>::new();
        // Inventory each check covered on passing rows (see the check owners).
        let mut covered = BTreeMap::<String, usize>::new();
        let mut add = |key: String, n: usize| *covered.entry(key).or_default() += n;
        let started = std::time::Instant::now();
        let mut count = 0;
        for line in lines {
            let line = line.unwrap();
            count += 1;
            if let Err(err) = verify_row(&line, cut, &mut claims) {
                let check = err.path.rsplit(['.', '/']).next().unwrap();
                let n = failures.entry(check.to_owned()).or_default();
                *n += 1;
                if *n <= 30 {
                    let record: Value = serde_json::from_str(&line).unwrap();
                    eprintln!(
                        "{} {}: {}",
                        record["sourceIndex"],
                        record["source"]["name"],
                        failure(err)
                    );
                }
                continue;
            }
            let record: Value = serde_json::from_str(&line).unwrap();
            add(format!("P1 rows {}", record["status"].as_str().unwrap()), 1);
            for face in record["printed"]["faces"].as_array().into_iter().flatten() {
                add(format!("P2 faces {}", face["status"].as_str().unwrap()), 1);
                for edit in face["edits"].as_array().into_iter().flatten() {
                    add(format!("P3 edits {}", edit["edit"].as_str().unwrap()), 1);
                }
                for line in face["lines"].as_array().into_iter().flatten() {
                    add(format!("P5 lines {}", line["status"].as_str().unwrap()), 1);
                    add(
                        "P4 tokens".into(),
                        line["tokens"].as_array().map_or(0, Vec::len),
                    );
                }
                for block in face["blocks"].as_array().into_iter().flatten() {
                    add(
                        format!("P6 blocks {}", block["status"].as_str().unwrap()),
                        1,
                    );
                    for node in block["nodes"].as_array().into_iter().flatten() {
                        add(format!("P6 nodes {}", node["basis"].as_str().unwrap()), 1);
                        let clauses = node["clauses"].as_array().map_or(0, Vec::len);
                        add("P6 hull clause runs".into(), clauses);
                    }
                    for fact in block["facts"].as_array().into_iter().flatten() {
                        add(format!("P7 facts {}", fact["fact"].as_str().unwrap()), 1);
                        if fact.get("field").is_some() {
                            add("P10 linked fields".into(), 1);
                        }
                        if fact.get("value").is_some() || fact.get("form").is_some() {
                            add("P8 valued facts".into(), 1);
                        }
                        if fact.get("targetIndex").is_some() {
                            add("P9 target introductions".into(), 1);
                        }
                    }
                }
            }
        }
        eprintln!(
            "{}",
            serde_json::json!({"rows": count, "failures": failures, "covered": covered,
                "elapsed_seconds": started.elapsed().as_secs_f64()})
        );
        assert!(
            count != 0 && failures.is_empty(),
            "rows={count}, failures={failures:?}"
        );
    }
}
