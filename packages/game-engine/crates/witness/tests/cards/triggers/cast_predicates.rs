//! Cast & cast-or-copy trigger predicates: announced-X MV + forged history, historic union,
//! Opus mana-spent shapes, Magecraft copies, and cast-from-zone.
//! CR 202.3e, 601.2a/h/i, 603.2c/3b, 608.2c/h, 700.6, 702.34a, 702.40a, 707.10.
use super::*;
use mtg_core::HistoryId;
use mtg_witness::{check, exec, record, run_cases, setup};

const PROWLER: &str = record!("d9c0e089-92ca-4fbd-9ddd-1802ac3553c9");
const GADWICK: &str = record!("c7530ecd-e22f-41e7-a76b-de32809901c8");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const LEGENDARY_ARTIFACT: &str = record!("2ffb38ec-5852-4e91-85a5-cfccd1f23556");
const DISCIPLE: &str = record!("0f052d9f-5a40-4eb9-9d8a-e01dec1db191");
const FIREBOLT: &str = record!("7aa31280-12c3-479d-a6dd-f1c669043083");
const CHATTERSTORM: &str = record!("7e6c7b57-bd6a-4ac8-bcab-c3a879f479c2");
const PYROMANCER: &str = record!("5fac139a-07d3-4e6c-98e3-d98b199f7a6f");
const VEGA: &str = record!("95e66851-7aff-4559-91b4-6b8a95c6e1f8");
const SECRETS: &str = record!("b9720c63-5aa7-4fb8-8d71-8f55d8b1337b");
const ASH_ZEALOT: &str = record!("ab9f03b4-eb67-4709-904d-abf4d491f0ee");
const FLARING_PAIN: &str = record!("cad19ad2-3ea9-43f5-bb5a-b0793402fab0");
const TACKLE_ARTIST: &str = record!("2e80d632-cf84-4562-8c93-5850cceb5bec");
const MUSE_SEEKER: &str = record!("31f3d37f-e613-427f-b34c-cc87611ea078");
const DELUGE_VIRTUOSO: &str = record!(witness_only "416c70ab-f136-43e0-b5d5-9af8d4211c01");
const THUNDERDRUM_SOLOIST: &str = record!(witness_only "43b5794a-4ed6-471d-bc45-22fac486895d");
const COLORSTORM_STALLION: &str = record!(witness_only "47ee6837-2e2f-4344-ab9f-6b8887874f77");
const SPECTACULAR_SKYWHALE: &str = record!(witness_only "6a6b19db-cdeb-4922-8642-5d872f90e7a1");
const EXHIBITION_TIDECALLER: &str = record!("d32c9439-4c97-412b-83cc-6d9acb48be3c");
const EXPRESSIVE_FIREDANCER: &str = record!("f1812d69-c016-4bc3-b899-ed47f5e893e5");
const ARCHMAGE_EMERITUS: &str = record!("8305d576-21d8-4ce7-8eda-a7cd9793aca5");
const MAGE_HUNTER: &str = record!("e3d2df4d-8c79-4391-bc4e-69325958a5be");
const DEEKAH: &str = record!("6b071146-2f83-4fda-a55a-46fcb74e6f28");
const BANNER: &str = record!("8cf38025-5821-45a0-9483-266353b7e82d");
const GWENNA: &str = record!("7d95e72a-461e-4993-a190-847466a4b17c");
const DUNGROVE: &str = record!("32083c9f-04c6-4b6f-9e24-cc8f3cae3e3e");
const ARTISAN: &str = record!("19409704-09c4-4a4b-a5a7-f95120b425db");
const CHRYSALIS: &str = record!("d27bebc9-348d-4b8e-816a-a4da66fb5618");
const BYGONE: &str = record!("494dc919-e429-491b-b19b-5037499e2dd6");
const SNUB: &str = record!("b284913e-3530-4a7e-8c75-efb18788dad0");
const VANGUARD: &str = record!("3da6d24b-ecbd-4a41-a37e-84a19b243414");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");

fn step_while(g: &mut Game, done: impl Fn(&Game, &Decision<Rules>) -> bool) {
    for _ in 0..64 {
        let d = g.req();
        if done(g, &d) {
            return;
        }
        let ans = match &d.reason {
            Reason::Priority => default_answer(&d),
            Reason::Targets { .. } => d.entity_targets(vec![TargetEntity::Player {
                player: PlayerId(1),
            }]),
            Reason::ResolveDiscard => d
                .pick_one(&Candidate::Object {
                    object: d.allowed_objects()[0],
                })
                .unwrap(),
            Reason::OrderTriggers => Answer::Order {
                order: (0..d.candidates.len() as u32).collect(),
            },
            other => panic!("unexpected {other:?}"),
        };
        g.reply(&d, ans);
    }
    panic!("stuck");
}

