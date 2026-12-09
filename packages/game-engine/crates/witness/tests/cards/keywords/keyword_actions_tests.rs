//! CR 701.14, 701.16, 701.34, 701.36, 704.5c, 707.2.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const PREY_UPON: &str = record!("b3c12848-528d-4005-878f-4f950a07240a");
const THRABEN_INSPECTOR: &str = record!("caa02547-66e3-4e27-a2d3-5e94f3e7a069");
const EYES_IN_THE_SKIES: &str = record!("9697cd05-474e-46f3-8bcc-d4b6fb2059a1");
const WAKE_THE_REFLECTIONS: &str = record!("211868ca-662b-4054-bf50-c9e16bb58c49");
const PROLOGUE_TO_PHYRESIS: &str = record!("3f661b58-e8ca-412c-bdac-af151162de12");
const CONTENTIOUS_PLAN: &str = record!("2fc6de19-9d04-422b-90bc-eee2f9f8c84c");
const TUNE_THE_NARRATIVE: &str = record!("4262a726-d1da-4bdc-ab14-73212aa83f9c");
const TITANIAS_BOON: &str = record!("0bf4c01d-3cb0-47be-b84a-6a399bc2d3fc");
/// "When this artifact enters, put a -1/-1 counter on each creature target
/// player controls. / {4}, {T}: Proliferate twice."
const CONTAGION_ENGINE: &str = record!("482bd55a-ba73-4722-8643-94fa12818515");
/// "Whenever you cast an artifact, instant, or sorcery spell, copy that
/// spell. ... This ability triggers only once each turn. (A copy of a
/// permanent spell becomes a token.)"
const JIN_GITAXIAS: &str = record!("f5daadc1-98ff-480a-82bb-fe7bfaa7b60e");
/// "Defender / {6}: Transform this creature. // Flying"
const THRABEN_GARGOYLE: &str = record!("9b5cf592-8385-4115-b27a-98f42bdf6329");

fn card(game: &Game, name: &str, player: u8, hand: bool) -> ObjectId {
    let zone = if hand {
        Zone::Hand {
            owner: PlayerId(player),
        }
    } else {
        Zone::Battlefield
    };
    game.state
        .rules
        .objects
        .values()
        .find(|object| {
            object.zone == zone
                && object.controller == PlayerId(player)
                && game
                    .copiable_definition(object.id)
                    .is_ok_and(|d| d.name == name)
        })
        .unwrap_or_else(|| panic!("missing {name} for seat {player} in {zone:?}"))
        .id
}

fn cast(game: &mut Game, name: &str, player: u8) {
    Driver::cast(game, card(game, name, player, true).card);
}

fn untapped_lands(game: &Game, player: u8, names: &[&str]) -> Vec<u32> {
    let mut chosen = vec![];
    for name in names {
        let land = game
            .state
            .rules
            .objects
            .values()
            .find(|land| {
                land.zone == Zone::Battlefield
                    && land.controller == PlayerId(player)
                    && !land.tapped
                    && !chosen.contains(&land.id.card.0)
                    && game
                        .copiable_definition(land.id)
                        .is_ok_and(|d| d.name == *name)
            })
            .unwrap_or_else(|| panic!("missing untapped {name} for seat {player}"));
        chosen.push(land.id.card.0);
    }
    chosen
}

fn pay(game: &mut Game, player: u8, names: &[&str]) {
    let lands = untapped_lands(game, player, names);
    Driver::pay(game, &lands);
}

fn choice(game: &mut Game, expected: Reason<Rules>) -> Decision<Rules> {
    let decision = game.next_choice();
    assert_eq!(decision.reason, expected, "{decision:?}");
    decision
}

fn pick(game: &mut Game, decision: &Decision<Rules>, candidates: &[Candidate<Rules>]) {
    let picks = vec![
        candidates
            .iter()
            .map(|c| decision.index(c).unwrap())
            .collect(),
    ];
    game.reply(decision, Answer::Pick { picks });
}

