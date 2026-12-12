//! Player activation bans (Grand Abolisher static, Abeyance EOT): priority offers, validation,
//! payment sources, planner, published view, and expiration.
//! CR 101.2, 109.2, 305.6, 514.2, 602.5, 603.2, 605.1a/3a, 606.3, 611.2c.
use mtg_contracts::kir::{ActivationBan, Atom, PlayerAction, Pred};
use mtg_core::mana_advice::plan_for;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const GRAND_ABOLISHER: &str = record!("c749f23c-40c0-4159-b84c-a70cbb062c14");
const ABEYANCE: &str = record!("6300de53-6e71-4f0e-87e1-b0acd25c59a8");
const INDATHA_CRYSTAL: &str = record!("3617c4ec-dc70-4fa8-94f3-fbc48abcaeea");
const GREED: &str = record!("1ff62220-be95-4901-b8d8-812b9a1a1b0a");
const LIQUIMETAL_COATING: &str = record!("f4bdc551-c2eb-4a34-a3e3-b4a017c925af");
const DREGSCAPE_ZOMBIE: &str = record!("be9d1346-4416-4ade-ae84-7a4121e0bd12");

fn published(g: &Game, viewer: u8, name: &str, ctrl: u8) -> Vec<Option<ActivationBan>> {
    let mut out: Vec<_> = g
        .observe_seat(viewer)
        .view
        .objects
        .iter()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && o.controller == PlayerId(ctrl)
                && o.names
                    .as_ref()
                    .is_some_and(|ns| ns.iter().any(|n| n == name))
        })
        .map(|o| o.activation_ban)
        .collect();
    out.sort();
    out
}

fn restrictions(g: &Game) -> Vec<Vec<PlayerAction>> {
    g.observe_seat(0)
        .view
        .players
        .iter()
        .map(|p| p.restrictions.clone())
        .collect()
}

fn planned(g: &Game, seat: u8, generic: u64) -> Option<Vec<String>> {
    let o = g.observe_seat(seat);
    let cost = ManaCost {
        generic: Quantity::from_u64(generic),
        colored: vec![],
    };
    let mut names: Vec<_> = plan_for(&g.prepared.catalog, &o.view, &cost, None)?
        .iter()
        .map(|s| {
            o.view
                .objects
                .iter()
                .find(|x| x.handle == s.source)
                .and_then(|x| x.names.as_ref()?.first().cloned())
                .unwrap()
        })
        .collect();
    names.sort();
    Some(names)
}

fn payment_sources(d: &Decision<Rules>) -> Vec<ObjectId> {
    let Shape::Pay {
        step: PayStep::Produce { sources, .. },
        ..
    } = &d.shape
    else {
        panic!()
    };
    let mut out: Vec<_> = sources
        .iter()
        .filter_map(|s| match &d.candidates[s.candidate as usize] {
            Candidate::Action {
                action: Action::ActivateMana { object },
            } => Some(*object),
            _ => None,
        })
        .collect();
    out.sort();
    out
}

fn at(g: &mut Game, holder: u8, owner: u8, step: TurnStep) {
    g.pass_until(|game, d| {
        d.reason == Reason::Priority
            && d.player == PlayerId(holder)
            && game.state.rules.turn_owner == PlayerId(owner)
            && game.state.rules.turn.step == step
            && game.state.rules.stack.is_empty()
    });
    assert_restorable(g);
    assert_recoverable_pending(g);
}

