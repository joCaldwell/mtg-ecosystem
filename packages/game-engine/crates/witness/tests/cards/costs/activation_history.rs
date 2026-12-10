//! "Activate only if" conditions (turn history, shared names, delirium, formidable, limits) and mana-sacrifice reversal.
//! CR 102.2-3, 103.4, 111.2, 201.2, 205.2a, 208.1, 302.6, 400.7, 500, 601.2i, 602.5, 605.3a-b, 700.4, 734.1.
use super::*;
use mtg_core::{HistoryFact, ManaAbilityIdentity};
use mtg_witness::{check, exec, setup};

const IDOL: &str = record!("c232d974-9c65-4bce-b045-e5a7cc0c62e0");
const ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const PRIEST: &str = record!("c6064c08-e4e0-49f4-9f0b-55cdecf443af");
const ATLAS: &str = record!("cb923c4d-1d2e-4039-90bb-72d1981b9738");
const SCEPTRE: &str = record!("ce08aff3-efe6-4186-9557-274e00a7ca38");
const STALLION: &str = record!("0dc6a90e-c517-445e-9a93-29b3119fb4dc");
const PIT_IMP: &str = record!("3decbc45-3e79-455f-9d62-878ee31b458d");
const BEAR: &str = record!("2f6f49a4-f2ea-4147-a6d3-69cf875c302e");
const RAPACIOUS_DRAGON: &str = record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe");
const WILD_CANTOR: &str = record!("24472823-d33c-4d96-add1-233116f6f4f7");
const OVERSEER: &str = record!("c1f085ce-5b52-45b3-aef0-f77f36b3da36");

fn evidence(g: &Game) -> Option<Vec<u32>> {
    match &g.state.rules.stack.last()?.kind {
        StackKind::Activated {
            condition: Some(c), ..
        } => Some(
            c.observed
                .iter()
                .filter_map(|o| match o {
                    Observed::Value(v) => v.to_u32(),
                    _ => None,
                })
                .collect(),
        ),
        _ => None,
    }
}
fn forge(g: &Game, counts: &[u32]) -> Game {
    let mut f = g.fork();
    let StackKind::Activated { condition, .. } = &mut f.state.rules.stack.last_mut().unwrap().kind
    else {
        panic!("activated")
    };
    *condition = Some(ConditionEvidence {
        passed: true,
        observed: counts
            .iter()
            .map(|&n| Observed::Value(i64::from(n).into()))
            .collect(),
    });
    f
}
fn may(g: &Game, card: u32) -> bool {
    g.validate_activation(
        PlayerId(0),
        g.obj(card),
        ActivatedAbilityIdentity::Printed { index: 0 },
    )
    .is_ok()
}
fn held_history(g: &Game) -> Vec<mtg_core::HistoryRecord> {
    let (Frame::Mana { cast } | Frame::Payment { cast, .. }) = &g.state.rules.frame else {
        panic!("mana window")
    };
    cast.mana_activations
        .iter()
        .flat_map(|p| p.ledger.records.clone())
        .collect()
}

