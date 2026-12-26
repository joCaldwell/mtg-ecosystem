//! Damage prevention & replacement: static/resolved prevention, CR 615.5 follow-ups, CR 615.7
//! shields, CR 615.12 unpreventable damage, and CR 616.1 affected-recipient ordering.
//! CR 115.4, 120.3c/4b/8, 514.2, 609.7a, 614.1a/5, 615.1/5/7/10/12, 616.1e-f, 702.16e.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

mod departures;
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
            d.candidates.iter().position(|c| matches!(c, Candidate::Replacement { choice: ReplacementOption::Damage { effect: EffectKey::StaticAbility { ability }, .. } } if (ability.source.object() == Some(dict)) == dbl_first)).unwrap()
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

/// CR 609.7, 614.9, 615.5, 615.8, 615.12-13: preventions and redirections created for the turn,
/// with a chosen source and what else they do, also when the damage can't be prevented.
#[test]
fn created_preventions_and_redirections_do_the_rest_of_their_effect() {
    const NANTUKO: &str = record!("0951b529-646c-4dfd-88ad-84ee117ce722");
    const MAZE: &str = record!("38a12bd7-4394-44a8-91a0-6a4ff7fa4f71");
    const GRACE: &str = record!("50ddbea3-7ef4-4f6a-83c9-0c3ea1dfa3c9");
    const GIDEON: &str = record!("51eae7ff-fed9-4afe-8053-7690379449dd");
    const KOR_CHANT: &str = record!("5b3f6817-5d7a-4d83-ad1d-df75b4e1970b");
    const PAY_NO_HEED: &str = record!("71da5acb-78bc-453a-ae28-d22faa5a4e43");
    const SQUIRE: &str = record!("7d079c78-b2a9-444f-ab54-c61c041baa6d");
    const SWANS: &str = record!("b187aeeb-5cf5-4b73-a3ef-f39188d2ba33");
    const INKSHIELD: &str = record!("da93264e-4e04-401a-9809-e4e1056cf604");
    const UNSUMMON: &str = record!("837182db-1bf3-4a2c-bd01-1af9d9873561");
    const SORCERER: &str = record!(witness_only "5e961d15-5972-4e4b-9385-1cd7cd7c6bbe");
    const PALM: &str = record!("dc5dffc8-fac5-4956-bac4-1ad2cc16f6be");
    const CHAINWHIRLER: &str = record!("0342b085-be20-475a-bc38-59b9cb6012e8");
    run_cases(&[
        (
            "Phantom Nantuko trades a counter for a whole hit",
            &[NANTUKO],
            "0H Phantom Nantuko; 0B Forest*3; 0H Lightning Bolt; 0B Mountain; libs Forest*6",
            "play 0 pay=1,2,3 check; play 4 t=0 pay=5 check",
            "ctr 0:+1/+1=1; dmg 0=0",
        ),
        (
            "and loses it to damage that can't be prevented",
            &[NANTUKO, FRENZIED_BALOTH],
            "0H Phantom Nantuko; 0B Forest*3; 1B Llanowar Elves; 1B Frenzied Baloth; libs Forest*6",
            "play 0 pay=1,2,3 check; to_main 1; atk 4->0; blk 0->4; to Main2",
            "zone 0=G0",
        ),
        (
            "Maze of Ith stops damage to and by the attacker",
            &[MAZE],
            "0B Grizzly Bears; 1B Grizzly Bears; 1B Maze of Ith; libs Forest*6",
            "atk 0->1; blk 1->0; pass; act 2; t 0; settle; to Main2",
            "tap 0=n; dmg 0=0; dmg 1=0",
        ),
        (
            "Pay No Heed stops one chosen attacker",
            &[PAY_NO_HEED],
            "0B Grizzly Bears*2; 1H Pay No Heed; 1B Plains; libs Forest*6",
            "atk 0->1,1->1; pass; play 2 pay=3 prio; to_choice; pickc 1; recover; settle; blk -; to Main2",
            "life 1=38",
        ),
        (
            "and the permanent a chosen spell becomes",
            &[PAY_NO_HEED, CHAINWHIRLER],
            "0H Goblin Chainwhirler; 0B Mountain*3; 1H Pay No Heed; 1B Plains; libs Forest*6",
            "cast 0; pay 1,2,3; pass; play 4 pay=5 prio; to_choice; pickc 0; settle_stack; recover",
            "zone 0=B; life 1=40; life 2=40",
        ),
        (
            "Inkshield makes an Inkling for each damage",
            &[INKSHIELD],
            "0B Grizzly Bears*2; 1H Inkshield; 1B Plains*3; 1B Swamp*2; libs Forest*6",
            "atk 0->1,1->1; pass; play 2 pay=3..=7 check; blk -; to Main2",
            "life 1=40; tok 1:Inkling Token=4",
        ),
        (
            "Deflecting Palm answers the chosen source's controller",
            &[PALM],
            "0B Grizzly Bears; 1H Deflecting Palm; 1B Mountain; 1B Plains; libs Forest*6",
            "atk 0->1; pass; play 1 pay=2,3 prio; to_choice; pickc 0; settle; blk -; to Main2",
            "life 1=40; life 0=38",
        ),
        (
            "the pending ability still names its source after a return to hand",
            &[SORCERER, PALM, UNSUMMON],
            "any; 0B Prodigal Sorcerer; 0H Unsummon; 0B Island; 1H Deflecting Palm; 1B Mountain; 1B Plains; libs Forest*6",
            "act 0; t p1; pass; play 3 pay=4,5 prio; pass 3; play 1 t=0 pay=2 prio; to_choice; chk seen 1,0=0; recover; pick 0; settle_stack",
            "life 1=40; life 0=39",
        ),
        (
            "choosing the returned permanent leaves the old ability's damage alone",
            &[
                SORCERER,
                PALM,
                record!("6879f5ce-7a1b-4606-bad1-885779b0d456"),
            ],
            "any; 0B Prodigal Sorcerer; 0H Cloudshift; 0B Plains; 1H Deflecting Palm; 1B Mountain; 1B Plains; libs Forest*6",
            "act 0; t p1; pass; play 3 pay=4,5 prio; pass 3; play 1 t=0 pay=2 prio; to_choice; chk offer_count=6; pickc 0; settle_stack",
            "life 1=39; life 0=40",
        ),
        (
            "the entering creature named by a trigger can be chosen after it leaves",
            &[
                PALM,
                record!("42fb1a1c-ab3d-4cdc-a6ff-a591f7481583"),
                UNSUMMON,
            ],
            "any; 0B Warstorm Surge; 0H Grizzly Bears; 0H Unsummon; 0B Forest*2; 0B Island; 1H Deflecting Palm; 1B Mountain; 1B Plains; libs Forest*6",
            "play 1 pay=3,4 prio; choice; t p1; pass; play 6 pay=7,8 prio; pass 3; play 2 t=1 pay=5 prio; to_choice; chk seen 1,0=0; recover; chk offer_count=8; pick 7; settle_stack",
            "life 1=40; life 0=38",
        ),
        (
            "a death trigger and a payment name the same sacrificed creature",
            &[
                PALM,
                record!("24227761-b50e-4b9e-93a2-e82d053b3e3d"),
                record!("5f4ff27f-ebc1-4a86-8b0b-eeea470a25fb"),
            ],
            "any; 0H Fling; 0B Grizzly Bears; 0B Stalking Vengeance; 0B Mountain*2; 1H Deflecting Palm; 1B Mountain; 1B Plains; libs Island*8",
            "cast 0; t p2; pay 3,4; pickc 1; choice; t p1; pass; play 5 pay=6,7 prio; to_choice; recover; pick 0; settle_stack",
            "life 1=40; life 0=38; life 2=38",
        ),
        (
            "a departed attacker remains named by the attack trigger",
            &[
                PALM,
                record!(witness_only "2f959c67-2b0b-4ba8-a8aa-90c25a3806ec"),
                UNSUMMON,
            ],
            "any; 0B Angelic Guardian; 0B Grizzly Bears; 0H Unsummon; 0B Island; 1H Deflecting Palm; 1B Mountain; 1B Plains; libs Forest*8",
            "atk 0->1,1->1; pass; play 4 pay=5,6 prio; pass 3; play 2 t=1 pay=3 prio; to_choice; recover",
            "seen 1,0=0; offer_count=6",
        ),
        (
            "only the creature cards in the matched mill group are named",
            &[
                PALM,
                record!(witness_only "df8e0d1b-b47c-4807-9c9b-84dcec835254"),
            ],
            "any; 0B Colossal Grave-Reaver; 1H Deflecting Palm; 1B Mountain; 1B Plains; 0L Grizzly Bears; 0L Forest; 0L Llanowar Elves; libs Forest*8",
            "atk 0->1; pass 4; pass; play 1 pay=2,3 prio; to_choice; recover",
            "offer_count=6",
        ),
        (
            "beside Inkshield it is a choice only for the hit both can stop",
            &[INKSHIELD, PALM],
            "any; 0B Grizzly Bears; 0B Llanowar Elves; 1H Inkshield; 1H Deflecting Palm; 1B Plains*4; 1B Swamp*2; 1B Mountain; libs Forest*6",
            "atk 0->1,1->1; pass; play 2 pay=4,5,6,8,9 check; pass; play 3 pay=7,10 prio; to_choice; pickc 0; settle; blk -; to_choice; chk offer_count=2; recover; pick 1; to Main2",
            "life 1=40; life 0=38; tok 1:Inkling Token=1",
        ),
        (
            "but not for damage that can't be prevented",
            &[PALM, FRENZIED_BALOTH],
            "0B Grizzly Bears; 1H Deflecting Palm; 1B Mountain; 1B Plains; 0B Frenzied Baloth; libs Forest*6",
            "atk 0->1; pass; play 1 pay=2,3 prio; to_choice; pickc 0; settle; blk -; to Main2",
            "life 1=38; life 0=40",
        ),
        (
            "Swans of Bryn Argoll pays each source's controller",
            &[SWANS],
            "0B Swans of Bryn Argoll; 1B Vampire Nighthawk*2; libs Forest*6",
            "atk 0->1; blk 1->0,2->0; to_choice; dmg_dist 1=4,2=0; to Main2",
            "dmg 0=0; zone 0=B; hand 1=4",
        ),
        (
            "Selfless Squire grows once by all the damage",
            &[SQUIRE],
            "0B Grizzly Bears*2; 1H Selfless Squire; 1B Plains*4; libs Forest*6",
            "atk 0->1,1->1; pass; play 2 pay=3..=6 check; blk -; to_pending; chk triggers=1; to Main2",
            "life 1=40; ctr 2:+1/+1=4",
        ),
        (
            "Gideon keeps his loyalty while he is a creature",
            &[GIDEON],
            "0H Gideon, Ally of Zendikar; 0B Plains*4; 0H Lightning Bolt; 0B Mountain; libs Forest*6",
            "play 0 pay=1..=4 check; use 0.0 check; play 5 t=0 pay=6 check",
            "ctr 0:loyalty=5; dmg 0=0",
        ),
        (
            "Saving Grace takes its controller's damage",
            &[GRACE],
            "0B Grizzly Bears*2; 1B Grizzly Bears; 1H Saving Grace; 1B Plains*2; libs Forest*6",
            "atk 0->1,1->1; pass; play 3 t=2 pay=4,5 check; blk -; to Main2",
            "life 1=40; dmg 2=4; zone 2=B",
        ),
        (
            "Kor Chant sends a chosen spell's damage to another creature",
            &[KOR_CHANT],
            "0H Kor Chant; 0B Plains*3; 0B Grizzly Bears; 1B Grizzly Bears; 1H Lightning Bolt; 1B Mountain; libs Forest*6",
            "pass; cast 6; t 4; pay 7; pass 3; cast 0; t 4,5; pay 1,2,3; to_choice; pickc 6; settle_stack",
            "zone 4=B; dmg 4=0; zone 5=G1",
        ),
    ]);
}
