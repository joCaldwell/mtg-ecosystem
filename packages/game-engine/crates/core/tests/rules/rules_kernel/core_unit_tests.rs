//! Unit tests moved from `mtg-core` so `mtg-core` compiles once
//! (`[lib] test = false`) while these tests build at opt-level 0.
use mtg_contracts::bulk_catalog::{BulkArtifact, BulkCardFacts, ValidatedCatalog};
use mtg_contracts::kir::{Change, HistoryQuery, HistoryWindow};
use mtg_core::testkit::*;
use mtg_core::{BuildIdentity, build_id, install_build_identity};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::ops::Bound;
use std::sync::{Arc, LazyLock};

#[path = "../../../src/engine/api/tests.rs"]
mod api_tests;
#[path = "../../../src/engine/api/decision/tests.rs"]
mod decision_tests;
#[path = "../../../src/engine/dynamic_admission/tests.rs"]
mod dynamic_admission_tests;

#[test]
fn an_uninstalled_process_is_fixed_to_the_test_identity() {
    assert_eq!(build_id(), BuildIdentity::TEST.id);
    assert!(install_build_identity(BuildIdentity::TEST).is_ok());
    let other = BuildIdentity {
        id: "0000000000000000000000000000000000000000000000000000000000000000",
        ..BuildIdentity::TEST
    };
    assert!(install_build_identity(other).is_err());
    assert_eq!(build_id(), BuildIdentity::TEST.id);
}

use mtg_contracts::sha256;

#[test]
fn all_named_ban_ids_are_bound_to_complete_authentic_source_records() {
    #[derive(serde::Deserialize)]
    struct Raw {
        source: Box<serde_json::value::RawValue>,
    }
    for raw in BANNED_LISTS {
        let p: serde_json::Value = mtg_contracts::strict_read(raw).unwrap();
        assert!(
            p["html_sha256"].as_str().unwrap().len() == 64
                && p["url"].as_str().unwrap().starts_with("https://")
        );
        let bans = p["named_bans"].as_array().unwrap();
        assert!(!bans.is_empty() && p["categories"]["lutri"] == "companion_only");
        for it in bans {
            let (id, name, rj) = (
                it["oracle_id"].as_str().unwrap(),
                it["name"].as_str().unwrap(),
                it["record_json"].as_str().unwrap(),
            );
            assert_eq!(sha256(rj.as_bytes()), it["record_sha256"]);
            let rec: serde_json::Value = mtg_contracts::strict_read(rj).unwrap();
            let src: Raw = serde_json::from_str(rj).unwrap();
            assert!(
                sha256(src.source.get().as_bytes()) == it["source_sha256"]
                    && rec["oracleIdentity"] == id
            );
            assert!(
                rec["sourceSha256"] == it["source_sha256"]
                    && rec["sourceIndex"] == it["source_index"]
            );
            assert!(
                rec["source"]["name"] == name
                    || rec["source"]["card_faces"]
                        .as_array()
                        .is_some_and(|fs| fs.iter().any(|f| f["name"] == name))
            );
        }
    }
}

#[test]
fn pure_cost_adds_x_additionals_and_tax_to_the_base() {
    let base = ManaCost {
        generic: 2.into(),
        colored: vec![Color::W, Color::C],
    };
    let additional = ManaCost {
        generic: 3.into(),
        colored: vec![Color::U],
    };
    assert_eq!(
        total_cost(base, &4.into(), &[additional], &2.into()),
        ManaCost {
            generic: 11.into(),
            colored: vec![Color::W, Color::C, Color::U]
        }
    );
}

#[test]
fn streaming_conflicts_match_pairwise_reference_exhaustively() {
    let keys = [FactKey::Object(CardId(0)), FactKey::Mana(PlayerId(1))];
    let sets: Vec<BTreeSet<_>> = (0..4)
        .map(|m| {
            keys.iter()
                .enumerate()
                .filter(|(i, _)| m & (1 << i) != 0)
                .map(|(_, k)| *k)
                .collect()
        })
        .collect();
    let fps: Vec<_> = sets
        .iter()
        .flat_map(|r| sets.iter().map(move |w| (r.clone(), w.clone())))
        .collect();
    assert!(independent_footprints([]));
    for a in &fps {
        assert!(independent_footprints([a.clone()]));
        for b in &fps {
            for c in &fps {
                let seq = [a.clone(), b.clone(), c.clone()];
                let exp = (0..3).all(|i| {
                    (i + 1..3)
                        .all(|j| seq[i].1.is_disjoint(&seq[j].0) && seq[j].1.is_disjoint(&seq[i].0))
                });
                assert_eq!(independent_footprints(seq), exp);
            }
        }
    }
}

