use super::{
    CardRecord, FaceRecord, Failure, RawValue, decode, evidence::CardEvidence, incomplete_parse,
    invalid, printed,
};
use mtg_contracts::{AcceptedArchive, ArchiveCut, R6Pins, Sha256Sink, sha256};
use mtg_oracle_ast::{printed::*, vocab::PRINTED_VOCABULARY_SHA256};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Parsed,
    Unsupported,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct RecordR6 {
    record_type: String,
    source_index: u32,
    oracle_identity: String,
    source_sha256: String,
    source: Box<RawValue>,
    status: Status,
    faces: Vec<FaceR6>,
    #[serde(default, deserialize_with = "present")]
    ast_sha256: Option<String>,
    /// The retired binder's fields: an R6 row carries them and Rust never
    /// reads or checks them; an R7 row must not carry them.
    #[serde(default, rename = "binding", deserialize_with = "seen")]
    binding: Option<()>,
    #[serde(default, rename = "bindingSha256", deserialize_with = "seen")]
    binding_sha256: Option<()>,
    #[serde(default, rename = "resolution", deserialize_with = "seen")]
    resolution: Option<()>,
    #[serde(default, rename = "resolutionSha256", deserialize_with = "seen")]
    resolution_sha256: Option<()>,
    printed: Box<RawValue>,
    printed_sha256: String,
}

// A present field, whatever its value; its contents are never read.
fn seen<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<()>, D::Error> {
    serde::de::IgnoredAny::deserialize(deserializer).map(|_| Some(()))
}

// A present hash must be a string. Unsupported cards omit the AST hash.
fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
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
pub(super) struct FaceR6 {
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

impl RecordR6 {
    pub(super) fn read(raw: &str, cut: ArchiveCut) -> Result<Self, Failure> {
        let row: Self = decode(raw, "printed.P1")?;
        let binder = [
            row.binding,
            row.binding_sha256,
            row.resolution,
            row.resolution_sha256,
        ];
        if cut == ArchiveCut::R7 && binder.iter().any(Option::is_some) {
            return Err(invalid("printed.P1", "an R7 row carries no binder field"));
        }
        Ok(row)
    }

    pub(super) fn into_card_record(self) -> Result<CardRecord, Failure> {
        let parsed = matches!(self.status, Status::Parsed);
        let faces = self
            .faces
            .into_iter()
            .map(|face| match (face.status, face.result, face.name) {
                (FaceStatus::Attempted, Some(result), _) => Ok(FaceRecord {
                    source_face_index: face.source_face_index,
                    attempted: true,
                    result,
                }),
                (FaceStatus::MissingOracleText, None, Some(_)) if !parsed => {
                    Err(incomplete_parse())
                }
                _ => Err(invalid(
                    "faces.result",
                    "face state and parse result disagree",
                )),
            })
            .collect::<Result<_, _>>()?;
        Ok(CardRecord {
            record_type: self.record_type,
            source_index: self.source_index,
            oracle_identity: self.oracle_identity,
            source_sha256: self.source_sha256,
            source: self.source,
            parsed,
            faces,
            ast_sha256: self.ast_sha256,
        })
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

pub(crate) struct ArchiveEvidence<'a>(Option<ArchiveR6<'a>>);

struct ArchiveR6<'a> {
    cut: ArchiveCut,
    pins: &'a R6Pins,
    source_hash: Sha256Sink,
    evidence_hash: Sha256Sink,
    names: printed::NameCatalog,
    claims: printed::NameClaims,
    input_records: u32,
    bytes: u64,
    max_line: usize,
}

impl<'a> ArchiveEvidence<'a> {
    pub(crate) fn new(archive: &'a AcceptedArchive, header_bytes: usize) -> Result<Self, String> {
        if !archive.cut.is_schema5() {
            return Ok(Self(None));
        }
        let pins = archive.r6.as_ref().ok_or("R6 cut has no measured pins")?;
        if pins.printed_schema_sha256 != PRINTED_SCHEMA_SHA256
            || pins.printed_vocabulary_sha256 != PRINTED_VOCABULARY_SHA256
            || !ACCEPTED_PRINTED_GENERATORS.contains(&pins.printed_generator_sha256.as_str())
        {
            return Err("R6 printed decoder identity mismatch".into());
        }
        Ok(Self(Some(ArchiveR6 {
            cut: archive.cut,
            pins,
            source_hash: Sha256Sink::new(),
            evidence_hash: Sha256Sink::new(),
            names: printed::NameCatalog::default(),
            claims: printed::NameClaims::default(),
            input_records: 0,
            bytes: header_bytes as u64,
            max_line: header_bytes,
        })))
    }

