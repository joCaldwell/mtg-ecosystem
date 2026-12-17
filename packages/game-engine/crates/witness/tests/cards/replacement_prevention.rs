//! Damage prevention & replacement: static/resolved prevention, CR 615.5 follow-ups, CR 615.7
//! shields, CR 615.12 unpreventable damage, and CR 616.1 affected-recipient ordering.
//! CR 115.4, 120.3c/4b/8, 514.2, 609.7a, 614.1a/5, 615.1/5/7/10/12, 616.1e-f, 702.16e.
use mtg_contracts::kir::{Node, Verb};
use mtg_core::HistoryFact;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

mod redirection;

const FOG_BANK: &str = record!("3a2bb47d-228d-499e-a34b-9e10d99e9b2c");
const FOG: &str = record!("27e9db49-7af7-4bef-ad4c-bf5dfb92030d");
const FRENZIED_BALOTH: &str = record!("6a4ef075-9254-4d36-9572-622833fae54e");
const DICTATE: &str = record!("3d960d33-623a-4415-ae00-f8cffbc15f5a");
const URZAS_ARMOR: &str = record!("e5fa232a-c8f2-4532-88bf-60d1223181b0");
const SHIELDMATES_BLESSING: &str = record!("4ed55e9c-84ea-42a3-a32f-469da56b3eb5");
const GUARD_GOMAZOA: &str = record!("7c565975-aebc-4599-ac32-5594c718e2cb");
const VODALIAN_ZOMBIE: &str = record!("58e4f299-bb32-4727-8498-a364166adc38");
const CHANT_OF_VITU_GHAZI: &str = record!("e245a736-5f65-4159-8e39-e279e1f8794f");
const TEST_OF_FAITH: &str = record!("3397aa3d-bf73-4ca3-a806-059361603079");
const STORMWILD_CAPRIDOR: &str = record!("2e83e8c8-adc4-4e33-9f8b-966b7231a6c9");

/// Attack with `(card, defender)` pairs to Main 2, answering replacements via `choose`; counts them.
pub(super) fn attack_to_main2(
    g: &mut Game,
    attacks: &[(u32, u8)],
    mut choose: impl FnMut(&Game, &Decision<Rules>) -> usize,
) -> usize {
    let mut choices = 0;
    for _ in 0..80 {
        let d = g.req();
        let ans = match &d.reason {
            Reason::Attackers => d.attack(
                attacks
                    .iter()
                    .map(|&(a, p)| (g.obj(a), PlayerId(p)))
                    .collect(),
            ),
            Reason::Blockers => d.block(vec![]),
            Reason::Replacement { .. } => {
                choices += 1;
                g.validate_state().unwrap();
                assert_recoverable_pending(g);
                g.checked_recoverable();
                d.select(d.candidates[choose(g, &d)].clone())
            }
            Reason::Priority if g.state.rules.turn.step == TurnStep::PostcombatMain => {
                g.checked_recoverable();
                return choices;
            }
            Reason::Priority => default_answer(&d),
            r => panic!("combat {r:?}"),
        };
        g.reply(&d, ans);
        if matches!(d.reason, Reason::Replacement { .. }) {
            g.checked_recoverable();
        }
    }
    panic!("combat did not finish");
}

