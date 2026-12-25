//! Public capture oracle, COW history survival, face-down rejection, and capture shape builders.
use super::*;

fn assert_old_capture(g: &Game, c: &SearchCapture) {
    let d = c.data();
    let old: Vec<PermittedView> = d.context.permitted_history.iter().collect();
    let k = &g.state.knowledge.visibility[0];
    let lv = k.last_view.as_ref().map(|v| v.to_public());
    assert_eq!((old.len() as u64, old.last().cloned()), (k.history_len, lv));
    assert!(d.known_library_tops.is_empty());
    let mut exp = serde_json::to_value(d).unwrap();
    exp["context"]["permitted_history"] = serde_json::to_value(&old).unwrap();
    let wire = canonical(&exp).unwrap();
    assert_eq!(canonical(d).unwrap(), wire);
    let od = digest(&old).unwrap();
    for (id, ctx) in [(c.context_id(), true), (c.sampler_identity(), false)] {
        assert_eq!(id, capture::capture_identity(d, &od, ctx).unwrap());
    }
    assert_eq!(&strict_read::<SearchCaptureData>(&wire).unwrap(), d);
}

#[test]
fn shared_capture_is_seed_free_survives_cow_and_rejects_tamper_and_stale_work() {
    let mut g = opening_root(2, true);
    let c = capture(&g);
    let bytes = canonical(c.data()).unwrap();
    let mut hid = g.fork();
    hid.state.rules.match_state.as_mut().unwrap().random.table = 12345;
    let lib1 = hid.state.rules.libraries.get_mut(&PlayerId(1)).unwrap();
    lib1.reverse();
    let paired = capture(&hid);
    assert_ne!(g.state_digest().unwrap(), hid.state_digest().unwrap());
    let p_id = (
        paired.data(),
        paired.context_id(),
        paired.sampler_identity(),
    );
    assert_eq!(p_id, (c.data(), c.context_id(), c.sampler_identity()));
    assert_old_capture(&hid, &paired);

    let (mut bad, mut bad_v) = (g.fork(), g.fork());
    bad.state.knowledge.visibility[0].history_len += 1;
    let lv = bad_v.state.knowledge.visibility[0]
        .last_view
        .as_mut()
        .unwrap();
    lv.update_public(|v| v.viewer = PlayerId(3));
    for b in [&bad, &bad_v] {
        assert!(matches!(
            b.capture_search(PlayerId(0), Budget::unlimited()),
            CaptureOutcome::Rejected(SearchRejection::Invariant(_))
        ));
    }
    assert_ne!(capture(&opening_root(1, true)).context_id(), c.context_id());

    let lazy = |g: &Game| match g.capture_search(PlayerId(0), Budget::new(0)) {
        CaptureOutcome::Incomplete { work, .. } => work,
        _ => panic!("lazy"),
    };
    let r1 = g
        .fork()
        .resume_search_capture(lazy(&g), Budget::unlimited());
    let w2 = lazy(&g);
    g.concede(PlayerId(3)).unwrap();
    let r2 = g.resume_search_capture(w2, Budget::unlimited());
    for r in [r1, r2] {
        assert!(matches!(
            r,
            CaptureOutcome::Rejected(SearchRejection::StaleWork)
        ));
    }
    drop((bad, bad_v, hid, g));
    assert_eq!(canonical(c.data()).unwrap(), bytes);
    let mut fg = Game::new(
        Board::witness("step-chain")
            .step(TurnStep::PostcombatMain)
            .empty_libraries()
            .library_card("Forest", 0)
            .prepare(),
    );
    let mut live: [Vec<PermittedView>; 4] = Default::default();
    loop {
        for (s, k) in fg.state.knowledge.visibility.iter().enumerate() {
            if k.history_len as usize > live[s].len() {
                assert_eq!(k.history_len as usize, live[s].len() + 1);
                live[s].push(k.last_view.as_ref().unwrap().to_public());
            }
        }
        match fg.advance(Budget::new(0)) {
            Advance::Suspended { .. } => _ = fg.advance(Budget::new(1)),
            Advance::AwaitingDecision(r) => fg.reply(&r, r.pass()),
            Advance::Finished { .. } => break,
            other => panic!("unexpected {other:?}"),
        }
    }
    let want = (fg.seating()).seats(|s| view_chain(live[usize::from(s.0)].iter().cloned()));
    assert!(fg.view_history_sha256().unwrap() == want && live.iter().all(|v| v.len() > 1));
}