fn reject(game: &Game, tamper: impl FnOnce(&mut serde_json::Value), expected: &str) {
    let mut forged: serde_json::Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    tamper(&mut forged["state"]);
    forged["state_sha256"] = digest(&forged["state"]).unwrap().into();
    let err = Game::restore(game.prepared.as_ref().clone(), &forged.to_string())
        .err()
        .expect("forged state restored");
    assert!(err.contains(expected), "{err}");
}

fn announce_fight(game: &mut Game) {
    let [mine, theirs] = [4, 5].map(|id| game.obj(id));
    exec(game, "cast 0");
    let decision = Driver::request(game, 1);
    assert!(matches!(decision.reason, Reason::Targets { .. }));
    let entry = game.top().unwrap();
    assert!(game.object_target_legal(entry, 0, mine));
    assert!(game.object_target_legal(entry, 1, theirs));
    assert!(!game.object_target_legal(entry, 0, theirs));
    assert!(!game.object_target_legal(entry, 1, mine));
    let own = decision.index(&Candidate::Object { object: mine }).unwrap();
    let opposing = decision
        .index(&Candidate::Object { object: theirs })
        .unwrap();
    assert!(
        decision
            .shape
            .check(&Answer::Pick {
                picks: vec![vec![opposing], vec![own]]
            })
            .is_err()
    );
    exec(game, "t 4,5; pay 1");
}

#[test]
fn fight_checks_both_targets_and_damage_requires_both_creatures() {
    for (extra, follow_up, expected) in [
        ("", "settle_stack", "zone 4=G0; zone 5=G1"),
        (
            "; 0H Unsummon; 0B Island",
            "play 6 t=5 pay=7 prio; settle_stack",
            "dmg 4=0; zone 5=H1",
        ),
    ] {
        let mut game = setup(
            &[PREY_UPON],
            &format!(
                "any; profile=r4-keyword-actions; 0H Prey Upon; 0B Forest*3; 0B Grizzly Bears; 1B Grizzly Bears{extra}; libs Forest*20"
            ),
        );
        announce_fight(&mut game);
        exec(&mut game, follow_up);
        check(&game, expected);
        assert_restorable(&game);
    }
}

#[test]
fn investigate_clue_activation_sacrifices_the_artifact_and_draws() {
    let mut game = setup(
        &[THRABEN_INSPECTOR],
        "any; profile=r4-keyword-actions; 0H Thraben Inspector; 0B Plains*3; libs Forest*20",
    );
    exec(&mut game, "play 0 pay=1");
    let clue = card(&game, "Clue Token", 0, false);
    assert_recoverable((&game).into());
    let library_before = game.state.rules.libraries[&PlayerId(0)].len();
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: clue,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    pay(&mut game, 0, &["Plains", "Plains"]);
    exec(&mut game, "settle_stack");
    assert!(game.object_id(clue.card).is_none());
    assert_eq!(
        game.state.rules.libraries[&PlayerId(0)].len(),
        library_before - 1
    );
    assert_restorable(&game);
}

