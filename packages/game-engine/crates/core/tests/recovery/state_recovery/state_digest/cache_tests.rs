use super::*;
use serde_json::json;

fn fixture() -> Game {
    Game::new(FixtureCatalog::Base.admit(ScenarioConfig::combat_game()))
}

fn check_views(views: &[PermittedView]) {
    let orig = views.to_vec();
    let mut stored = stored_history::StoredHistory::default();
    views.iter().for_each(|v| stored.push_public(v.clone()));
    let mut seg = vec![b'['];
    for (i, v) in stored.iter().enumerate() {
        if i != 0 {
            seg.push(b',');
        }
        v.write_canonical(&mut seg).unwrap();
    }
    seg.push(b']');
    let exp = canonical(&views).unwrap();
    assert_eq!(seg, exp.as_bytes());
    let (mut prev, mut bytes) = (ObjectBytes::new(), vec![]);
    raw(&mut bytes, b"[").unwrap();
    for (i, v) in views.iter().enumerate() {
        if i != 0 {
            raw(&mut bytes, b",").unwrap();
        }
        write_view(&mut bytes, v, &mut prev).unwrap();
        assert!(prev.len() <= v.objects.len());
        assert!(
            prev.keys()
                .all(|k| v.objects.iter().any(|o| &o.handle.0 == k))
        );
    }
    raw(&mut bytes, b"]").unwrap();
    assert_eq!(
        (bytes.as_slice(), sha256(&bytes), views),
        (exp.as_bytes(), digest(&views).unwrap(), orig.as_slice())
    );
}

#[test]
fn every_object_field_change_invalidates_only_exact_equal_row_bytes() {
    fn ch(o: &mut VisibleObject) -> &mut Characteristics {
        o.characteristics.as_mut().unwrap()
    }
    #[allow(clippy::type_complexity)]
    let muts: [(&str, fn(&mut VisibleObject)); 19] = [
        ("marked damage", |o| o.marked_damage = (-123456789).into()),
        ("attack ready", |o| o.attack_ready = !o.attack_ready),
        ("handle", |o| o.handle.0 = "v0-雪\u{0}\"\\o".into()),
        ("oracle", |o| o.oracle_id = "oracle\n\u{0}é🦀".into()),
        ("owner", |o| o.owner = PlayerId(3)),
        ("controller", |o| o.controller = PlayerId(2)),
        ("zone", |o| o.zone = Zone::Library { owner: PlayerId(3) }),
        ("tap", |o| o.tapped = !o.tapped),
        ("nullable characteristics", |o| o.characteristics = None),
        ("kind", |o| ch(o).kind = CardKind::Land),
        ("subtypes", |o| ch(o).subtypes.push("雪\u{0}\n".into())),
        ("basic", |o| ch(o).basic = !ch(o).basic),
        ("legendary", |o| ch(o).legendary = !ch(o).legendary),
        ("mana generic", |o| ch(o).mana_cost.generic = 999.into()),
        ("mana colors", |o| {
            ch(o).mana_cost.colored = vec![Color::R, Color::B]
        }),
        ("colors", |o| ch(o).colors = vec![Color::R]),
        ("color identity", |o| ch(o).color_identity = vec![Color::U]),
        ("power nullable", |o| ch(o).power = None),
        ("toughness nullable", |o| ch(o).toughness = None),
    ];
    let mut base = rich_view();
    let lv = fixture().state.knowledge.visibility[0]
        .last_view
        .as_ref()
        .unwrap()
        .to_public();
    let cr = lv
        .objects
        .into_iter()
        .find(|o| {
            o.owner == PlayerId(0)
                && o.characteristics
                    .as_ref()
                    .is_some_and(|c| c.kind == CardKind::Creature)
        })
        .unwrap();
    base.objects = vec![cr];
    assert!(!base.effects.is_empty());
    for (name, m) in muts {
        let mut x = base.clone();
        m(&mut x.objects[0]);
        assert_ne!(x, base, "mutation {name}");
        check_views(&[base.clone(), base.clone(), x.clone(), x, base.clone()]);
    }
    let mut x = base.clone();
    let c = ch(&mut x.objects[0]);
    (c.power, c.toughness) = (Some((-999).into()), Some(1234567.into()));
    check_views(&[base.clone(), x, base]);
}

#[test]
fn memoized_complete_views_preserve_every_field_through_fork_mutation_and_old_reference() {
    let rich = rich_view();
    let val = serde_json::to_value(&rich).unwrap();
    let alts = json!([
        ["setup", null], ["effects", []], ["combat", []], ["viewer", 3], ["active", null],
        ["turn_owner", 3], ["live_turn_order", []], ["commanders", []], ["priority", null],
        ["players", []], ["objects", []], ["stack", []],
        ["turn", {"number":999,"step":"cleanup","lands_played":1,"schedule":{"begun":[{"phase":"beginning","added":false}],"to_come":["combat"]}}]
    ]);
    let alts = alts.as_array().unwrap();
    let fields: BTreeSet<_> = val.as_object().unwrap().keys().cloned().collect();
    assert_eq!(
        fields,
        alts.iter()
            .map(|r| r[0].as_str().unwrap().to_string())
            .collect()
    );
    let vbytes = |g: &Game| {
        let mut b = vec![];
        g.state.knowledge.visibility[0]
            .last_view
            .as_ref()
            .unwrap()
            .write_canonical(&mut b)
            .unwrap();
        b
    };
    let mut g = fixture();
    g.state.knowledge.visibility[0].last_view = Some(rich.clone().into());
    let (osha, obytes) = (g.state_digest().unwrap(), vbytes(&g));
    let mut stored: stored_history::StoredPermittedView = rich.clone().into();
    for row in alts {
        let f = row[0].as_str().unwrap();
        let mut alt = val.clone();
        alt[f] = row[1].clone();
        let ch: PermittedView = jval(alt);
        assert_ne!(rich, ch, "mutation {f}");
        stored.update_public(|v| *v = ch.clone());
        let mut sb = vec![];
        stored.write_canonical(&mut sb).unwrap();
        assert_eq!(sb, canonical(&ch).unwrap().as_bytes());
        let mut br = g.fork();
        br.state.knowledge.visibility[0].last_view = Some(ch.clone().into());
        check_views(&[rich.clone(), ch]);
        let exp = canonical(&br.state).unwrap();
        let mut act = vec![];
        write_state(&br.state, &mut act).unwrap();
        assert_eq!(act, exp.as_bytes(), "field {f}");
        let bsha = br.state_digest().unwrap();
        assert!(bsha == sha256(exp.as_bytes()) && bsha != osha);
        assert_eq!(
            (g.state_digest().unwrap(), vbytes(&g)),
            (osha.clone(), obytes.clone())
        );
        br.state.knowledge.visibility[0].last_view = Some(rich.clone().into());
        assert_eq!(br.state_digest().unwrap(), osha);
    }
}
