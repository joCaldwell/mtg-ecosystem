//! CR 701.14, 701.16, 701.34, 701.36, 704.5c-f, 707.2/8a/10, 712.15: keyword actions.
use mtg_contracts::CardFace;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, reject_forged, run_cases, setup};

const PREY_UPON: &str = record!("b3c12848-528d-4005-878f-4f950a07240a");
const THRABEN_INSPECTOR: &str = record!("caa02547-66e3-4e27-a2d3-5e94f3e7a069");
const EYES_IN_THE_SKIES: &str = record!("9697cd05-474e-46f3-8bcc-d4b6fb2059a1");
const WAKE_THE_REFLECTIONS: &str = record!("211868ca-662b-4054-bf50-c9e16bb58c49");
const PROLOGUE_TO_PHYRESIS: &str = record!("3f661b58-e8ca-412c-bdac-af151162de12");
const CONTENTIOUS_PLAN: &str = record!("2fc6de19-9d04-422b-90bc-eee2f9f8c84c");
const TUNE_THE_NARRATIVE: &str = record!("4262a726-d1da-4bdc-ab14-73212aa83f9c");
const TITANIAS_BOON: &str = record!("0bf4c01d-3cb0-47be-b84a-6a399bc2d3fc");
const CONTAGION_ENGINE: &str = record!("482bd55a-ba73-4722-8643-94fa12818515");
const JIN_GITAXIAS: &str = record!("f5daadc1-98ff-480a-82bb-fe7bfaa7b60e");
const THRABEN_GARGOYLE: &str = record!("9b5cf592-8385-4115-b27a-98f42bdf6329");
const AGENTS_TOOLKIT: &str = record!("a87abe7a-fee9-45fd-b3d8-896e43ed6b3c");
const VILLAINOUS_HIDEOUT: &str = record!("cd2888aa-71f3-47ee-ba33-7bb95d5bc836");
const KANG: &str = record!("b43350a8-fc4d-41ed-becd-f0277512bb5f");
const WOJEK_INVESTIGATOR: &str = record!("ab41243d-b178-4ebe-a7ac-bea37427be99");
const LETHAL_SCHEME: &str = record!("c4660b3c-a234-4a3e-83e7-e2fa9d556685");
const DIREGRAF_GHOUL: &str = record!("6048fc70-0dcc-4b54-977d-16e240225f82");
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
const TURN_AGAINST: &str = record!("634d6357-af76-4e25-8c63-81522bc726f5");
const EXPANSION_ALGORITHM: &str = record!("afbc348a-7b27-4577-8c24-cd6d5b894dc1");