/// CR 514.2, 615.1/5/12, 702.16e: Fog Bank vs Guard Gomazoa, Frenzied Baloth bypassing Fog Bank
/// and Vodalian Zombie protection, follow-ups reading the damage prevented, and Fog preventing all
/// combat damage until cleanup.
#[test]
fn static_resolved_and_unpreventable_combat_prevention() {
    run_cases(&[
        (
            "Fog Bank prevents to/by; Guard Gomazoa prevents to only",
            &[FOG_BANK, GUARD_GOMAZOA],
            "0B Grizzly Bears*2; 1B Fog Bank; 1B Guard Gomazoa; libs Forest*6",
            "atk 0->1,1->1; blk 2->0,3->1; to Main2",
            "dmg 0=0; dmg 2=0; dmg 3=0; dmg 1=1; life 1=40",
        ),
        (
            "Frenzied Baloth bypasses Fog Bank",
            &[FRENZIED_BALOTH, FOG_BANK],
            "0B Frenzied Baloth; 0B Grizzly Bears; 1B Fog Bank; libs Forest*6",
            "atk 0->1,1->1; blk 2->1; to Main2",
            "zone 2=G1; life 1=37",
        ),
        (
            "Vodalian Zombie protection prevents green Bears without Baloth",
            &[VODALIAN_ZOMBIE],
            "0B Grizzly Bears; 1B Vodalian Zombie; libs Forest*6",
            "atk 0->1; blk 1->0; to Main2",
            "dmg 1=0; zone 0=G0",
        ),
        (
            "Frenzied Baloth bypasses Vodalian Zombie protection",
            &[FRENZIED_BALOTH, VODALIAN_ZOMBIE],
            "0B Grizzly Bears; 1B Vodalian Zombie; 0B Frenzied Baloth; libs Forest*6",
            "atk 0->1; blk 1->0; to Main2",
            "zone 1=G1; zone 0=G0",
        ),
        (
            "Chant of Vitu-Ghazi gains the life its shield prevented",
            &[CHANT_OF_VITU_GHAZI],
            "0H Chant of Vitu-Ghazi; 0B Plains*8; 0B Grizzly Bears; libs Forest*6",
            "play 0 pay=1,2,3,4,5,6,7,8 check; atk 9->1; blk -; to Main2",
            "life 1=40; life 0=42",
        ),
        (
            "Stormwild Capridor's static counters itself",
            &[STORMWILD_CAPRIDOR],
            "0B Stormwild Capridor; 1H Lightning Bolt; 1B Mountain; libs Forest*6",
            "pass; play 1 t=0 pay=2 check",
            "ctr 0:+1/+1=3; dmg 0=0; zone 0=B",
        ),
    ]);

    let mut g = setup(
        &[TEST_OF_FAITH],
        "0H Test of Faith; 0B Plains*2; 0B Grizzly Bears; 1B Grizzly Bears; libs Forest*6",
    );
    exec(&mut g, "play 0 t=3 pay=1,2 check");
    assert!(matches!(g.observe_seat(1).view.effects.as_slice(),
        [VisibleEffect::PreventDamage { after: Some(body), .. }]
            if matches!(body.as_ref(), Node::Do(Verb::PutCounters { .. }))));
    exec(&mut g, "atk 3->1; blk 4->3; to Main2");
    check(&g, "ctr 3:+1/+1=2; dmg 3=0; zone 4=G1");
    g.checked_recoverable();

    let mut g = setup(
        &[FOG],
        "0H Fog; 0B Forest; 0B Grizzly Bears*2; libs Forest*6",
    );
    exec(&mut g, "play 0 pay=1 check");
    g.actual_journal = Some(Box::default());
    exec(&mut g, "atk 2->1,3->1; blk -; to Main2");
    check(&g, "life 1=40");
    assert!(
        g.actual_journal
            .take()
            .unwrap()
            .actuals
            .iter()
            .all(|m| m.facet(FacetKind::Damage).is_none())
    );
    assert!(!turn_history(&g, 1).any(|f| matches!(f, HistoryFact::Damaged { combat: true, .. })));
    assert_eq!(g.state.rules.effects.len(), 1);
    exec(&mut g, "next_turn; recover");
    assert!(g.state.rules.effects.is_empty());
}

