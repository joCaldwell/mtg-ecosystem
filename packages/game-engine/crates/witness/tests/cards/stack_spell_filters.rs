//! Stack target filters (color, MV, controller, face-down), modal hiding, spell copies, and
//! ability copying (triggered & activated with sacrificed-object retention).
//! CR 105.2b-c, 109.5, 115.1, 202.3e, 608.2b, 700.2a, 707.10, 708.4.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const GAINSAY: &str = record!("5115eb6b-efae-4561-912a-f7909cc75775");
const DOUSE: &str = record!("3bdc96d9-7272-4e38-b81a-ec928dd49eaa");
const BLUE_ELEMENTAL_BLAST: &str = record!("65e1558c-6b09-4ddc-b520-f19f4fb972af");
const NULL_ELEMENTAL_BLAST: &str = record!("ec7699e3-ce56-46e4-9e4d-5ed2bd5fca83");
const OPT: &str = record!("713332c1-5bd8-400f-bfff-c1ca0697a043");
const GROWTH_SPIRAL: &str = record!("34bcc217-dd91-45a0-90d7-a94d02f1f317");
const GUTTERSNIPE: &str = record!("c6bdaf76-6a03-4695-9c4b-f040e73435af");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const THELONITE_HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const NIVIX_GUILDMAGE: &str = record!("d04356f1-0e1a-4689-8e54-f88c4c6dd936");
const IZZET_GUILDMAGE: &str = record!("34778e85-cd02-40c8-855c-4f4529aa458b");
const DELUGE: &str = record!("cd271e61-0135-484f-ae02-5aaca57c1124");
const STRIONIC_RESONATOR: &str = record!("cf751552-156f-4f81-ac94-9814dce099f9");
const PIRANHA_MARSH: &str = record!("6bc8fd7e-7616-484a-ac23-04d37c93733b");
const STIFLE: &str = record!("b3b00911-ece7-4484-bc36-f211ce72b6cc");
const PETER_PARKERS_CAMERA: &str = record!("10777360-c046-43e3-ab44-9d0b926fbbf8");
const GOBLIN_BOMBARDMENT: &str = record!("edad60c6-80de-4033-af1b-a703ac332983");

fn assert_stack_targets(g: &Game, expected: &[StackId], label: &str) {
    let req = g.next_test_decision();
    assert!(
        matches!(req.reason, Reason::Targets { .. })
            && g.next_test_viewer_decision().candidates.len() == req.candidates.len()
            && req.candidates.len() == expected.len()
            && expected
                .iter()
                .all(|&stack| req.candidates.contains(&Candidate::Stack { stack })),
        "{label}"
    );
}

fn resolve_top(g: &mut Game) {
    let top = g.state.rules.stack.last().map(|s| s.id);
    g.pass_until(|g, _| g.state.rules.stack.last().map(|s| s.id) != top);
}