#[test]
fn populate_copies_the_chosen_token_including_flying_without_temporary_stats() {
    let mut game = setup(
        &[EYES_IN_THE_SKIES, WAKE_THE_REFLECTIONS],
        "any; profile=r4-keyword-actions; 0H Eyes in the Skies; 0H Wake the Reflections*2; 0H Giant Growth; 0B Grizzly Bears; 0B Forest; 0B Plains*6; libs Forest*20",
    );
    exec(&mut game, "play 1 pay=6");
    assert!(game.state.rules.tokens.is_empty());

    exec(&mut game, "cast 0; pay 7,8,9,10");
    let decision = choice(&mut game, Reason::ResolveObjectChoice);
    let [Candidate::Object { object: first }] = decision.candidates.as_slice() else {
        panic!("expected only the newly created Bird: {decision:?}");
    };
    let first = *first;
    assert_restorable(&game);
    assert_recoverable((&game).into());
    pick(&mut game, &decision, &[Candidate::Object { object: first }]);
    exec(&mut game, "settle_stack");
    assert_eq!(game.state.rules.tokens.len(), 2);

    exec(&mut game, &format!("play 3 t={} pay=5", first.card.0));
    assert_eq!(game.characteristics(first).unwrap().power, Some(4.into()));

    exec(&mut game, "cast 2; pay 11");
    let decision = choice(&mut game, Reason::ResolveObjectChoice);
    assert_eq!(decision.candidates.len(), 2);
    assert_recoverable((&game).into());
    pick(&mut game, &decision, &[Candidate::Object { object: first }]);
    exec(&mut game, "settle_stack");
    assert_eq!(game.state.rules.tokens.len(), 3);
    let copied = game.state.rules.objects[game.state.rules.tokens.last_key_value().unwrap().0].id;
    assert_eq!(game.characteristics(copied).unwrap().power, Some(1.into()));
    assert!(
        game.current_keywords(copied)
            .contains(&KeywordAbility::Flying)
    );
    assert_restorable(&game);
    assert_recoverable((&game).into());

    reject(
        &game,
        |state| {
            state["tokens"][copied.card.0.to_string()]["definition"]["name"] = "Forged Bird".into();
        },
        "token characteristic identity",
    );
    reject(
        &game,
        |state| {
            state["tokens"][copied.card.0.to_string()]["spec"]["original"]["card"] =
                copied.card.0.into();
        },
        "token copy provenance",
    );
    // CR 707.8a: only a copy of a two-faced card can be up on a back face.
    reject(
        &game,
        |state| {
            state["tokens"][copied.card.0.to_string()]["spec"]["original"]["face"] = "back".into();
        },
        "token copy provenance",
    );
}

#[test]
fn proliferate_selects_permanents_and_players_and_adds_every_existing_kind() {
    let mut game = setup(
        &[
            PROLOGUE_TO_PHYRESIS,
            CONTENTIOUS_PLAN,
            TUNE_THE_NARRATIVE,
            TITANIAS_BOON,
        ],
        "any; profile=r4-keyword-actions; 0H Prologue to Phyresis; 1H Tune the Narrative; 0H Titania's Boon; 0H Contentious Plan; 0B Grizzly Bears; 1B Grizzly Bears; 1B Island; 0B Island*4; 0B Forest*4; libs Forest*20",
    );
    let permanent = game.obj(4);
    exec(
        &mut game,
        "cast 0; pay 7,8; pass; cast 1; pay 6; settle_stack; play 2 pay=11,12,13,14; cast 3; pay 9,10",
    );
    let draw_before = game.state.rules.libraries[&PlayerId(0)].len();
    let opponents = [PlayerId(1), PlayerId(2), PlayerId(3)];
    // CR 701.34a: only the Bears with a counter is asked about; the other
    // Bears has none and is not offered.
    choice(&mut game, Reason::OptionalEffect);
    let before = game.trace().records.len();
    crate::proliferate(&mut game, 0, &[(permanent, true)], None);
    // The player pick follows at once; the caster, who has no counter, is
    // not offered, and choosing nobody is allowed.
    let decision = choice(&mut game, Reason::ResolveEntityChoice);
    assert_eq!(
        decision.candidates,
        opponents
            .iter()
            .map(|&player| Candidate::Player { player })
            .collect::<Vec<_>>()
    );
    decision
        .shape
        .check(&Answer::Pick {
            picks: vec![vec![]],
        })
        .unwrap();
    // Nothing ran between the two picks: no event, no counter, no draw.
    assert!(
        !game
            .trace()
            .records
            .iter()
            .skip(before)
            .any(|record| matches!(record.record, EvidenceRecord::Batch { .. })),
        "an event between proliferate's picks"
    );
    assert_eq!(
        game.state.rules.objects[&permanent.card].plus_one_counters,
        1.into()
    );
    assert_eq!(game.state.rules.libraries[&PlayerId(0)].len(), draw_before);
    // Restored while the player pick is pending.
    assert_restorable(&game);
    reject(
        &game,
        |state| {
            state["frame"]["task"]["stage"]["candidates"]
                .as_array_mut()
                .unwrap()
                .insert(0, 0.into());
        },
        "kernel choice includes an unrelated player",
    );
    pick(
        &mut game,
        &decision,
        &[Candidate::Player {
            player: PlayerId(1),
        }],
    );
    assert_restorable(&game);
    exec(&mut game, "settle_stack");
    check(
        &game,
        "ctr 4:+1=2; pt 4=4/4; ctr 5:+1=0; poison 1=2; poison 2=1",
    );
    assert_eq!(game.state.rules.players[1].energy_counters, 3.into());
    for kind in ["poison", "energy"] {
        assert!(game.state.rules.history.records.iter().any(|row| {
            matches!(&row.fact, mtg_core::HistoryFact::CountersPlaced { change, route, holder: None }
                if change.holder == (CounterHolder::Player { player: PlayerId(1) })
                    && change.placed_by == [PlayerId(0)] && change.delta() == 1.into()
                    && matches!(&change.counter, mtg_contracts::kir::CounterKind::Named { name } if name == kind)
                    && serde_json::to_value(route).unwrap() == "instruction")
        }));
    }
    assert_eq!(
        game.state.rules.libraries[&PlayerId(0)].len(),
        draw_before - 1
    );
    assert_restorable(&game);
    reject(
        &game,
        |state| {
            state["players"][1]["energy_counters"] = "-1".into();
        },
        "player counter quantity",
    );
}