#[test]
fn subtype_setters_take_effect_only_on_matching_types() {
    let mut f: Characteristics = serde_json::from_str(r#"{"kind":"land","subtypes":["Forest"],"basic":false,"legendary":false,"mana_cost":{"generic":"0","colored":[]},"colors":[],"color_identity":[]}"#).unwrap();
    let mtn: Change = serde_json::from_str(
        r#"{"change":"subtypes","op":"set","family":"land","subtypes":["Mountain"]}"#,
    )
    .unwrap();
    let elk: Change = serde_json::from_str(
        r#"{"change":"subtypes","op":"set","family":"creature","subtypes":["Elk"]}"#,
    )
    .unwrap();
    assert!(change_takes_effect(&mtn, &f) && !change_takes_effect(&elk, &f));
    let printed = f.clone();
    apply_type_change(
        &mut f,
        &Change::SetCardTypes {
            kinds: vec![CardKind::Creature],
        },
        &printed,
        &mut false,
    );
    assert!(f.subtypes.is_empty() && f.power.is_some());
    assert!(!change_takes_effect(&mtn, &f) && change_takes_effect(&elk, &f));
    assert!(!change_takes_effect(
        &Change::RemoveCardTypes {
            kinds: vec![CardKind::Land]
        },
        &f
    ));
}

#[test]
fn history_map_keys_reject_aliases_ranges_duplicates_and_wrong_shapes() {
    let h = CommanderHistory {
        owner: PlayerId(2),
        color_identity: vec![Color::W],
        command_casts: [(PlayerId(2), 1.into()), (PlayerId(255), 3.into())].into(),
        combat_damage: [(PlayerId(0), 22.into()), (PlayerId(3), 2.into())].into(),
    };
    let original = mtg_contracts::canonical(&h).unwrap();
    for key in [
        "", "+2", "02", "-0", "-1", "256", " 2", "2 ", "2.0", "2e0", "２",
    ] {
        let bad = original.replace(
            "\"2\":\"1\"",
            &format!("{}:\"1\"", serde_json::to_string(key).unwrap()),
        );
        assert!(
            serde_json::from_str::<CommanderHistory>(&bad).is_err(),
            "{key}"
        );
    }
    assert!(
        serde_json::from_str::<CommanderHistory>(
            &original.replace("\"2\":\"1\"", "\"2\":\"1\",\"2\":\"2\"")
        )
        .is_err()
    );
    for value in [
        serde_json::json!([]),
        serde_json::json!(null),
        serde_json::json!(2),
    ] {
        let mut bad = serde_json::to_value(&h).unwrap();
        bad["combat_damage"] = value;
        assert!(serde_json::from_value::<CommanderHistory>(bad).is_err());
    }
}

#[test]
fn numeric_actions_follow_exact_wire_order_and_identity() {
    type Object = HandleId<b'o'>;
    let mut ids: Vec<_> = (0..4)
        .flat_map(|seat| {
            [None, Some(HYPOTHESIS), Some("table:v2")]
                .into_iter()
                .flat_map(move |ns| {
                    [
                        0,
                        1,
                        2,
                        10,
                        11,
                        19,
                        99,
                        100,
                        u64::MAX >> 3,
                        (u64::MAX >> 3) + 1,
                        u64::MAX,
                    ]
                    .into_iter()
                    .map(move |s| {
                        let id = Object::new(seat, s, ns);
                        assert_eq!(id, Object::parse(&id.to_string()));
                        id
                    })
                })
        })
        .collect();
    ids.extend(["v0-o01", "v0-o+1", "v1-s0", "v2-o", "v2-o4:search:1", ""].map(Object::parse));
    for a in &ids {
        for b in &ids {
            assert_eq!(a.cmp(b), a.to_string().cmp(&b.to_string()));
            assert_eq!(*a == *b, a.cmp(b).is_eq());
        }
    }
}

#[test]
fn captured_rows_restore_the_complete_object() {
    let o: Object = serde_json::from_str(r#"{"id":{"card":0,"incarnation":4},"controller":1,"default_controller":3,"zone":{"zone":"battlefield"},"tapped":true,"marked_damage":"2","deathtouch_damage":true,"exile_on_leave":true,"entry_haste":true,"attack_ready":true,"plus_one_counters":"1","loyalty_counters":"4","loyalty_used_turn":3,"counters":[{"kind":{"counter":"minus_one_minus_one"},"count":"2","timestamp":4}],"transforms":3,"exile_permission":{"player":2,"designation":"adventure","action":"play"},"face_down":"cast","phased_out":{"Indirect":{"attached_to":{"card":7,"incarnation":2}}},"attached_to":{"card":7,"incarnation":2},"attachment_timestamp":9,"keyword_timestamp":5,"keyword_rank":1,"battlefield_entry_turn":1,"battlefield_entry_timestamp":2,"control_upkeeps":2}"#).unwrap();
    let mut v = serde_json::to_value(&o).unwrap();
    let m = v.as_object_mut().unwrap();
    let id = m.remove("id").unwrap();
    m.insert("object".into(), id);
    m.insert("owner".into(), 0.into());
    m.insert("keywords".into(), serde_json::json!([]));
    m.insert("characteristics".into(), serde_json::from_str(r#"{"basic":false,"color_identity":[],"colors":[],"kind":"artifact","legendary":false,"mana_cost":{"colored":[],"generic":"1"},"power":null,"subtypes":[],"toughness":null}"#).unwrap());
    let before: ObjectBefore = serde_json::from_value(v).unwrap();
    assert_eq!(restored_object(&before), o);
}

mod state_objects {

    use super::*;
    use std::collections::BTreeMap;

    const CARDS: [u32; 10] = [
        0,
        1,
        31,
        32,
        33,
        399,
        9_999,
        1 << 31,
        (1 << 31) + 64,
        u32::MAX,
    ];

    fn obj(c: u32, inc: u32) -> Object {
        let s = format!(
            r#"{{"id":{{"card":{c},"incarnation":{inc}}},"controller":0,"default_controller":0,"zone":{{"zone":"exile"}},"tapped":false,"marked_damage":"0","loyalty_counters":"0","loyalty_used_turn":null,"attack_ready":false}}"#
        );
        serde_json::from_str(&s).unwrap()
    }
    fn check(t: &ObjectTable, m: &BTreeMap<CardId, Object>) {
        assert!(t.len() == m.len() && t.is_empty() == m.is_empty());
        assert_eq!(
            t.first_key_value(),
            m.first_key_value().map(|(c, o)| (*c, o))
        );
        assert!(
            t.iter().eq(m.iter().map(|(c, o)| (*c, o)))
                && t.iter().rev().eq(m.iter().rev().map(|(c, o)| (*c, o)))
        );
        assert!(t.keys().eq(m.keys().copied()) && t.values().eq(m.values()));
        for c in CARDS.into_iter().chain([2, 30, 34, 1 << 30]).map(CardId) {
            assert!(t.get(&c) == m.get(&c) && t.contains_key(&c) == m.contains_key(&c));
            for b in [
                (Bound::Included(c), Bound::Unbounded),
                (Bound::Excluded(c), Bound::Unbounded),
                (Bound::Unbounded, Bound::Included(c)),
                (Bound::Unbounded, Bound::Excluded(c)),
            ] {
                assert!(t.range(b).eq(m.range(b).map(|(k, o)| (*k, o))));
            }
        }
        let wire = serde_json::to_string(m).unwrap();
        assert!(
            serde_json::to_string(t).unwrap() == wire
                && &serde_json::from_str::<ObjectTable>(&wire).unwrap() == t
        );
    }

    #[test]
    fn object_table_matches_the_ordered_map_it_replaces() {
        let (mut t, mut m) = (ObjectTable::default(), BTreeMap::new());
        check(&t, &m);
        for (i, c) in CARDS.into_iter().rev().enumerate() {
            let r = obj(c, i as u32);
            assert_eq!(t.insert(CardId(c), r.clone()), m.insert(CardId(c), r));
        }
        assert_eq!(
            t.insert(CardId(32), obj(32, 77)),
            m.insert(CardId(32), obj(32, 77))
        );
        t.get_mut(&CardId(399)).unwrap().tapped = true;
        m.get_mut(&CardId(399)).unwrap().tapped = true;
        assert!(t.get_mut(&CardId(2)).is_none());
        t.values_mut().for_each(|r| r.attack_ready = true);
        m.values_mut().for_each(|r| r.attack_ready = true);
        check(&t, &m);
        for c in [0, 33, 1 << 31, u32::MAX, 5] {
            assert_eq!(t.remove(&CardId(c)), m.remove(&CardId(c)));
        }
        let moved = t.remove(&CardId(1)).unwrap();
        m.remove(&CardId(1));
        t.insert(CardId(99), moved.clone());
        m.insert(CardId(99), moved);
        check(&t, &m);
        t.clear();
        m.clear();
        check(&t, &m);
    }
}

#[test]
fn forced_tapped_entry_still_offers_the_payment_and_enters_tapped() {
    let mut cat = FixtureCatalog::Witness.get().clone();
    let land = cat
        .definitions
        .iter_mut()
        .find(|d| d.name == "Forest")
        .unwrap();
    land.source_labels = None;
    land.static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: StaticEffect::PayLifeOrEnterTapped { amount: 2.into() },
    });
    land.capabilities = land.requirements();
    for pay in [true, false] {
        let b = Board::new(cat.clone(), "entry-replacement-move")
            .step(TurnStep::PrecombatMain)
            .card("Forest", 0, 0, Zone::Library { owner: PlayerId(0) })
            .libraries("Forest", 4);
        let mut g = Game::new(b.prepare());
        let obj = Driver::object(&g, 0);
        let before = g.state_digest().unwrap();
        assert_eq!(
            g.move_object(obj, Zone::Battlefield).unwrap_err(),
            "payable entry requires a battlefield entry continuation"
        );
        assert_eq!(g.state_digest().unwrap(), before);
        let mut life = g.state.rules.players[0].life.clone();
        g.begin_battlefield_entry(obj, BatchCause::Fixture, Frame::Priority, true)
            .unwrap();
        g.refresh_visibility().unwrap();
        let d = Driver::request(&mut g, u64::MAX);
        assert_eq!(d.reason, Reason::OptionalEffect);
        let Shape::Pick { slots, .. } = &d.shape else {
            panic!()
        };
        assert_eq!(
            slots[0].subject.map(|i| d.candidates[i as usize].clone()),
            Some(Candidate::Object { object: obj })
        );
        let QueryResult::Complete(QueryValue::Observation(mine)) =
            g.observe(PlayerId(0), Budget::unlimited())
        else {
            panic!()
        };
        let Candidate::Object { object: handle } = &mine.decision.as_ref().unwrap().candidates[2]
        else {
            panic!()
        };
        assert!(
            mine.view
                .objects
                .iter()
                .any(|o| &o.handle == handle && matches!(o.zone, Zone::Library { .. }))
        );
        let QueryResult::Complete(QueryValue::Observation(theirs)) =
            g.observe(PlayerId(1), Budget::unlimited())
        else {
            panic!()
        };
        assert!(
            theirs
                .view
                .objects
                .iter()
                .all(|o| !matches!(o.zone, Zone::Library { .. }))
        );
        mtg_core::testkit::with_fixture_entry_allowed(|| g.validate_state()).unwrap();
        let flag = if pay { Flag::Accept } else { Flag::Decline };
        g.respond(
            d.player,
            d.id,
            d.pick_one(&Candidate::Flag { flag }).unwrap(),
        )
        .unwrap();
        let _ = Driver::request(&mut g, u64::MAX);
        if pay {
            life.subtract(&2.into());
        }
        let succ = g.current(Driver::object(&g, 0)).unwrap();
        assert!(
            succ.zone == Zone::Battlefield && succ.tapped && g.state.rules.players[0].life == life
        );
        g.validate_state().unwrap();
    }
}

#[test]
fn combat_history_contains_attackers_and_blockers_until_combat_ends() {
    let board = Board::new(
        FixtureCatalog::Witness.get().clone(),
        "combat-window-history",
    )
    .step(TurnStep::BeginningCombat)
    .permanent_or_hand("Grizzly Bears", 0, 0, false)
    .permanent_or_hand("Grizzly Bears", 1, 1, false)
    .libraries("Forest", 4);
    let mut g = Game::new(board.prepare());
    let (atk, blk) = (Driver::object(&g, 0), Driver::object(&g, 1));
    let mut q: HistoryQuery = serde_json::from_str(r#"{"window":"combat","player":"any","event":{"event":"combat_declaration","role":"either","participant":[{"atom":"is","object":{"ref":"source"}}],"candidate":false},"aggregate":{"aggregate":"count"}}"#).unwrap();
    q.check().unwrap();
    let mut rel: HistoryQuery = serde_json::from_str(r#"{"window":"combat","player":"any","event":{"event":"combat_declaration","role":"attacker","participant":[{"atom":"type","kind":"creature"}],"counterpart":[{"atom":"type","kind":"creature"}],"candidate":true},"aggregate":{"aggregate":"exists"}}"#).unwrap();
    assert!(rel.check().is_err());
    let ctx = |s| HistoryContext {
        source: Some(s),
        ..HistoryContext::for_controller(PlayerId(0))
    };
    let read = |g: &Game, h: &HistoryQuery| {
        g.read_history(
            h,
            HistoryContext {
                candidate: Some(atk),
                ..HistoryContext::for_controller(PlayerId(0))
            },
        )
        .unwrap()
    };
    loop {
        let d = Driver::request(&mut g, 1);
        if g.state.rules.turn.step == TurnStep::EndCombat {
            break;
        }
        let ans = match d.reason {
            Reason::Priority => d
                .pick_one(&Candidate::Action {
                    action: Action::Pass,
                })
                .unwrap(),
            Reason::Attackers => d.attack(vec![(atk, PlayerId(1))]),
            Reason::Blockers => d.block(vec![(blk, atk)]),
            r => panic!("{r:?}"),
        };
        g.respond(d.player, d.id, ans).unwrap();
    }
    assert!(
        g.read_history(&q, ctx(atk)).unwrap() == 1.into()
            && g.read_history(&q, ctx(blk)).unwrap() == 1.into()
    );
    assert_eq!(read(&g, &rel), 1.into());
    while g.state.rules.turn.step == TurnStep::EndCombat {
        Driver::pass(&mut g);
        Driver::request(&mut g, 1);
    }
    assert!(g.read_history(&q, ctx(atk)).unwrap() == 0.into() && read(&g, &rel) == 0.into());
    q.window = HistoryWindow::Turn;
    assert_eq!(g.read_history(&q, ctx(atk)).unwrap(), 1.into());
    assert_recoverable((&g).into());
    g.rules_mut().history.combat = Some(g.state.rules.next_batch_id);
    assert_eq!(read(&g, &rel), 0.into());
    rel.window = HistoryWindow::Turn;
    assert_eq!(read(&g, &rel), 1.into());
}

#[test]
fn hidden_destination_keeps_public_origin_facts_only() {
    let board = Board::new(FixtureCatalog::Witness.get().clone(), "move-facts")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .libraries("Forest", 2);
    let mut g = Game::new(board.prepare());
    let (lib, gy) = (
        Zone::Library { owner: PlayerId(0) },
        Zone::Graveyard { owner: PlayerId(0) },
    );
    for (card, destination, exp) in [
        (0, lib, Some(Zone::Battlefield)),
        (1, lib, None),
        (2, gy, Some(gy)),
    ] {
        let object = Driver::object(&g, card);
        let group = EventGroup::Occurrence {
            proposed: ProposedEvent::Move {
                object,
                destination,
            },
        };
        let batch = g.commit_batch(BatchCause::Fixture, group).unwrap();
        let EventFacts {
            movement: Some(m), ..
        } = &batch.occurrences[0].actual
        else {
            panic!()
        };
        let facts = g.public_move_characteristics(m, Some(&batch)).unwrap();
        assert_eq!(facts.as_ref().map(|f| f.zone), exp, "card {card}");
        assert!(
            facts
                .as_ref()
                .is_none_or(|f| f.characteristics.kind == CardKind::Creature)
        );
    }
}

#[test]
fn pod_admission_normalizes_valid_pods_and_rejects_violations() {
    let c = FixtureCatalog::Match.get();
    let input = MatchConfig::for_profile("commander-foundations-v1", [7; 32], PlayerId(3)).unwrap();
    let pod = validate_pod(c, &input).unwrap();
    let flips: [fn(&mut MatchConfig); 2] =
        [|x| x.seed[0] ^= 1, |x| x.starting_player = PlayerId(2)];
    for f in flips {
        let mut ch = input.clone();
        f(&mut ch);
        assert_ne!(
            pod.identity_digest("").unwrap(),
            validate_pod(c, &ch).unwrap().identity_digest("").unwrap()
        );
    }
    let prof = match_profile("commander-foundations-v1").unwrap();
    for d in &prof.decks[..2] {
        let mut m = input.clone();
        m.decks = std::array::from_fn(|_| d.clone());
        assert!(validate_pod(c, &m).is_ok());
    }
    let base = MatchConfig::for_profile("commander-foundations-v1", [0; 32], PlayerId(0)).unwrap();
    fn row<'a>(x: &'a mut MatchConfig, id: &str) -> &'a mut DeckEntry {
        x.decks[0]
            .cards
            .iter_mut()
            .find(|r| r.oracle_id == id)
            .unwrap()
    }
    use MatchAdmissionError as E;
    #[allow(clippy::type_complexity)]
    let bad: [(fn(&mut MatchConfig), fn(&E) -> bool); 11] = [
        (
            |x| x.decks[0].cards[0].count = 0,
            |e| matches!(e, E::InvalidCount { .. }),
        ),
        (
            |x| x.decks[0].cards[0].count = u32::MAX,
            |e| matches!(e, E::InvalidDeckSize { .. }),
        ),
        (
            |x| row(x, PLAINS).count -= 1,
            |e| matches!(e, E::InvalidDeckSize { total: 99, .. }),
        ),
        (
            |x| {
                row(x, PLAINS).count -= 1;
                x.decks[0].cards.push(DeckEntry {
                    oracle_id: OX.into(),
                    count: 1,
                });
            },
            |e| matches!(e, E::SingletonName { .. }),
        ),
        (
            |x| row(x, OX).oracle_id = FOREST.into(),
            |e| matches!(e, E::ColorIdentity { .. }),
        ),
        (
            |x| row(x, OX).oracle_id = "unknown-oracle".into(),
            |e| matches!(e, E::UnsupportedCard { .. }),
        ),
        (
            |x| x.decks[0].commanders = vec![BEARS.into()],
            |e| matches!(e, E::UnsupportedCommander { .. }),
        ),
        (
            |x| row(x, ISAMARU).oracle_id = PLAINS.into(),
            |e| matches!(e, E::CommanderCount { count: 0, .. }),
        ),
        (
            |x| {
                row(x, PLAINS).count -= 1;
                x.decks[0].cards.push(DeckEntry {
                    oracle_id: ISAMARU.into(),
                    count: 1,
                });
            },
            |e| matches!(e, E::CommanderCount { count: 2, .. }),
        ),
        (
            |x| x.profile = "unreviewed".into(),
            |e| matches!(e, E::UnsupportedProfile),
        ),
        (
            |x| x.starting_player = PlayerId(4),
            |e| matches!(e, E::InvalidStartingPlayer),
        ),
    ];
    for (f, ok) in bad {
        let mut x = base.clone();
        f(&mut x);
        assert!(ok(&validate_pod(c, &x).unwrap_err()));
    }
}

fn finish(s: &PlayerSession<'_>, mut r: QueryResult) -> QueryValue {
    loop {
        r = match r {
            QueryResult::Complete(v) => return v,
            QueryResult::Incomplete { work, .. } => s.resume(work, Budget::new(1)),
            QueryResult::Rejected(e) => panic!("{e:?}"),
        };
    }
}

#[test]
fn sessions_enforce_privacy_purity_and_token_boundaries() {
    let g = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::land_return()));
    let (before, pass) = (
        g.snapshot().unwrap(),
        Answer::Pick {
            picks: vec![vec![0]],
        },
    );
    for v in [PlayerId(0), PlayerId(1)] {
        let s = g.player_session(v);
        let QueryValue::Observation(obs) = finish(&s, s.observe(Budget::new(0))) else {
            panic!()
        };
        assert!(
            obs.view.viewer == v
                && obs.view.objects.iter().any(|o| o.oracle_id == SPELL) == (v == PlayerId(0))
        );
        let QueryValue::Decision(dec) = finish(&s, s.decision(Budget::new(0))) else {
            panic!()
        };
        assert_eq!(dec, obs.decision);
        let QueryValue::SearchContext(ctx) =
            finish(&s, s.search_context("s".into(), Budget::new(0)))
        else {
            panic!()
        };
        let QueryResult::Complete(QueryValue::SearchContext(exp)) =
            g.search_context(v, "s".into(), Budget::unlimited())
        else {
            panic!()
        };
        assert_eq!(ctx, exp);
    }
    let s0 = g.player_session(PlayerId(0));
    let QueryValue::Decision(Some(req)) = finish(&s0, s0.decision(Budget::new(0))) else {
        panic!()
    };
    assert!(matches!(
        finish(
            &s0,
            s0.check_response(req.id.clone(), pass.clone(), Budget::new(0))
        ),
        QueryValue::Validated(_)
    ));
    assert_eq!(g.snapshot().unwrap(), before);
    let inv = g.player_session(PlayerId(4));
    for res in [
        inv.observe(Budget::new(0)),
        inv.decision(Budget::new(0)),
        inv.check_response(DecisionToken("x".into()), pass.clone(), Budget::new(0)),
        inv.search_context("s".into(), Budget::new(0)),
    ] {
        assert!(matches!(
            res,
            QueryResult::Rejected(QueryRejection::InvalidViewer)
        ));
    }
    assert!(matches!(
        g.player_session(PlayerId(1))
            .check_response(req.id, pass, Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::InvalidResponse)
    ));
}