#[test]
fn spell_targets_counters_and_ability_copies_on_the_stack() {
    let cards = &[
        GAINSAY,
        DOUSE,
        BLUE_ELEMENTAL_BLAST,
        NULL_ELEMENTAL_BLAST,
        OPT,
        GROWTH_SPIRAL,
        GUTTERSNIPE,
        NIVIX_GUILDMAGE,
        IZZET_GUILDMAGE,
        DELUGE,
    ];
    let mut open = setup(
        cards,
        "any; 0B Guttersnipe; 0H Sol Ring; 0H Opt; 0H Growth Spiral; 0H Lightning Bolt; 0B Mountain; 0B Island; 0B Forest; 0B Island; 0B Mountain; 1H Gainsay; 1H Blue Elemental Blast; 1H Null Elemental Blast; 1B Douse; 1B Island*2; 1B Sol Ring; 1B Nivix Guildmage; 1B Izzet Guildmage; 1H Opt; 1H Deluge; 1B Island*4; 1B Mountain; libs Forest*4",
    );
    exec(
        &mut open,
        "cast 1; pay 5; cast 2; pay 6; cast 3; pay 7,8; cast 4; t p1; pay 9; pass; cast 19; pay 21; cast 20; pay 22,23,24",
    );
    let st: Vec<_> = open.state.rules.stack.iter().map(|s| s.id).collect();
    let [_, opt, _, spiral, _, bolt, _, own_opt, deluge] = st[..] else {
        panic!("{st:?}")
    };

    let mut hidden = setup(
        &[GUTTERSNIPE, THELONITE_HERMIT, GAINSAY, BLUE_ELEMENTAL_BLAST],
        "any; 0B Guttersnipe; 0H Thelonite Hermit; 0B Island*3; 1H Gainsay; 1H Blue Elemental Blast; 1B Island*2; libs Forest*4",
    );
    exec(&mut hidden, "cast_down 1; pay 2,3,4; pass");
    check(&hidden, "can_cast 5=n");

    #[allow(clippy::type_complexity)]
    let cases: [(&str, &Game, &str, &[u8], &[StackId]); 7] = [
        (
            "Gainsay",
            &open,
            "cast 10",
            &[],
            &[opt, spiral, own_opt, deluge],
        ),
        ("BEB", &open, "cast 11", &[1, 2], &[bolt]),
        ("NEB", &open, "cast 12", &[1, 2], &[spiral]),
        ("Douse", &open, "act 13", &[], &[bolt]),
        ("Nivix", &open, "act 17.1", &[], &[own_opt, deluge]),
        ("Izzet", &open, "act 18", &[], &[own_opt]),
        ("BEB face down", &hidden, "cast 6", &[2], &[]),
    ];
    for (label, base, cmd, modes, targets) in cases {
        let mut g = base.fork();
        exec(&mut g, cmd);
        if !modes.is_empty() {
            let d = g.req();
            if let [only] = modes {
                assert_eq!(g.top().unwrap().declaration.modes, Some(*only));
                continue;
            }
            assert!(
                d.reason == Reason::ChooseModes && crate::distinct_modes(&d).keys().eq(modes),
                "{label}"
            );
            exec(&mut g, "mode 0");
        }
        assert_stack_targets(&g, targets, label);
    }
    exec(&mut open, "act 17.1; t s7; pay 14,16,25");
    resolve_top(&mut open);
    let copy = open.state.rules.stack.last().unwrap();
    assert!(!st.contains(&copy.id) && copy.controller == PlayerId(1));

    let mut g = setup(
        &[OPT, TWINCAST, GAINSAY, DOUSE],
        "any; 0H Lightning Bolt*2; 0H Opt; 0H Twincast; 0B Mountain*2; 0B Island*3; 1H Gainsay; 1B Douse; 1B Island*6; libs Forest*4",
    );
    exec(
        &mut g,
        "cast 0; t p1; pay 4; cast 1; t p1; pay 5; pass; act 10; t s1; pay 11,12; act 10; t s0; pay 13,14; settle",
    );
    check(&g, "stack=0; zone 0=G0; zone 1=G0; life 1=40");
    exec(&mut g, "cast 2; pay 6; cast 3; t s0; pay 7,8");
    let opt = g.state.rules.stack[0].id;
    resolve_top(&mut g);
    let [orig, copy] = g.state.rules.stack.iter().map(|s| s.id).collect::<Vec<_>>()[..] else {
        panic!()
    };
    assert_eq!(orig, opt);
    exec(&mut g, "pass; cast 9");
    assert_stack_targets(&g, &[opt, copy], "Gainsay on copy");
    exec(&mut g, "t s1; pay 15,16; recover");
    resolve_top(&mut g);
    assert_eq!(
        g.state.rules.stack.iter().map(|s| s.id).collect::<Vec<_>>(),
        [opt]
    );

    // CR 707.10c, 800.4a–d: only the surviving spells deal damage.
    let mut pending = setup(
        &[TWINCAST],
        "any; 0H Lightning Bolt; 1H Twincast; 0B Mountain; 1B Island*2",
    );
    exec(
        &mut pending,
        "cast 0; t p2; pay 2; pass; cast 1; t s0; pay 3,4; choice",
    );
    let save = pending.snapshot().unwrap();
    for (after, outcome) in [
        ("concede 1", "life 2=37; zone 0=G0"),
        ("concede 0; choice; restore; pick -", "life 2=37; zone 1=G1"),
        ("concede 3; choice; pickp 0", "life 2=37; life 0=37"),
    ] {
        let mut g = restore_snapshot(&pending, &save);
        exec(&mut g, after);
        exec(&mut g, "settle; recover");
        check(&g, outcome);
    }

    let acards = &[
        STRIONIC_RESONATOR,
        PIRANHA_MARSH,
        STIFLE,
        PETER_PARKERS_CAMERA,
        GOBLIN_BOMBARDMENT,
    ];
    let aboard = "any; 0B Strionic Resonator; 0B Grizzly Bears; 0B Island*2; 0H Piranha Marsh; 1H Stifle; 1B Island; 0H Peter Parker's Camera; 0B Goblin Bombardment; 0B Island; libs Forest*4";
    for (label, pre, copier, retarget, exp) in [
        (
            "Resonator retarget",
            "land 4; t p1",
            "act 0",
            "pickp 0",
            "life 0=39; life 1=40",
        ),
        (
            "Resonator keep",
            "land 4; t p1",
            "act 0",
            "pick -",
            "life 0=40; life 1=39",
        ),
        (
            "Camera",
            "play 7 pay=9; act 8; t p1; pickc 1",
            "act 7",
            "pickp 0",
            "life 0=39; life 1=40",
        ),
    ] {
        let mut g = setup(acards, aboard);
        exec(&mut g, pre);
        let orig = g.state.rules.stack[0].id;
        exec(&mut g, copier);
        assert_stack_targets(&g, &[orig], label);
        exec(&mut g, &format!("t s0; pay 2,3; choice; {retarget}; req"));
        let copy = g.state.rules.stack.last().unwrap();
        assert!(copy.controller == PlayerId(0), "{label}");
        let cid = copy.id;
        exec(&mut g, "pass; cast 5; t s0; pay 6; recover");
        resolve_top(&mut g);
        assert_eq!(
            g.state.rules.stack.iter().map(|s| s.id).collect::<Vec<_>>(),
            [cid],
            "{label}"
        );
        resolve_top(&mut g);
        check(&g, exp);
    }
}