#[test]
fn object_keyword_actions() {
    run_cases(&[
        (
            "only the first resolving activation makes the permanent monstrous",
            &[record!("e3c8cdf7-a26a-45eb-9498-99b618cfba99")],
            "any; 0B Fleecemane Lion; 0B Forest*8; 0B Plains*2; libs Forest*8",
            "act 0; pay 1..=4,9; act 0; pay 5..=8,10; settle; recover",
            "ctr 0:+1=1; has_kw 0=hexproof; has_kw 0=indestructible",
        ),
        (
            "becoming monstrous triggers each player's land sacrifice",
            &[record!("0cdc86c4-8c68-4ba6-8165-511f32156a4c")],
            "any; 0B Ember Swallower; 0B Mountain*7; 1B Forest*2; libs Forest*8",
            "act 0; pay 1..=7; choice; recover; pickc 1,2,3; settle_order",
            "ctr 0:+1=3; gy 0=3; gy 1=2",
        ),
        (
            "support targets other creatures and rewards placing counters on an opponent's creature",
            &[record!("fb084141-cb80-479e-b5d4-114c1f31eb6c")],
            "any; 0H Generous Patron; 0B Forest*3; 0B Grizzly Bears; 1B Grizzly Bears; libs Forest*8",
            "cast 0; pay 1..=3; choice; chk offer_objs=4,5; recover; t 4,5; settle",
            "pt 4=3/3; pt 5=3/3; hand 0=1",
        ),
        (
            "bolster offers only the creatures tied for least toughness",
            &[
                record!("87e6aabb-41f5-41d2-b662-cd09ad61a1c8"),
                record!("fb084141-cb80-479e-b5d4-114c1f31eb6c"),
            ],
            "any; 0H Honor's Reward; 0B Plains*3; 0B Grizzly Bears*2; 0B Generous Patron; libs Plains*8",
            "cast 0; pay 1..=3; choice; chk offer_objs=4,5; recover; pickc 5; settle",
            "pt 4=2/2; pt 5=4/4; pt 6=1/4; life 0=44",
        ),
        (
            "bolster with one least-toughness creature puts the counters without asking",
            &[
                record!("87e6aabb-41f5-41d2-b662-cd09ad61a1c8"),
                record!("fb084141-cb80-479e-b5d4-114c1f31eb6c"),
            ],
            "any; 0H Honor's Reward; 0B Plains*3; 0B Grizzly Bears; 0B Generous Patron; libs Plains*8",
            "cast 0; pay 1..=3; settle",
            "pt 4=4/4; pt 5=1/4; life 0=44",
        ),
        (
            "explore shows the nonland until the choice and completes once",
            &[
                record!("52714c3c-6821-44dd-88ba-813554df9914"),
                record!("d80562c2-cf90-43a4-9721-28da40fdfeed"),
            ],
            "any; 0H Grizzly Bears; 0B Forest*2; 0B Path of Discovery; 0B Wildgrowth Walker; libs Grizzly Bears*8",
            "cast 0; pay 1,2; choice; chk reason=0:OptionalEffect; chk ctr 0:+1=1; recover; opt y; settle",
            "gy 0=1; ctr 4:+1=1; life 0=43",
        ),
        (
            "the explorer's new controller reveals and places, not the Path controller",
            &[
                record!("52714c3c-6821-44dd-88ba-813554df9914"),
                record!("634d6357-af76-4e25-8c63-81522bc726f5"),
                record!("fb084141-cb80-479e-b5d4-114c1f31eb6c"),
            ],
            "any; 0H Grizzly Bears; 0B Forest*2; 0B Path of Discovery; 0B Generous Patron; 1H Turn Against; 1B Mountain*5; libs Grizzly Bears*8",
            "cast 0; pay 1,2; pass 5; cast 5; t 0; pay 6..=10; choice; chk reason=1:OptionalEffect; recover; opt y; settle",
            "ctrl 0=1; ctr 0:+1=1; gy 1=2; hand 0=0",
        ),
        (
            "the explorer's temporary controller leaves after placing the counter",
            &[
                record!("52714c3c-6821-44dd-88ba-813554df9914"),
                record!("634d6357-af76-4e25-8c63-81522bc726f5"),
                record!("d80562c2-cf90-43a4-9721-28da40fdfeed"),
            ],
            "any; 0H Grizzly Bears; 0B Forest*2; 0B Path of Discovery; 0B Wildgrowth Walker; 1H Turn Against; 1B Mountain*5; libs Grizzly Bears*8",
            "cast 0; pay 1,2; pass 5; cast 5; t 0; pay 6..=10; choice; chk reason=1:OptionalEffect; concede 1; req; recover; settle",
            "ctrl 0=0; ctr 0:+1=1; ctr 4:+1=1; life 0=43",
        ),
        (
            "an absent explorer completes using its last battlefield appearance",
            &[
                record!("52714c3c-6821-44dd-88ba-813554df9914"),
                record!("d80562c2-cf90-43a4-9721-28da40fdfeed"),
                record!("837182db-1bf3-4a2c-bd01-1af9d9873561"),
            ],
            "any; 0H Grizzly Bears; 0B Forest*2; 0B Path of Discovery; 0B Wildgrowth Walker; 0H Unsummon; 0B Island; libs Forest*8",
            "cast 0; pay 1,2; pass 4; req; cast 5; t 0; pay 6; settle; recover",
            "zone 0=H0; hand 0=2; ctr 4:+1=1; life 0=43",
        ),
        (
            "a may move is offered only while the entered creature remains",
            &[
                AGENTS_TOOLKIT,
                record!("837182db-1bf3-4a2c-bd01-1af9d9873561"),
            ],
            "any; 0H Agent's Toolkit; 0H Grizzly Bears*2; 0H Unsummon; 0B Forest*4; 0B Island*4; libs Forest*8",
            "play 0 pay=4,8,9; cast 1; pay 5,10; choice; chk prompt 0=Move a counter?; recover; flag accept; pick 1; settle; cast 2; pay 6,7; pass 4; req; cast 3; t 2; pay 11; settle",
            "ctr 1:kw:flying=1; ctr 0:kw:flying=0; ctr 0:+1=1; ctr 0:kw:deathtouch=1; zone 2=H0",
        ),
        (
            "double reads each prior balance before the batch",
            &[
                record!("7bd36106-04fe-481f-b16e-e076dcbb183b"),
                record!("fb084141-cb80-479e-b5d4-114c1f31eb6c"),
            ],
            "any; 0H Kalonian Hydra; 0H Generous Patron; 0B Forest*5; 0B Grizzly Bears; libs Forest*8",
            "play 0 pay=2..=6; to_main 1; to_main 0; cast 1; pay 2..=4; choice; t 7; settle; atk 0->1; settle_stack",
            "ctr 0:+1=8; ctr 7:+1=2; ctr 1:+1=0",
        ),
    ]);

    // A target and an attacker connive; only a nonland discard adds a counter.
    // CR 701.50a: every seat reads each completed connive and who connived.
    let mut g = setup(
        &[VILLAINOUS_HIDEOUT, KANG],
        "0B Villainous Hideout; 0B Kang, Temporal Tyrant; 0B Island*3; 0H Grizzly Bears; libs Forest*8",
    );
    let script = "act 0; t 1; pay 2,3,4; choice; chk reason=0:ResolveDiscard; recover; pickc 5; settle; atk 1->1; choice; pick 0; settle; recover";
    let seats = g.capture_table_events(|g| exec(g, script));
    check(
        &g,
        "ctr 1:+1=1; zone 5=G0; gy 0=2; hand 0=1; life 0=41; life 1=39",
    );
    for (seat, mut events) in seats.into_iter().enumerate() {
        let kang = g.object_handle_id(PlayerId(seat as u8), g.obj(1)).unwrap();
        events.retain(|e| matches!(e, VisibleTableEvent::KeywordAction { .. }));
        let connived = VisibleTableEvent::KeywordAction {
            player: PlayerId(0),
            action: TableKeywordAction::Connive,
            objects: vec![kang.into()],
        };
        assert_eq!(events, [connived.clone(), connived]);
    }
}