#[test]
fn reversing_an_object_departure_restores_only_issued_aliases() {
    let game = Game::new(
        Board::new(
            FixtureCatalog::Witness.get().clone(),
            "retired-object-aliases",
        )
        .permanent_or_hand("Sol Ring", 0, 0, false)
        .empty_libraries()
        .prepare(),
    );
    let object = Driver::object(&game, 0);
    let mut txn = RulesTxn::fork(&game);
    txn.state.knowledge.visibility[1]
        .handles
        .retain_objects(&BTreeSet::new());
    let issued = txn.issued_object_handles(object);
    let original = issued[0].as_ref().unwrap();
    assert!(issued[1].is_none());
    txn.state.knowledge.visibility[0]
        .handles
        .retain_objects(&BTreeSet::new());
    txn.restore_issued_object_handles(object, &issued).unwrap();
    assert_eq!(txn.object_handle_id(PlayerId(0), object), Ok(original));
    assert!(txn.object_handle_id(PlayerId(1), object).is_err());
}

#[test]
fn cached_foreign_handles_invalidate_when_source_leaves_zone() {
    let game = Game::new(
        Board::witness("linked-exile-departure")
            .battlefield(0, "Sol Ring")
            .card("Grizzly Bears", 1, 1, Zone::Exile)
            .empty_libraries()
            .prepare(),
    );
    let source = Driver::object(&game, 0);
    let exiled = Driver::object(&game, 1);
    let mut txn = RulesTxn::fork(&game);
    txn.link_exile_return(
        source,
        exiled,
        OccurrenceId {
            batch: 0,
            path: vec![],
        },
        true,
    );
    txn.refresh_visibility().unwrap();
    let source_handle = txn.object_handle_id(PlayerId(0), source).unwrap().clone();
    let exiled_by = |txn: &RulesTxn| {
        let handle = txn.object_handle_id(PlayerId(0), exiled).unwrap();
        txn.state.knowledge.visibility[0]
            .last_view
            .as_ref()
            .unwrap()
            .objects
            .iter()
            .find(|row| row.handle == *handle)
            .unwrap()
            .exiled_by
            .clone()
    };
    assert_eq!(exiled_by(&txn), Some(source_handle));
    // CR 400.7: source leaves the battlefield with a new incarnation while
    // the exiled card stays in place and viewer knowledge stays shared.
    let departed = txn.rules_mut().objects.get_mut(&source.card).unwrap();
    departed.zone = Zone::Exile;
    departed.id.incarnation += 1;
    txn.refresh_visibility().unwrap();
    assert_eq!(exiled_by(&txn), None);
}