#[test]
fn face_down_root_rejects_without_exporting_the_card_identity() {
    let mut g = crate::search_adversarial::root_with_public_lands();
    let obj = g
        .state
        .rules
        .objects
        .values()
        .find(|o| o.zone == Zone::Battlefield && o.controller == PlayerId(1))
        .unwrap()
        .id;
    g.state.rules.objects.get_mut(&obj.card).unwrap().face_down = Some(FaceDown::Cast);
    let QueryResult::Complete(QueryValue::Observation(obs)) =
        g.observe(PlayerId(0), Budget::unlimited())
    else {
        panic!("obs")
    };
    let row = obs.view.objects.iter().position(|o| o.face_down).unwrap();
    assert!(obs.view.objects[row].oracle_id.is_empty());
    let before = g.state_digest().unwrap();
    let cap = g.capture_search(PlayerId(0), Budget::unlimited());
    let CaptureOutcome::Rejected(SearchRejection::UnsupportedHistory(path)) = cap else {
        panic!("rej")
    };
    let exp = format!("observation.view.objects[{row}].visibility");
    assert_eq!((path, g.state_digest().unwrap()), (exp, before));

    let fd = r#"{"kind":"morph","cost":{"mana":{"base":{"generic":"1","colored":[]}}}}"#;
    let cat = edit_def(FixtureCatalog::Witness, "Grizzly Bears", |b| {
        b.face_down = Some(serde_json::from_str(fd).unwrap())
    });
    let b = Board::new(cat, "past-face-down").step(TurnStep::PrecombatMain);
    let b = b.hand(0, "Grizzly Bears").battlefield_n(0, "Forest", 4);
    let mut m = Game::new(b.libraries("Forest", 93).prepare());
    let card = Driver::object(&m, 0);
    Driver::action(&mut m, Action::CastFaceDown { card });
    m.req();
    Driver::pay(&mut m, &[1, 2, 3]);
    while !m.state.rules.stack.is_empty() {
        Driver::pass(&mut m);
        m.req();
    }
    let perm = Driver::object(&m, 0);
    assert!(m.current(perm).unwrap().face_down.is_some());
    Driver::action(
        &mut m,
        Action::TurnFaceUp {
            object: perm,
            route: FaceUpRoute::Morph,
        },
    );
    m.req();
    Driver::pay(&mut m, &[4]);
    assert!(m.current(perm).unwrap().face_down.is_none());
    m.pass_until(|m, d| {
        let at5 = m.turn().number >= 5 && m.turn().step == TurnStep::PrecombatMain;
        at5 && d.player == PlayerId(0) && d.reason == Reason::Priority
    });
    assert_eq!(m.turn().number, 5);
    let sc = m.search_context(PlayerId(0), "fd".into(), Budget::unlimited());
    let QueryResult::Complete(QueryValue::SearchContext(ctx)) = sc else {
        panic!("ctx")
    };
    let fd_pos =
        |(i, v): (usize, PermittedView)| v.objects.iter().position(|o| o.face_down).map(|r| (i, r));
    let (i, r) = ctx
        .permitted_history
        .iter()
        .enumerate()
        .find_map(fd_pos)
        .unwrap();
    let res = SearchWorldWitness::new(&m).capture(PlayerId(0), Budget::unlimited());
    let Err(SearchRejection::UnsupportedHistory(path)) = res else {
        panic!("rej")
    };
    assert_eq!(
        path,
        format!("permitted_history[{i}].objects[{r}].visibility")
    );
}

pub(crate) fn format_projection_capture() -> String {
    let mut g = crate::search_adversarial::root_with_public_lands();
    let id = g
        .state
        .rules
        .objects
        .values()
        .find(|o| o.zone == Zone::Battlefield)
        .unwrap()
        .id;
    let marks = &mut g
        .state
        .rules
        .objects
        .get_mut(&id.card)
        .unwrap()
        .marks;
    marks.give(Mark::number(MarkName::Level, 2));
    marks.give(Mark::flag(MarkName::Monstrous));
    marks.give(Mark::by(MarkName::Goaded, PlayerId(1)));
    let rm = r#"{"rule":{"permit":[{"purchase":"activation","source":[],"battlefield":false}]},"color":"C"}"#;
    let kind = serde_json::from_str(rm).unwrap();
    g.state.rules.players[0].mana.add(kind, &2.into());
    canonical(capture(&g).data()).unwrap()
}