/// CR 702.51c, 701.50b-c: the creatures that convoked a spell connive one at
/// a time, in an order their controllers pick.
#[test]
fn convoking_creatures_connive_in_turn() {
    run_cases(&[
        (
            "a phased-out creature is skipped, and the destroyed one draws but gets no counter",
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
            "an opponent who controls one by then connives with it after the caster",
            &[LETHAL_SCHEME, DIREGRAF_GHOUL, TURN_AGAINST],
            "any; 0H Lethal Scheme; 0B Diregraf Ghoul*2; 0B Grizzly Bears*2; 1H Turn Against; 1B Mountain*5; 1B Grizzly Bears; libs Grizzly Bears*8",
            "cast 0; t 11; reserve 1,2,3,4; finish; pass; cast 5; t 1; pay 6..=10; pass 4; req; choice; chk reason=0:ResolveObjectChoice; chk offer_objs=2,3,4; recover; pickc 4; choice; pickc 2; settle",
            "ctrl 1=1; ctr 1:+1=1; ctr 2:+1=1; ctr 3:+1=1; ctr 4:+1=1; gy 0=4; gy 1=3",
        ),
        (
            "a player who leaves while asked takes their departed creature along",
            &[LETHAL_SCHEME, DIREGRAF_GHOUL, TURN_AGAINST],
            "any; 0H Lethal Scheme; 0B Diregraf Ghoul*2; 0B Grizzly Bears*2; 1H Turn Against*2; 1B Mountain*10; libs Grizzly Bears*8",
            "cast 0; t 1; reserve 1,2,3,4; finish; pass; cast 5; t 1; pay 7..=11; pass 4; req; pass; cast 6; t 2; pay 12..=16; pass 4; req; choice; chk offer_objs=3,4; pickc 4; choice; chk reason=1:ResolveObjectChoice; chk offer_count=2; recover; concede 1; req; recover; settle",
            "zone 1=G0; ctrl 2=0; ctr 2:+1=1; ctr 3:+1=1; ctr 4:+1=1; gy 0=5",
        ),
        (
            "a permanent's own entry counts only the convoking creatures still there",
            &[
                record!("d157a9df-59bc-40ad-b62b-43f973f14be1"),
                record!("837182db-1bf3-4a2c-bd01-1af9d9873561"),
                CLOUDSHIFT,
            ],
            "any; 0H Venerated Loxodon; 0B Grizzly Bears*4; 0H Unsummon; 0H Cloudshift*2; 0B Island; 0B Plains*3; libs Forest*8",
            "cast 0; reserve 1,2,3,4; pay 9; req; pass 4; req; chk stack=1; cast 5; t 1; pay 8; pass 4; req; cast 6; t 2; pay 10; pass 4; req; recover; settle; chk ctr 0:+1=0; chk ctr 3:+1=1; cast 7; t 0; pay 11; settle",
            "zone 1=H0; ctr 2:+1=0; ctr 3:+1=1; ctr 4:+1=1",
        ),
    ]);

    // CR 708.9: the bounced manifest is public, the order choice is private.
    let mut g = setup(
        &[
            LETHAL_SCHEME,
            DIREGRAF_GHOUL,
            record!("c0604afb-eae2-41c8-b390-dbc0f7e025ed"),
        ],
        "any; profile=face-down; 0H Lethal Scheme; 0B Diregraf Ghoul*2; 0L Diregraf Ghoul; 0L Forest; 0H Ethereal Ambush; 0B Forest*3; 0B Island*3; 0H Unsummon; 1B Grizzly Bears; libs Forest*8",
    );
    exec(
        &mut g,
        "play 5 pay=6..=10 prio; settle; chk face_down 3=y; cast 0; t 13; reserve 1,2,3,4; finish",
    );
    let moves = g.capture_moves(|g| exec(g, "cast 12; t 3; pay 11; pass 4; req"));
    exec(&mut g, "choice; chk reason=0:ResolveObjectChoice; recover");
    let ghoul_id = Some("6048fc70-0dcc-4b54-977d-16e240225f82");
    assert!(moves.iter().all(|seat| {
        seat.iter()
            .any(|m| m.0 == Zone::Battlefield && m.4.as_deref() == ghoul_id)
    }));
    let ctx = g.observe_seat(0).decision_context.unwrap();
    assert!(
        ctx.candidates
            .iter()
            .any(|label| label.text == "Diregraf Ghoul"
                && label.departed_oracle_id.as_deref() == ghoul_id)
    );
    for seat in 1..4 {
        let other = g.observe_seat(seat);
        assert!(other.decision.is_none() && other.decision_context.is_none());
    }

    // CR 707.10: a copy names the creatures that convoked the original, and
    // shows no payment of its own.
    let mut g = setup(
        &[
            LETHAL_SCHEME,
            DIREGRAF_GHOUL,
            record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb"),
        ],
        "any; 0H Lethal Scheme; 0B Diregraf Ghoul*2; 0B Grizzly Bears*2; 0H Twincast; 0B Island*2; 1B Grizzly Bears; 0H Grizzly Bears; libs Grizzly Bears*8",
    );
    let ghoul = [0, 1, 2, 3].map(|seat| g.handle_for(PlayerId(seat), g.obj(1)).unwrap());
    exec(
        &mut g,
        "cast 0; t 8; reserve 1,2,3,4; finish; cast 5; t s0; pay 6,7; pass 4; choice; pickc 1; req; recover",
    );
    let stack = g.observe_seat(1).view.stack;
    let convoked = |row: usize| {
        stack[row]
            .paid_costs
            .as_ref()
            .map(|paid| paid.objects.len())
    };
    assert_eq!([convoked(0), convoked(1)], [Some(4), None]);
    exec(
        &mut g,
        "choice; chk offer_count=4; chk prompt 0=Choose the next creature to connive; recover",
    );
    let ctx = g.observe_seat(0).decision_context.unwrap();
    let left = ctx.candidates.last().unwrap();
    assert_eq!(
        (left.text.as_str(), left.ordinal),
        ("Diregraf Ghoul", Some(2))
    );
    assert_eq!(left.departed_oracle_id.as_deref(), ghoul_id);
    reject_forged(
        &g,
        |state| drop(state.as_object_mut().unwrap().remove("departed_facts")),
        "a convoking creature has no facts",
    );
    exec(&mut g, "pick 3; choice; chk reason=0:ResolveDiscard");
    let ctx = g.observe_seat(0).decision_context.unwrap();
    assert_eq!((ctx.name.as_str(), ctx.about), ("Diregraf Ghoul", None));
    let seats = g.capture_table_events(|g| exec(g, "pick 1; choice"));
    for (events, handle) in seats.iter().zip(ghoul) {
        assert!(events.contains(&VisibleTableEvent::KeywordAction {
            player: PlayerId(0),
            action: TableKeywordAction::Connive,
            objects: vec![handle],
        }));
    }
    exec(&mut g, "pickc 3; choice; restore");
    let ctx = g.observe_seat(0).decision_context.unwrap();
    assert_eq!(ctx.name, "Grizzly Bears");
    assert_eq!(
        ctx.about.unwrap(),
        g.handle_for(PlayerId(0), g.obj(3)).unwrap()
    );
    exec(
        &mut g,
        "pick 1; choice; pickc 2; choice; pick 1; choice; pick 1; req",
    );
    check(
        &g,
        "stack=1; zone 1=G0; ctr 2:+1=1; ctr 3:+1=1; ctr 4:+1=1; gy 0=6",
    );
}