    pub(crate) fn record(
        &mut self,
        raw: &str,
        line_bytes: usize,
        line: usize,
    ) -> Result<Option<CardEvidence>, String> {
        let Some(state) = &mut self.0 else {
            return Ok(Some(CardEvidence::legacy()));
        };
        state
            .record(raw, line_bytes)
            .map_err(|err| format!("archive line {line}: {}", failure(err)))
    }

    pub(crate) fn finish(self) -> Result<(), String> {
        let Some(state) = self.0 else {
            return Ok(());
        };
        if state.input_records != state.pins.input_records
            || state.bytes != state.pins.file_bytes
            || state.max_line != state.pins.max_line_bytes
            || state.source_hash.finalize_hex() != state.pins.canonical_records_sha256
            || state.evidence_hash.finalize_hex() != state.pins.printed_records_sha256
        {
            return Err("R6 archive population, size or ordered digest mismatch".into());
        }
        state.names.verify(&state.claims, state.pins)
    }

    pub(crate) fn verify_fixture(
        archive: &'a AcceptedArchive,
        raw: &str,
    ) -> Result<Option<CardEvidence>, Failure> {
        if !archive.cut.is_schema5() {
            return Ok(Some(CardEvidence::legacy()));
        }
        Self::new(archive, 0).map_err(|e| invalid("manifest", e))?;
        let raw = raw.strip_suffix('\n').unwrap_or(raw);
        if !archive.record_sha256.contains(&sha256(raw.as_bytes())) {
            return Err(invalid(
                "record",
                "R6 fixture is not pinned to its archive origin",
            ));
        }
        // The reviewed raw-row pin carries the corpus-wide catalog check
        // performed at registration. A standalone fixture has no source corpus.
        Ok(verify_row(raw, archive.cut, &mut printed::NameClaims::default())?.evidence)
    }
}

struct RowIdentity {
    index: u32,
    identity: String,
    source: Box<RawValue>,
    printed_sha256: String,
    evidence: Option<CardEvidence>,
}

impl ArchiveR6<'_> {
    fn record(&mut self, raw: &str, line_bytes: usize) -> Result<Option<CardEvidence>, Failure> {
        if line_bytes != raw.len() + 1 || !raw.starts_with('{') || !raw.ends_with('}') {
            return Err(invalid(
                "record",
                "R6 requires an exact JSON object followed by LF",
            ));
        }
        let row = verify_row(raw, self.cut, &mut self.claims)?;
        if row.index != self.input_records || self.input_records >= self.pins.input_records {
            return Err(invalid("record", "R6 source index is out of sequence"));
        }
        self.input_records += 1;
        self.bytes += line_bytes as u64;
        self.max_line = self.max_line.max(line_bytes);
        self.source_hash.update(row.source.get().as_bytes());
        self.source_hash.update(b"\n");
        self.evidence_hash.update(
            format!("{}\t{}\t{}\n", row.index, row.identity, row.printed_sha256).as_bytes(),
        );
        self.names
            .add_source(&decode(row.source.get(), "source")?)
            .map_err(|e| invalid("source", e))?;
        Ok(row.evidence)
    }
}

