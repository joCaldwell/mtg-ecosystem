use super::*;
use mtg_contracts::{JsonByteProof, accepted_archives, bulk_catalog::*, sha256};
use mtg_core::{DeckRole, DynamicDeckEntry, match_profile};
use std::io::Cursor;

fn pod_artifact(commander: &str, lands: &[(&str, u32)]) -> (BulkArtifact, Vec<DynamicDeckEntry>) {
    let mut cat = match_profile("commander-foundations-v1")
        .unwrap()
        .catalog()
        .clone();
    cat.definitions
        .retain(|d| d.name == commander || lands.iter().any(|(name, _)| d.name == *name));
    let proof = |b: &str| JsonByteProof {
        bytes: b.len() as u64,
        sha256: sha256(b.as_bytes()),
    };
    let rows: Vec<_> = cat.definitions.iter().enumerate().map(|(i, d)| {
        let p = &d.provenance;
        let f = BulkCardFacts::from_source(&serde_json::from_str(&p.source_json).unwrap()).unwrap();
        let raw = format!(
            r#"{{"oracle_id":"{}","facts":{},"archive_line":{},"raw_row_sha256":"{}","record_sha256":"{}","source_index":{},"source_sha256":"{}","ast_sha256":"{}","status":"lowered_validated","reason_code":null}}"#,
            d.oracle_id, serde_json::to_string(&f).unwrap(), i + 2, p.source_sha256,
            p.source_sha256, p.source_index, p.source_sha256, p.ast_sha256
        );
        serde_json::from_str::<BulkIndexRow>(&raw).unwrap()
    }).collect();
    let deck: Vec<_> = rows
        .iter()
        .map(|r| {
            let (role, quantity) =
                if let Some((_, q)) = lands.iter().find(|(name, _)| r.facts.name == *name) {
                    (DeckRole::Main, *q)
                } else {
                    (DeckRole::Commander, 1)
                };
            DynamicDeckEntry {
                oracle_id: r.oracle_id.clone(),
                quantity,
                role,
            }
        })
        .collect();
    let (mid, idx) = (
        &cat.definitions[0].provenance.archive_manifest_sha256,
        BulkIndex { rows },
    );
    let a = accepted_archives()
        .unwrap()
        .iter()
        .find(|a| a.manifest_sha256 == *mid)
        .unwrap();
    let prov = BulkProvenance::detach(&mut cat);
    let (cp, ip) = (
        proof(&canonical(&cat).unwrap()),
        proof(&canonical(&idx).unwrap()),
    );
    let pps = serde_json::to_string(&proof(&canonical(&prov).unwrap())).unwrap();
    let (cps, ips) = (
        serde_json::to_string(&cp).unwrap(),
        serde_json::to_string(&ip).unwrap(),
    );
    let (af, am, pr, ps) = (
        &a.file_sha256,
        &a.manifest_sha256,
        &a.parser_revision,
        &a.parser_source_sha256,
    );
    let mraw = format!(
        r#"{{"format_version":{BULK_FORMAT_VERSION},"ir_version":{},"rules_edition":"{}","rules_sha256":"{}","producer_build_id":"{}","archive_sha256":"{af}","archive_manifest_sha256":"{am}","parser_revision":"{pr}","parser_source_sha256":"{ps}","catalog":{cps},"index":{ips},"provenance":{pps},"names":{pps},"catalog_digest":"{}","outcome_counts":{{"lowered_validated":{}}}}}"#,
        mtg_contracts::CURRENT_IR_VERSION,
        mtg_contracts::RULES_EDITION,
        mtg_contracts::RULES_SHA256,
        crate::BUILD.id,
        cp.sha256,
        idx.rows.len()
    );
    let m: BulkManifest = serde_json::from_str(&mraw).unwrap();
    let mp = proof(&canonical(&m).unwrap());
    let pin = mp.sha256.clone();
    let art = BulkArtifact::verify((m, mp), &pin, crate::BUILD.id, (cat, cp), (idx, ip)).unwrap();
    (art, deck)
}

fn mirror_artifact() -> (BulkArtifact, Vec<DynamicDeckEntry>) {
    pod_artifact("Isamaru, Hound of Konda", &[("Plains", 99)])
}