#[test]
fn investigate_and_fight_bounce_scenarios() {
    run_cases(&[
        (
            "investigate clue token sacrifices and draws",
            &[THRABEN_INSPECTOR],
            "any; profile=r4-keyword-actions; 0H Thraben Inspector; 0B Plains*3; libs Forest*20",
            "play 0 pay=1; recover; act T0; pay 2,3; settle_stack",
            "zone T0=gone; lib 0=19",
        ),
        (
            // CR 608.2c, 608.2h: once per opponent with more cards in hand than you, read at resolution.
            "investigate once for each opponent who has more cards in hand",
            &[WOJEK_INVESTIGATOR],
            "any; profile=r4-keyword-actions; 0B Wojek Investigator; 0H Forest; 1H Island*2; 2H Island; libs Forest*20",
            "to_turn 0; restore",
            "tok 0=2",
        ),
    ]);

    for (extra, follow, expected) in [
        ("", "settle_stack", "zone 4=G0; zone 5=G1"),
        (
            "; 0H Unsummon; 0B Island",
            "play 6 t=5 pay=7 prio; settle_stack",
            "dmg 4=0; zone 5=H1",
        ),
    ] {
        let mut g = setup(
            &[PREY_UPON],
            &format!(
                "any; profile=r4-keyword-actions; 0H Prey Upon; 0B Forest*3; 0B Grizzly Bears; 1B Grizzly Bears{extra}; libs Forest*20"
            ),
        );
        let [mine, theirs] = [4, 5].map(|i| g.obj(i));
        exec(&mut g, "cast 0; req; chk reason=Targets");
        let d = g.next_test_decision();
        let [own, opp] = [mine, theirs].map(|o| d.index(&Candidate::Object { object: o }).unwrap());
        assert!(
            d.shape
                .check(&Answer::Pick {
                    picks: vec![vec![opp], vec![own]]
                })
                .is_err()
        );
        exec(&mut g, &format!("t 4 | 5; pay 1; {follow}; restore"));
        check(&g, expected);
    }
}

