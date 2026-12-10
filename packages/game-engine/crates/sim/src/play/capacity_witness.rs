//! Test-only staged pods and the COR-5 capacity witness. Four mirrored decks of
//! Krenko, Mob Boss and 99 Mountains, compiled from the pinned fixture cut
//! (`archive-manifest-r7-candidate-e68e2fbd…`), play Develop decisions except
//! that every attack declaration is empty. Krenko's "{T}: Create X 1/1 red
//! Goblin creature tokens, where X is the number of Goblins you control." then
//! doubles each board until the engine's 256 live-token capacity truncates the
//! game. That capacity is a finite engine resource, not a rules outcome. These
//! full games run in the slow tier (`npm run check:engine:slow`); the per-PR
//! typed-fault witness is mtg-witness `token_creation`'s small Krenko board.
use super::*;
use crate::events::EventSink;
use mtg_contracts::{
    CURRENT_IR_VERSION, JsonByteProof, RULES_EDITION, RULES_SHA256, accepted_archives,
    bulk_catalog::{
        BULK_FORMAT_VERSION, BulkArtifact, BulkCardFacts, BulkIndex, BulkIndexRow, BulkManifest,
        BulkProvenance, BulkStatus,
    },
    canonical,
};
use mtg_core::{Answer, DeckRole, DynamicDeckEntry, Reason, Shape};
use std::collections::BTreeMap;

const KRENKO_MOB_BOSS: &str =
    include_str!("../../../../tests/fixtures/cards/68418069-f615-40ef-ae0d-764192acae00.json");
const MOUNTAIN: &str =
    include_str!("../../../../tests/fixtures/cards/a3fb7228-e76b-4e96-a40e-20b5fed75685.json");
pub(crate) const SEED_DOMAIN: &str = "cor5-krenko";

/// One deck row: a card name, its role and its quantity.
pub(crate) type DeckRow<'a> = (&'a str, DeckRole, u32);