#[test]
fn sequence_verification_departures_and_forged_snapshots() {
    let p = FixtureCatalog::Base.admit(ScenarioConfig::combat_interactions());
    let (mut g, mut v) = (
        Game::with_trace(p.clone(), TraceMode::Detailed),
        SnapshotVerifier::new(p.clone(), TraceMode::Detailed),
    );
    let (mut fin, mut auto, mut dec) = (false, false, false);
    for i in 0..400 {
        let j = g.snapshot().unwrap();
        let rec = v.verify(&j).unwrap();
        assert!(
            rec.state == g.state
                && rec.trace == g.trace
                && v.verified_digest() == Some(g.state_digest().unwrap().as_str())
        );
        if i % 23 == 0 {
            let s = Game::restore(p.clone(), &j).unwrap();
            assert!(rec.state == s.state && rec.trace == s.trace);
        }
        match g.advance(Budget::new(if i % 2 == 0 { 1 } else { 8 })) {
            Advance::AwaitingDecision(r) => {
                dec = true;
                let a = match r.reason {
                    Reason::Priority => Answer::Pick {
                        picks: vec![vec![0]],
                    },
                    Reason::Attackers => r.attack(vec![]),
                    _ => panic!(),
                };
                g.respond(r.player, r.id, a).unwrap();
            }
            Advance::Suspended { .. } => auto = true,
            Advance::Finished { winner } => {
                assert_eq!(winner, PlayerId(0));
                v.verify(&g.snapshot().unwrap()).unwrap();
                fin = true;
                break;
            }
            other => panic!("{other:?}"),
        }
    }
    assert!(fin && auto && dec);

    let p = FixtureCatalog::Base.admit(ScenarioConfig::land_return());
    let (mut g, mut v) = (
        Game::new(p.clone()),
        SnapshotVerifier::new(p.clone(), TraceMode::Detailed),
    );
    for pl in [PlayerId(1), PlayerId(2)] {
        g.concede(pl).unwrap();
        let j = g.snapshot().unwrap();
        assert_eq!(
            v.verify(&j).unwrap().state,
            Game::restore(p.clone(), &j).unwrap().state
        );
    }
    for _ in 0..2 {
        g.advance(Budget::new(1));
        v.verify(&g.snapshot().unwrap()).unwrap();
    }
    g.concede(PlayerId(3)).unwrap();
    v.verify(&g.snapshot().unwrap()).unwrap();
    assert_eq!(
        g.advance(Budget::new(1)),
        Advance::Finished {
            winner: PlayerId(0)
        }
    );
    v.verify(&g.snapshot().unwrap()).unwrap();

    let p = FixtureCatalog::Base.admit(ScenarioConfig::combat_game());
    let (mut g, mut v) = (
        Game::new(p.clone()),
        SnapshotVerifier::new(p, TraceMode::Detailed),
    );
    let init = g.snapshot().unwrap();
    let mut rec = v.verify(&init).unwrap();
    let pass = Answer::Pick {
        picks: vec![vec![0]],
    };
    assert!(
        rec.submit(g.check_response(PlayerId(0), 0, pass.clone()).unwrap())
            .is_err()
    );
    let forge = |raw: &str, f: fn(&mut Snapshot)| {
        let mut s: Snapshot = strict_read(raw).unwrap();
        f(&mut s);
        s.state_sha256 = digest(&s.state).unwrap();
        canonical(&s).unwrap()
    };
    assert!(
        v.verify(&forge(&init, |s| s.state.rules.turn.lands_played = 1))
            .is_err()
    );
    assert_eq!(v.verify(&init).unwrap().state, g.state);
    g.respond(PlayerId(0), 0, pass.clone()).unwrap();
    let acc = g.snapshot().unwrap();
    v.verify(&acc).unwrap();
    let Advance::AwaitingDecision(req) = g.advance(Budget::unlimited()) else {
        panic!()
    };
    g.respond(req.player, req.id, pass.clone()).unwrap();
    let valid = g.snapshot().unwrap();
    assert!(
        v.verify(&forge(&valid, |s| s.state.rules.turn.lands_played = 1))
            .is_err()
    );
    assert_eq!(v.verify(&acc).unwrap().state.audit.journal.len(), 1);
    let bad_ans = forge(&valid, |s| {
        s.state.audit.journal[0].answer = Answer::Pick {
            picks: vec![vec![u32::MAX]],
        }
    });
    assert!(v.verify(&bad_ans).is_err() && v.verify(&init).is_err());
    let mut bm: Snapshot = strict_read(&valid).unwrap();
    bm.trace.mode = TraceMode::Off;
    assert!(v.verify(&canonical(&bm).unwrap()).is_err());
    let rec = v.verify(&valid).unwrap();
    assert!(rec.state == g.state && rec.trace == g.trace && rec.snapshot().unwrap() == valid);
    assert!(g.check_response(req.player, req.id, pass).is_err());
}