fn clear0(g: &mut Game) {
    step_while(g, |g, d| {
        d.reason == Reason::Priority && d.player == PlayerId(0) && g.state.rules.stack.is_empty()
    });
}

#[test]
fn cast_spell_predicates() {
    // CR 601.2i, 607.2d, 604.3: the trigger resolves before the spell.
    run_cases(&[
        (
            "Banner draws only for the creature type chosen as it entered",
            &[BANNER],
            "0H Vanquisher's Banner; 0H Grizzly Bears; 0H Isamaru, Hound of Konda; \
             0B Island*5; 0B Forest*2; 0B Plains; libs Island*4",
            "play 0 pay=3..=7 prio; choice; ctype Bear; settle; play 2 pay=10; chk hand 0=1; \
             play 1 pay=8,9 prio; recover; pass 4; req; chk zone 1=S; chk hand 0=1; settle",
            "pt 1=3/3; pt 2=2/2",
        ),
        (
            "five Forests give Dungrove Elder power five on the stack",
            &[GWENNA, DUNGROVE],
            "0B Gwenna, Eyes of Gaea; 0H Dungrove Elder; 0B Forest*5; libs Island*4",
            "mana 0; cols G,G; req; chk tap 0=y; cast 1; pay 2; req; pass 4; req",
            "zone 1=S; ctr 0:+1=1; tap 0=n",
        ),
    ]);

    let board = "0B Stormkeld Prowler*2; 0H Gadwick, the Wizened; 1H Counterspell; 0B Island*5; 1B Island*2; libs Island*6";
    for (x, pay) in [(1, "4,5,6,7"), (2, "4,5,6,7,8")] {
        let mut g = setup(&[PROWLER, GADWICK, COUNTERSPELL], board);
        exec(&mut g, &format!("cast 2; x {x}; pay {pay}"));
        let d = g.req();
        if x < 2 {
            assert_eq!(d.reason, Reason::Priority);
            exec(&mut g, "chk triggers=0; recover");
            continue;
        }
        assert!(d.reason == Reason::OrderTriggers && d.candidates.len() == 2);
        exec(
            &mut g,
            "recover; order 0,1; req; chk reason=Priority; chk triggers=2",
        );
        let spell = g.state.rules.stack[0].id;
        exec(&mut g, "recover; pass; cast 3; t s0; pay 9,10");
        drive(&mut g, &[], |g| {
            g.card_zone(2) == Some(Zone::Graveyard { owner: PlayerId(0) })
        });
        exec(&mut g, "chk triggers=2; recover");

        let mut f = snap(&g);
        let row = f
            .state
            .rules
            .history
            .records
            .iter_mut()
            .find(|r| r.id == HistoryId::Cast(spell))
            .unwrap();
        let HistoryFact::Cast { cast } = &mut row.fact else {
            panic!()
        };
        assert_eq!(cast.mana_value, 5.into());
        cast.mana_value = 4.into();
        f.state_sha256 = digest(&f.state).unwrap();
        let err = Game::restore(g.prepared.as_ref().clone(), &canonical(&f).unwrap())
            .err()
            .unwrap();
        assert!(err.contains("snapshot trigger event witness invariant"));

        exec(&mut g, "settle");
        check(&g, "pt 0=4/3; pt 1=4/3");
    }

    for (card, pay, n) in [
        ("Grizzly Bears", "3,4", 0),
        ("Sol Ring", "5", 2),
        ("Tarrian's Soulcleaver", "5", 2),
        ("The Birth of Meletis", "5,6", 2),
    ] {
        let mut g = setup(
            &[DISCIPLE, LEGENDARY_ARTIFACT],
            &format!("0B Serra Disciple*2; 0H {card}; 0B Forest*2; 0B Plains*2; libs Island*6"),
        );
        exec(&mut g, &format!("cast 2; pay {pay}"));
        let d = g.req();
        assert!(if n == 0 {
            d.reason == Reason::Priority
        } else {
            d.reason == Reason::OrderTriggers && d.candidates.len() == n
        });
        exec(&mut g, &format!("chk triggers={n}; recover"));
    }
}