#[test]
fn proliferating_the_tenth_poison_counter_causes_a_state_based_loss() {
    let mut game = setup(
        &[PROLOGUE_TO_PHYRESIS, CONTENTIOUS_PLAN],
        "any; profile=r4-keyword-actions; 0H Contentious Plan; 0H Prologue to Phyresis*9; 0B Island*20; libs Forest*20",
    );
    for card in 1..=9 {
        exec(
            &mut game,
            &format!("play {card} pay={},{}", 8 + 2 * card, 9 + 2 * card),
        );
    }
    check(&game, "poison 1=9; poison 2=9");
    exec(&mut game, "cast 0; pay 28,29");
    // Player-only: no permanent has a counter, so only the player pick is
    // asked, and it offers every poisoned opponent.
    crate::proliferate(
        &mut game,
        0,
        &[],
        Some((&[PlayerId(1), PlayerId(2), PlayerId(3)], &[PlayerId(1)])),
    );
    exec(&mut game, "settle_stack");
    assert_eq!(
        game.live_players(),
        vec![PlayerId(0), PlayerId(2), PlayerId(3)]
    );
    check(&game, "poison 2=9");
    assert_restorable(&game);
}

/// Contagion Engine, "Proliferate twice": CR 608.2c, 701.34a. Each pass is a
/// whole proliferate, the second choosing anew and seeing the counters the
/// first gave; nothing is checked between them (CR 704.3), so a creature
/// the first pass leaves at 0 toughness is still there to be chosen again,
/// and dies only once the ability has resolved (CR 704.5f).
#[test]
fn contagion_engine_proliferates_twice_each_pass_whole() {
    let mut game = setup(
        &[PROLOGUE_TO_PHYRESIS, TITANIAS_BOON, CONTAGION_ENGINE],
        "any; profile=r4-keyword-actions; 0H Prologue to Phyresis; 0H Titania's Boon; 0H Contagion Engine; 0B Grizzly Bears*3; 1B Grizzly Bears; 0B Island*12; 0B Forest*4; libs Forest*20",
    );
    exec(
        &mut game,
        "play 0 pay=7,8; play 1 pay=19,20,21,22; cast 2; pay 9,10,11,12,13,14",
    );
    let targets = loop {
        let request = Driver::request(&mut game, 1);
        if matches!(request.reason, Reason::Targets { .. }) {
            break request;
        }
        assert_eq!(request.reason, Reason::Priority, "{request:?}");
        exec(&mut game, "pass");
    };
    pick(
        &mut game,
        &targets,
        &[Candidate::Player {
            player: PlayerId(1),
        }],
    );
    exec(&mut game, "settle_stack");
    let [both, first, neither, shrinking] = [3, 4, 5, 6].map(|id| game.obj(id));
    check(
        &game,
        "ctr 3:+1=1; ctr 4:+1=1; ctr 5:+1=1; ctr 6:-1=1; ctr 6:+1=0",
    );
    let opponents = [PlayerId(1), PlayerId(2), PlayerId(3)];
    exec(&mut game, "act 2; pay 15,16,17,18");
    crate::proliferate(
        &mut game,
        0,
        &[
            (both, true),
            (first, true),
            (neither, false),
            (shrinking, true),
        ],
        Some((&opponents, &[PlayerId(1)])),
    );
    // Between the passes: the first gave its counters, the second has not
    // yet asked anything, and no state-based action has run.
    let pending = game.req();
    assert_eq!(pending.reason, Reason::OptionalEffect, "{pending:?}");
    assert!(!game.state.rules.stack.is_empty());
    check(
        &game,
        "ctr 3:+1=2; ctr 4:+1=2; ctr 5:+1=1; ctr 6:-1=2; pt 6=0/0; poison 1=2",
    );
    assert_restorable(&game);
    // The second pass offers the same holders, the 0-toughness Bears among
    // them, and chooses anew.
    crate::proliferate(
        &mut game,
        0,
        &[
            (both, true),
            (first, false),
            (neither, false),
            (shrinking, true),
        ],
        Some((&opponents, &[PlayerId(1)])),
    );
    exec(&mut game, "settle_stack");
    check(
        &game,
        "ctr 3:+1=3; ctr 4:+1=2; ctr 5:+1=1; zone 6=G1; poison 1=3; poison 2=1; poison 3=1",
    );
    assert_recoverable((&game).into());
    assert_restorable(&game);
}

