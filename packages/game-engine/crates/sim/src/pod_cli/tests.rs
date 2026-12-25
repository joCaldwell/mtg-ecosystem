use super::*;
use mtg_contracts::{JsonByteProof, accepted_archives, bulk_catalog::*, sha256};
use mtg_core::{DeckRole, DynamicDeckEntry, match_profile};
use std::io::Cursor;

fn mirror_artifact() -> (BulkArtifact, Vec<DynamicDeckEntry>) {
    let mut cat = match_profile("commander-foundations-v1")
        .unwrap()
        .catalog()
        .clone();
    cat.definitions
        .retain(|d| matches!(d.name.as_str(), "Isamaru, Hound of Konda" | "Plains"));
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
            let (role, quantity) = if r.facts.name == "Plains" {
                (DeckRole::Main, 99)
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

#[test]
#[ignore = "slow tier"]
fn pod_replays_bind_the_staged_admission_and_seed() {
    let (art, deck) = mirror_artifact();
    let decks = Seating::of(3).unwrap().seats(|_| deck.clone());
    let tpl = DynamicPodTemplate::admit(&art, &decks).unwrap();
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
    use crate::events::{EventSink, PodOutcome};
    use mtg_contracts::Quantity;
    use mtg_core::{
        CardId, Zone,
        testkit::{Board, FixtureCatalog, PreparedCatalog},
    };

    struct OutcomeSink(Option<(bool, Option<PlayerId>, Seats<Option<usize>>)>);
    impl EventSink for OutcomeSink {
        fn record(&mut self, _: &mtg_core::TraceRecord) -> Result<(), String> {
            Ok(())
        }
        fn decision(
            &mut self,
            _: &mtg_core::Observation,
            _: &mtg_core::Answer,
        ) -> Result<(), String> {
            Ok(())
        }
        fn finish(&mut self, outcome: &PodOutcome) -> Result<(), String> {
            self.0 = Some((outcome.terminal, outcome.winner, outcome.placements));
            Ok(())
        }
    }

    let (art, deck) = mirror_artifact();
    let catalog = FixtureCatalog::Match.get();
    let prepared_catalog = PreparedCatalog::new(catalog.clone());
    let build = *crate::BUILD;
    mtg_core::install_build_identity(build).unwrap();
    for players in [2, 6] {
        let seating = Seating::of(players).unwrap();
        let decks = seating.seats(|_| deck.clone());
        DynamicPodTemplate::admit(&art, &decks).unwrap();

        let mut board = Board::from_catalog(prepared_catalog.clone(), "bots-finish-pods")
            .players(players)
            .libraries("Plains", 16)
            .seed(play::seed_for("bots-finish-pods", players as u32));
        for seat in seating.all().map(|s| s.0) {
            board.config.initial.life[PlayerId(seat)] = Quantity::from(6);
            let cmd = CardId(u32::try_from(board.config.cards.len()).unwrap());
            board = board
                .card(
                    "Isamaru, Hound of Konda",
                    seat,
                    seat,
                    Zone::Command {
                        owner: PlayerId(seat),
                    },
                )
                .commander(cmd)
                .hand(seat, "Plains");
        }
        let prepared = board.prepare();
        let mut sink = OutcomeSink(None);
        let ev = play::run_prepared(
            build,
            catalog,
            prepared.clone(),
            players,
            PlayerId(0),
            false,
            Policy::Develop,
            seating.seats(|_| 0),
            1024,
            Some(&mut sink),
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(ev.outcome, "finished");
        assert!(ev.winner.is_some() && ev.decisions > 0);
        play::verify_prepared(prepared, &ev).unwrap();
        let (terminal, winner, places) = sink.0.expect("pod outcome recorded");
        assert!(terminal && winner == ev.winner);
        assert!(places.len() == players && places.iter().all(|place| place.is_some()));
    }
}
