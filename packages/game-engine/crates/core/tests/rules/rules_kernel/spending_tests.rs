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
        br.reply(&d, spend_pay(&d, sp.clone()));
        br.req();
        assert!(br.mana(p(0), B) == Some(q(rb)) && br.mana(p(0), G) == Some(q(rg)));
        assert_restorable(&br);
        assert_replay_eq(&br);
        let saw = |e: &OccurrenceResult| {
            e.actual
                .mana
                .as_ref()
                .is_some_and(|m| m.spending.by_color() == sp)
        };
        assert!(br.trace().occurrences().any(saw));
    }
    assert!(g.mana(p(0), B) == Some(q(4)) && g.mana(p(0), G) == Some(q(5)));
    let d = g.req();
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
        reject_resp(&mut g, p(0), spend_pay(&d, sp));
        assert_eq!(g.replay_journal(), j);
    }
    reject_resp(&mut g, p(1), spend_pay(&d, sel(2, 4)));
    reject_resp(&mut g, p(0), finish_pay(true));
    let own = obs(&g, 0);
    let dec = own.decision.unwrap();
    assert!(matches!(dec.reason, Reason::SpendMana { .. }) && own.view.priority.is_none());
    assert!(matches!(
        &dec.shape,
        Shape::Pay { pool, cost, .. } if pool.available() == sel(4, 5) && cost.generic == q(3)
    ));
    for seat in [1, 2, 3] {
        let other = obs(&g, seat);
        assert!(other.decision.is_none() && other.view.priority.is_none());
    }
    verify_resumable_receipt(&mut g, dec.id, spend_pay(&d, sel(2, 4)), false);
}

#[test]
fn mana_with_a_rule_is_public_and_says_what_it_is_for() {
    let mut g = game();
    let act = ManaSpendPermit::Activation {
        source: Default::default(),
        battlefield: false,
    };
    let art = mtg_contracts::kir::Pred(vec![mtg_contracts::kir::Atom::Type {
        kind: CardKind::Artifact,
    }]);
    let sp = ManaSpendPermit::Spell { filter: art };
    for (permit, color, n) in [(act, C, 2), (sp, G, 1)] {
        let rule = Some(ManaUnitRule::new(vec![permit], None).into());
        let kind = ManaKind {
            rule,
            ..ManaKind::plain(color)
        };
        g.state.rules.players[0].mana.add(kind, &q(n));
    }
    g.validate_state().unwrap();
    let pool = g.state.rules.players[0].mana.clone();
    let seen: Vec<_> = (0..4).map(|s| obs(&g, s).view.players).collect();
    for players in &seen {
        assert_eq!(*players, seen[0]);
        assert_eq!(players[0].mana_total(), pool.by_color());
        let ruled: Vec<_> = players[0]
            .mana
            .iter()
            .filter_map(|m| m.rule.as_ref())
            .collect();
        assert_eq!(ruled.len(), 2);
        assert!((ruled.iter()).all(|r| !r.label.is_empty() && !r.short_label.is_empty()));
    }
}

/// CR 106.4, 601.2h, 734.1: of two kinds of red, a payment nobody asks about
/// takes the one lost soonest, and undoing gives back the kind that was taken.
#[test]
fn a_payment_takes_the_mana_lost_soonest() {
    let kept = ManaKind {
        until: ManaUntil::Turn,
        ..ManaKind::plain(R)
    };
    let mut pool = colors(&[(R, 1)]);
    pool.add(kept.clone(), &q(1));
    let left = pool.pick(|kind| kind.color == R, &q(1)).unwrap();
    assert_eq!(left, colors(&[(R, 1)]));
    assert_eq!(pool.without(&left).unwrap().amount(&kept), q(1));
}