#[test]
fn combat_admission_rejects_every_unreviewed_setup_mutation() {
    let cat = FixtureCatalog::Base.get();
    let edits: [fn(&mut ScenarioConfig); 13] = [
        |c| c.mode = Mode::CommanderMatch,
        |c| c.players = 3,
        |c| c.profile.push_str("-x"),
        |c| c.commanders.push(CardId(1)),
        |c| c.cards[0].controller = PlayerId(1),
        |c| c.cards[0].owner = PlayerId(1),
        |c| c.cards[0].zone = Zone::Hand { owner: PlayerId(0) },
        |c| c.cards[0].oracle_id = ISLAND.into(),
        |c| c.cards[0].id = CardId(99),
        |c| {
            c.cards.pop();
        },
        |c| c.cards.push(c.cards[0].clone()),
        |c| c.cards.reverse(),
        |c| {
            c.initial.libraries.remove(&PlayerId(0));
        },
    ];
    for cfg in [
        ScenarioConfig::combat_game(),
        ScenarioConfig::combat_interactions(),
    ] {
        assert!(Prepared::admit(cat.clone(), cfg.clone()).is_ok());
        for f in edits {
            let mut ch = cfg.clone();
            f(&mut ch);
            assert!(Prepared::admit(cat.clone(), ch).is_err());
        }
        let mut cc = cat.clone();
        cc.definitions
            .iter_mut()
            .find(|d| d.oracle_id == BEARS)
            .unwrap()
            .characteristics
            .power = Some(3.into());
        cc.validate().unwrap();
        assert!(Prepared::admit(cc, cfg).is_err());
    }
}

