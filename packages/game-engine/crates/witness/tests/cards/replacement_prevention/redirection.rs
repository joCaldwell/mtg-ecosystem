//! Damage redirection: simultaneous shields, deathtouch/lifelink, prevention ordering, equipment
//! incarnation detachment, damageable type filter, and painland rider with forged snapshot refusal.
//! CR 120.3, 614.9, 615.7, 616.1-2.
use super::*;
use mtg_contracts::kir::{StaticEffect, StaticRule, Tiers};
use mtg_witness::{check, exec, record, setup};

const PARIAH: &str = record!("2c5c8250-1860-42a1-a335-071f54830d37");
const PARIAHS_SHIELD: &str = record!("f2103ab8-a183-4db8-98dd-4146217b5125");
const ARCHANGEL: &str = record!("3a105959-dfce-4202-b37f-ae635dfcb30b");
const DEFEND: &str = record!("1dd64972-5713-4c25-b7a5-a35a56886ef4");
const COURSER: &str = record!("2f5bf099-2e01-4e1c-9ebf-0ce0ac66939e");
const FLICKER: &str = record!("ad0070db-6454-41cb-861f-8f5b8fc2a3b8");

fn attack_to_main2(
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
    }
    panic!("combat did not finish");
}

fn pick_static(g: &mut Game, d: &Decision<Rules>, card: u32) {
    let src = g.obj(card);
    let c = d.candidates.iter().find(|c| matches!(c, Candidate::Replacement { choice: ReplacementOption::Damage { effect: EffectKey::StaticAbility { source, .. }, .. } } if *source == src)).unwrap().clone();
    g.reply(d, d.pick_one(&c).unwrap());
}

fn reject_forged_rider(g: &Game, field: &str, value: serde_json::Value) {
    let mut snap: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    let grp = &mut snap["state"]["frame"]["batch"]["occurrences"][0]["group"];
    let slot = if field == "original_recipient" {
        &mut grp["entries"][0][field]
    } else {
        &mut grp["applications"][0][field]
    };
    assert!(!slot.is_null());
    *slot = value;
    snap["state_sha256"] = mtg_contracts::digest(&snap["state"]).unwrap().into();
    assert!(Game::restore(g.prepared.as_ref().clone(), &snap.to_string()).is_err());
}

