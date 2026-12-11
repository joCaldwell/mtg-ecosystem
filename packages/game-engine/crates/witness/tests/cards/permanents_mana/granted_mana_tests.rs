//! Static-granted mana abilities: Lantern, Gemhide Sliver, Abundant Growth, Humility timestamps,
//! and departed grantors. CR 106.7, 109.5, 113.7a/10a, 302.6, 303.4, 605.3a, 613.1f/7, 800.4a.
use super::*;
use mtg_contracts::kir::{Change, GrantedAbility, StaticEffect};
use mtg_core::{GrantedAbilityId, ManaAbilityIdentity};
use mtg_witness::{check, exec, record, setup};

const LANTERN: &str = record!("539f5396-d99a-417d-a84c-dff7930b5900");
const GEMHIDE: &str = record!("2c09ca09-8e62-4fe3-9b3d-61573dd2ffbc");
const GROWTH: &str = record!("947a2665-2f4d-4193-8768-118f85334549");
const CRYPTOLITH_RITE: &str = record!("043f869d-b11c-4c0d-9591-2bf0df7bde55");
const HUMILITY: &str = record!("ed7bdb3e-5c51-4547-9266-76a791e0b2b0");

fn grant_of(g: &Game, grantor: u32) -> GrantedAbilityId<ObjectId, mtg_core::EffectKey> {
    let (s, c) = g
        .definition(CardId(grantor))
        .unwrap()
        .static_abilities
        .iter()
        .enumerate()
        .find_map(|(s, a)| match &a.effect {
            StaticEffect::Continuous { changes, .. } => changes
                .iter()
                .position(|c| matches!(c, Change::GrantAbility { .. }))
                .map(|c| (s as u32, c as u32)),
            _ => None,
        })
        .unwrap();
    GrantedAbilityId::Static {
        grantor: g.obj(grantor),
        static_ability: s,
        change: c,
    }
}

fn granted(g: &Game, grantor: u32) -> Candidate<Rules> {
    Candidate::ManaAbility {
        ability: ManaAbilityIdentity::Granted {
            grant: grant_of(g, grantor),
        },
    }
}

fn any_color() -> Vec<Candidate<Rules>> {
    [Color::W, Color::U, Color::B, Color::R, Color::G]
        .map(|color| Candidate::Color { color })
        .to_vec()
}

fn pick(g: &mut Game, expected: &[Candidate<Rules>], choice: Candidate<Rules>) {
    let d = g.req();
    assert!(d.player == PlayerId(0) && d.candidates == expected);
    g.reply(&d, d.pick_one(&choice).unwrap());
}

