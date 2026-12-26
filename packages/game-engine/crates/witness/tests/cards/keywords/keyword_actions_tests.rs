//! CR 701.14, 701.16, 701.34, 701.36, 701.50, 702.87, 704.5c-f, 707.2, 711, 717: keyword actions.
use mtg_contracts::CardFace;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const PREY_UPON: &str = record!("b3c12848-528d-4005-878f-4f950a07240a");
const THRABEN_INSPECTOR: &str = record!("caa02547-66e3-4e27-a2d3-5e94f3e7a069");
const EYES_IN_THE_SKIES: &str = record!("9697cd05-474e-46f3-8bcc-d4b6fb2059a1");
const WAKE_THE_REFLECTIONS: &str = record!("211868ca-662b-4054-bf50-c9e16bb58c49");
const PROLOGUE_TO_PHYRESIS: &str = record!("3f661b58-e8ca-412c-bdac-af151162de12");
const CONTENTIOUS_PLAN: &str = record!("2fc6de19-9d04-422b-90bc-eee2f9f8c84c");
const TUNE_THE_NARRATIVE: &str = record!("4262a726-d1da-4bdc-ab14-73212aa83f9c");
const TITANIAS_BOON: &str = record!("0bf4c01d-3cb0-47be-b84a-6a399bc2d3fc");
const JIN_GITAXIAS: &str = record!("f5daadc1-98ff-480a-82bb-fe7bfaa7b60e");
const THRABEN_GARGOYLE: &str = record!("9b5cf592-8385-4115-b27a-98f42bdf6329");
const VILLAINOUS_HIDEOUT: &str = record!("cd2888aa-71f3-47ee-ba33-7bb95d5bc836");
const KANG: &str = record!("b43350a8-fc4d-41ed-becd-f0277512bb5f");
const LETHAL_SCHEME: &str = record!("c4660b3c-a234-4a3e-83e7-e2fa9d556685");
const DIREGRAF_GHOUL: &str = record!("6048fc70-0dcc-4b54-977d-16e240225f82");
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
const EXPANSION_ALGORITHM: &str = record!("afbc348a-7b27-4577-8c24-cd6d5b894dc1");
const TIDUS: &str = record!("e8fbcafd-3617-4cd7-b55d-457fb7b60162");
const AVEN: &str = record!(witness_only "83c0c648-f000-470d-bcc3-9ec81257d0cd");
const SKULL_SKAAB: &str = record!(witness_only "c73839bf-7500-4fd4-aa2b-e2e2e157784d");
const RECRUIT: &str = record!("00abb43b-550f-42d2-9049-61ac56ff5d8d");