#[test]
fn activation_conditions_turn_history_shared_names_delirium_and_formidable() {
    // Idol of Oblivion: token creation count + forged evidence rejections.
    mtg_witness::lower_tiers(IDOL, Tiers::EXECUTES);
    let mut g = setup(
        &[IDOL, ALARM],
        "any; profile=r4-cost-witness; 0B Idol of Oblivion; 0H Raise the Alarm; 0B Plains; 0B Sol Ring; 1H Raise the Alarm; libs Forest*3",
    );
    assert!(!may(&g, 0));
    exec(
        &mut g,
        "chk can_act 0=n; play 1 pay=2,3 check; chk can_act 0=y",
    );
    assert_eq!(
        turn_history(&g, 0)
            .filter(|f| matches!(f, HistoryFact::CreatedToken {}))
            .count(),
        2
    );
    assert_eq!(
        turn_history(&g, 1)
            .filter(|f| matches!(f, HistoryFact::CreatedToken {}))
            .count(),
        0
    );
    exec(&mut g, "act 0; req; restore");
    assert_eq!(evidence(&g), Some(vec![2]));
    forge(&g, &[2]).validate_state().unwrap();
    for bad in [&[0u32][..], &[3], &[2, 2]] {
        assert!(forge(&g, bad).validate_state().is_err(), "{bad:?}");
    }
    exec(&mut g, "settle; chk hand 0=1");

    // Skirsdag High Priest: morbid reads any creature dying.
    let mut g = setup(
        &[PRIEST],
        "profile=r4-cost-witness; unstarted; 0B Skirsdag High Priest; 0B Grizzly Bears*2; 1B Grizzly Bears; 0H Lightning Bolt; 0B Mountain; empty",
    );
    assert!(!may(&g, 0));
    exec(&mut g, "play 4 t=3 pay=5 check; chk can_act 0=y; recover");
    assert!(may(&g, 0));

    // Endless Atlas + Sceptre of Eternal Glory: 3+ lands with shared name.
    let printed = |index| Candidate::ManaAbility {
        ability: ManaAbilityIdentity::Printed { index },
    };
    for (third, holds) in [("Island", false), ("Forest", true)] {
        let mut g = setup(
            &[ATLAS, SCEPTRE],
            &format!(
                "0B Endless Atlas; 0B Sceptre of Eternal Glory; 0B Forest*2; 0B {third}; 0B Sol Ring; libs Forest*3"
            ),
        );
        check(&g, if holds { "can_act 0=y" } else { "can_act 0=n" });
        let mut f = g.fork();
        exec(&mut f, "mana 1");
        assert_eq!(
            f.req().candidates,
            if holds {
                vec![printed(0), printed(1)]
            } else {
                vec![printed(0)]
            }
        );
        if holds {
            exec(&mut g, "act 0; pay 5");
            assert!(evidence(&g) == Some(vec![3]) && forge(&g, &[2]).validate_state().is_err());
            exec(&mut g, "restore; settle");
        }
    }

    // Stallion of Ashmouth (delirium 4 card types) and Dragon-Scarred Bear (formidable power >= 8).
    for (cards, board, holds, want, bad) in [
        (
            &[STALLION][..],
            "0B Stallion of Ashmouth; 0B Swamp; 0B Forest; 0G Forest; 0G Lightning Bolt; 0G Grizzly Bears; 1G Sol Ring; empty",
            false,
            4,
            &[3u32, 10][..],
        ),
        (
            &[STALLION],
            "0B Stallion of Ashmouth; 0B Swamp; 0B Forest; 0G Forest; 0G Lightning Bolt; 0G Grizzly Bears; 1G Sol Ring; 0G Sol Ring; empty",
            true,
            4,
            &[3, 10],
        ),
        (
            &[BEAR],
            "0B Dragon-Scarred Bear; 0B Forest*2; 0B Grizzly Bears*2; 1B Colossal Dreadmaw; empty",
            false,
            13,
            &[7],
        ),
        (
            &[BEAR],
            "0B Dragon-Scarred Bear; 0B Forest*2; 0B Grizzly Bears*2; 1B Colossal Dreadmaw; 0B Colossal Dreadmaw; empty",
            true,
            13,
            &[7],
        ),
    ] {
        let mut g = setup(cards, board);
        check(&g, if holds { "can_act 0=y" } else { "can_act 0=n" });
        if holds {
            exec(&mut g, "act 0; pay 1,2");
            assert_eq!(evidence(&g), Some(vec![want]));
            assert!(
                bad.iter()
                    .all(|&c| forge(&g, &[c]).validate_state().is_err())
            );
            exec(&mut g, "restore; settle");
        }
    }
}

#[test]
fn pit_imp_per_turn_activation_limit_validation_and_zone_reset() {
    let mut g = setup(
        &[PIT_IMP],
        "profile=r4-cost-witness; unstarted; 0B Pit Imp; 0B Swamp*4; 0H Unsummon; 0B Island; empty",
    );
    let imp = g.obj(0);
    exec(
        &mut g,
        "chk can_act 0=y; use 0 pay=1 check; chk can_act 0=y; use 0 pay=2 check; chk can_act 0=n; chk pt 0=2/1",
    );
    assert!(g.state.rules.activation_uses.len() == 2 && !may(&g, 0));
    let used = *g.state.rules.activation_uses.iter().next().unwrap();
    let mut f = g.fork();
    f.state
        .rules
        .activation_uses
        .insert(stack_costs::ActivationUse { nth: 2, ..used });
    assert!(f.validate_state().is_err());
    let mut f = g.fork();
    f.state.rules.activation_uses.retain(|k| k.nth != 0);
    assert!(f.validate_state().is_err());
    exec(&mut g, "play 5 t=0 pay=6 check");
    assert!(g.state.rules.activation_uses.is_empty());
    exec(&mut g, "cast 0; pay 3; settle; chk can_act 0=y");
    assert_ne!(g.obj(0), imp);
}