/// The tokens on the battlefield, in creation order.
fn tokens(game: &Game) -> Vec<ObjectId> {
    game.state
        .rules
        .tokens
        .keys()
        .filter_map(|card| game.object_id(*card))
        .filter(|id| game.state.rules.objects[&id.card].zone == Zone::Battlefield)
        .collect()
}

/// `token`'s face up, the name of that face, and its front and back names.
fn faces(game: &Game, token: ObjectId) -> (CardFace, String, String, Option<String>) {
    let object = &game.state.rules.objects[&token.card];
    let definition = game.definition(token.card).unwrap();
    (
        object.face(),
        game.copiable_definition(token).unwrap().name.clone(),
        definition.name.clone(),
        definition.back_face.as_ref().map(|back| back.name.clone()),
    )
}

fn transform(game: &mut Game, token: ObjectId) {
    Driver::action(
        game,
        Action::ActivateAbility {
            object: token,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    pay(game, 0, &["Plains"; 6]);
    exec(game, "settle_stack");
}

fn populate(game: &mut Game, original: ObjectId, offered: usize) {
    cast(game, "Wake the Reflections", 0);
    pay(game, 0, &["Plains"]);
    let decision = choice(game, Reason::ResolveObjectChoice);
    assert_eq!(decision.candidates.len(), offered, "{decision:?}");
    pick(game, &decision, &[Candidate::Object { object: original }]);
    exec(game, "settle_stack");
}

/// CR 701.36a, 707.8a, 712.15: Jin-Gitaxias copies a Thraben Gargoyle
/// spell into a token, which transforms. Populating that token creates a
/// double-faced token with both faces that enters back face up; a copy of
/// that copy does too. A front-up copy made before the transform keeps its
/// values and can transform itself. Each copy survives restore after its
/// original has ceased to exist (CR 704.5d).
#[test]
fn populate_copies_a_transformed_token_back_face_up_with_both_faces() {
    // Murder ("Destroy target creature.") is in the witness catalog.
    let mut game = setup(
        &[WAKE_THE_REFLECTIONS, JIN_GITAXIAS, THRABEN_GARGOYLE],
        "any; profile=r4-keyword-actions; 0B Jin-Gitaxias, Progress Tyrant; 0H Thraben Gargoyle; 0H Wake the Reflections*3; 0H Murder; 0B Plains*16; 0B Swamp*3; libs Forest*20",
    );
    let (gargoyle, stonewing) = (
        "Thraben Gargoyle".to_string(),
        Some("Stonewing Antagonizer".to_string()),
    );

    // CR 707.10: Jin-Gitaxias copies the artifact spell; the copy resolves
    // into a token Gargoyle with both faces, front face up.
    exec(&mut game, "play 1 pay=6");
    let [first] = tokens(&game)[..] else {
        panic!("expected the copied Gargoyle: {:?}", tokens(&game));
    };
    assert_eq!(
        faces(&game, first),
        (
            CardFace::Front,
            gargoyle.clone(),
            gargoyle.clone(),
            stonewing.clone()
        )
    );

    // A front-up original: unchanged behaviour, both faces, front up.
    populate(&mut game, first, 1);
    let [_, front_copy] = tokens(&game)[..] else {
        panic!("expected a front-up copy: {:?}", tokens(&game));
    };
    assert_eq!(front_copy.face, CardFace::Front);

    // CR 712.15: the original transforms; the earlier copy keeps its values.
    transform(&mut game, first);
    assert_eq!(
        faces(&game, first),
        (
            CardFace::Back,
            "Stonewing Antagonizer".into(),
            gargoyle.clone(),
            stonewing.clone()
        )
    );
    assert_eq!(faces(&game, front_copy).0, CardFace::Front);

    // CR 707.8a: the copy of the back-up token has both faces and enters
    // with its back face up, with the back face's flying.
    populate(&mut game, first, 2);
    let [_, _, back_copy] = tokens(&game)[..] else {
        panic!("expected a back-up copy: {:?}", tokens(&game));
    };
    assert_eq!((back_copy.face, back_copy.incarnation), (CardFace::Back, 0));
    assert_eq!(
        faces(&game, back_copy),
        (
            CardFace::Back,
            "Stonewing Antagonizer".into(),
            gargoyle.clone(),
            stonewing.clone()
        )
    );
    assert!(
        game.current_keywords(back_copy)
            .contains(&KeywordAbility::Flying)
    );
    assert_eq!(
        game.characteristics(back_copy).unwrap().power,
        Some(4.into())
    );
    assert_restorable(&game);
    assert_recoverable((&game).into());

    // CR 707.2-3: a copy of that copy is the same, back face up.
    populate(&mut game, back_copy, 3);
    let [_, _, _, copy_of_copy] = tokens(&game)[..] else {
        panic!("expected a copy of the copy: {:?}", tokens(&game));
    };
    assert_eq!(faces(&game, copy_of_copy), faces(&game, back_copy));

    // CR 712.15: the front-up copy has both faces and transforms itself.
    transform(&mut game, front_copy);
    assert_eq!(faces(&game, front_copy).0, CardFace::Back);

    // CR 704.5d: the transformed original ceases to exist; its copies keep
    // their values and restore.
    exec(
        &mut game,
        &format!("play 5 t={} pay=22,23,24", first.card.0),
    );
    assert!(game.object_id(first.card).is_none());
    assert_eq!(faces(&game, back_copy).0, CardFace::Back);
    assert_restorable(&game);
    assert_recoverable((&game).into());
}
