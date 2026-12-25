use super::*;

fn game() -> Game {
    let mut cat = FixtureCatalog::Match.get().clone();
    let cfg = ScenarioConfig::damage_life();
    for (card, amt) in [(0, 1), (14, 3)] {
        let oid = &cfg.cards[card].oracle_id;
        let defs = &mut cat.definitions;
        let def = defs.iter_mut().find(|d| d.oracle_id == *oid).unwrap();
        Driver::add_damage_activation(def, q(amt));
    }
    Game::new(witness_scenario(cat, cfg))
}
fn prep_hit(g: &mut Game, source: u32, rcpt: DamageRecipient) {
    let src = g.obj(source);
    let index = (g.definition(src.card).unwrap().activated.len() - 1) as u32;
    Driver::prepare_damage_activation(g, src, ActivatedAbilityIdentity::Printed { index }, rcpt);
}
fn member(g: &mut Game) -> &mut PreparedDamage {
    let Frame::SettleBatch { batch } = &mut g.state.rules.frame else {
        panic!()
    };
    &mut batch.damage_mut().unwrap().entries[0]
}

#[test]
fn damage_and_life_events_preserve_facts_and_reject_invalid_mutations_atomically() {
    let init = game();
    let mut g = init.fork();
    let target = g.obj(15);
    prep_hit(&mut g, 0, DamageRecipient::Permanent { object: target });
    let dmg = g.pending_damage().unwrap().entries[0].clone();
    let r = g.commit_prepared_damage().unwrap();
    assert_eq!(
        r.before.damage_sources.as_slice(),
        std::slice::from_ref(&dmg.source)
    );
    let objs = &r.before.objects;
    let before = objs.iter().find(|f| f.object == target).unwrap();
    let DamageSettlement { hits, results, .. } = r.result(&[]).unwrap().damage.as_ref().unwrap();
    let want = ActualDamage {
        id: dmg.id,
        source: dmg.source,
        controller: dmg.controller,
        recipient: dmg.recipient,
        amount: dmg.amount,
        excess: q(0),
    };
    assert!(before.marked_damage == q(0) && hits == &[want] && results.len() == 1);
    assert!(results[0].recipient == dmg.recipient && results[0].previous == q(0));
    assert!(results[0].current == q(1) && g.current(target).unwrap().marked_damage == q(1));
    assert_eq!(g.life(1), q(40));

    let mut g = init.fork();
    prep_hit(&mut g, 0, DamageRecipient::Player { player: p(1) });
    let muts: [fn(&mut PreparedDamage); 10] = [
        |d| d.amount = q(0),
        |d| d.amount = q(-1),
        |d| d.source.tapped = !d.source.tapped,
        |d| d.source.controller = p(1),
        |d| d.source.owner = p(2),
        |d| d.source.object.incarnation = 99,
        |d| d.controller = p(4),
        |d| d.source.zone = hand(0),
        |d| d.source.default_controller = p(1),
        |d| d.source.object.card = c(999),
    ];
    for m in muts {
        let mut br = g.fork();
        m(member(&mut br));
        assert_commit_err(&mut br, |g| g.commit_prepared_damage());
    }
    for rcpt in [
        DamageRecipient::Player { player: p(4) },
        DamageRecipient::Permanent { object: g.obj(1) },
        DamageRecipient::Permanent {
            object: oid(15, 99),
        },
    ] {
        let mut br = g.fork();
        member(&mut br).recipient = rcpt;
        assert_commit_err(&mut br, |g| g.commit_prepared_damage());
    }
    assert!(restore(&g, &g.snapshot().unwrap()).is_ok());
    let mut forged = g.fork();
    member(&mut forged).source.characteristics.power = Some(q(100));
    assert!(restore(&g, &forged.snapshot().unwrap()).is_err());

    let mut life_g = init;
    for (seat, amt) in [(0, 0), (0, -1), (4, 0), (4, -1), (4, 1)] {
        let gain = ProposedEvent::GainLife {
            player: p(seat),
            amount: q(amt),
        };
        assert_commit_err(&mut life_g, |g| {
            g.commit_batch(BatchCause::Fixture, leaf(gain))
        });
        if !(seat == 4 && amt == 1) {
            let lose = ProposedEvent::LoseLife {
                player: p(seat),
                amount: q(amt),
            };
            assert_commit_err(&mut life_g, |g| {
                g.commit_batch(BatchCause::Fixture, leaf(lose))
            });
        }
    }
}

#[test]
fn ordered_life_events_measure_zero_then_recover_before_state_based_actions() {
    let cat = FixtureCatalog::Match.get().clone();
    let mut g = Game::new(witness_scenario(cat, ScenarioConfig::damage_life_low()));
    let occs = vec![
        ProposedEvent::LoseLife {
            player: p(0),
            amount: q(4),
        },
        ProposedEvent::GainLife {
            player: p(0),
            amount: q(4),
        },
    ];
    let r = commit_ord(&mut g, BatchCause::Fixture, occs);
    let l0 = r.result(&[0]).unwrap().life.as_ref().unwrap();
    let l1 = r.result(&[1]).unwrap().life.as_ref().unwrap();
    assert!(r.occurrences[1].before.players[0].life == q(0) && l0.current == q(0));
    assert!(l1.previous == q(0) && l1.current == q(4));
    assert!(g.life(0) == q(4) && g.is_live(p(0)));
}