#[test]
fn mana_sacrifice_death_and_morbid_reverse_on_failed_payment() {
    // Wild Cantor: sacrifice death + pending Overseer trigger survive only on completed payment.
    for complete in [false, true] {
        let mut g = setup(
            &[WILD_CANTOR, OVERSEER],
            "any; profile=r4-cost-witness; unstarted; 0H Wild Cantor; 0B Forest; 0H Murder; 1B Grizzly Bears; 1B Overseer of the Damned; 0B Swamp; 0B Island; libs Island*4",
        );
        exec(
            &mut g,
            "cast 0; chk reason=0:ManaCostChoices; hyb G; pay 1; settle",
        );
        let (cantor, obs, hist, before, mana) = (
            g.obj(0),
            g.obj(4),
            g.state.rules.history.clone(),
            g.current(g.obj(0)).unwrap().clone(),
            g.state.rules.players[0].mana.clone(),
        );
        exec(
            &mut g,
            "cast 2; t 3; mana 0; req; chk reason=ManaColor; chk zone 0=G0",
        );
        let src = g.observe_seat(0).decision_context.unwrap().source.unwrap();
        assert_eq!(
            (src.kind, src.ability, src.text.as_ref()),
            (
                DecisionSourceKind::ManaAbility,
                Some(0),
                "Sacrifice this creature: Add one mana of any color."
            )
        );
        exec(&mut g, "recover; col B; req");
        assert_eq!(
            g.state
                .rules
                .pending_triggers
                .iter()
                .filter(|t| t.source == Some(obs))
                .count(),
            1
        );
        assert!(matches!(
            held_history(&g).as_slice(),
            [m, s] if matches!(&m.fact, HistoryFact::Moved { appearance, .. } if appearance.object == Some(cantor))
                && matches!(&s.fact, HistoryFact::Sacrificed { appearance } if appearance.object == Some(cantor))
        ));
        exec(
            &mut g,
            if complete {
                "recover; pay 5,6; settle"
            } else {
                "recover; pay -; settle"
            },
        );
        if complete {
            check(&g, "zone 0=G0; tok 1=1");
        } else {
            assert!(
                g.current(cantor).unwrap() == &before
                    && g.state.rules.players[0].mana == mana
                    && g.state.rules.history == hist
            );
            assert!(g.state.rules.pending_triggers.is_empty() && g.state.rules.tokens.is_empty());
        }
    }

    // Animated Treasure sacrificed for failed Murder does not enable morbid; earlier death does.
    let creature_died = |g: &Game, seat: u8| {
        turn_history(g, seat.into()).any(|f| matches!(f, HistoryFact::Moved { to: Some(Zone::Graveyard { .. }), appearance, .. } if appearance.characteristics.has_type(CardKind::Creature)))
    };
    for earlier in [false, true] {
        mtg_witness::lower_tiers(PRIEST, Tiers::EXECUTES);
        let mut g = setup(
            &[RAPACIOUS_DRAGON, PRIEST],
            "any; profile=r4-cost-witness; 0H Rapacious Dragon; 0B Skirsdag High Priest; 0H Murder; 1B Grizzly Bears; 0H Lightning Bolt; 1B Grizzly Bears; 0B Mountain*6; empty",
        );
        exec(&mut g, "play 0 pay=6..=10 prio; settle");
        if earlier {
            exec(&mut g, "play 4 t=5 pay=11 check");
        }
        let treasure = g.obj(g.state.rules.tokens.keys().next().unwrap().0);
        let c = &mut std::sync::Arc::make_mut(&mut g.state.rules.tokens)
            .get_mut(&treasure.card)
            .unwrap()
            .definition
            .characteristics;
        (c.kind, c.additional_types, c.power, c.toughness) = (
            CardKind::Creature,
            vec![CardKind::Artifact],
            Some(1.into()),
            Some(1.into()),
        );
        g.state
            .rules
            .objects
            .get_mut(&treasure.card)
            .unwrap()
            .attack_ready = true;
        assert_eq!(may(&g, 1), earlier);
        let target = g.obj(3);
        Driver::cast(&mut g, CardId(2));
        Driver::pick_object(&mut g, target);
        exec(&mut g, "mana T0");
        let d = g.req();
        g.reply(
            &d,
            d.pick_one(&Candidate::Color { color: Color::B }).unwrap(),
        );
        g.req();
        assert!(creature_died(&g, 0));
        let undo = held_history(&g);
        assert!(
            undo.len() == 2
                && undo[0].player == PlayerId(0)
                && matches!(undo[1].fact, HistoryFact::Sacrificed { .. })
        );
        Driver::answer(
            &mut g,
            u64::MAX,
            Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: true,
                },
            },
        );
        exec(
            &mut g,
            "req; chk reason=Priority; chk stack=0; chk zone T0=B",
        );
        assert!(!creature_died(&g, 0) && creature_died(&g, 1) == earlier && may(&g, 1) == earlier);
    }
}