#[test]
#[ignore = "slow tier"]
fn pod_replays_bind_the_staged_admission_and_seed() {
    let (art, deck) = mirror_artifact();
    let decks = Seating::of(3).unwrap().seats(|_| deck.clone());
    let tpl = DynamicPodTemplate::admit(
        &art,
        mtg_contracts::format::FormatId::of_fixed_profiles(),
        &decks,
    )
    .unwrap();
    let build = *crate::BUILD;
    mtg_core::install_build_identity(build).unwrap();
    let start = PlayerId(1);
    let seed = play::seed_for("commander-deck-isamaru-mirror-v1", 17);
    let pod = tpl.prepare(start, seed, 0).unwrap();
    let cfg = PodMatchConfig {
        pod: pod.normalized_config().clone(),
        admission: pod.identity,
    };
    let mut live = Vec::new();
    let ev = play::run_prepared(
        build,
        tpl.catalog().catalog(),
        pod.prepared,
        cfg,
        start,
        false,
        Policy::Develop,
        [2, 0, 1].into(),
        1024,
        None,
        |r| {
            serde_json::to_writer(&mut live, r).unwrap();
            live.push(b'\n');
            Ok(())
        },
    )
    .unwrap();
    let mut ev: play::Evidence<PodMatchConfig> = strict_read(&canonical(&ev).unwrap()).unwrap();
    assert!(ev.outcome == "finished" && ev.decisions > 0);
    play::verify_prepared(ev.config.prepare(&tpl).unwrap(), &ev).unwrap();
    let r = play::replay_live_admitted(build, Cursor::new(live), |c: PodMatchConfig| {
        c.prepare(&tpl)
    })
    .unwrap();
    assert!(
        r["status"] == "live_journal_footer_verified"
            && r["state_sha256"] == ev.final_state_sha256
            && r["accepted_inputs"] == ev.decisions
    );
    let bad = Some("pod replay admission differs from staged inputs");
    let dig = std::mem::replace(&mut ev.config.admission.admission_digest, "0".repeat(64));
    assert_eq!(ev.config.prepare(&tpl).err().as_deref(), bad);
    ev.config.admission.admission_digest = dig;
    ev.config.pod.seed[0] ^= 1;
    assert_eq!(ev.config.prepare(&tpl).err().as_deref(), bad);
}

/// CR 800.1: bots play a game of any admitted size to its end, and every seat has a place in it.
#[test]
fn bots_finish_pods_of_two_and_of_six() {
    let (art, deck) = pod_artifact("Yargle and Multani", &[("Swamp", 50), ("Forest", 49)]);
    for players in [2, 6] {
        let decks = Seating::of(players).unwrap().seats(|_| deck.clone());
        let tpl = DynamicPodTemplate::admit(
            &art,
            mtg_contracts::format::FormatId::of_fixed_profiles(),
            &decks,
        )
        .unwrap();
        let args = ["--games", "1", "--seed-start", "5"].map(String::from);
        let options = Options::parse(&args).unwrap();
        let (report, verified) = run(*crate::BUILD, PodSource::Dynamic(&tpl), &options).unwrap();
        assert!(verified && report["outcomes"]["win"] == 1, "{report}");
        let places = report["rows"][0]["placements"].as_array().unwrap();
        assert!(places.len() == players && places.iter().all(|place| !place.is_null()));
    }
}