#[test]
fn self_cast_triggers() {
    // CR 113.6k, 113.7a, 601.2i, 603.3d, 707.10.
    run_cases(&[
        (
            "a countered Artisan's trigger still returns its target",
            &[ARTISAN, COUNTERSPELL],
            "0H Artisan of Kozilek; 0G Grizzly Bears; 1H Counterspell; 0B Island*9; 1B Island*2",
            "cast 0; pay 3..=11; choice; recover; t 1; pass; cast 2; t s0; pay 12,13; pass 4; \
             req; chk zone 0=G0; chk triggers=1; recover; choice; opt y; settle",
            "zone 1=B",
        ),
        (
            "with no creature card in the graveyard nobody chooses",
            &[ARTISAN],
            "0H Artisan of Kozilek; 0G Island; 0B Island*9",
            "cast 0; pay 2..=10; req; chk reason=0:Priority; chk triggers=0; settle",
            "zone 0=B",
        ),
        (
            "Chrysalis makes its Spawn before it resolves",
            &[CHRYSALIS],
            "0H Writhing Chrysalis; 0B Mountain*2; 0B Forest*2",
            "cast 0; pay 1..=4; pass 4; req; chk zone 0=S",
            "tok 0=2",
        ),
        (
            "ten permanent cards copy Bygone Marvels twice, and the seven left copy nothing",
            &[BYGONE],
            "0H Bygone Marvels*2; 0G Forest*10; 0B Forest*4",
            "cast 0; t 2; pay 12,13; choice; recover; t 3; choice; t 4; settle; chk gy 0=7; \
             cast 1; t 5; pay 14,15; req; chk triggers=0; settle",
            "zone 0=E; zone 2=H0; zone 3=H0; zone 4=H0; hand 0=4",
        ),
        (
            "Social Snub reads its creature only as it is cast",
            &[SNUB],
            "0H Social Snub*2; 0B Grizzly Bears; 1H Lightning Bolt; 0B Plains*4; 0B Swamp*2; 1B Mountain",
            "cast 0; pay 4,5,8; pass; cast 3; t 2; pay 10; pass 4; req; chk zone 2=G0; choice; \
             opt y; settle; chk life 0=42; cast 1; pay 6,7,9; req; chk triggers=0; settle",
            "life 0=43; life 1=37",
        ),
        (
            "Titans' Vanguard triggers once as cast and once as it attacks",
            &[VANGUARD, ORNITHOPTER],
            "any; 0H Titans' Vanguard; 0B Ornithopter; 0B Mountain*3; 0B Forest*2; libs Island*9",
            "cast 0; pay 2..=6; pass 4; req; chk zone 0=S; chk ctr 1:+1=1; settle; \
             chk ctr 0:+1=0; to_turn 0; atk 0->1; settle",
            "ctr 0:+1=1; ctr 1:+1=2",
        ),
    ]);
}