#[test]
fn keyword_actions_table() {
    run_cases(&[
        (
            "monstrous only applies once",
            &[record!("e3c8cdf7-a26a-45eb-9498-99b618cfba99")],
            "any; 0B Fleecemane Lion; 0B Forest*8; 0B Plains*2; libs Forest*8",
            "act 0; pay 1..=4,9; act 0; pay 5..=8,10; settle; recover",
            "ctr 0:+1=1; has_kw 0=hexproof; has_kw 0=indestructible",
        ),
        (
            "support targets other creatures and triggers on opponent's creature",
            &[record!("fb084141-cb80-479e-b5d4-114c1f31eb6c")],
            "any; 0H Generous Patron; 0B Forest*3; 0B Grizzly Bears; 1B Grizzly Bears; libs Forest*8",
            "cast 0; pay 1..=3; choice; chk offer_objs=4,5; recover; t 4,5; settle",
            "pt 4=3/3; pt 5=3/3; hand 0=1",
        ),
        (
            "bolster offers only creatures tied for least toughness",
            &[
                record!("87e6aabb-41f5-41d2-b662-cd09ad61a1c8"),
                record!("fb084141-cb80-479e-b5d4-114c1f31eb6c"),
            ],
            "any; 0H Honor's Reward; 0B Plains*3; 0B Grizzly Bears*2; 0B Generous Patron; libs Plains*8",
            "cast 0; pay 1..=3; choice; chk offer_objs=4,5; recover; pickc 5; settle",
            "pt 4=2/2; pt 5=4/4; pt 6=1/4; life 0=44",
        ),
        (
            "explore puts +1/+1 counter on nonland and offers graveyard",
            &[
                record!("52714c3c-6821-44dd-88ba-813554df9914"),
                record!("d80562c2-cf90-43a4-9721-28da40fdfeed"),
            ],
            "any; 0H Grizzly Bears; 0B Forest*2; 0B Path of Discovery; 0B Wildgrowth Walker; libs Grizzly Bears*8",
            "cast 0; pay 1,2; choice; chk reason=0:OptionalEffect; chk ctr 0:+1=1; recover; opt y; settle",
            "gy 0=1; ctr 4:+1=1; life 0=43",
        ),
        (
            "double counters reads each prior balance before the batch",
            &[
                record!("7bd36106-04fe-481f-b16e-e076dcbb183b"),
                record!("fb084141-cb80-479e-b5d4-114c1f31eb6c"),
            ],
            "any; 0H Kalonian Hydra; 0H Generous Patron; 0B Forest*5; 0B Grizzly Bears; libs Forest*8",
            "play 0 pay=2..=6; to_main 1; to_main 0; cast 1; pay 2..=4; choice; t 7; settle; atk 0->1; settle_stack",
            "ctr 0:+1=8; ctr 7:+1=2; ctr 1:+1=0",
        ),
        (
            "connive adds a +1/+1 counter only for a nonland discard",
            &[VILLAINOUS_HIDEOUT, KANG],
            "0B Villainous Hideout; 0B Kang, Temporal Tyrant; 0B Island*3; 0H Grizzly Bears; libs Forest*8",
            "act 0; t 1; pay 2,3,4; choice; chk reason=0:ResolveDiscard; recover; pickc 5; settle; atk 1->1; choice; pick 0; settle; recover",
            "ctr 1:+1=1; zone 5=G0; gy 0=2; hand 0=1; life 0=41; life 1=39",
        ),
        (
            "to connive a counted 0 is no event",
            &[
                record!("69ddca4b-5cc0-45f3-b2e6-a047c8d601be"),
                record!("182baad0-ec6e-4e93-9dfc-7c80b37005de"),
            ],
            "any; 0B Spymaster's Vault; 0B Glorious Purpose; 0B Grizzly Bears; 0B Swamp; libs Forest*8",
            "act 0; t 2; pay 3; settle",
            "tap 0=y; ctr 2:+1=0; ctr 1:plan=0",
        ),
        (
            "convoking creatures connive in chosen order; phased-out skipped, destroyed draws only",
            &[
                LETHAL_SCHEME,
                DIREGRAF_GHOUL,
                record!("504d5c29-7c37-4c31-8549-2a49eeef74c8"),
            ],
            "any; 0H Lethal Scheme; 0B Diregraf Ghoul*2; 0B Grizzly Bears*2; 0H Reality Ripple; 0B Island*2; 0H Grizzly Bears; libs Grizzly Bears*8",
            "cast 0; t 1; reserve 1,2,3,4; finish; cast 5; t 4; pay 6,7; pass 4; req; chk phased 4=y; recover; choice; chk reason=0:ResolveObjectChoice; chk offer_count=3; recover; pickc 3; choice; chk reason=0:ResolveDiscard; recover; pick 1; choice; chk offer_count=2; recover; pick 1; choice; recover; pick 1; choice; chk reason=0:ResolveDiscard; pick 1; settle",
            "zone 1=G0; ctr 2:+1=1; ctr 3:+1=1; ctr 4:+1=0; gy 0=6; hand 0=1",
        ),
        (
            "venerated loxodon puts counters only on convoking creatures still on battlefield",
            &[
                record!("d157a9df-59bc-40ad-b62b-43f973f14be1"),
                record!("837182db-1bf3-4a2c-bd01-1af9d9873561"),
                CLOUDSHIFT,
            ],
            "any; 0H Venerated Loxodon; 0B Grizzly Bears*4; 0H Unsummon; 0H Cloudshift*2; 0B Island; 0B Plains*3; libs Forest*8",
            "cast 0; reserve 1,2,3,4; pay 9; req; pass 4; req; chk stack=1; cast 5; t 1; pay 8; pass 4; req; cast 6; t 2; pay 10; pass 4; req; recover; settle; chk ctr 0:+1=0; chk ctr 3:+1=1; cast 7; t 0; pay 11; settle",
            "zone 1=H0; ctr 2:+1=0; ctr 3:+1=1; ctr 4:+1=1",
        ),
        (
            "exploit sacrifices one creature, and both watchers see it",
            &[AVEN, SKULL_SKAAB],
            "any; 0H Vulturous Aven; 0B Skull Skaab; 0B Grizzly Bears; 0B Swamp*4; 0H Unsummon; 0B Island; libs Forest*8",
            "cast 0; pay 3..=6; choice; recover; pickc 2; to_pending; recover; settle_order",
            "zone 2=G0; hand 0=3; life 0=38; tok 0:Zombie Token=1",
        ),
        (
            "a creature that exploits itself still exploits a creature (CR 603.10a)",
            &[AVEN, SKULL_SKAAB],
            "any; 0H Vulturous Aven; 0B Skull Skaab; 0B Grizzly Bears; 0B Swamp*4; 0H Unsummon; 0B Island; libs Forest*8",
            "cast 0; pay 3..=6; choice; pickc 0; settle_order; recover",
            "zone 0=G0; hand 0=3; life 0=38; tok 0:Zombie Token=1",
        ),
        (
            "a creature that left first exploits nothing",
            &[AVEN, SKULL_SKAAB],
            "any; 0H Vulturous Aven; 0B Skull Skaab; 0B Grizzly Bears; 0B Swamp*4; 0H Unsummon; 0B Island; libs Forest*8",
            "cast 0; pay 3..=6; pass 4; req; play 7 t=0 pay=8 prio; pass 4; choice; pickc 2; settle_order; recover",
            "zone 0=H0; zone 2=G0; hand 0=1; tok 0:Zombie Token=0",
        ),
        (
            "investigate clue token sacrifices and draws",
            &[THRABEN_INSPECTOR],
            "any; profile=r4-keyword-actions; 0H Thraben Inspector; 0B Plains*3; libs Forest*20",
            "play 0 pay=1; recover; act T0; pay 2,3; settle_stack",
            "zone T0=gone; lib 0=19",
        ),
        (
            "prey upon fights two creatures, or deals no damage if one leaves",
            &[PREY_UPON],
            "any; profile=r4-keyword-actions; 0H Prey Upon; 0B Forest*3; 0B Grizzly Bears; 1B Grizzly Bears; libs Forest*20",
            "cast 0; t 4 | 5; pay 1; settle_stack; restore",
            "zone 4=G0; zone 5=G1",
        ),
        (
            "prey upon deals no damage if a fighter is bounced",
            &[PREY_UPON],
            "any; profile=r4-keyword-actions; 0H Prey Upon; 0B Forest*3; 0B Grizzly Bears; 1B Grizzly Bears; 0H Unsummon; 0B Island; libs Forest*20",
            "cast 0; t 4 | 5; pay 1; play 6 t=5 pay=7 prio; settle_stack; restore",
            "dmg 4=0; zone 5=H1",
        ),
        (
            "Wizard Class draws on gaining level two and rewards only later level-three draws",
            &[record!(witness_only "36f68aa3-9955-46f1-bc87-497f16ef5222")],
            "any; 0B Wizard Class; 0B Grizzly Bears; 0B Island*8; libs Island*6",
            "chk level 0=-; chk can_act 0.1=n; use 0 pay=2..=4 prio; pass 4; req; chk triggers=1; chk reads 1=-; recover; chk level 0=2; settle; chk hand 0=2; chk ctr 1:+1=0; use 0.1 pay=5..=9; to_choice; t 1; settle",
            "level 0=3; ctr 1:+1=1",
        ),
        (
            "Hada Spy Patrol levels only at sorcery speed and gains shroud in its upper band",
            &[record!(witness_only "8db3152a-11b1-4c59-a745-1c40a9b235b7")],
            "any; step=Upkeep; 0B Hada Spy Patrol; 1B Grizzly Bears; 0B Island*9; libs Island*6",
            "chk pt 0=1/1; chk no_kw 0=shroud; chk blocks 1=0; chk can_act 0=n; to Main; chk can_act 0=y; use 0 pay=2..=4; use 0 pay=5..=7; chk ctr 0:level=2; chk pt 0=2/2; chk blocks 1=!0; chk no_kw 0=shroud; recover; use 0 pay=8..=10",
            "ctr 0:level=3; pt 0=3/3; has_kw 0=shroud; blocks 1=!0; statics 0=2",
        ),
        (
            "Kazandu Tuskcaller gains its Elephant activation at two level counters",
            &[record!(witness_only "ee60ccae-b3ae-47a1-a0bb-2fe51645e95d")],
            "any; 0B Kazandu Tuskcaller; 0B Forest*4",
            "use 0 pay=1,2; chk can_act_grant 0=n; use 0 pay=3,4; chk ctr 0:level=2; act_grant 0; recover; settle",
            "tap 0=y; tok 0:Elephant Token=1; pt T0=3/3",
        ),
        (
            "tidus draws and proliferates once a turn",
            &[TIDUS, TITANIAS_BOON, RECRUIT],
            "any; 0B Tidus, Yuna's Guardian; 0B Boros Recruit; 0H Titania's Boon; 0B Forest*4; libs Forest*8",
            "cast 2; pay 3..=6; settle; to_choice; t 0,1; to_choice; opt n; settle; atk 0->1,1->1; to_choice; recover; opt y; to_choice; recover; pickc 0; settle; pass 4; req; chk stack=0",
            "ctr 0:+1=2; ctr 1:+1=1; hand 0=1; life 1=33",
        ),
    ]);
}