/// CR 100.2a, 903.5: the decks the deck builder's check reads too
/// (`packages/deck-builder/test/formats.test.ts`), and one game of the first.
#[test]
fn each_format_refuses_what_its_row_says_and_plays_the_rest() {
    use crate::play::capacity_witness::{bulk_artifact, witness_catalog};
    use mtg_contracts::format::FormatId;
    use mtg_core::{CardGapCode as Card, DeckGapCode as Deck, inspect_dynamic_deck};
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let read = |file: String| std::fs::read_to_string(fixtures.join(file)).unwrap();
    let table: serde_json::Value = serde_json::from_str(&read("format-decks.json".into())).unwrap();
    let compiled = table["cards"].as_object().unwrap();
    let raws: Vec<_> = compiled
        .values()
        .map(|id| read(format!("cards/{}.json", id.as_str().unwrap())))
        .collect();
    let raws: Vec<_> = raws.iter().map(String::as_str).collect();
    let mut raws = raws;
    raws.push(include_str!(
        "../../../../tests/fixtures/cards/dda9ac6c-1ab2-4f77-b499-f03d587163d8.json"
    ));
    let (art, _) = bulk_artifact(witness_catalog(&raws), [&[]; 4]);
    let unplayable = &table["unplayable"][0];
    let mut played = None;
    for deck in table["decks"].as_array().unwrap() {
        let format = FormatId::parse(deck["format"].as_str().unwrap()).unwrap();
        let name_of = |id: &str| match compiled.iter().find(|(_, known)| *known == id) {
            Some((name, _)) => name.as_str(),
            None => unplayable["name"].as_str().unwrap(),
        };
        let cards = deck["cards"].as_object().unwrap();
        let beside = deck["sideboard"].as_object().into_iter().flatten();
        let rows: Vec<_> = (cards.iter().map(|card| (card, DeckRole::Main)))
            .chain(beside.map(|card| (card, DeckRole::Sideboard)))
            .map(|((name, quantity), pile)| DynamicDeckEntry {
                oracle_id: (compiled.get(name).unwrap_or(&unplayable["oracle_id"]))
                    .as_str()
                    .unwrap()
                    .into(),
                quantity: quantity.as_u64().unwrap() as u32,
                role: if deck["commander"] == **name {
                    DeckRole::Commander
                } else {
                    pile
                },
            })
            .collect();
        let report = inspect_dynamic_deck(&art, format, &rows);
        let mut problems: Vec<_> = report
            .deck_issues
            .iter()
            .map(|issue| match issue {
                Deck::InvalidDeckSize => serde_json::json!(["size", null]),
                Deck::InvalidSideboardSize => serde_json::json!(["sideboard_size", null]),
                Deck::UnsupportedCommanderConfiguration => serde_json::json!(["commanders", null]),
                other => panic!("{other:?}"),
            })
            .collect();
        let mut missing = vec![];
        for gap in &report.card_gaps {
            for issue in &gap.issues {
                let code = match issue.code {
                    Card::TooManyCopies => "copies",
                    Card::Banned => "banned",
                    Card::Restricted => "restricted",
                    Card::NotLegal => "not_legal",
                    Card::ColorIdentity => "color_identity",
                    Card::ArchiveMissing => {
                        missing.push(gap.oracle_id.as_str());
                        continue;
                    }
                    other => panic!("{other:?}"),
                };
                problems.push(serde_json::json!([code, name_of(&gap.oracle_id)]));
            }
        }
        problems.sort_by_key(|problem| problem.to_string());
        assert_eq!(serde_json::json!(problems), deck["problems"], "{deck}");
        let unplayed = cards.contains_key(unplayable["name"].as_str().unwrap());
        assert_eq!(!missing.is_empty(), unplayed, "{deck}");
        played.get_or_insert((format, rows));
    }
    let (format, rows) = played.unwrap();
    let pod = |players| Seating::of(players).unwrap().seats(|_| rows.clone());
    assert!(DynamicPodTemplate::admit(&art, format, &pod(3)).is_err());
    let mut registered = pod(2);
    let island = compiled["Island"].as_str().unwrap();
    registered[0].push(DynamicDeckEntry {
        oracle_id: island.into(),
        quantity: 1,
        role: DeckRole::Sideboard,
    });
    let tpl = DynamicPodTemplate::admit(&art, format, &registered).unwrap();
    assert!(
        tpl.catalog()
            .catalog()
            .definition_by_oracle_id(island)
            .is_none()
    );
    registered[1].push(DynamicDeckEntry {
        oracle_id: "dda9ac6c-1ab2-4f77-b499-f03d587163d8".into(),
        quantity: 1,
        role: DeckRole::Main,
    });
    assert!(
        matches!(DynamicPodTemplate::admit(&art, format, &registered),
        Err(mtg_core::DynamicAdmissionError::DeckGaps { decks }) if decks.iter().all(|d| d.deck_issues.contains(&Deck::OutsideWithSideboard)))
    );
    let opened = tpl.prepare(PlayerId(0), [5; 32], 0).unwrap().prepared;
    let game = mtg_core::Game::new(opened);
    assert!(
        game.config()
            .initial
            .life
            .iter()
            .all(|life| *life == 20.into())
    );
    assert!(game.config().commanders.is_empty());
    let options = Options::parse(&["--games", "1"].map(String::from)).unwrap();
    let (report, verified) = run(*crate::BUILD, PodSource::Dynamic(&tpl), &options).unwrap();
    assert!(verified && report["outcomes"]["win"] == 1, "{report}");
}
