use super::*;
use Color::*;

fn game() -> Game {
    Game::new(FixtureCatalog::Action.admit(ScenarioConfig::mixed_mana()))
}
fn sel(b: i64, g: i64) -> BTreeMap<Color, Quantity> {
    [(B, q(b)), (G, q(g))].into()
}

#[test]
fn spending_branches_rejections_and_resumable_queries() {
    let mut g = game();
    Driver::cast(&mut g, c(0));
    for card in 1..=9 {
        let d = g.req();
        g.reply(&d, d.activate_mana(g.obj(card)));
    }
    let d = g.req();
    g.reply(&d, finish_pay(true));
    assert!(matches!(g.req().reason, Reason::SpendMana { .. }));
    for (sp, rb, rg) in [(sel(2, 4), 2, 1), (sel(4, 2), 0, 3)] {
        let mut br = g.fork();
        let d = br.req();
        br.reply(&d, spend_pay(sp.clone()));
        br.req();
        assert!(br.mana(p(0), B) == Some(q(rb)) && br.mana(p(0), G) == Some(q(rg)));
        assert_restorable(&br);
        assert_replay_eq(&br);
        let saw = |e: &OccurrenceResult| e.actual.mana.as_ref().is_some_and(|m| m.spending == sp);
        assert!(br.trace().occurrences().any(saw));
    }
    assert!(g.mana(p(0), B) == Some(q(4)) && g.mana(p(0), G) == Some(q(5)));
    let mut zero = sel(2, 4);
    zero.insert(U, q(0));
    for sp in [
        sel(1, 5),
        sel(2, 3),
        sel(3, 4),
        sel(5, 1),
        sel(-1, 7),
        zero,
        [(U, q(6))].into(),
        BTreeMap::new(),
    ] {
        let j = g.replay_journal();
        reject_resp(&mut g, p(0), spend_pay(sp));
        assert_eq!(g.replay_journal(), j);
    }
    reject_resp(&mut g, p(1), spend_pay(sel(2, 4)));
    reject_resp(&mut g, p(0), finish_pay(true));
    let own = obs(&g, 0);
    let dec = own.decision.unwrap();
    assert!(matches!(dec.reason, Reason::SpendMana { .. }) && own.view.priority.is_none());
    assert!(matches!(
        &dec.shape,
        Shape::Pay { pool, cost, .. } if pool.unrestricted == sel(4, 5) && cost.generic == q(3)
    ));
    for seat in [1, 2, 3] {
        let other = obs(&g, seat);
        assert!(other.decision.is_none() && other.view.priority.is_none());
    }
    verify_resumable_receipt(&mut g, dec.id, spend_pay(sel(2, 4)), false);
}

#[test]
fn restricted_pool_buckets_are_public_to_every_seat_and_omitted_when_empty() {
    let all = |g: &Game| -> Vec<Observation> { (0..4).map(|s| obs(g, s)).collect() };
    let mut g = game();
    let before = all(&g);
    for o in &before {
        for row in &o.view.players {
            assert!(row.restricted_mana.is_empty() && row.mana_total() == row.mana);
            let val = serde_json::to_value(row).unwrap();
            assert!(val.get("restricted_mana").is_none());
        }
    }
    let unres = g.state.rules.players[0].mana.clone();
    let act = ManaSpendPermit::Activation {
        source: Default::default(),
        battlefield: false,
    };
    let art = mtg_contracts::kir::Pred(vec![mtg_contracts::kir::Atom::Type {
        kind: CardKind::Artifact,
    }]);
    let sp = ManaSpendPermit::Spell { filter: art };
    let mk = |pm, color, n| RestrictedMana {
        restriction: ManaUnitRule::new(vec![pm], None),
        color,
        amount: q(n),
    };
    let mut buckets = vec![mk(act, C, 2), mk(sp, G, 1)];
    buckets.sort_by(|a, b| a.key().cmp(&b.key()));
    g.state.rules.players[0].restricted_mana = buckets.clone();
    g.validate_state().unwrap();
    let after = all(&g);
    let mut exp = unres.clone();
    exp.entry(C).or_default().add(&q(2));
    exp.entry(G).or_default().add(&q(1));
    for (seen, old) in after.iter().zip(&before) {
        let row = &seen.view.players[0];
        let pairs: Vec<_> = row
            .restricted_mana
            .iter()
            .map(|u| (u.color, u.amount.clone()))
            .collect();
        let want_pairs: Vec<_> = buckets
            .iter()
            .map(|u| (u.color, u.amount.clone()))
            .collect();
        assert!(row.mana == unres && pairs == want_pairs && row.mana_total() == exp);
        assert!(
            row.restricted_mana
                .iter()
                .all(|u| !u.label.is_empty() && !u.short_label.is_empty())
        );
        assert_eq!(seen.view.players, after[0].view.players);
        let mut stripped = seen.view.clone();
        stripped.players[0].restricted_mana.clear();
        stripped.players[0].emptying_mana = old.view.players[0].emptying_mana.clone();
        let sc = seen.decision.as_ref().map(|d| &d.candidates);
        let oc = old.decision.as_ref().map(|d| &d.candidates);
        assert!(stripped == old.view && sc == oc);
    }
    let json = serde_json::to_value(&after[1].view.players[0]).unwrap();
    assert_eq!(json["restricted_mana"].as_array().unwrap().len(), 2);
}