#[test]
fn public_entry_ranks_preserve_order_and_simultaneity_without_clock_gaps() {
    let b = Board::new(FixtureCatalog::Match.get().clone(), "projection-timestamps")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Plains", 1, 1, false)
        .empty_libraries();
    let mut g = Game::new(b.prepare());
    let proj = |g: &Game| {
        let QueryResult::Complete(QueryValue::Observation(o)) =
            g.observe(PlayerId(0), Budget::unlimited())
        else {
            panic!()
        };
        g.project_sampled_world(&o, &CopyOrigins::default())
            .unwrap()
    };
    let snap = proj(&g);
    let (snap_count, snap_bf) = projection_timestamps(&snap);
    assert!(snap_count == 1 && snap_bf.values().all(|(_, kw)| *kw == Some(1)));
    let shift = |g: &mut Game, gaps: usize| {
        for card in [CardId(1), CardId(0)] {
            for _ in 0..gaps {
                g.allocate_timestamp(None).unwrap();
            }
            let t = g.allocate_timestamp(None).unwrap();
            let o = g.rules_mut().objects.get_mut(&card).unwrap();
            (
                o.battlefield_entry_timestamp,
                o.battlefield_entry_turn,
                o.keyword_timestamp,
            ) = (Some(t), Some(1), Some(t));
        }
    };
    shift(&mut g, 0);
    let first = proj(&g);
    let (_, first_bf) = projection_timestamps(&first);
    let h = |c| {
        g.handle_for(PlayerId(0), g.object_id(CardId(c)).unwrap())
            .unwrap()
            .0
    };
    assert!(first_bf[&h(1)].0 == Some(1) && first_bf[&h(0)].0 == Some(2));
    shift(&mut g, 6);
    assert_eq!(proj(&g), first);
}