/// CR 109.2, 305.6, 514.2, 602.5, 603.2, 605.3a, 606.3: Grand Abolisher (coated land, resolution
/// payment, planner, published bans, removal) and Abeyance (non-mana across zones until EOT).
#[test]
fn grand_abolisher_and_abeyance_activation_bans() {
    let of = |kind| Pred(vec![Atom::Type { kind }]);
    let abol_rules = vec![
        PlayerAction::Cast {
            spells: Pred(vec![]),
        },
        PlayerAction::Activate {
            abilities: ActivationBan::All,
            sources: Some(Pred(vec![Atom::AnyOf {
                alternatives: vec![
                    of(CardKind::Artifact),
                    of(CardKind::Creature),
                    of(CardKind::Enchantment),
                ],
            }])),
        },
    ];
    let p0 = ActivatedAbilityIdentity::Printed { index: 0 };

    let mut g = setup(
        &[GRAND_ABOLISHER, LIQUIMETAL_COATING, GREED, INDATHA_CRYSTAL],
        "any; 0B Grand Abolisher; 0B Sol Ring; 0B Liquimetal Coating; 0H Murder; 0B Swamp*3; \
         1B Sol Ring; 1B Llanowar Elves; 1B Greed; 1B Kamahl, Pit Fighter; 1B Forest*2; 1B Swamp; 1H Indatha Crystal; libs Island*8",
    );
    let [ring, elves, greed, kamahl, coated, forest, swamp, crystal] =
        [7, 8, 9, 10, 11, 12, 13, 14].map(|i| g.obj(i));
    check(&g, "can_mana 1=y; can_act 2=y");
    exec(&mut g, "use 2 t=11 check");
    check(&g, "has_type 11=Artifact");
    assert_eq!(
        restrictions(&g),
        [vec![], abol_rules.clone(), abol_rules.clone(), abol_rules]
    );

    exec(&mut g, "pass");
    check(
        &g,
        "can_mana 7=n; can_mana 8=n; can_mana 11=n; can_act 9=n; can_act 10=n; can_mana 12=y; can_mana 13=y; can_act 14=y",
    );
    assert!(
        [ring, elves, coated]
            .iter()
            .all(|&s| g.validate_mana_activation(PlayerId(1), s).is_err())
    );
    assert!(
        g.validate_activation(PlayerId(1), greed, p0).is_err()
            && g.validate_activation(PlayerId(1), kamahl, p0).is_err()
    );
    assert!(
        g.validate_mana_activation(PlayerId(1), forest).is_ok()
            && g.validate_activation(PlayerId(1), crystal, p0).is_ok()
    );
    for v in [0, 1] {
        assert_eq!(published(&g, v, "Sol Ring", 1), [Some(ActivationBan::All)]);
        assert_eq!(
            (
                published(&g, v, "Sol Ring", 0),
                published(&g, v, "Grand Abolisher", 0)
            ),
            (vec![None], vec![None])
        );
        assert_eq!(
            published(&g, v, "Forest", 1),
            [None, Some(ActivationBan::All)]
        );
    }
    assert_eq!(
        (planned(&g, 1, 2), planned(&g, 1, 3)),
        (Some(vec!["Forest".into(), "Swamp".into()]), None)
    );

    exec(&mut g, "act 14");
    let mut lands = vec![forest, swamp];
    lands.sort();
    assert_eq!(payment_sources(&g.req()), lands);
    exec(
        &mut g,
        "restore; pay 12,13; settle; play 3 t=0 pay=4,5,6 check",
    );
    assert!(
        restrictions(&g).iter().all(Vec::is_empty) && published(&g, 1, "Sol Ring", 1) == [None]
    );
    exec(&mut g, "pass");
    check(
        &g,
        "zone 14=G1; zone 0=G0; can_mana 7=y; can_mana 8=y; can_mana 11=y; can_act 10=y",
    );

    // Wooden Sphere resolution payment under Grand Abolisher offers only uncoated Forest.
    let mut g = setup(
        &[GRAND_ABOLISHER],
        "0B Grand Abolisher; 0H Grizzly Bears; 0B Forest*2; 1B Wooden Sphere; 1B Sol Ring; 1B Llanowar Elves; 1B Forest; libs Island*8",
    );
    let forest = g.obj(7);
    exec(&mut g, "play 1 pay=2,3 prio; choice");
    assert!(g.req().player == PlayerId(1) && g.req().reason == Reason::OptionalEffect);
    exec(&mut g, "flag accept");
    assert!(
        payment_sources(&g.req()) == [forest] && planned(&g, 1, 1) == Some(vec!["Forest".into()])
    );
    exec(&mut g, "restore; pay 7; settle");
    check(&g, "life 1=41");

    // Abeyance: non-mana ban across battlefield, loyalty, hand cycling, GY unearth; expires at P2 upkeep.
    const ABEYANCE_BAN: PlayerAction = PlayerAction::Activate {
        abilities: ActivationBan::NonMana,
        sources: None,
    };
    for abey in [false, true] {
        let mut g = setup(
            &[
                ABEYANCE,
                super::planeswalker::JACE,
                INDATHA_CRYSTAL,
                DREGSCAPE_ZOMBIE,
            ],
            "any; 0H Abeyance; 0B Plains*2; 1B Jace Beleren; 1H Indatha Crystal; 1G Dregscape Zombie; \
             1B Kamahl, Pit Fighter; 1B Sol Ring; 1B Llanowar Elves; 1B Swamp; 1B Forest; 2B Kamahl, Pit Fighter; libs Island*8",
        );
        let banned = [3, 4, 5, 6].map(|i| g.obj(i));
        at(&mut g, 0, 1, TurnStep::Upkeep);
        if abey {
            exec(&mut g, "play 0 t=p1 pay=1,2 check");
        }
        at(&mut g, 1, 1, TurnStep::PrecombatMain);
        let rs = restrictions(&g);
        assert!(
            rs[1].contains(&ABEYANCE_BAN) == abey
                && rs[0].is_empty()
                && rs[2].is_empty()
                && rs[3].is_empty()
        );
        for name in ["Kamahl, Pit Fighter", "Sol Ring", "Forest"] {
            assert_eq!(
                published(&g, 2, name, 1),
                [abey.then_some(ActivationBan::NonMana)]
            );
        }
        assert_eq!(published(&g, 2, "Kamahl, Pit Fighter", 2), [None]);
        let y = if abey { "n" } else { "y" };
        check(
            &g,
            &format!(
                "can_act 3={y}; can_act 4={y}; can_act 5={y}; can_act 6={y}; can_mana 7=y; can_mana 8=y; can_mana 9=y; can_mana 10=y"
            ),
        );
        assert!(
            banned
                .iter()
                .all(|&s| g.validate_activation(PlayerId(1), s, p0).is_err() == abey)
        );
        let plan = planned(&g, 1, 5).unwrap();
        assert!(plan.iter().any(|n| n == "Sol Ring") && plan.iter().any(|n| n == "Llanowar Elves"));
        if abey {
            exec(&mut g, "mana 8; req; restore");
            check(&g, "mana 1=G:1");
            exec(&mut g, "pass");
            check(&g, "can_act 11=y");
            at(&mut g, 1, 2, TurnStep::Upkeep);
            assert!(
                restrictions(&g).iter().all(Vec::is_empty)
                    && published(&g, 1, "Sol Ring", 1) == [None]
            );
            check(&g, "can_act 6=y; can_act 4=y");
        }
    }
}
