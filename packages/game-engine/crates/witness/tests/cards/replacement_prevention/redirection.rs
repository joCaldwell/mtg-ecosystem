//! Damage redirection: simultaneous shields, deathtouch/lifelink, prevention ordering, and equipment
//! incarnation detachment. CR 120.3, 614.9, 615.7, 616.1-2.
use super::*;
use mtg_witness::{check, exec, record, setup};

const PARIAH: &str = record!("2c5c8250-1860-42a1-a335-071f54830d37");
const PARIAHS_SHIELD: &str = record!("f2103ab8-a183-4db8-98dd-4146217b5125");
const DEFEND: &str = record!("1dd64972-5713-4c25-b7a5-a35a56886ef4");
const COURSER: &str = record!("2f5bf099-2e01-4e1c-9ebf-0ce0ac66939e");
const FLICKER: &str = record!("ad0070db-6454-41cb-861f-8f5b8fc2a3b8");

/// CR 120.3, 614.9, 615.7, 616.1-2: simultaneous redirects group before budget shields and preserve
/// deathtouch/lifelink; redirect vs prevention ordering (and unpreventable); equipment flicker detachment.
#[test]
fn redirection_shields_ordering_and_equipment_detachment() {
    for shield_ll in [false, true] {
        let mut g = setup(
            &[PARIAH, COURSER, SHIELDMATES_BLESSING],
            "any; 0H Pariah; 0B Plains*3; 1B Colossal Dreadmaw; 1B Vampire Nighthawk; 1B Centaur Courser; 1H Shieldmate's Blessing; 1B Plains; libs Forest*6",
        );
        exec(
            &mut g,
            "play 0 t=4 pay=1,2,3 check; to_main 1; play 7 t=4 pay=8 check",
        );
        let n = attack_to_main2(&mut g, &[(5, 0), (6, 0)], |g, d| {
            let grp = g.pending_damage().unwrap();
            assert!(d.player == PlayerId(1) && d.candidates.len() == 2);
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
    }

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
            let aura = g.obj(0);
            d.candidates.iter().position(|c| matches!(c, Candidate::Replacement { choice: ReplacementOption::Damage { effect: EffectKey::StaticAbility { ability }, .. } } if ability.source.object() == Some(aura)) == redir_first).unwrap()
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
    exec(
        &mut g,
        "play 5 t=p0 pay=8 check; chk life 0=37; use 0 t=1 pay=2,3,4 check; play 6 t=p0 pay=9 check; chk dmg 1=3; chk life 0=37; cast 11; t 1,12; pay 13,14,12; settle; play 7 t=p0 pay=10 check",
    );
    assert_ne!(g.obj(1), old);
    check(&g, "zone 1=B; life 0=34");
}