#[test]
fn populate_and_proliferate_contracts() {
    // Populate copies base token values (ignoring pump) and copies transformed DFC tokens back-face up.
    let mut g = setup(
        &[EYES_IN_THE_SKIES, WAKE_THE_REFLECTIONS],
        "any; profile=r4-keyword-actions; 0H Eyes in the Skies; 0H Wake the Reflections*2; 0H Giant Growth; 0B Grizzly Bears; 0B Forest; 0B Plains*6; libs Forest*20",
    );
    exec(
        &mut g,
        "play 1 pay=6; chk tok 0=0; cast 0; pay 7..=10; settle_stack; play 3 t=T0 pay=5; chk pt T0=4/4; cast 2; pay 11; choice; pickc T0; settle_stack; chk tok 0=3; chk pt T-1=1/1; chk has_kw T-1=flying; recover",
    );

    let mut g = setup(
        &[WAKE_THE_REFLECTIONS, JIN_GITAXIAS, THRABEN_GARGOYLE],
        "any; profile=r4-keyword-actions; 0B Jin-Gitaxias, Progress Tyrant; 0H Thraben Gargoyle; 0H Wake the Reflections*2; 0B Plains*12; libs Forest*20",
    );
    exec(
        &mut g,
        "play 1 pay=4; act T0; pay 5..=10; settle_stack; cast 2; pay 11; settle_stack; chk tok 0=2; chk has_kw T1=flying; chk pt T1=4/2; recover",
    );
    let copied_card = *g.state.rules.tokens.keys().nth(1).unwrap();
    assert_eq!(g.state.rules.objects[&copied_card].face(), CardFace::Back);

    // Proliferate adds counters to chosen permanents and players (poison + energy) in one pass.
    let mut g = setup(
        &[
            PROLOGUE_TO_PHYRESIS,
            CONTENTIOUS_PLAN,
            TUNE_THE_NARRATIVE,
            TITANIAS_BOON,
        ],
        "any; profile=r4-keyword-actions; 0H Prologue to Phyresis; 1H Tune the Narrative; 0H Titania's Boon; 0H Contentious Plan; 0B Grizzly Bears; 1B Grizzly Bears; 1B Island; 0B Island*4; 0B Forest*4; libs Forest*20",
    );
    let perm = g.obj(4);
    exec(
        &mut g,
        "cast 0; pay 7,8; pass; cast 1; pay 6; settle_stack; play 2 pay=11..=14; cast 3; pay 9,10; choice; chk reason=ResolveEntityChoice",
    );
    crate::proliferate(&mut g, 0, &[(perm, true)], None);
    exec(&mut g, "choice; pickp 1; restore; settle_stack");
    check(
        &g,
        "ctr 4:+1=2; pt 4=4/4; ctr 5:+1=0; poison 1=2; poison 2=1; energy 1=3; lib 0=18",
    );

    // 10th poison counter SBA loss.
    let mut g = setup(
        &[PROLOGUE_TO_PHYRESIS, CONTENTIOUS_PLAN],
        "any; profile=r4-keyword-actions; 0H Contentious Plan; 0H Prologue to Phyresis*9; 0B Island*20; libs Forest*20",
    );
    for c in 1..=9 {
        exec(&mut g, &format!("play {c} pay={},{}", 8 + 2 * c, 9 + 2 * c));
    }
    exec(&mut g, "cast 0; pay 28,29");
    crate::proliferate(
        &mut g,
        0,
        &[],
        Some((&[PlayerId(1), PlayerId(2), PlayerId(3)], &[PlayerId(1)])),
    );
    exec(&mut g, "settle_stack; restore");
    check(&g, "live 0=y; live 1=n; live 2=y; live 3=y; poison 2=9");

    // Expansion Algorithm proliferates X times; 0-toughness creature survives between passes and dies after resolution.
    let mut g = setup(
        &[PROLOGUE_TO_PHYRESIS, TITANIAS_BOON, EXPANSION_ALGORITHM],
        "any; profile=r4-keyword-actions; 0H Prologue to Phyresis; 0H Titania's Boon; 0H Expansion Algorithm; 0B Grizzly Bears; 0B Island*6; 0B Forest*4; libs Forest*20",
    );
    exec(
        &mut g,
        "play 0 pay=4,5; play 1 pay=10..=13; cast 2; x 2; pay 6..=9; choice; pickc 3; choice; pickp 1; req; chk stack=1; chk ctr 3:+1=2; chk poison 1=2; restore; pickc 3; choice; pickp 1; settle_stack; recover",
    );
    check(&g, "ctr 3:+1=3; poison 1=3; poison 2=1");
}