/// A verified staged artifact holding `catalog`, and four decks of its cards
/// by name.
pub(crate) fn bulk_artifact(
    mut catalog: Catalog,
    decks: [&[DeckRow<'_>]; 4],
) -> (BulkArtifact, [Vec<DynamicDeckEntry>; 4]) {
    let index = BulkIndex {
        rows: catalog
            .definitions
            .iter()
            .enumerate()
            .map(|(line, definition)| {
                let p = &definition.provenance;
                let source = serde_json::from_str(&p.source_json).unwrap();
                BulkIndexRow {
                    oracle_id: definition.oracle_id.clone(),
                    facts: BulkCardFacts::from_source(&source).unwrap(),
                    archive_line: line + 2,
                    raw_row_sha256: p.source_sha256.clone(),
                    record_sha256: p.source_sha256.clone(),
                    source_index: p.source_index,
                    source_sha256: p.source_sha256.clone(),
                    ast_sha256: Some(p.ast_sha256.clone()),
                    status: BulkStatus::LoweredValidated,
                    reason_code: None,
                }
            })
            .collect(),
    };
    let archive = accepted_archives()
        .unwrap()
        .iter()
        .find(|archive| {
            archive.manifest_sha256 == catalog.definitions[0].provenance.archive_manifest_sha256
        })
        .unwrap();
    let proof = |bytes: String| JsonByteProof {
        bytes: bytes.len() as u64,
        sha256: sha256(bytes.as_bytes()),
    };
    let provenance = proof(canonical(&BulkProvenance::detach(&mut catalog)).unwrap());
    let catalog_proof = proof(canonical(&catalog).unwrap());
    let index_proof = proof(canonical(&index).unwrap());
    let manifest = BulkManifest {
        format_version: BULK_FORMAT_VERSION,
        ir_version: CURRENT_IR_VERSION,
        rules_edition: RULES_EDITION.into(),
        rules_sha256: RULES_SHA256.into(),
        producer_build_id: crate::BUILD.id.into(),
        archive_sha256: archive.file_sha256.clone(),
        archive_manifest_sha256: archive.manifest_sha256.clone(),
        parser_revision: archive.parser_revision.clone(),
        parser_source_sha256: archive.parser_source_sha256.clone(),
        catalog: catalog_proof.clone(),
        index: index_proof.clone(),
        provenance,
        catalog_digest: catalog_proof.sha256.clone(),
        outcome_counts: BTreeMap::from([(BulkStatus::LoweredValidated, index.rows.len())]),
    };
    let manifest_proof = proof(canonical(&manifest).unwrap());
    let pin = manifest_proof.sha256.clone();
    let artifact = BulkArtifact::verify(
        (manifest, manifest_proof),
        &pin,
        crate::BUILD.id,
        (catalog, catalog_proof),
        (index, index_proof),
    )
    .unwrap();
    let decks = decks.map(|rows| {
        rows.iter()
            .map(|&(name, role, quantity)| DynamicDeckEntry {
                oracle_id: artifact
                    .catalog()
                    .catalog()
                    .definitions
                    .iter()
                    .find(|definition| definition.name == name)
                    .unwrap_or_else(|| panic!("{name} is not in the staged catalog"))
                    .oracle_id
                    .clone(),
                quantity,
                role,
            })
            .collect()
    });
    (artifact, decks)
}

/// Exact pinned card source lowered whole into one catalog.
pub(crate) fn witness_catalog(raws: &[&str]) -> Catalog {
    let mut definitions: Vec<_> = raws
        .iter()
        .map(|raw| {
            match mtg_compiler::catalog::compile_frozen_witness(
                mtg_compiler::fixtures::CURRENT_HEADER,
                raw,
            ) {
                mtg_compiler::CompileResult::Lowered { definition } => *definition,
                other => panic!("pinned witness card failed to lower: {other:?}"),
            }
        })
        .collect();
    definitions.sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Catalog {
        schema_version: CURRENT_IR_VERSION,
        rules_edition: RULES_EDITION.into(),
        rules_sha256: RULES_SHA256.into(),
        definitions,
    }
}

/// The Krenko mirror, lowered from exact pinned source.
pub(crate) fn krenko_artifact() -> (BulkArtifact, [Vec<DynamicDeckEntry>; 4]) {
    let catalog = witness_catalog(&[KRENKO_MOB_BOSS, MOUNTAIN]);
    let deck: &[DeckRow] = &[
        ("Krenko, Mob Boss", DeckRole::Commander, 1),
        ("Mountain", DeckRole::Main, 99),
    ];
    bulk_artifact(catalog, [deck; 4])
}

/// One driven witness game: the game at its end, its retained evidence and its
/// newline-delimited live journal, in the formats `run_prepared` writes.
pub(crate) struct Driven<C> {
    pub game: Game,
    pub evidence: Evidence<C>,
    pub live: Vec<u8>,
}

/// Drive `prepared` from the opening with accepted inputs only: Develop
/// decisions with zero mulligans, except legal empty attack declarations.
pub(crate) fn drive<C: Serialize + Clone>(
    catalog: &Catalog,
    prepared: Prepared,
    config: C,
    mode: TraceMode,
    mut sink: Option<&mut dyn EventSink>,
) -> Driven<C> {
    const QUANTUM: u64 = 1024;
    let mut live = Vec::new();
    let mut record = |value: serde_json::Value| {
        serde_json::to_writer(&mut live, &value).unwrap();
        live.push(b'\n');
    };
    record(
        serde_json::json!({"kind":"header","build_id":crate::BUILD.id,"config":config,"policy":Policy::Develop,"mulligans":[0, 0, 0, 0]}),
    );
    let mut strategy = Strategy::new(catalog, Policy::Develop, [0; 4]);
    let mut game = Game::with_trace(prepared, mode);
    let (mut advances, mut work, mut queries) = (0, 0, 0);
    let mut stream_losses = vec![];
    let mut survivor_counts = vec![4];
    let outcome = loop {
        advances += 1;
        work += 1;
        let next = game.advance(Budget::new(QUANTUM));
        if let Some(sink) = sink.as_deref_mut() {
            game.drain_trace(&mut |record| {
                if let mtg_core::EvidenceRecord::Batch { batch } = &record.record {
                    stream_losses.extend(batch.player_losses());
                }
                sink.record(record).unwrap();
            });
        }
        let living = game.live_players().len();
        if survivor_counts.last() != Some(&living) {
            survivor_counts.push(living);
        }
        let request = match next {
            Advance::Suspended { .. } => continue,
            Advance::AwaitingDecision(request) => request,
            Advance::Fault(error) if game.typed_fault().is_some() => {
                break format!("resource_truncation: {error}");
            }
            other => panic!("capacity witness ended before truncation: {other:?}"),
        };
        assert!(
            game.turn().number <= 80,
            "capacity witness did not truncate"
        );
        let observation = observe(&game, request.player, QUANTUM, &mut work, &mut queries).unwrap();
        let answer = match (&request.reason, &request.shape) {
            (Reason::Attackers, Shape::Pick { slots, .. }) => Answer::Pick {
                picks: vec![vec![]; slots.len()],
            },
            _ => strategy.choose_with_game(&observation, &game).unwrap(),
        };
        game.respond(request.player, request.id, answer.clone())
            .unwrap();
        if let Some(sink) = sink.as_deref_mut() {
            sink.decision(&observation, &answer).unwrap();
        }
        record(serde_json::json!({"kind":"accepted","input":game.journal().last().unwrap()}));
    };
    let final_state_sha256 = game.state_digest().unwrap();
    record(
        serde_json::json!({"kind":"footer","outcome":outcome,"winner":null,"state_sha256":final_state_sha256,"rule_boundary":game.rule_boundary()}),
    );
    let evidence = Evidence {
        config,
        policy: Policy::Develop,
        mulligans: [0; 4],
        journal: game.replay_journal(),
        trace_mode: mode,
        losses: if mode == TraceMode::Stream {
            stream_losses
        } else {
            losses(&game)
        },
        checkpoints: vec![],
        outcome,
        winner: None,
        decisions: game.journal().len(),
        advances,
        rule_steps: game.rule_boundary(),
        query_calls: queries,
        work_limit: WORK_LIMIT,
        quantum: QUANTUM,
        turns: game.turn().number,
        final_state_sha256,
        surviving_seats: game.live_players(),
        survivor_counts,
        elapsed_millis: 0,
    };
    Driven {
        game,
        evidence,
        live,
    }
}

/// The witness pod: `seed_for("cor5-krenko", 0)`, seat 0 starts, no rotation.
pub(crate) fn krenko_pod(template: &mtg_core::DynamicPodTemplate<'_>) -> mtg_core::DynamicPod {
    template
        .prepare(PlayerId(0), seed_for(SEED_DOMAIN, 0), 0)
        .unwrap()
}

/// The witness's typed capacity fault.
pub(crate) const FAULT: &str = "token capacity exceeded";

#[cfg(test)]
mod tests {
    use super::*;
    use mtg_core::{DynamicMatchConfig, DynamicPodTemplate};
    use std::io::Cursor;

    const BOUNDARY: u64 = 4446;

    #[test]
    #[ignore = "slow tier"]
    fn capacity_truncation_verifies_from_evidence_and_live_journal() {
        let (art, decks) = krenko_artifact();
        let tpl = DynamicPodTemplate::admit(&art, &decks).unwrap();
        mtg_core::install_build_identity(*crate::BUILD).unwrap();
        let pod = krenko_pod(&tpl);
        let cfg = pod.normalized_config().clone();
        let admit = |c: DynamicMatchConfig| {
            let p = tpl.prepare(c.starting_player, c.seed, 0).unwrap();
            assert_eq!(p.normalized_config(), &c);
            Ok::<_, String>(p.prepared)
        };
        let d = drive(
            tpl.catalog().catalog(),
            pod.prepared,
            cfg,
            TraceMode::Off,
            None,
        );
        let fault = serde_json::to_value(d.game.typed_fault()).unwrap();
        let want_f: serde_json::Value = serde_json::from_str(
            r#"{"fault":"token_capacity_exceeded","capacity":256,"created":252,"requested":64}"#,
        )
        .unwrap();
        assert!(fault == want_f && d.evidence.outcome == format!("resource_truncation: {FAULT}"));
        let ev: Evidence<DynamicMatchConfig> =
            strict_read(&canonical(&d.evidence).unwrap()).unwrap();
        assert_eq!(
            (ev.turns, ev.rule_steps, ev.decisions, ev.winner),
            (41, BOUNDARY, 1546, None)
        );
        let recs: Vec<serde_json::Value> = d
            .live
            .split(|b| *b == b'\n')
            .filter(|l| !l.is_empty())
            .map(|l| serde_json::from_slice(l).unwrap())
            .collect();
        let (footer, inputs) = recs.split_last().unwrap();
        let verify =
            |e: &Evidence<DynamicMatchConfig>| verify_prepared(admit(e.config.clone()).unwrap(), e);
        let replay = |rows: &[serde_json::Value], f: &serde_json::Value| {
            let mut buf = vec![];
            for r in rows.iter().chain(std::iter::once(f)) {
                serde_json::to_writer(&mut buf, r).unwrap();
                buf.push(b'\n');
            }
            replay_live_admitted(*crate::BUILD, Cursor::new(buf), admit)
        };
        let v = verify(&ev).unwrap();
        let rep = v.report(&ev.final_state_sha256);
        assert!(
            v.outcome == OutcomeClass::ResourceTruncation
                && rep["outcome_verification"] == "resource_truncation"
                && rep["resource_fault"] == fault
        );
        let r = replay(inputs, footer).unwrap();
        assert!(
            r["status"] == "live_journal_footer_verified"
                && r["outcome_verification"] == "resource_truncation"
                && r["resource_fault"] == fault
                && r["accepted_inputs"] == 1546
                && r["rule_boundary"] == BOUNDARY
        );
        for (k, val) in [
            (
                "outcome",
                serde_json::Value::String(format!("fault: {FAULT}")),
            ),
            ("rule_boundary", (BOUNDARY + 1).into()),
            ("state_sha256", "0".repeat(64).into()),
        ] {
            let mut e: Evidence<DynamicMatchConfig> =
                strict_read(&canonical(&ev).unwrap()).unwrap();
            let mut f = footer.clone();
            match k {
                "outcome" => e.outcome = val.as_str().unwrap().into(),
                "rule_boundary" => e.rule_steps = val.as_u64().unwrap(),
                _ => e.final_state_sha256 = val.as_str().unwrap().into(),
            }
            f[k] = val;
            assert!(verify(&e).is_err() && replay(inputs, &f).is_err());
        }
        let at = |b| {
            Game::replay_to_boundary(
                admit(ev.config.clone()).unwrap(),
                &ev.journal,
                b,
                TraceMode::Off,
            )
            .unwrap()
        };
        let base = at(BOUNDARY);
        let mut end = base.fork();
        assert_eq!(
            verify_end(&mut end, ClaimedEnd::Truncation(FAULT), None),
            Some(OutcomeClass::ResourceTruncation)
        );
        assert_eq!(end.state_digest().unwrap(), ev.final_state_sha256);
        for c in [
            ClaimedEnd::Fault(FAULT),
            ClaimedEnd::Truncation("stack capacity exceeded"),
            ClaimedEnd::Stop,
            ClaimedEnd::Draw,
            ClaimedEnd::Finished(PlayerId(0)),
        ] {
            assert_eq!(verify_end(&mut base.fork(), c, None), None);
        }
        assert!(
            ClaimedEnd::read(&format!("resource_truncation: {FAULT}"), Some(PlayerId(0))).is_none()
        );
        assert_eq!(
            verify_end(&mut at(BOUNDARY - 1), ClaimedEnd::Truncation(FAULT), None),
            None
        );
        let (_, prefix) = inputs.split_last().unwrap();
        let mut j = ev.journal.clone();
        j.decisions.pop();
        let stopped =
            Game::replay_with_trace(admit(ev.config.clone()).unwrap(), &j, TraceMode::Off).unwrap();
        let mut f = footer.clone();
        (f["outcome"], f["state_sha256"], f["rule_boundary"]) = (
            "host_limit".into(),
            stopped.state_digest().unwrap().into(),
            stopped.rule_boundary().into(),
        );
        let r = replay(prefix, &f).unwrap();
        assert!(
            r["outcome_verification"] == "nonterminal_stop_only"
                && r["diagnostic_stop_reason_verified"] == false
                && r["accepted_inputs"] == 1545
        );
        f["outcome"] = format!("resource_truncation: {FAULT}").into();
        assert!(replay(prefix, &f).is_err());
    }

    #[test]
    fn a_legendary_vehicle_commands_a_deck_of_its_colour_identity() {
        macro_rules! c {
            ($($id:literal),*) => { &[$(include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))),*] };
        }
        let cat = witness_catalog(c!(
            "73b3682f-396a-4ebe-aaac-6ce3ee36283a",
            "de2440de-e948-4811-903c-0bbe376ff64d",
            "05d24b0c-904a-46b6-b42a-96a4d91a0dd4",
            "bc71ebf6-2056-41f7-be35-b2e5c34afa99"
        ));
        let v: &[DeckRow] = &[
            ("Weatherlight", DeckRole::Commander, 1),
            ("Wastes", DeckRole::Main, 99),
        ];
        let c: &[DeckRow] = &[
            ("Weatherlight", DeckRole::Commander, 1),
            ("Wastes", DeckRole::Main, 98),
            ("Plains", DeckRole::Main, 1),
        ];
        let a: &[DeckRow] = &[
            ("Mox Opal", DeckRole::Commander, 1),
            ("Wastes", DeckRole::Main, 99),
        ];
        let (art, [v, c, a, _]) = bulk_artifact(cat, [v, c, a, v]);
        let issues = |rows: &[DynamicDeckEntry]| -> Vec<_> {
            let i = mtg_core::inspect_dynamic_deck(&art, rows).unwrap();
            assert!(i.deck_issues.is_empty());
            i.card_gaps
                .into_iter()
                .flat_map(|g| g.issues.into_iter().map(|x| x.code))
                .collect()
        };
        assert!(
            issues(&v).is_empty() && issues(&c).contains(&mtg_core::CardGapCode::ColorIdentity)
        );
        assert_eq!(
            issues(&a),
            [mtg_core::CardGapCode::UnsupportedCommanderType]
        );
    }
}