pub(crate) fn format_completion_capture() -> String {
    let kick = r#"{"keyword":"kicker","label":"Kicker","role":{"extra":{}},"price":[{"mana":{"base":{"generic":"1","colored":[]}}}]}"#;
    let cat = edit_def(FixtureCatalog::Witness, "Grizzly Bears", |b| {
        b.cast_options.push(serde_json::from_str(kick).unwrap())
    });
    let b = Board::new(cat, "fmt-comp").step(TurnStep::PrecombatMain);
    let b = b.hand(0, "Grizzly Bears").battlefield_n(0, "Forest", 3);
    let mut g = Game::new(b.libraries("Forest", 92).prepare());
    Driver::cast(&mut g, CardId(0));
    let d = Driver::request(&mut g, 1);
    g.reply(&d, d.pick_one(&d.candidates[0]).unwrap());
    Driver::pay(&mut g, &[1, 2, 3]);
    for _ in 0..g.live_players().len() {
        Driver::pass(&mut g);
    }
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    let c = SearchWorldWitness::new(&g)
        .capture(PlayerId(0), Budget::unlimited())
        .unwrap();
    let wire = canonical(c.data()).unwrap();
    assert!(wire.contains(r#""selected":[{"option":{"printed":{"printed":0}}}]"#));
    wire
}

pub(crate) fn block_history_shape() -> Game {
    let sa = r#"{"functioning_zone":"battlefield","effect":{"rule":{"rule":{"rule":"combat","affects":{"scope":"source"},"rules":[{"combat":"declare","act":"block","other":{"kind":"any"},"says":{"says":"more","creatures":1}}]}}}}"#;
    let cat = edit_def(FixtureCatalog::Witness, "Grizzly Bears", |g| {
        g.static_abilities.push(serde_json::from_str(sa).unwrap())
    });
    let mut b = Board::new(cat, "block-hist").step(TurnStep::BeginningCombat);
    let bf = [
        (0, "Isamaru, Hound of Konda"),
        (0, "Llanowar Elves"),
        (1, "Grizzly Bears"),
        (1, "Glorious Anthem"),
        (1, "Glorious Anthem"),
    ];
    for (s, n) in bf {
        b = b.battlefield(s, n);
    }
    let mut g = Game::new(
        b.libraries("Forest", 92)
            .library_card("Forest", 1)
            .prepare(),
    );
    let (atk, sec, blk, turn) = (g.obj(0), g.obj(1), g.obj(2), g.turn().number);
    for _ in 0..100 {
        let d = g.req();
        if g.turn().number > turn && g.turn().step == TurnStep::PrecombatMain {
            assert_eq!(d.player, PlayerId(1));
            assert!(g.current(atk).is_err() && g.current(sec).is_err() && g.current(blk).is_ok());
            return g;
        }
        let a = match d.reason {
            Reason::Priority => d.pass(),
            Reason::Attackers => d.attack(vec![(atk, PlayerId(1)), (sec, PlayerId(1))]),
            Reason::Blockers => d.block(vec![(blk, atk), (blk, sec)]),
            Reason::CombatDamage { source, .. } if source == blk => {
                d.damage_to(vec![(atk, 2.into()), (sec, 2.into())])
            }
            r => panic!("unexpected {r:?}"),
        };
        g.reply(&d, a);
    }
    panic!("next precombat main")
}

pub(crate) fn format_block_history_capture() -> String {
    let c = SearchWorldWitness::new(&block_history_shape())
        .capture(PlayerId(1), Budget::unlimited())
        .unwrap();
    canonical(c.data()).unwrap()
}

#[test]
fn payload_charge_and_compact_json_match_serde_json() {
    use serde::{Serialize, ser::SerializeMap};
    use std::collections::BTreeMap;

    fn assert_matches_serde_json<T: Serialize>(value: &T) {
        let want_bytes = serde_json::to_vec(value).expect("serde_json::to_vec");
        assert_eq!(stored_history::payload_charge(value), want_bytes.len());
        assert_eq!(
            compact_json_vec(value).expect("compact_json_vec"),
            want_bytes
        );
    }

    // 1. Real games, stored views, captures, journals, and detailed trace.
    let profile = match_profile("commander-foundations-v1").expect("embedded profile");
    let config = MatchConfig::for_profile(&profile.name, [7u8; 32], PlayerId(0)).expect("config");
    let prepared = Prepared::admit_pod(profile.catalog().clone(), config).expect("admit");
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    for _ in 0..40 {
        match game.advance(Budget::unlimited()) {
            Advance::Suspended { .. } => continue,
            Advance::AwaitingDecision(req) => {
                let answer = default_answer(&req);
                let checked = game
                    .check_response(req.player, req.id, answer)
                    .expect("valid default answer");
                game.submit(checked).expect("submit");
            }
            Advance::Finished { .. } | Advance::Draw | Advance::Fault(_) => break,
        }
    }
    let cap = capture(&opening_root(2, true));
    assert_matches_serde_json(&game.state);
    assert_matches_serde_json(&game.replay_journal());
    assert_matches_serde_json(game.trace());
    assert_matches_serde_json(cap.data());
    for vis in &game.state.knowledge.visibility {
        let view = vis.last_view.as_ref().expect("published view");
        assert_matches_serde_json(view);
        assert_matches_serde_json(&view.to_public());
        for row in view.players.iter() {
            assert_matches_serde_json(row);
        }
        for row in view.objects.iter() {
            assert_matches_serde_json(row);
        }
    }
    let bh = block_history_shape();
    assert_matches_serde_json(&bh.state);
    for vis in &bh.state.knowledge.visibility {
        if let Some(view) = &vis.last_view {
            assert_matches_serde_json(view);
            assert_matches_serde_json(&view.to_public());
        }
    }

    // 2. Synthetic edge cases: floats, i128/u128, escapes, RawValue, Number, map keys, tags, flatten, errors, Quantity.
    #[derive(Serialize)]
    #[serde(tag = "kind")]
    enum Tagged {
        Obj { a: i128, b: u128 },
    }
    #[derive(Serialize)]
    enum Variants {
        Unit,
        Newtype(i32),
        Tuple(u8, bool),
        Struct { s: String },
    }
    #[derive(Serialize)]
    struct UnitStruct;
    #[derive(Serialize)]
    struct Flat {
        #[serde(flatten)]
        extra: BTreeMap<String, i64>,
    }
    #[derive(Serialize)]
    struct EdgeBag {
        f32s: Vec<f32>,
        f64s: Vec<f64>,
        text: String,
        raw: Box<serde_json::value::RawValue>,
        num: serde_json::Number,
        bool_map: BTreeMap<bool, i32>,
        int_map: BTreeMap<i128, u128>,
        char_map: BTreeMap<char, ()>,
        str_map: BTreeMap<String, UnitStruct>,
        tagged: Tagged,
        variants: Vec<Variants>,
        flat: Flat,
        bytes: Vec<u8>,
        small_q: Quantity,
        big_q: Quantity,
    }
    let mut big = Quantity::from(i64::MAX);
    big.add(&Quantity::from(42));
    let mut big_clone = big.clone();
    assert_eq!(big, big_clone);
    assert!(big > Quantity::from(i64::MAX));
    big_clone.add(&Quantity::from(1));
    assert!(big < big_clone);
    assert_eq!(
        canonical(&big).unwrap(),
        format!("\"{}\"", i128::from(i64::MAX) + 42)
    );

    let bag = EdgeBag {
        f32s: vec![0.0, -0.0, 1.5, -1e20, f32::NAN, f32::INFINITY],
        f64s: vec![0.0, -0.0, std::f64::consts::PI, f64::NAN, f64::NEG_INFINITY],
        text: "\x00\x07\x08\x0c\n\r\t\"\\é🦀".to_owned(),
        raw: serde_json::value::RawValue::from_string("[1,2,3]".to_owned()).unwrap(),
        num: serde_json::Number::from_f64(12.5).unwrap(),
        bool_map: BTreeMap::from([(false, 1), (true, 2)]),
        int_map: BTreeMap::from([(i128::MIN, u128::MAX), (-1, 0), (i128::MAX, 42)]),
        char_map: BTreeMap::from([('"', ()), ('\n', ())]),
        str_map: BTreeMap::from([("a\nb\"\\".to_owned(), UnitStruct)]),
        tagged: Tagged::Obj {
            a: i128::MIN,
            b: u128::MAX,
        },
        variants: vec![
            Variants::Unit,
            Variants::Newtype(-9),
            Variants::Tuple(7, true),
            Variants::Struct { s: "ok".to_owned() },
        ],
        flat: Flat {
            extra: BTreeMap::from([("x".to_owned(), 1), ("y".to_owned(), -2)]),
        },
        bytes: vec![0, 9, 10, 99, 100, 255],
        small_q: Quantity::from(-12345),
        big_q: big,
    };
    assert_matches_serde_json(&bag);

    struct BadKeyMap;
    impl Serialize for BadKeyMap {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            let mut m = s.serialize_map(Some(1))?;
            m.serialize_entry(&[1u8, 2u8], &3u8)?;
            m.end()
        }
    }
    assert_eq!(stored_history::payload_charge(&BadKeyMap), usize::MAX);
    assert!(compact_json_vec(&BadKeyMap).is_err());
    assert!(serde_json::to_vec(&BadKeyMap).is_err());
}