/// CR 120.3, 614.9, 615.7, 616.1-2: simultaneous redirects group before budget shields (with &
/// without Dictate), and redirection preserves deathtouch & lifelink (or yields to a host shield).
#[test]
fn redirection_simultaneous_shields_deathtouch_and_lifelink() {
    for shield_ll in [false, true] {
        let mut g = setup(
            &[PARIAH, COURSER, SHIELDMATES_BLESSING],
            "any; 0H Pariah; 0B Plains*3; 1B Colossal Dreadmaw; 1B Vampire Nighthawk; 1B Centaur Courser; 1H Shieldmate's Blessing; 1B Plains; libs Forest*6",
        );
        let host = g.obj(4);
        exec(
            &mut g,
            "play 0 t=4 pay=1,2,3 check; to_main 1; play 7 t=4 pay=8 check",
        );
        let n = attack_to_main2(&mut g, &[(5, 0), (6, 0)], |g, d| {
            let grp = g.pending_damage().unwrap();
            assert!(
                d.player == PlayerId(1) && d.candidates.len() == 2 && grp.applications.len() == 2
            );
            assert!(
                grp.applications
                    .iter()
                    .all(|a| a.recipient_after.is_some() && a.prevented == Quantity::zero())
            );
            d.candidates.iter().position(|c| matches!(c, Candidate::Replacement { choice: ReplacementOption::Damage { damage, .. } }
                if (grp.entries[damage.0 as usize].source.object.card == CardId(5)) == shield_ll)).unwrap()
        });
        assert_eq!(n, 1);
        check(
            &g,
            if shield_ll {
                "life 1=40; life 0=40; zone 4=B"
            } else {
                "life 1=42; life 0=40; zone 4=G1"
            },
        );
        let hit = g
            .trace()
            .occurrences()
            .filter_map(|r| r.actual.damage.as_ref())
            .flat_map(|s| &s.hits)
            .find(|h| h.recipient == DamageRecipient::Permanent { object: host })
            .unwrap();
        assert_eq!(hit.amount, 2.into());
    }

    for ll_first in [true, false] {
        let mut g = setup(
            &[PARIAH, COURSER, SHIELDMATES_BLESSING, DICTATE],
            "any; 0H Pariah; 0B Plains*3; 1B Colossal Dreadmaw; 1B Vampire Nighthawk; 1B Centaur Courser; 1H Shieldmate's Blessing; 1B Plains; 1B Dictate of the Twin Gods; libs Forest*6",
        );
        exec(
            &mut g,
            "play 0 t=4 pay=1,2,3 check; to_main 1; play 7 t=4 pay=8 check",
        );
        let n = attack_to_main2(&mut g, &[(5, 0), (6, 0)], |g, d| {
            let grp = g.pending_damage().unwrap();
            let done = grp.applications.len();
            let redir = done < 2;
            assert_eq!(d.player, if redir { PlayerId(0) } else { PlayerId(1) });
            if done == 2 {
                assert_eq!(d.candidates.len(), 4);
                assert!(grp.entries.iter().all(|h| d.candidates.iter().any(|c| matches!(c, Candidate::Replacement { choice: ReplacementOption::Damage { effect: EffectKey::Resolved { .. }, damage } } if *damage == h.id))));
            }
            let card = CardId(match done {
                0 => 5,
                1 => 6,
                2 => {
                    if ll_first {
                        5
                    } else {
                        6
                    }
                }
                3 if ll_first => 6,
                _ => panic!(),
            });
            d.candidates.iter().position(|c| match c {
                Candidate::Replacement { choice: ReplacementOption::Damage { effect, damage } } => {
                    let ok = if redir { matches!(effect, EffectKey::StaticAbility { source, .. } if source.card == CardId(0)) } else { matches!(effect, EffectKey::Resolved { .. }) };
                    ok && grp.entries[damage.0 as usize].source.object.card == card
                }
                _ => false,
            }).unwrap()
        });
        assert_eq!(n, if ll_first { 4 } else { 3 });
        check(
            &g,
            if ll_first {
                "life 1=40; life 0=40; zone 4=B"
            } else {
                "life 1=44; life 0=40; zone 4=G1"
            },
        );
    }

    let mut g = setup(
        &[ARCHANGEL],
        "1B Empyrial Archangel; 0B Vampire Nighthawk; libs Forest*6",
    );
    attack_to_main2(&mut g, &[(1, 1)], |_, d| panic!("{d:?}"));
    check(&g, "zone 0=G1; life 0=42; life 1=40");

    let mut g = setup(
        &[PARIAH, SHIELDMATES_BLESSING],
        "0H Pariah; 0B Plains*4; 0B Colossal Dreadmaw; 1B Vampire Nighthawk; 0H Shieldmate's Blessing; libs Forest*6",
    );
    exec(
        &mut g,
        "play 0 t=5 pay=1,2,3 check; to_main 1; pass 3; play 7 t=5 pay=4 check",
    );
    attack_to_main2(&mut g, &[(6, 0)], |_, d| panic!("{d:?}"));
    check(&g, "dmg 5=0; life 1=40");
}