#[test]
fn copy_tuple_does_not_authenticate_a_foreign_graveyard_card() {
    let prep = FixtureCatalog::Base.admit(ScenarioConfig::land_return());
    let mut txn = RulesTxn::new(prep);
    let source = txn.state.rules.objects[&CardId(1)].id;
    let mut entry: StackInstance = serde_json::from_str(r#"{"id":1,"source":null,"controller":0,"kind":{"entry":"spell"},"targets":[],"announced_targets":[[],[],[],[]],"total_cost":{"generic":"0","colored":[]},"cast_from":{"zone":"hand","owner":0}}"#).unwrap();
    entry.source = Some(source);
    let mut prog = txn.program_for(&entry).unwrap().clone();
    prog.targets = vec![
        TargetSpec::new(0, "t0", TargetDomain::AnyPlayer),
        TargetSpec::new(
            1,
            "t1",
            TargetDomain::PlayerGraveyardCards {
                owner_slot: 0,
                maximum: 1,
            },
        ),
    ];
    let mut ann = freeze_spell_announcement(&txn, &entry).unwrap();
    let (own, foreign) = (
        txn.state.rules.objects[&CardId(0)].id,
        txn.state.rules.objects[&CardId(2)].id,
    );
    txn.rules_mut().objects.get_mut(&own.card).unwrap().zone =
        Zone::Graveyard { owner: PlayerId(0) };
    txn.rules_mut().objects.get_mut(&foreign.card).unwrap().zone =
        Zone::Graveyard { owner: PlayerId(1) };
    ann.targets = vec![
        AnnouncedTarget::Player {
            player: PlayerId(1),
        },
        AnnouncedTarget::Object {
            object: own,
            handles: (0..4).map(|s| HandleId::new(s, 1, None)).collect(),
        },
    ];
    assert!(!valid_target_tuple(
        &txn,
        &prog,
        &ann,
        Some(entry.controller),
        entry.id
    ));
    assert_eq!(
        freeze_target_tuple(&entry, &prog).unwrap_err(),
        "retarget:dependent_target_domain"
    );
}

mod state_digest {

    use super::*;
    fn check(g: &Game) {
        let exp = canonical(&g.state).unwrap();
        let mut act = vec![];
        write_state(&g.state, &mut act).unwrap();
        assert!(act == exp.as_bytes() && g.state_digest().unwrap() == sha256(exp.as_bytes()));
    }

    #[test]
    fn canonical_state_digest_matches_profiles_escaping_and_history_chain() {
        check(&Game::new(
            FixtureCatalog::Base.admit(ScenarioConfig::combat_interactions()),
        ));
        check(&Game::new(
            FixtureCatalog::Action.admit(ScenarioConfig::commander_damage()),
        ));
        let mcat = FixtureCatalog::Match.get().clone();
        let cfg =
            MatchConfig::for_profile("commander-foundations-v1", [0; 32], PlayerId(0)).unwrap();
        let mut g = Game::new(Prepared::admit_pod(mcat, cfg).unwrap());
        check(&g);
        let _ = g.advance(Budget::new(37));
        check(&g);
        let _ = g.advance(Budget::unlimited());
        check(&g);
        let (v1, trace) = (g.state.knowledge.visibility[1].clone(), g.trace.clone());
        let mut chain = g.state.knowledge.visibility[0].history_digest.clone();
        for i in 0..70 {
            let mut v = g.state.knowledge.visibility[0]
                .last_view
                .as_ref()
                .unwrap()
                .to_public();
            v.objects[0].oracle_id = format!("\"\\\n\u{0000}é🦀/{i}");
            v.players[0].life = Quantity::from(-(i + 1));
            let mut sink = Sha256Sink::new();
            sink.update(visibility::VIEW_HISTORY_DOMAIN);
            sink.update(chain.as_bytes());
            sink.update(b"\0");
            sink.update(canonical(&v).unwrap().as_bytes());
            chain = sink.finalize_hex();
            assert!(
                g.state.knowledge.visibility[0]
                    .record_public_view(v)
                    .unwrap()
            );
        }
        check(&g);
        let mut bytes = vec![];
        write_state(&g.state, &mut bytes).unwrap();
        let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(
            val["visibility"][0]["history_len"] == 71
                && val["visibility"][0]["history_digest"] == chain
        );
        assert!(
            val["visibility"][0]["last_view"].is_object()
                && g.trace == trace
                && g.state.knowledge.visibility[1] == v1
        );
        struct Reject;
        impl Write for Reject {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("fail"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        assert!(write_state(&g.state, &mut Reject).is_err());
    }
}

/// Synthetic settlement evidence only. No card currently writes effect
/// reassignment or entry blocking. Neither supplies a declaration (CR 509.4).
#[test]
fn synthetic_blocking_transitions() {
    use TriggerEventWitness::*;
    let mut before = Game::new(
        Board::witness("synthetic-blocking")
            .step(TurnStep::DeclareBlockers)
            .battlefield_n(0, "Grizzly Bears", 2)
            .battlefield(1, "Grizzly Bears")
            .hand(1, "Grizzly Bears")
            .empty_libraries()
            .prepare(),
    );
    let (first, second, wall, card) = (before.obj(0), before.obj(1), before.obj(2), before.obj(3));
    let attack = |attacker, blockers| Attacker {
        attacker,
        defender: PlayerId(1),
        planeswalker: None,
        defender_removed: false,
        blocked: true,
        blockers,
    };
    before.rules_mut().combat = vec![attack(first, vec![wall]), attack(second, vec![])];
    before.rules_mut().blocking_creatures.insert(wall);
    let mut after = before.fork();
    let mut batch = after
        .commit_batch(
            BatchCause::Fixture,
            EventGroup::Simultaneous {
                occurrences: vec![
                    ProposedEvent::Tap { object: wall },
                    ProposedEvent::Move {
                        object: card,
                        destination: Zone::Battlefield,
                    },
                ],
            },
        )
        .unwrap();
    let entrant = after.obj(3);
    after.rules_mut().combat = vec![attack(first, vec![entrant]), attack(second, vec![wall])];
    after.rules_mut().blocking_creatures.insert(entrant);
    batch.occurrences[0].actual.blocks = vec![(wall, second), (wall, second)];
    batch.occurrences[1].actual.blocks = vec![(entrant, first)];
    let mut seen = BlockingChanges::default();
    let mut events = Vec::new();
    for occurrence in &batch.occurrences {
        seen.collect(&after, &before, occurrence, &mut events)
            .unwrap();
    }
    assert!(
        matches!(events.as_slice(),[BlockedCreature {..},BlockedByCreature {blocker:b,..},BlockedByCreature {blocker:e,..}]
    if b.object==wall && e.object==entrant && entrant!=card)
    );
    let mut settled = after;
    settled.rules_mut().history = before.state.rules.history.clone();
    settled
        .publish_actuals(&before, &batch.cause, None, &batch.occurrences, false)
        .unwrap();
    assert!(settled.state.rules.history.combat.is_none());
}

#[test]
fn land_and_absent_active_transition_capture_consumed_turn_facts() {
    let mut g = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::turns_permanents()));
    let landed = g
        .commit(
            ProposedEvent::LandPlayed {
                player: PlayerId(0),
            },
            BatchCause::Fixture,
        )
        .unwrap();
    let mut expected = EventFacts::default();
    expected.player = Some(PlayerId(0));
    expected.land_plays = Some(LandPlayChange {
        previous: 0,
        current: 1,
    });
    assert_eq!(landed, expected);
    let f = g
        .trace
        .records
        .iter()
        .find_map(|r| match &r.record {
            EvidenceRecord::Batch { batch } => batch.before.turn.as_ref(),
            _ => None,
        })
        .unwrap();
    assert!(
        f.turn.step == TurnStep::PostcombatMain
            && f.turn.lands_played == 0
            && f.priority == Some(PlayerId(0))
            && f.stack_empty
    );
    assert_eq!(f.live_turn_order, [0, 1, 2, 3].map(PlayerId));
    g.concede(PlayerId(0)).unwrap();
    let _ = g.advance(Budget::new(1));
    g.state.rules.turn.step = TurnStep::Cleanup;
    g.state.rules.turn.schedule = PhaseSchedule::printed_through(TurnStep::Cleanup);
    g.state.rules.frame = Frame::Transition;
    let (next, owner) = g.next_turn_state().unwrap();
    let b = g
        .commit_batch(
            BatchCause::TurnProgression,
            EventGroup::Occurrence {
                proposed: ProposedEvent::TurnTransition { next, owner },
            },
        )
        .unwrap();
    let tf = b.occurrences[0].before.turn.as_ref().unwrap();
    assert!(
        tf.active.is_none()
            && tf.priority.is_none()
            && tf.owner == PlayerId(0)
            && tf.live_turn_order == [1, 2, 3].map(PlayerId)
    );
    assert!(g.state.rules.active == Some(PlayerId(1)) && g.state.rules.turn.lands_played == 0);
}