#[test]
fn populate_copies_token_values_and_double_faced_transform_and_rejects_forgeries() {
    let mut g = setup(
        &[EYES_IN_THE_SKIES, WAKE_THE_REFLECTIONS],
        "any; profile=r4-keyword-actions; 0H Eyes in the Skies; 0H Wake the Reflections*2; 0H Giant Growth; 0B Grizzly Bears; 0B Forest; 0B Plains*6; libs Forest*20",
    );
    exec(
        &mut g,
        "play 1 pay=6; chk tok 0=0; cast 0; pay 7..=10; recover; settle_stack; chk tok 0=2",
    );
    exec(
        &mut g,
        "play 3 t=T0 pay=5; chk pt T0=4/4; cast 2; pay 11; choice; chk reason=ResolveObjectChoice; chk offer_count=2; recover; pickc T0; settle_stack; chk tok 0=3; chk pt T-1=1/1; chk has_kw T-1=flying; recover",
    );
    let copied = g.state.rules.tokens.last_key_value().unwrap().0.0;
    let key = copied.to_string();
    reject_forged(
        &g,
        |s| s["tokens"][&key]["definition"]["name"] = "Forged Bird".into(),
        "token characteristic identity",
    );
    reject_forged(
        &g,
        |s| s["tokens"][&key]["spec"]["original"]["card"] = copied.into(),
        "token copy provenance",
    );
    reject_forged(
        &g,
        |s| s["tokens"][&key]["spec"]["original"]["face"] = "back".into(),
        "token copy provenance",
    );

    // Double-faced token copy: Jin-Gitaxias + Thraben Gargoyle transform & populate back-face up.
    let mut g = setup(
        &[WAKE_THE_REFLECTIONS, JIN_GITAXIAS, THRABEN_GARGOYLE],
        "any; profile=r4-keyword-actions; 0B Jin-Gitaxias, Progress Tyrant; 0H Thraben Gargoyle; 0H Wake the Reflections*3; 0H Murder; 0B Plains*16; 0B Swamp*3; libs Forest*20",
    );
    let faces = |g: &Game, idx: usize| {
        let card = *g.state.rules.tokens.keys().nth(idx).unwrap();
        let id = g.obj(card.0);
        let def = g.definition(card).unwrap();
        (
            g.state.rules.objects[&card].face(),
            g.copiable_definition(id).unwrap().name.clone(),
            def.name.clone(),
            def.back_face.as_ref().map(|b| b.name.clone()),
        )
    };
    let (front, back) = (
        "Thraben Gargoyle".to_owned(),
        Some("Stonewing Antagonizer".to_owned()),
    );
    exec(&mut g, "play 1 pay=6; chk tok 0=1");
    assert_eq!(
        faces(&g, 0),
        (CardFace::Front, front.clone(), front.clone(), back.clone())
    );
    exec(&mut g, "cast 2; pay 7; settle_stack; chk tok 0=2");
    assert_eq!(faces(&g, 1).0, CardFace::Front);
    exec(&mut g, "act T0; pay 8..=13; settle_stack");
    assert_eq!(
        faces(&g, 0),
        (
            CardFace::Back,
            "Stonewing Antagonizer".into(),
            front.clone(),
            back.clone()
        )
    );
    assert_eq!(faces(&g, 1).0, CardFace::Front);
    exec(
        &mut g,
        "cast 3; pay 14; choice; chk offer_count=2; pickc T0; settle_stack; chk tok 0=3; chk has_kw T2=flying; chk pt T2=4/2; recover",
    );
    assert_eq!(
        faces(&g, 2),
        (
            CardFace::Back,
            "Stonewing Antagonizer".into(),
            front.clone(),
            back.clone()
        )
    );
    exec(
        &mut g,
        "cast 4; pay 15; choice; chk offer_count=3; pickc T2; settle_stack; chk tok 0=4",
    );
    assert_eq!(faces(&g, 3), faces(&g, 2));
    exec(&mut g, "act T1; pay 16..=21; settle_stack");
    assert_eq!(faces(&g, 1).0, CardFace::Back);
    exec(&mut g, "play 5 t=T0 pay=22..=24; chk zone T0=gone; recover");
    assert_eq!(faces(&g, 2).0, CardFace::Back);
}