#[test]
fn spells_and_abilities_are_told_apart_by_target_and_source() {
    const REBUFF_THE_WICKED: &str = record!("f5822e53-ddec-4c77-bcf4-091e35c1e731");
    run_cases(&[
        (
            "only the spell that targets my permanent",
            &[REBUFF_THE_WICKED],
            "any; 0H Lightning Bolt*2; 1H Rebuff the Wicked; 0B Grizzly Bears; 1B Grizzly Bears; 0B Mountain*2; 1B Plains; libs Forest*4",
            "cast 0; t 3; pay 5; cast 1; t 4; pay 6; pass; cast 2; chk has_offer=s1; chk no_offer=s0; t s1; pay 7; settle",
            "zone 3=G0; zone 4=B; zone 1=G0",
        ),
        (
            "a target that has left is ignored",
            &[REBUFF_THE_WICKED],
            "any; 0H Lightning Bolt; 1H Rebuff the Wicked; 1H Unsummon; 1B Grizzly Bears; 0B Mountain; 1B Plains; 1B Island; libs Forest*4",
            "cast 0; t 3; pay 4; pass; chk can_cast 1=y; cast 2; t 3; pay 6; pass 4; req; chk zone 3=H1; pass; chk can_cast 1=n",
            "zone 1=H1",
        ),
        (
            "an ability is from an artifact source that was sacrificed to pay for it",
            &[
                record!("597ca66c-6bb1-4661-8ed9-8236f546e536"),
                record!("1b5e6560-ff2e-4475-96cb-63f64c8a86db"),
                record!("29b3cb3e-aeb1-43eb-8095-9f7881aa34bd"),
            ],
            "any; 0B Soul-Guide Lantern; 0B Prodigal Pyromancer; 1H Rust; 0B Island; 1B Forest; libs Forest*4",
            "act 1; t p1; act 0.1; pay 3; pass; cast 2; chk has_offer=s1; chk no_offer=s0; t s1; pay 4; settle",
            "zone 0=G0; life 1=39; hand 0=0",
        ),
        (
            "a legendary spell or any ability, each by its own description",
            &[
                record!("8ebb6fe0-3ed1-4cc9-bcb1-5317de199efc"),
                record!("29b3cb3e-aeb1-43eb-8095-9f7881aa34bd"),
            ],
            "any; 0H Isamaru, Hound of Konda; 0H Lightning Bolt; 0B Prodigal Pyromancer; 1H Tale's End; 0B Plains; 0B Mountain; 1B Island*2; libs Forest*4",
            "cast 0; pay 4; act 2; t p1; cast 1; t p1; pay 5; pass; cast 3; \
             chk has_offer=s0; chk has_offer=s1; chk no_offer=s2; t s0; pay 6,7; settle",
            "zone 0=G0; life 1=36",
        ),
        (
            "a countered spell's mana value counts the X it had on the stack",
            &[
                record!("58940a7e-3827-43fa-8bf5-cc88dc295df0"),
                record!("c7530ecd-e22f-41e7-a76b-de32809901c8"),
            ],
            "any; 0H Gadwick, the Wizened; 1H Mystic Genesis; 0B Island*5; 1B Island*4; 1B Forest; libs Forest*4",
            "cast 0; x 2; pay 2..=6; pass; cast 1; t s0; pay 7..=11; recover; settle",
            "zone 0=G0; pt T0=5/5",
        ),
        (
            "cast triggers read what the spell targets, alone or beside others",
            &[
                record!("4b5c7f11-75f2-4bad-86cd-f0232861f569"),
                record!("f69574dd-097f-4908-9cab-344b0eb39c62"),
                record!("e56056dc-637e-4229-ae2c-dfd06d24086b"),
            ],
            "any; 0B Danitha, Spear of Agony; 0B Leyline of Resonance; 0B Grizzly Bears; 1B Grizzly Bears; 0H Giant Growth; 0H Dual Shot; 0H Lightning Bolt; 0B Forest; 0B Mountain*2; libs Forest*4",
            "cast 4; t 2; pay 7; req; chk triggers=1; recover; to_choice; pick -; settle; chk pt 2=8/8; chk ctr 0:+1=0; \
             cast 5; t 0,3; pay 8; req; chk triggers=1; settle; chk ctr 0:+1=1; \
             cast 6; t p1; pay 9; req; chk triggers=1; settle",
            "ctr 0:+1=2; life 1=37",
        ),
        (
            "a spell of the color its source chose",
            &[record!("129ee7d6-e3df-40ef-9502-7aad10183031")],
            "0H Prism Ring; 0H Lightning Bolt; 0H Grizzly Bears; 0B Mountain*2; 0B Forest*2; libs Forest*4",
            "play 0 pay=3 prio; choice; col R; settle; cast 1; t p1; pay 4; settle; chk life 0=41; cast 2; pay 5,6; settle",
            "life 0=41",
        ),
    ]);
}