/// CR 614.9, 615.12, 616.1: redirect vs prevention (and Baloth unpreventable), Pariah's Shield
/// flicker detachment, damageable type check (Jace vs Sol Ring), and painland rider + forgeries.
#[test]
fn redirection_ordering_equipment_incarnation_type_filter_and_painland_rider() {
    for (unprev, redir_first) in [(false, false), (false, true), (true, true)] {
        let mut g = setup(
            &[PARIAH, DEFEND, FRENZIED_BALOTH],
            &format!(
                "0H Pariah; 0B Plains*3; 0B Forest; 0H Defend the Hearth; 0B Colossal Dreadmaw; 1B Vampire Nighthawk; 1B {}; 0B Forest; libs Forest*6",
                if unprev { "Frenzied Baloth" } else { "Forest" }
            ),
        );
        exec(
            &mut g,
            "play 0 t=6 pay=1,2,3 check; to_main 1; pass 3; play 5 pay=4,9 check",
        );
        let n = attack_to_main2(&mut g, &[(7, 0)], |g, d| {
            assert!(d.player == PlayerId(0) && d.candidates.len() == 2);
            let aura = g.obj(0);
            d.candidates.iter().position(|c| matches!(c, Candidate::Replacement { choice: ReplacementOption::Damage { effect: EffectKey::StaticAbility { source, .. }, .. } } if *source == aura) == redir_first).unwrap()
        });
        assert_eq!(n, usize::from(!unprev));
        check(
            &g,
            if redir_first {
                "zone 6=G0; life 0=40; life 1=42"
            } else {
                "zone 6=B; life 0=40; life 1=40"
            },
        );
    }

    let mut g = setup(
        &[PARIAHS_SHIELD, FLICKER],
        "any; 0B Pariah's Shield; 0B Colossal Dreadmaw; 0B Plains*3; 0H Lightning Bolt*3; 0B Mountain*3; 0H Ghostly Flicker; 0B Island*3; libs Forest*6",
    );
    let old = g.obj(1);
    exec(&mut g, "play 5 t=p0 pay=8 check");
    check(&g, "life 0=37");
    exec(&mut g, "use 0 t=1 pay=2,3,4 check; play 6 t=p0 pay=9 check");
    check(&g, "dmg 1=3; life 0=37");
    exec(
        &mut g,
        "cast 11; t 1,12; pay 13,14,12; settle; play 7 t=p0 pay=10 check",
    );
    assert_ne!(g.obj(1), old);
    check(&g, "zone 1=B; life 0=34");

    let redir = mtg_witness::lower_tiers(ARCHANGEL, Tiers::EXECUTES)
        .static_abilities
        .into_iter()
        .find(|a| {
            matches!(
                a.effect,
                StaticEffect::Rule {
                    rule: StaticRule::RedirectDamage { .. },
                    ..
                }
            )
        })
        .unwrap();
    for (name, ok) in [("Jace Beleren", true), ("Sol Ring", false)] {
        let mut cat = mtg_witness::catalog(&[super::super::planeswalker::JACE]);
        let def = cat.definitions.iter_mut().find(|d| d.name == name).unwrap();
        def.static_abilities.push(redir.clone());
        def.capabilities = def.requirements();
        def.source_labels = None;
        let mut g = Board::from_catalog(cat, "redirect-type")
            .battlefield(1, name)
            .battlefield(0, "Grizzly Bears")
            .libraries("Forest", 6)
            .start();
        attack_to_main2(&mut g, &[(1, 1)], |_, d| panic!("{d:?}"));
        check(
            &g,
            &format!(
                "life 1={}; dmg 0=0{}",
                if ok { 40 } else { 38 },
                if ok { "; ctr 0:loyalty=1" } else { "" }
            ),
        );
    }

    for redirect in [false, true] {
        let mut g = setup(
            &[PARIAH, URZAS_ARMOR, DICTATE, SHIELDMATES_BLESSING],
            "0H Pariah; 0B Yavimaya Coast; 1B Colossal Dreadmaw; 0B Urza's Armor; 1B Dictate of the Twin Gods; 0H Shieldmate's Blessing; 0B Plains*4; 1B Dictate of the Twin Gods; libs Forest*6",
        );
        exec(
            &mut g,
            "play 0 t=2 pay=6,7,8 check; play 5 t=2 pay=9 check; mana 1",
        );
        let land = g.obj(1);
        let d = g.req();
        g.reply(
            &d,
            d.pick_one(&Candidate::ManaAbility {
                ability: ManaAbilityIdentity::Printed { index: 1 },
            })
            .unwrap(),
        );
        exec(&mut g, "col U");
        let orig = g.req();
        assert!(orig.player == PlayerId(0) && orig.candidates.len() == 4);
        g.checked_recoverable();
        pick_static(&mut g, &orig, if redirect { 0 } else { 3 });
        if redirect {
            let m1 = g.req();
            assert!(m1.player == PlayerId(1) && m1.candidates.len() == 3);
            g.checked_recoverable();
            let [e] = g.pending_damage().unwrap().entries.as_slice() else {
                panic!()
            };
            assert!(
                e.source.object == land
                    && e.original_recipient
                        == DamageRecipient::Player {
                            player: PlayerId(0)
                        }
                    && e.recipient == DamageRecipient::Permanent { object: g.obj(2) }
            );
            reject_forged_rider(
                &g,
                "original_recipient",
                serde_json::to_value(DamageRecipient::Player {
                    player: PlayerId(1),
                })
                .unwrap(),
            );
            reject_forged_rider(
                &g,
                "recipient_after",
                serde_json::to_value(DamageRecipient::Permanent { object: land }).unwrap(),
            );
            reject_forged_rider(&g, "prevented", serde_json::json!("1"));
            pick_static(&mut g, &m1, 4);
            let m2 = g.req();
            pick_static(&mut g, &m2, 10);
        }
        assert_eq!(g.req().reason, Reason::Priority);
        check(
            &g,
            &format!("life 0=40; dmg 2={}; tap 1=y", usize::from(redirect)),
        );
        let hit = g
            .trace()
            .occurrences()
            .filter_map(|r| r.actual.damage.as_ref())
            .flat_map(|s| &s.hits)
            .find(|h| h.source.object == land);
        assert_eq!(hit.is_some(), redirect);
        if let Some(h) = hit {
            assert!(
                h.recipient == DamageRecipient::Permanent { object: g.obj(2) }
                    && h.amount == 1.into()
            );
        }
        assert_eq!(
            g.trace()
                .occurrences()
                .filter(|r| r
                    .actual
                    .mana
                    .as_ref()
                    .and_then(|m| m.production.as_ref())
                    .is_some_and(|m| m.source == land))
                .count(),
            1
        );
        g.checked_recoverable();
    }
}