#[test]
fn proliferate_permanent_player_poison_loss_and_contagion_engine_double_pass() {
    // Permanent + player proliferate, no batch between picks, history records, forged rejections.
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
    let before = g.trace().records.len();
    crate::proliferate(&mut g, 0, &[(perm, true)], None);
    exec(
        &mut g,
        "choice; chk reason=ResolveEntityChoice; chk offer_count=3; chk ctr 4:+1=1; chk lib 0=19; restore",
    );
    let d = g.next_test_decision();
    assert_eq!(
        d.candidates,
        [1, 2, 3].map(|p| Candidate::Player {
            player: PlayerId(p)
        })
    );
    assert!(
        d.shape
            .check(&Answer::Pick {
                picks: vec![vec![]]
            })
            .is_ok()
    );
    assert!(
        !g.trace()
            .records
            .iter()
            .skip(before)
            .any(|r| matches!(r.record, EvidenceRecord::Batch { .. }))
    );
    reject_forged(
        &g,
        |s| {
            s["frame"]["task"]["stage"]["candidates"]
                .as_array_mut()
                .unwrap()
                .insert(0, 0.into())
        },
        "kernel choice includes an unrelated player",
    );
    exec(&mut g, "pickp 1; restore; settle_stack");
    check(
        &g,
        "ctr 4:+1=2; pt 4=4/4; ctr 5:+1=0; poison 1=2; poison 2=1; energy 1=3; lib 0=18",
    );
    assert_restorable(&g);
    for kind in ["poison", "energy"] {
        assert!(g.state.rules.history.records.iter().any(|r| matches!(
            &r.fact,
            mtg_core::HistoryFact::CountersPlaced { change, route, holder: None, action: None }
            if change.holder == (CounterHolder::Player { player: PlayerId(1) })
                && change.placed_by == [PlayerId(0)] && change.delta() == 1.into()
                && matches!(&change.counter, mtg_contracts::kir::CounterKind::Named { name } if name == kind)
                && serde_json::to_value(route).unwrap() == "instruction"
        )));
    }
    reject_forged(
        &g,
        |s| s["players"][1]["energy_counters"] = "-1".into(),
        "player counter quantity",
    );

    // CR 800.4a: the last permanent leaves after the answer, before it runs.
    let mut left = setup(
        &[
            PROLOGUE_TO_PHYRESIS,
            CONTENTIOUS_PLAN,
            crate::planeswalker::JACE,
        ],
        "any; 0H Prologue to Phyresis; 0H Contentious Plan; 1B Jace Beleren; 0B Island*4; libs Forest*6",
    );
    exec(
        &mut left,
        "play 0 pay=3,4; play 1 pay=5,6 prio; choice; chk offer_objs=2; pickc 2; concede 1; choice; pickp 2; settle; chk poison 2=2; recover",
    );

    // 10th poison counter SBA loss (player-only proliferate).
    let mut g = setup(
        &[PROLOGUE_TO_PHYRESIS, CONTENTIOUS_PLAN],
        "any; profile=r4-keyword-actions; 0H Contentious Plan; 0H Prologue to Phyresis*9; 0B Island*20; libs Forest*20",
    );
    for c in 1..=9 {
        exec(&mut g, &format!("play {c} pay={},{}", 8 + 2 * c, 9 + 2 * c));
    }
    exec(&mut g, "chk poison 1=9; chk poison 2=9; cast 0; pay 28,29");
    crate::proliferate(
        &mut g,
        0,
        &[],
        Some((&[PlayerId(1), PlayerId(2), PlayerId(3)], &[PlayerId(1)])),
    );
    exec(&mut g, "settle_stack; restore");
    check(&g, "live 0=y; live 1=n; live 2=y; live 3=y; poison 2=9");

    // Expansion Algorithm proliferates X times: X=0 does nothing; with X=2 a 0-toughness permanent stays through pass 2, dies after resolution.
    let mut g = setup(
        &[
            PROLOGUE_TO_PHYRESIS,
            TITANIAS_BOON,
            CONTAGION_ENGINE,
            EXPANSION_ALGORITHM,
        ],
        "any; profile=r4-keyword-actions; 0H Prologue to Phyresis; 0H Titania's Boon; 0H Contagion Engine; 0H Expansion Algorithm*2; 0B Grizzly Bears*3; 1B Grizzly Bears; 0B Island*14; 0B Forest*4; 0B Island*4; libs Forest*20",
    );
    exec(
        &mut g,
        "play 0 pay=9,10; play 1 pay=23..=26; cast 2; pay 11..=16; choice; t p1; settle_stack",
    );
    let [both, first, neither, shrinking] = [5, 6, 7, 8].map(|i| g.obj(i));
    let opps = [PlayerId(1), PlayerId(2), PlayerId(3)];
    exec(
        &mut g,
        "play 4 x=0 pay=17,18; settle_stack; chk zone 4=G0; chk ctr 5:+1=1; chk ctr 8:-1=1; chk poison 1=1; cast 3; x 2; pay 19..=22; choice; chk progress 0={\"chosen\":0,\"total\":2}",
    );
    // Even an answer naming only survivors is stale when the offer changes.
    let mut revised = g.fork();
    exec(
        &mut revised,
        "pickc 5; concede 1; choice; chk offer_count=3; chk offer_slot 0=0..3; pickc 6; choice; pickp 2; req; chk ctr 5:+1=1; chk ctr 6:+1=2",
    );
    crate::proliferate(
        &mut g,
        0,
        &[
            (both, true),
            (first, true),
            (neither, false),
            (shrinking, true),
        ],
        Some((&opps, &[PlayerId(1)])),
    );
    exec(
        &mut g,
        "req; chk progress 0={\"chosen\":1,\"total\":2}; chk stack=1; chk ctr 5:+1=2; chk ctr 6:+1=2; chk ctr 7:+1=1; chk ctr 8:-1=2; chk pt 8=0/0; chk poison 1=2; restore",
    );
    crate::proliferate(
        &mut g,
        0,
        &[
            (both, true),
            (first, false),
            (neither, false),
            (shrinking, true),
        ],
        Some((&opps, &[PlayerId(1)])),
    );
    exec(&mut g, "settle_stack; recover");
    check(
        &g,
        "ctr 5:+1=3; ctr 6:+1=2; ctr 7:+1=1; zone 8=G1; poison 1=3; poison 2=1; poison 3=1",
    );
    exec(
        &mut g,
        "act 2; pay 27..=30; choice; chk progress 0={\"chosen\":0,\"total\":2}; pickc 5; choice; pickp 1; choice; chk progress 0={\"chosen\":1,\"total\":2}",
    );
}

