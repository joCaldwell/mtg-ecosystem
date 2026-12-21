//! Mana base sources: pain, could-produce, Signet nested payment, life cost, damaging reversal,
//! and restricted mana (Castle Garenbrig IR + Omen Hawker nested Signet payment).
//! CR 106.1a/6/7, 118.3, 119.4, 120.3a, 601.2g-h, 605.3a-b, 734.1.
use super::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const CASTLE_GARENBRIG: &str = record!("de75e5dd-8a52-406c-b55c-96d686885500");
const OMEN_HAWKER: &str = record!("215fd0b4-5817-4335-a0ed-1694e44bde41");
const STANDING_STONES: &str = record!("2cc8c24f-cca8-462c-a5ad-1f8662e69a8a");

fn pick(g: &mut Game, expected: &[Candidate<Rules>], choice: Candidate<Rules>) {
    let d = g.req();
    assert_eq!(d.candidates, expected);
    g.reply(&d, d.pick_one(&choice).unwrap());
}

fn colors(list: &[Color]) -> Vec<Candidate<Rules>> {
    list.iter()
        .map(|&color| Candidate::Color { color })
        .collect()
}

/// CR 106.1a/6/7, 118.3, 119.4, 120.3a, 605.3a, 734.1: Talisman pain/colorless, Lotus/Orchard/Pool
/// color choices, Signet nested payment, Confluence life cost, damaging reversal, Castle Garenbrig
/// IR, and Omen Hawker restricted Signet payment.
#[test]
fn mana_base_sources_reversals_and_restricted_mana() {
    run_cases(&[
        (
            "Izzet Signet nested Forest payment",
            &[],
            "0B Izzet Signet; 0B Forest",
            "mana 0; mana 1; finish_undo; req",
            "mana 0=U:1,R:1; tap 0=y; tap 1=y",
        ),
        (
            "Mana Confluence unpayable at 0 life",
            &[],
            "life 0=0; 0B Mana Confluence",
            "",
            "can_mana 0=n",
        ),
        (
            "Reversal undoes plain Forest",
            &[],
            "life 0=20; 0H Colossal Dreadmaw; 0B Forest",
            "cast 0; mana 1; finish_undo; req",
            "stack=0; zone 0=H0; tap 1=n; mana 0=-; life 0=20",
        ),
        // Talisman of Creativity: option 0 adds {C}; option 1 deals 1 damage
        // for {U} or {R}; a payment chooses both up front (`mana N.option=output`).
        (
            "Talisman damaging colour in one answer",
            &[],
            "life 0=20; 0H Colossal Dreadmaw; 0B Talisman of Creativity",
            "cast 0; mana 1.1=1; req",
            "mana 0=R:1; life 0=19; tap 1=y",
        ),
        (
            "Talisman colourless",
            &[],
            "life 0=20; 0H Colossal Dreadmaw; 0B Talisman of Creativity",
            "cast 0; mana 1.0; req",
            "mana 0=C:1; life 0=20; tap 1=y",
        ),
        // CR 734.1: Cancel reverses the Forest alone; the painland's damaging
        // activation is kept whole.
        (
            "Cancel keeps the painland whole",
            &[],
            "life 0=20; 0H Colossal Dreadmaw; 0B Forest; 0B Yavimaya Coast",
            "cast 0; mana 1; mana 2.1=0; cancel; req; restore",
            "stack=0; zone 0=H0; tap 1=n; tap 2=y; mana 0=G:1; life 0=19",
        ),
        (
            "Cancel reverses a nested Signet payment",
            &[],
            "0H Colossal Dreadmaw; 0B Izzet Signet; 0B Forest",
            "cast 0; mana 1.0=0; mana 2; finish; cancel; req",
            "stack=0; zone 0=H0; tap 1=n; tap 2=n; mana 0=-",
        ),
        // The Forest's mana paid Standing Stones, which paid life and stays.
        (
            "Cancel keeps the Forest feeding a kept ability",
            &[STANDING_STONES],
            "life 0=20; 0H Colossal Dreadmaw; 0B Forest; 0B Standing Stones",
            "cast 0; mana 2.0=4; mana 1; finish; cancel; req",
            "stack=0; zone 0=H0; tap 1=y; tap 2=y; mana 0=G:1; life 0=19",
        ),
    ]);

    // Gilded Lotus (5 -> 3), Exotic Orchard cycle ([B,R,G]), Reflecting Pool ([U,G,C]), Mana Confluence (5, -1 life).
    for (board, offered, chosen, expect) in [
        (
            "0B Gilded Lotus",
            &[Color::W, Color::U, Color::B, Color::R, Color::G][..],
            Color::G,
            "mana 0=G:3",
        ),
        (
            "0B Exotic Orchard; 0B Forest; 1B Mountain; 1B Swamp; 1B Exotic Orchard",
            &[Color::B, Color::R, Color::G],
            Color::G,
            "mana 0=G:1",
        ),
        (
            "0B Reflecting Pool; 0B Yavimaya Coast; 0B Island; 1B Mountain",
            &[Color::U, Color::G, Color::C],
            Color::C,
            "mana 0=C:1",
        ),
        (
            "life 0=20; 0B Mana Confluence",
            &[Color::W, Color::U, Color::B, Color::R, Color::G],
            Color::W,
            "mana 0=W:1; life 0=19",
        ),
    ] {
        let mut g = setup(&[], board);
        exec(&mut g, "mana 0");
        pick(&mut g, &colors(offered), Candidate::Color { color: chosen });
        exec(&mut g, "req; restore");
        check(&g, expect);
    }

    // Castle Garenbrig IR restriction.
    let def = mtg_witness::lower(CASTLE_GARENBRIG);
    let creature = || {
        kir::Pred(vec![kir::Atom::Type {
            kind: CardKind::Creature,
        }])
    };
    let [plain, six] = def.mana_abilities.as_slice() else {
        panic!()
    };
    assert_eq!(plain.spend_restriction, None);
    assert_eq!(
        six.spend_restriction,
        Some(ManaUnitRule::new(
            vec![
                ManaSpendPermit::Spell { filter: creature() },
                ManaSpendPermit::Activation {
                    source: creature(),
                    battlefield: true
                }
            ],
            None
        ))
    );

    // Omen Hawker pays Signet leaving restricted {U}.
    let mut g = setup(&[OMEN_HAWKER], "any; 0B Omen Hawker; 0B Izzet Signet");
    exec(&mut g, "mana 0; mana 1");
    let d = g.req();
    g.reply(
        &d,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    let d = g.req();
    let Shape::Pay {
        pool,
        step: PayStep::Spend { .. },
        ..
    } = &d.shape
    else {
        panic!()
    };
    let (bucket, unit) = pool
        .restricted
        .iter()
        .enumerate()
        .find(|(_, u)| u.color == Color::C)
        .unwrap();
    g.reply(
        &d,
        Answer::Pay {
            pay: PayAnswer::SpendRestricted {
                unrestricted: BTreeMap::new(),
                restricted: vec![RestrictedSpend {
                    bucket: bucket as u32,
                    amount: unit.amount.clone(),
                }],
            },
        },
    );
    exec(&mut g, "req; restore");
    check(&g, "mana 0=U:1,R:1");
    assert!(
        g.state.rules.players[0].restricted_mana.len() == 1
            && g.state.rules.players[0].restricted_mana[0].color == Color::U
    );
}

/// CR 205.4g, 707.2: both the artifact and the creature copy keep snow.
#[test]
fn snow_permanents() {
    let heart = record!("21d700e8-0255-418e-96a0-6fe05b3f836d");
    let frostfang = record!("b99ada26-9a61-4175-9fb8-15a106960220");
    let g = mtg_witness::run(
        &[heart, frostfang, crate::permanent_copies::CLONE],
        "0H Coldsteel Heart; 1B Ohran Frostfang; 0H Clone; 0B Grizzly Bears; 0B Island*6; libs Forest*6",
        "play 0 pay=4,5 prio; choice; col G; settle; play 2 pay=6..=9 prio; choice; pickc 1; settle; \
         atk 3->1; to Blockers; chk has_kw 3=deathtouch; blk -; to CombatDamage; settle_stack",
        "tap 0=y; hand 0=1",
    );
    for game in [&g, &restore_snapshot(&g, &g.snapshot().unwrap())] {
        let snow = |id| game.characteristics(game.obj(id)).unwrap().snow;
        assert!(snow(0) && snow(2) && !snow(3));
    }
}