/// CR 115.4, 615.7, 616.1e-f: Shieldmate's Blessing depletes across simultaneous combat events
/// (on player with label checks, and on Jace Beleren); Dictate + Urza's Armor ordered by affected player.
#[test]
fn prevention_shields_and_affected_player_replacement_ordering() {
    for first in [0u32, 1] {
        let mut g = setup(
            &[SHIELDMATES_BLESSING],
            "0H Shieldmate's Blessing; 0B Plains; 0B Grizzly Bears*2; libs Forest*6",
        );
        exec(&mut g, "play 0 t=p1 pay=1 check");
        check(&g, "zone 0=G0");
        let n = attack_to_main2(&mut g, &[(2, 1), (3, 1)], |g, d| {
            assert!(d.player == PlayerId(1) && d.candidates.len() == 2);
            let lbls = crate::checked_decision_labels(g, d)
                .decision_context
                .unwrap()
                .candidates;
            let hits: Vec<_> = lbls.iter().map(|l| l.hit.as_ref().unwrap()).collect();
            assert_eq!(hits[0].effect, hits[1].effect);
            assert_ne!(hits[0].damage, hits[1].damage);
            assert_ne!(hits[0].damage_source.current, hits[1].damage_source.current);
            for (i, hit) in hits.iter().enumerate() {
                assert_eq!(hit.source_ordinal, Some(i as u32 + 1));
                assert!(hit.effect_source.current.is_none() && hit.label.is_some());
                assert_eq!(
                    (&hit.amount_before, &hit.amount_after),
                    (&Quantity::from(2), &Quantity::zero())
                );
            }
            let chosen = g.handle_for(d.player, g.obj(2 + first)).unwrap();
            hits.iter()
                .position(|hit| hit.damage_source.current.as_ref() == Some(&chosen))
                .unwrap()
        });
        assert!(n == 1 && g.state.rules.effects.is_empty());
        check(&g, "life 1=39");
    }

    let mut g = setup(
        &[SHIELDMATES_BLESSING, super::planeswalker::JACE],
        "0H Shieldmate's Blessing; 0B Plains; 0B Grizzly Bears*2; 1B Jace Beleren; libs Forest*6",
    );
    let jace = g.obj(4);
    exec(&mut g, "play 0 t=4 pay=1 check");
    let [eff] = g.state.rules.effects.as_slice() else {
        panic!()
    };
    assert!(
        matches!(&eff.kind, ResolvedEffectKind::PreventDamage { to: Some(to), remaining: Some(r), .. } if *to == [TargetEntity::Object { object: jace }] && *r == 3.into())
    );
    exec(&mut g, "to Attackers");
    let d = g.req();
    let tgt = d.index(&Candidate::Object { object: jace }).unwrap();
    g.reply(
        &d,
        Answer::Pick {
            picks: vec![vec![tgt], vec![tgt]],
        },
    );
    exec(&mut g, "blk -; choice");
    let d = g.req();
    assert!(d.player == PlayerId(1) && d.candidates.len() == 2);
    g.checked_recoverable();
    g.reply(&d, d.select(d.candidates[0].clone()));
    exec(&mut g, "to Main2; recover");
    assert!(g.state.rules.effects.is_empty());
    check(&g, "ctr 4:loyalty=2; life 1=40");

    // CR 608.2h: Ballista is gone before the shield and Armor compete.
    let mut g = setup(
        &[
            super::entry_x::WALKING_BALLISTA,
            SHIELDMATES_BLESSING,
            URZAS_ARMOR,
        ],
        "any; 0H Walking Ballista; 0B Island*2; 0H Shieldmate's Blessing; 0B Plains; 1B Urza's Armor; libs Forest*9",
    );
    exec(
        &mut g,
        "cast 0; x 1; pay 1,2; settle_stack; play 3 t=p1 pay=4 check; act 0.1; t p1; to_choice",
    );
    let d = g.req();
    let context = crate::checked_decision_labels(&g, &d)
        .decision_context
        .unwrap();
    let hit = context.candidates[0].hit.as_ref().unwrap();
    assert!(hit.damage_source.current.is_none());
    assert_eq!(
        hit.last_known_name.as_ref(),
        Some(&g.definition(CardId(0)).unwrap().name)
    );

    for (dbl_first, lost) in [(true, 3), (false, 2)] {
        let mut g = setup(
            &[DICTATE, URZAS_ARMOR],
            "0B Grizzly Bears; 0B Dictate of the Twin Gods; 1B Urza's Armor; libs Forest*6",
        );
        let (bears, dict, armor) = (g.obj(0), g.obj(1), g.obj(2));
        g.actual_journal = Some(Box::default());
        let n = attack_to_main2(&mut g, &[(0, 1)], |g, d| {
            assert!(d.player == PlayerId(1) && d.candidates.len() == 2);
            let lbls = crate::checked_decision_labels(g, d)
                .decision_context
                .unwrap()
                .candidates;
            for (cand, lbl) in d.candidates.iter().zip(lbls) {
                let Candidate::Replacement {
                    choice:
                        ReplacementOption::Damage {
                            effect: EffectKey::StaticAbility { source, .. },
                            ..
                        },
                } = cand
                else {
                    panic!()
                };
                assert!(*source == dict || *source == armor);
                assert_eq!(
                    lbl.source.unwrap().object,
                    Some(g.handle_for(PlayerId(1), *source).unwrap())
                );
            }
            d.candidates.iter().position(|c| matches!(c, Candidate::Replacement { choice: ReplacementOption::Damage { effect: EffectKey::StaticAbility { source, .. }, .. } } if (*source == dict) == dbl_first)).unwrap()
        });
        assert_eq!(n, 1);
        check(&g, &format!("life 1={}", 40 - lost));
        let j = g.actual_journal.take().unwrap();
        let hits: Vec<_> = j
            .actuals
            .iter()
            .filter_map(|m| m.facet(FacetKind::Damage))
            .collect();
        let [
            Facet::Damage {
                kind,
                hit,
                assigned,
                replacements,
                ..
            },
        ] = hits.as_slice()
        else {
            panic!()
        };
        assert!(
            *kind == DamageKind::Combat
                && hit.source.object == bears
                && hit.amount == lost.into()
                && *assigned == 2.into()
        );
        let srcs: Vec<_> = replacements
            .iter()
            .map(|e| match e {
                EffectKey::StaticAbility { source, .. } => *source,
                _ => panic!(),
            })
            .collect();
        assert_eq!(
            srcs,
            if dbl_first {
                [dict, armor]
            } else {
                [armor, dict]
            }
        );
    }
}