#[test]
fn opus_magecraft_and_cast_from_zone_triggers() {
    for (raw, name, h_chk, fb_chk) in [
        (TACKLE_ARTIST, "Tackle Artist", "pt 0=5/4", "pt 0=7/6"),
        (MUSE_SEEKER, "Muse Seeker", "hand 0=0", "hand 0=1"),
        (DELUGE_VIRTUOSO, "Deluge Virtuoso", "pt 0=3/3", "pt 0=5/5"),
        (
            THUNDERDRUM_SOLOIST,
            "Thunderdrum Soloist",
            "life 2=39; life 3=39",
            "life 2=36; life 3=36",
        ),
        (
            COLORSTORM_STALLION,
            "Colorstorm Stallion",
            "pt 0=4/4; tok 0=0",
            "pt 0=5/5; tok 0:Colorstorm Stallion=1",
        ),
        (
            SPECTACULAR_SKYWHALE,
            "Spectacular Skywhale",
            "pt 0=4/4; ctr 0:+1=0",
            "pt 0=7/7; ctr 0:+1=3",
        ),
        (
            EXHIBITION_TIDECALLER,
            "Exhibition Tidecaller",
            "lib 1=17",
            "lib 1=7",
        ),
        (
            EXPRESSIVE_FIREDANCER,
            "Expressive Firedancer",
            "pt 0=3/3; no_kw 0=double strike",
            "pt 0=4/4; has_kw 0=double strike",
        ),
    ] {
        let b = format!(
            "any; 0B {name}; 0H Firebolt; 1H Counterspell; 0B Mountain*4; 0B Sol Ring; 1B Island*2; libs Island*20"
        );
        let mut g = setup(&[raw, FIREBOLT, COUNTERSPELL], &b);
        exec(&mut g, "cast 1; t p1; pay 3");
        clear0(&mut g);
        check(&g, h_chk);
        exec(&mut g, "cast 1; t p1; pay 4,5,6,7");
        step_while(&mut g, |_, d| {
            d.reason == Reason::Priority && d.player == PlayerId(0)
        });
        exec(&mut g, "chk triggers=1; pass; cast 2; t s0; pay 8,9");
        clear0(&mut g);
        check(&g, &format!("zone 1=E; {fb_chk}"));
        assert_restorable(&g);
    }

    for (raw, name, seat, bolts_chk, storm_chk) in [
        (
            ARCHMAGE_EMERITUS,
            "Archmage Emeritus",
            0,
            "hand 0=3",
            "hand 0=5",
        ),
        (MAGE_HUNTER, "Mage Hunter", 1, "life 0=38", "life 0=35"),
        (
            DEEKAH,
            "Deekah, Fractal Theorist",
            0,
            "tok 0:Fractal Token=2",
            "tok 0:Fractal Token=5",
        ),
    ] {
        let b = format!(
            "0B Young Pyromancer; {seat}B {name}; 0H Lightning Bolt*2; 0H Chatterstorm; 0B Mountain*2; 0B Forest*2; libs Island*8"
        );
        let mut g = setup(&[raw, CHATTERSTORM, PYROMANCER], &b);
        for cmd in ["cast 2; t p1; pay 5", "cast 3; t p1; pay 6"] {
            exec(&mut g, cmd);
            clear0(&mut g);
        }
        check(&g, &format!("tok 0:Elemental Token=2; {bolts_chk}"));
        exec(&mut g, "play 4 pay=7,8 prio");
        step_while(&mut g, |g, d| {
            d.reason == Reason::Priority
                && g.state
                    .rules
                    .stack
                    .iter()
                    .any(|e| e.kind.is_spell() && e.paid.is_none())
        });
        let st = &g.state.rules.stack;
        assert_eq!(
            st.iter()
                .filter(|e| e.kind.is_spell() && e.paid.is_none())
                .count(),
            2
        );
        assert_eq!(
            st.iter().rev().take_while(|e| !e.kind.is_spell()).count(),
            2
        );
        assert_restorable(&g);
        clear0(&mut g);
        check(&g, &format!("tok 0:Elemental Token=3; {storm_chk}"));
        if name == "Deekah, Fractal Theorist" {
            let sum: u32 = g
                .tokens(0, Some("Fractal Token"))
                .iter()
                .map(|&o| {
                    g.characteristics(o)
                        .unwrap()
                        .power
                        .unwrap()
                        .to_u32()
                        .unwrap()
                })
                .sum();
            assert_eq!(sum, 8);
        }
        assert_restorable(&g);
    }

    for (raw, name, exp) in [
        (
            VEGA,
            "Vega, the Watcher",
            [
                "hand 0=0; life 0=40; life 1=37",
                "hand 0=1; life 0=40; life 1=37",
                "hand 0=2; life 0=40; life 1=37",
                "hand 0=2; life 0=40; life 1=37",
            ],
        ),
        (
            SECRETS,
            "Secrets of the Dead",
            [
                "hand 0=0; life 0=40; life 1=37",
                "hand 0=0; life 0=40; life 1=37",
                "hand 0=1; life 0=40; life 1=37",
                "hand 0=1; life 0=40; life 1=37",
            ],
        ),
        (
            ASH_ZEALOT,
            "Ash Zealot",
            [
                "hand 0=0; life 0=40; life 1=37",
                "hand 0=0; life 0=40; life 1=37",
                "hand 0=0; life 0=37; life 1=37",
                "hand 0=0; life 0=37; life 1=34",
            ],
        ),
    ] {
        let b = format!(
            "any; 0B {name}; 0H Lightning Bolt; 0C! Isamaru, Hound of Konda; 0G Flaring Pain; 1G Flaring Pain; 0B Mountain; 0B Plains; 0B Mountain; 1B Mountain; libs Island*6"
        );
        let mut g = setup(&[raw, FLARING_PAIN], &b);
        for (cmd, want) in [
            ("cast 1; t p1; pay 5", exp[0]),
            ("play 2 pay=6 prio", exp[1]),
            ("play 3 pay=7 prio", exp[2]),
            ("pass; play 4 pay=8 prio", exp[3]),
        ] {
            exec(&mut g, cmd);
            clear0(&mut g);
            check(&g, want);
        }
        assert_restorable(&g);
    }
}