// CR 717.2a–d, 603.10: the level change can trigger the ability it just granted.
#[test]
fn class_levels() {
    run_cases(&[
        (
            "Wizard Class draws on gaining level two and rewards only later level-three draws",
            &[record!(witness_only "36f68aa3-9955-46f1-bc87-497f16ef5222")],
            "any; 0B Wizard Class; 0B Grizzly Bears; 0B Island*8; libs Island*6",
            "chk level 0=-; chk can_act 0.1=n; use 0 pay=2..=4 prio; pass 4; req; chk triggers=1; chk reads 1=-; recover; chk level 0=2; settle; chk hand 0=2; chk ctr 1:+1=0; use 0.1 pay=5..=9; to_choice; t 1; settle",
            "level 0=3; ctr 1:+1=1",
        ),
        (
            "Caretaker's Talent copies a token at level two and boosts creature tokens at three",
            &[
                record!(witness_only "c97957a2-8310-4cff-8aad-871b7901d124"),
                record!("5b2364d7-a811-4595-a1b4-224c70555ffa"),
            ],
            "any; 0B Caretaker's Talent; 0H Raise the Alarm; 0B Plains*7; libs Plains*6",
            "play 1 pay=2,3; chk pt T0=1/1; use 0 pay=4 prio; choice; t T0; settle; chk tok 0=3; chk pt T2=1/1; use 0.1 pay=5..=8; recover",
            "level 0=3; pt T0=3/3; pt T2=3/3; hand 0=1",
        ),
    ]);
}

// CR 702.87a, 711.2–5: level up stays printed, each symbol gates its box and abilities.
#[test]
fn level_symbols() {
    run_cases(&[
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
    ]);
}
