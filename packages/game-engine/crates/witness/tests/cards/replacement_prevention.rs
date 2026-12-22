//! Damage prevention & replacement: static/resolved prevention, CR 615.5 follow-ups, CR 615.7
//! shields, CR 615.12 unpreventable damage, and CR 616.1 affected-recipient ordering.
//! CR 115.4, 120.3c/4b/8, 514.2, 609.7a, 614.1a/5, 615.1/5/7/10/12, 616.1e-f, 702.16e.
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
/// and protection, prevention follow-ups, and Fog expiry.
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
            "Frenzied Baloth bypasses Fog Bank and Vodalian Zombie protection",
            &[FRENZIED_BALOTH, FOG_BANK, VODALIAN_ZOMBIE],
            "0B Frenzied Baloth; 0B Grizzly Bears*2; 1B Fog Bank; 1B Vodalian Zombie; libs Forest*6",
            "atk 0->1,1->1,2->1; blk 3->1,4->2; to Main2",
            "zone 3=G1; zone 4=G1; zone 2=G0; life 1=37",
        ),
        (
            "Chant of Vitu-Ghazi gains the life its shield prevented",
            &[CHANT_OF_VITU_GHAZI],
            "0H Chant of Vitu-Ghazi; 0B Plains*8; 0B Grizzly Bears; libs Forest*6",
            "play 0 pay=1..=8 check; atk 9->1; blk -; to Main2",
            "life 1=40; life 0=42",
        ),
        (
            "Stormwild Capridor and Test of Faith convert prevented damage to counters",
            &[STORMWILD_CAPRIDOR, TEST_OF_FAITH],
            "0B Stormwild Capridor; 0H Test of Faith; 0B Plains*2; 0B Grizzly Bears; 1B Grizzly Bears; 1H Lightning Bolt; 1B Mountain; libs Forest*6",
            "play 1 t=4 pay=2,3 check; pass; play 6 t=0 pay=7 check; atk 4->1; blk 5->4; to Main2",
            "ctr 0:+1/+1=3; dmg 0=0; ctr 4:+1/+1=2; dmg 4=0; zone 5=G1",
        ),
        (
            "Fog prevents all combat damage until cleanup",
            &[FOG],
            "0H Fog; 0B Forest; 0B Grizzly Bears*2; 1B Grizzly Bears; libs Forest*6",
            "play 0 pay=1 check; atk 2->1,3->1; blk -; to Main2; chk life 1=40; next_turn; atk 4->0; blk -; to Main2; recover",
            "life 1=40; life 0=38",
        ),
    ]);
}

/// CR 115.4, 615.7, 616.1e-f: Shieldmate's Blessing depletes across simultaneous combat events;
/// Dictate + Urza's Armor ordered by affected player.
#[test]
fn prevention_shields_and_affected_player_replacement_ordering() {
    let mut g = setup(
        &[SHIELDMATES_BLESSING],
        "0H Shieldmate's Blessing; 0B Plains; 0B Grizzly Bears*2; libs Forest*6",
    );
    exec(&mut g, "play 0 t=p1 pay=1 check");
    let n = attack_to_main2(&mut g, &[(2, 1), (3, 1)], |_, d| {
        assert!(d.player == PlayerId(1) && d.candidates.len() == 2);
        0
    });
    assert!(n == 1 && g.state.rules.effects.is_empty());
    check(&g, "life 1=39");

    for (dbl_first, lost) in [(true, 3), (false, 2)] {
        let mut g = setup(
            &[DICTATE, URZAS_ARMOR],
            "0B Grizzly Bears; 0B Dictate of the Twin Gods; 1B Urza's Armor; libs Forest*6",
        );
        let dict = g.obj(1);
        let n = attack_to_main2(&mut g, &[(0, 1)], |_, d| {
            assert!(d.player == PlayerId(1) && d.candidates.len() == 2);
            d.candidates.iter().position(|c| matches!(c, Candidate::Replacement { choice: ReplacementOption::Damage { effect: EffectKey::StaticAbility { source, .. }, .. } } if (*source == dict) == dbl_first)).unwrap()
        });
        assert_eq!(n, 1);
        check(&g, &format!("life 1={}", 40 - lost));
    }
}

/// CR 615.5, 601.2h, 800.4a: a prevention effect's life gain asks while another player is paying
/// for a spell. The game restores there, and either player may leave.
#[test]
fn a_prevention_follow_up_interrupts_a_payment() {
    const ELVES: &str = record!("20347559-95a9-4689-bb79-c5bb3809b719");
    const ANGEL: &str = record!("635fe908-6f58-4c9e-ac55-0775a7c6f278");
    const BOON: &str = record!("b86d3142-568a-4eea-b1ae-5fcfc1453533");
    const RITUAL: &str = record!("53f7c868-b03e-4fc2-8dcf-a75bbfa3272b");
    const LEAK: &str = record!("c61fe162-2202-4e56-9ba0-393547f9875f");
    for (after, want) in [
        (
            "pick 0; finish; settle_stack",
            "life 0=44; life 1=40; zone 12=G1",
        ),
        ("concede 1; pick 0; req", "live 1=n; life 0=44"),
        (
            "concede 0; finish; settle_stack",
            "live 0=n; life 1=40; zone 12=G1",
        ),
    ] {
        let mut g = setup(
            &[CHANT_OF_VITU_GHAZI, ELVES, ANGEL, BOON, RITUAL],
            "0H Chant of Vitu-Ghazi; 0B Plains*8; 0B Angel of Vitality; 0B Boon Reflection; 1B Elves of Deep Shadow; 1H Dark Ritual; libs Forest*6",
        );
        exec(&mut g, "play 0 pay=1..=8 check; pass; cast 12; mana 11");
        exec(&mut g, "req; chk reason=0:Replacement; restore; recover");
        exec(&mut g, after);
        exec(&mut g, "recover");
        check(&g, want);
    }
    // The payment is itself part of a resolution, which ends with its payer.
    let mut g = setup(
        &[CHANT_OF_VITU_GHAZI, ELVES, ANGEL, BOON, RITUAL, LEAK],
        "0H Chant of Vitu-Ghazi; 0B Plains*8; 0B Angel of Vitality; 0B Boon Reflection; 1B Elves of Deep Shadow; 1H Dark Ritual; 0H Mana Leak; 0B Island*2; 1B Swamp*4; libs Forest*6",
    );
    exec(
        &mut g,
        "play 0 pay=1..=8 check; pass; cast 12; pay 16; pass 3; cast 13; t s0; pay 14,15; pass 4; req; opt y; mana 11; req; chk reason=0:Replacement",
    );
    exec(&mut g, "concede 1; restore; recover; pick 0; req; recover");
    check(&g, "live 1=n; life 0=44; stack=0");
}