fn verify_row(
    raw: &str,
    cut: ArchiveCut,
    claims: &mut printed::NameClaims,
) -> Result<RowIdentity, Failure> {
    // Choose the exclusion envelope within R6, never the wire schema.
    #[derive(Deserialize)]
    struct RowStatus {
        status: String,
    }
    let status: RowStatus =
        serde_json::from_str(raw).map_err(|e| invalid("printed.P1", e.to_string()))?;
    let (record_type, index, identity, source, source_hash, printed_sha256, evidence) =
        if status.status == "excluded" {
            let r: Excluded = decode(raw, "printed.P1")?;
            if r.status != "excluded" || r.reason.is_empty() {
                return Err(invalid("printed.P1", "invalid exclusion"));
            }
            (
                r.record_type,
                r.source_index,
                r.oracle_identity,
                r.source,
                r.source_sha256,
                "excluded".into(),
                None,
            )
        } else {
            let r = RecordR6::read(raw, cut)?;
            let source: Value = decode(r.source.get(), "printed.P2/source")?;
            if sha256(r.source.get().as_bytes()) != r.source_sha256 {
                return Err(invalid("printed.P2/source", "source SHA-256 mismatch"));
            }
            if sha256(r.printed.get().as_bytes()) != r.printed_sha256 {
                return Err(invalid("printed.P1", "printed SHA-256 mismatch"));
            }
            let evidence = PrintedCard::decode(r.printed.get())
                .map_err(|e| invalid("printed.P1", e.to_string()))?;
            let (ast_sha256, faces) = printed::verify(&source, &r.faces, &evidence, claims)?;
            if ast_sha256.is_some() != matches!(r.status, Status::Parsed)
                || ast_sha256 != r.ast_sha256
            {
                return Err(invalid(
                    "printed.P1",
                    "legacy AST hash or card status differs",
                ));
            }
            (
                r.record_type,
                r.source_index,
                r.oracle_identity,
                r.source,
                r.source_sha256,
                r.printed_sha256.clone(),
                Some(CardEvidence::verified(evidence, faces, r.printed_sha256)),
            )
        };
    let decoded: Value = decode(source.get(), "source")?;
    if record_type != "card"
        || !mtg_contracts::bulk_catalog::is_oracle_id(&identity)
        || decoded["oracle_id"] != identity
        || sha256(source.get().as_bytes()) != source_hash
    {
        return Err(invalid("record", "invalid R6 source identity or hash"));
    }
    Ok(RowIdentity {
        index,
        identity,
        source,
        printed_sha256,
        evidence,
    })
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
    fn reader_opens_every_registered_r6_cut_and_no_other_generator() {
        let registered: Vec<_> = mtg_contracts::accepted_archives()
            .unwrap()
            .iter()
            .filter(|a| a.cut == ArchiveCut::R6)
            .collect();
        let generators: Vec<_> = registered
            .iter()
            .map(|a| a.r6.as_ref().unwrap().printed_generator_sha256.as_str())
            .collect();
        assert_eq!(
            generators,
            [
                R6_V4_PRINTED_GENERATOR_SHA256,
                R6_BATCH2_PRINTED_GENERATOR_SHA256
            ]
        );
        for archive in &registered {
            assert!(ArchiveEvidence::new(archive, 0).is_ok());
        }
        let mut other = registered[0].clone();
        other.r6.as_mut().unwrap().printed_generator_sha256 = sha256(b"another generator");
        assert_eq!(
            ArchiveEvidence::new(&other, 0).err().as_deref(),
            Some("R6 printed decoder identity mismatch")
        );
    }

    fn rehash(row: &mut Value) {
        row["printedSha256"] = sha256(row["printed"].to_string().as_bytes()).into();
    }

    #[test]
    fn migrated_block_requires_both_field_and_printed_coverage() {
        use crate::ingest::evidence::Check;

        let mut row = print_row("Example target three", "~ target three");
        let block_path = "/printed/faces/0/blocks/0";
        row.pointer_mut(block_path).unwrap()["nodes"][0]["basis"] = json!("recorded");
        let view = |row: &mut Value| {
            rehash(row);
            verify_row(
                &row.to_string(),
                ArchiveCut::R6,
                &mut printed::NameClaims::default(),
            )
            .unwrap()
            .evidence
            .unwrap()
        };
        let card = view(&mut row);
        let block = card.block(0, 0, "test draw").unwrap();
        let target_field = "/effects/0/target/selectionId";
        let quantity_field = "/effects/0/count/value";
        let check = |coverage: &mut crate::ingest::evidence::Coverage<'_, '_>| {
            coverage.meaning("/kind", [0, 0, 1], |value, text| {
                value == "spell" && text == "~"
            })?;
            coverage.meaning("/effects/0/effect", [0, 0, 1], |value, text| {
                value == "draw" && text == "~"
            })?;
            coverage.field(target_field)?;
            Ok(())
        };
        block
            .check_family(|coverage| {
                check(coverage)?;
                coverage.meaning("/effects/0/count/amount", [0, 2, 3], |value, text| {
                    value == "fixed" && text == "three"
                })?;
                assert_eq!(coverage.field(quantity_field)?.range, [15, 20]);
                coverage.field(quantity_field)?;
                Ok(())
            })
            .unwrap();
        let error = block
            .check_family(|coverage| {
                coverage.field("/effects/0/optional")?;
                Ok(())
            })
            .unwrap_err();
        assert_eq!(error.check, Check::P11);

        // Drop both the operand and its fact. The original token still needs
        // a checked meaning even when the resolver explicitly looks at it.
        let result = &mut row["faces"][0]["result"];
        let ability = &mut result["lines"][0]["ability"];
        ability["effects"][0]
            .as_object_mut()
            .unwrap()
            .remove("count");
        let ability = ability.clone();
        result["abilities"] = json!([ability]);
        row["astSha256"] = sha256(json!([[ability]]).to_string().as_bytes()).into();
        let wire = row.pointer_mut(block_path).unwrap();
        wire["nodes"].as_array_mut().unwrap().remove(2);
        wire["facts"].as_array_mut().unwrap().pop();
        let card = view(&mut row);
        let block = card.block(0, 0, "test draw").unwrap();
        let error = block
            .check_family(|coverage| {
                check(coverage)?;
                assert_eq!(coverage.token(0, 2)?.range, [15, 20]);
                Ok(())
            })
            .unwrap_err();
        assert_eq!(error.check, Check::P12);
        assert_eq!(error.range, Some([15, 20]));

        // P7 accepts the root fallback for an uncovered source-name mention.
        // The opt-in query requires a node whose extent actually covers it.
        let wire = row.pointer_mut(block_path).unwrap();
        wire["nodes"][0]["span"] = json!([[0, 1, 3]]);
        wire["nodes"][1]["span"] = json!([[0, 1, 3]]);
        wire["facts"].as_array_mut().unwrap().push(json!({
            "fact":"mention","at":"","tok":[0,0,1],"form":"source-name","field":null
        }));
        let card = view(&mut row);
        let block = card.block(0, 0, "test source").unwrap();
        let error = block.fact(1).unwrap_err();
        assert_eq!(error.check, Check::P11);
        assert_eq!(error.range, Some([0, 7]));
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
        assert_eq!(
            read(&row, ArchiveCut::R7).unwrap_err().reason,
            "an R7 row carries no binder field"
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
            assert!(
                verify_row(&raw, cut, &mut printed::NameClaims::default())
                    .unwrap()
                    .evidence
                    .is_some()
            );
            let archive = mtg_contracts::accepted_archives()
                .unwrap()
                .iter()
                .find(|archive| archive.cut == cut)
                .unwrap();
            assert!(matches!(
                crate::coverage::assess_record(archive, &raw, &row),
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
        assert!(super::super::r5::read(&row.to_string()).is_err());
        let map = row.as_object_mut().unwrap();
        map.remove("printed");
        map.remove("printedSha256");
        assert!(super::super::r5::read(&row.to_string()).is_ok());
        assert!(RecordR6::read(&row.to_string(), ArchiveCut::R6).is_err());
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
        let path = std::env::var_os("MTG_R6_VERIFIER_ROWS").expect("set MTG_R6_VERIFIER_ROWS");
        let reader = std::io::BufReader::new(std::fs::File::open(path).unwrap());
        let mut claims = printed::NameClaims::default();
        let mut failures = BTreeMap::<String, usize>::new();
        // Inventory each check covered on passing rows (see the check owners).
        let mut covered = BTreeMap::<String, usize>::new();
        let mut add = |key: String, n: usize| *covered.entry(key).or_default() += n;
        let started = std::time::Instant::now();
        let mut count = 0;
        for (index, line) in reader.lines().enumerate() {
            let line = line.unwrap();
            if index == 0 && line.starts_with("{\"recordType\":\"manifest\"") {
                continue;
            }
            count += 1;
            if let Err(err) = verify_row(&line, ArchiveCut::R6, &mut claims) {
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