/// CR 106.7, 109.5, 113.7a/10a, 302.6, 303.4, 605.3a, 613.7, 800.4a: Chromatic Lantern, Gemhide
/// Sliver, Abundant Growth, Humility vs Cryptolith Rite timestamps, and departed grantor activation.
#[test]
fn static_granted_mana_abilities_timestamps_and_departed_grantor() {
    // Chromatic Lantern: own lands only (not opponent's Island or Lantern itself).
    let mut g = setup(
        &[LANTERN],
        "any; 0B Chromatic Lantern; 0B Forest; 1B Island; 0H Storm Crow; 0B Forest",
    );
    assert_eq!(
        g.granted_mana_abilities(g.obj(1))
            .into_iter()
            .map(|(k, _)| k)
            .collect::<Vec<_>>(),
        [grant_of(&g, 0)]
    );
    assert!(
        g.granted_mana_abilities(g.obj(2)).is_empty()
            && g.granted_mana_abilities(g.obj(0)).is_empty()
    );
    check(&g, "mana_abils 2=U; mana_abils 1=G,W,U,B,R");
    exec(&mut g, "cast 3");
    for (land, col) in [(1, Color::U), (4, Color::B)] {
        exec(&mut g, &format!("mana {land}"));
        let l = granted(&g, 0);
        pick(
            &mut g,
            &[
                Candidate::ManaAbility {
                    ability: ManaAbilityIdentity::Intrinsic { color: Color::G },
                },
                l.clone(),
            ],
            l,
        );
        pick(&mut g, &any_color(), Candidate::Color { color: col });
        check(&g, &format!("tap {land}=y"));
        g.req();
    }
    check(&g, "mana 0=U:1,B:1");
    exec(&mut g, "finish_undo");
    check(&g, "mana 0=-; stack=1");
    exec(&mut g, "settle");
    check(&g, "zone 3=B");

    // Gemhide Sliver: both Slivers get 2 published grants; summoning-sick can't tap; activating opponent's grant taps self for own pool.
    let mut g = setup(&[GEMHIDE], "any; 0B Gemhide Sliver; 1B Gemhide Sliver");
    let (mine, theirs) = (g.obj(0), g.obj(1));
    assert_eq!(
        (
            g.granted_mana_abilities(mine).len(),
            g.granted_mana_abilities(theirs).len()
        ),
        (2, 2)
    );
    let hs: Vec<_> = [mine, theirs]
        .map(|o| {
            g.visible_object(PlayerId(0), g.current(o).unwrap())
                .unwrap()
                .unwrap()
                .handle
        })
        .to_vec();
    for o in g
        .observe_seat(0)
        .view
        .objects
        .iter()
        .filter(|o| o.zone == Zone::Battlefield)
    {
        let grantors: Vec<_> = o
            .granted_abilities
            .iter()
            .filter_map(|a| a.id.grantor())
            .collect();
        assert_eq!(grantors, hs.iter().collect::<Vec<_>>());
        // Each Sliver shows its printed static line; each grant names it.
        let line = format!("Granted by Gemhide Sliver: {}", o.statics[0].text);
        assert_eq!(o.statics.len(), 1);
        for a in &o.granted_abilities {
            assert_eq!(a.text.as_deref(), Some(line.as_str()));
            assert_eq!(
                a.ability,
                GrantedAbility::Mana(g.granted_mana_abilities(mine)[0].1.clone())
            );
            assert_eq!(
                a.id.clone().map_handles(|_| (), |_| ()),
                grant_of(&g, 0).map_handles(|_| (), |_| ())
            );
        }
    }
    let mut sick = g.fork();
    sick.state
        .rules
        .objects
        .get_mut(&CardId(0))
        .unwrap()
        .attack_ready = false;
    check(&sick, "can_mana 0=n");
    exec(&mut g, "mana 0");
    let (a, b) = (granted(&g, 0), granted(&g, 1));
    pick(&mut g, &[a, b.clone()], b);
    pick(&mut g, &any_color(), Candidate::Color { color: Color::R });
    exec(&mut g, "req; recover");
    check(&g, "mana 0=R:1; mana 1=-; tap 0=y; tap 1=n");

    // Abundant Growth: ETB draw + grants only to enchanted Plains.
    let mut g = setup(
        &[GROWTH],
        "any; 0H Abundant Growth; 0B Forest; 0B Plains; 0B Mountain",
    );
    exec(&mut g, "play 0 t=2 pay=1 check");
    check(&g, "hand 0=1; attach 0=2");
    assert!(
        g.granted_mana_abilities(g.obj(2)).len() == 1
            && g.granted_mana_abilities(g.obj(3)).is_empty()
    );
    exec(&mut g, "mana 2");
    let gr = granted(&g, 0);
    pick(
        &mut g,
        &[
            Candidate::ManaAbility {
                ability: ManaAbilityIdentity::Intrinsic { color: Color::W },
            },
            gr.clone(),
        ],
        gr,
    );
    pick(&mut g, &any_color(), Candidate::Color { color: Color::G });
    exec(&mut g, "req; recover");
    check(&g, "mana 0=G:1");

    // Humility vs Cryptolith Rite timestamp order (both internal and published grants).
    for (first, later, land, pay, want) in [
        ("Cryptolith Rite", "Humility", "Plains", "3,4,5,6", 0),
        ("Humility", "Cryptolith Rite", "Forest", "3,4", 1),
    ] {
        let mut g = setup(
            &[CRYPTOLITH_RITE, HUMILITY],
            &format!("any; 0B {first}; 0B Grizzly Bears; 0H {later}; 0B {land}*4"),
        );
        exec(&mut g, &format!("play 2 pay={pay} check"));
        check(&g, "pt 1=1/1");
        let bears = g.obj(1);
        let h = g
            .visible_object(PlayerId(0), g.current(bears).unwrap())
            .unwrap()
            .unwrap()
            .handle;
        let pub_n = g
            .observe_seat(0)
            .view
            .objects
            .iter()
            .find(|o| o.handle == h)
            .map_or(0, |o| o.granted_abilities.len());
        assert_eq!((g.granted_mana_abilities(bears).len(), pub_n), (want, want));
    }

    // Departed grantor: seat 1 concedes during color choice; activation still adds {G}.
    let mut g = setup(
        &[CRYPTOLITH_RITE],
        "any; 1>0B Cryptolith Rite; 0B Grizzly Bears",
    );
    let rite = g.obj(0);
    exec(&mut g, "mana 1");
    assert_eq!(g.req().candidates, any_color());
    exec(&mut g, "concede 1");
    pick(&mut g, &any_color(), Candidate::Color { color: Color::G });
    exec(&mut g, "req; recover");
    assert!(g.current(rite).is_err());
    check(&g, "live 1=n; mana 0=G:1; tap 1=y");
}
