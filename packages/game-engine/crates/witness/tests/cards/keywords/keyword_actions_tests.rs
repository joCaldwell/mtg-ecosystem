//! CR 701.14, 701.16, 701.34, 701.36, 704.5c, 707.2.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const PREY_UPON: &str = record!("b3c12848-528d-4005-878f-4f950a07240a");
const RUTHLESS_PREDATION: &str = record!("478e59b8-03ad-4f8e-8c18-6ab5ad77a6f8");
const THRABEN_INSPECTOR: &str = record!("caa02547-66e3-4e27-a2d3-5e94f3e7a069");
const EYES_IN_THE_SKIES: &str = record!("9697cd05-474e-46f3-8bcc-d4b6fb2059a1");
const WAKE_THE_REFLECTIONS: &str = record!("211868ca-662b-4054-bf50-c9e16bb58c49");
const PROLOGUE_TO_PHYRESIS: &str = record!("3f661b58-e8ca-412c-bdac-af151162de12");
const CONTENTIOUS_PLAN: &str = record!("2fc6de19-9d04-422b-90bc-eee2f9f8c84c");
const TUNE_THE_NARRATIVE: &str = record!("4262a726-d1da-4bdc-ab14-73212aa83f9c");
const TITANIAS_BOON: &str = record!("0bf4c01d-3cb0-47be-b84a-6a399bc2d3fc");
const KARN_S_BASTION: &str = record!("9fb8cd81-403a-4988-8f1c-b8eccf8abd9c");
const PIT_FIGHT: &str = record!("ef4b0ced-70a1-41d8-9aed-34e75f979c5f");
const CONSULATE_SURVEILLANCE: &str = record!("06d62e22-df9c-488e-8d2d-793eaf4cd75c");
const OLTEC_MATTERWEAVER: &str = record!("3cb91696-242f-4e91-806b-61b1bb45a20c");
const ELECTRODUPLICATE: &str = record!("112f2b3f-32e7-40b1-b80e-0b99184a840c");
const BLOOD_FOUNTAIN: &str = record!("abfa5753-8c02-4e2f-8f98-b0636907293a");
const RAPACIOUS_DRAGON: &str = record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe");
const REST_IN_PEACE: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");
const DOUBLING_SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
/// "When this artifact enters, put a -1/-1 counter on each creature target
/// player controls. / {4}, {T}: Proliferate twice."
const CONTAGION_ENGINE: &str = record!("482bd55a-ba73-4722-8643-94fa12818515");
/// "When Roalesk dies, proliferate, then proliferate again."
const ROALESK: &str = record!("ca4936cf-48d4-4469-9243-8dbf8ec4cdca");
/// "When this creature enters, investigate twice."
const WAVESIFTER: &str = record!("d1ec1e4e-faa6-4afc-9e00-a3327105c11b");
/// "Whenever you cast an artifact, instant, or sorcery spell, copy that
/// spell. ... This ability triggers only once each turn. (A copy of a
/// permanent spell becomes a token.)"
const JIN_GITAXIAS: &str = record!("f5daadc1-98ff-480a-82bb-fe7bfaa7b60e");
/// "Defender / {6}: Transform this creature. // Flying"
const THRABEN_GARGOYLE: &str = record!("9b5cf592-8385-4115-b27a-98f42bdf6329");

fn compile(raw: &str) -> mtg_compiler::CompileResult {
    mtg_witness::compile_pinned(raw)
}

fn board(records: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        let result = compile(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("frozen keyword action witness failed: {result:?}");
        };
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "r4-keyword-actions")
        .step(TurnStep::PrecombatMain)
        .libraries("Forest", 20)
}

fn add(board: Board, name: &str, player: u8, hand: bool) -> Board {
    board.permanent_or_hand(name, player, player, hand)
}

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

fn empty_stack(game: &mut Game) {
    for _ in 0..24 {
        let request = Driver::request(game, 1);
        assert_eq!(request.reason, Reason::Priority, "{request:?}");
        if game.state.rules.stack.is_empty() {
            return;
        }
        Driver::pass(game);
    }
    panic!("expected empty stack priority");
}

fn choice(game: &mut Game, expected: Reason<Rules>) -> Decision<Rules> {
    for _ in 0..24 {
        let request = Driver::request(game, 1);
        if request.reason == expected {
            return request;
        }
        assert_eq!(request.reason, Reason::Priority, "{request:?}");
        Driver::pass(game);
    }
    panic!("expected {expected:?}");
}

fn pick(game: &mut Game, decision: &Decision<Rules>, candidates: &[Candidate<Rules>]) {
    let picks = vec![
        candidates
            .iter()
            .map(|c| decision.index(c).unwrap())
            .collect(),
    ];
    game.respond(decision.player, decision.id, Answer::Pick { picks })
        .unwrap();
}

fn checked(game: &Game) {
    assert_restorable(game);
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

fn fight_game(spell: &str, record: &str, escape: bool) -> Game {
    let mut scenario = board(&[record]);
    for (name, seat, hand) in [
        (spell, 0, true),
        ("Forest", 0, false),
        ("Forest", 0, false),
        ("Forest", 0, false),
        ("Grizzly Bears", 0, false),
        ("Grizzly Bears", 1, false),
    ] {
        scenario = add(scenario, name, seat, hand);
    }
    if escape {
        scenario = add(scenario, "Unsummon", 0, true);
        scenario = add(scenario, "Island", 0, false);
    }
    Game::new(scenario.prepare())
}

fn announce_fight(game: &mut Game, spell: &str) -> (ObjectId, ObjectId) {
    let mine = card(game, "Grizzly Bears", 0, false);
    let theirs = card(game, "Grizzly Bears", 1, false);
    cast(game, spell, 0);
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
    game.respond(
        decision.player,
        decision.id,
        Answer::Pick {
            picks: vec![vec![own], vec![opposing]],
        },
    )
    .unwrap();
    (mine, theirs)
}

#[test]
fn fight_both_creatures_deal_damage_and_both_die() {
    let mut game = fight_game("Prey Upon", PREY_UPON, false);
    let (mine, theirs) = announce_fight(&mut game, "Prey Upon");
    pay(&mut game, 0, &["Forest"]);
    empty_stack(&mut game);
    for object in [mine, theirs] {
        assert!(matches!(
            game.state.rules.objects[&object.card].zone,
            Zone::Graveyard { .. }
        ));
    }
    checked(&game);
}

#[test]
fn pit_fight_distinguishes_two_occurrences_of_target_creature() {
    // CR 115.3: the second target can be controlled by either player,
    // but it must be a different creature from the first.
    let mut game = fight_game("Pit Fight", PIT_FIGHT, false);
    let mine = card(&game, "Grizzly Bears", 0, false);
    let theirs = card(&game, "Grizzly Bears", 1, false);
    cast(&mut game, "Pit Fight", 0);
    let cost = Driver::request(&mut game, 1);
    assert_eq!(cost.reason, Reason::ManaCostChoices);
    pick(
        &mut game,
        &cost,
        &[Candidate::HybridPayment {
            payment: HybridPayment::Mana(Color::G),
        }],
    );
    let targets = Driver::request(&mut game, 1);
    let own = targets.index(&Candidate::Object { object: mine }).unwrap();
    let other = targets
        .index(&Candidate::Object { object: theirs })
        .unwrap();
    assert!(
        targets
            .shape
            .check(&Answer::Pick {
                picks: vec![vec![own], vec![own]],
            })
            .is_err()
    );
    assert!(game.object_target_legal(game.top().unwrap(), 1, mine));
    assert_recoverable((&game).into());
    game.respond(
        targets.player,
        targets.id,
        Answer::Pick {
            picks: vec![vec![own], vec![other]],
        },
    )
    .unwrap();
    pay(&mut game, 0, &["Forest", "Forest"]);
    empty_stack(&mut game);
    for object in [mine, theirs] {
        assert!(matches!(
            game.state.rules.objects[&object.card].zone,
            Zone::Graveyard { .. }
        ));
    }
    checked(&game);
}

#[test]
fn fight_resolves_on_the_front_of_a_modal_double_faced_card() {
    let mut game = fight_game(
        "Khalni Ambush",
        record!("37a55560-6e32-4f54-b9a8-fd157aea6eb5"),
        false,
    );
    let (mine, theirs) = announce_fight(&mut game, "Khalni Ambush");
    pay(&mut game, 0, &["Forest", "Forest", "Forest"]);
    empty_stack(&mut game);
    for object in [mine, theirs] {
        assert!(matches!(
            game.state.rules.objects[&object.card].zone,
            Zone::Graveyard { .. }
        ));
    }
    checked(&game);
}

#[test]
fn fight_uses_power_after_the_preceding_effect_and_rejects_forged_power() {
    let mut game = fight_game("Ruthless Predation", RUTHLESS_PREDATION, false);
    let (mine, theirs) = announce_fight(&mut game, "Ruthless Predation");
    pay(&mut game, 0, &["Forest", "Forest"]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    for _ in 0..100 {
        if matches!(game.state.rules.frame, Frame::SettleBatch { ref batch } if batch.damage().is_some())
        {
            break;
        }
        assert!(matches!(
            game.advance(Budget::new(1)),
            Advance::Suspended { .. }
        ));
    }
    assert!(matches!(
        game.state.rules.frame,
        Frame::SettleBatch { ref batch } if batch.damage().is_some()
    ));
    checked(&game);
    reject(
        &game,
        |state| {
            let entry = &mut state["frame"]["batch"]["occurrences"][0]["group"]["entries"][0];
            entry["original_amount"] = "9".into();
            entry["amount"] = "9".into();
        },
        "unbound fight damage",
    );
    empty_stack(&mut game);
    assert!(matches!(
        game.state.rules.objects[&theirs.card].zone,
        Zone::Graveyard { .. }
    ));
    assert_eq!(
        game.state.rules.objects[&mine.card].marked_damage,
        Quantity::from(2)
    );
    assert_eq!(
        game.characteristics(mine).unwrap().toughness,
        Some(4.into())
    );
    checked(&game);
}

#[test]
fn fight_does_nothing_if_one_participant_changes_zone() {
    let mut game = fight_game("Prey Upon", PREY_UPON, true);
    let (mine, theirs) = announce_fight(&mut game, "Prey Upon");
    pay(&mut game, 0, &["Forest"]);
    cast(&mut game, "Unsummon", 0);
    Driver::pick_object(&mut game, theirs);
    pay(&mut game, 0, &["Island"]);
    empty_stack(&mut game);
    assert_eq!(
        game.state.rules.objects[&mine.card].marked_damage,
        Quantity::zero()
    );
    assert_eq!(
        game.state.rules.objects[&theirs.card].zone,
        Zone::Hand { owner: PlayerId(1) }
    );
    checked(&game);
}

#[test]
fn investigate_clue_activation_sacrifices_the_artifact_and_draws() {
    let mut scenario = board(&[THRABEN_INSPECTOR]);
    scenario = add(scenario, "Thraben Inspector", 0, true);
    for _ in 0..3 {
        scenario = add(scenario, "Plains", 0, false);
    }
    let mut game = Game::new(scenario.prepare());
    cast(&mut game, "Thraben Inspector", 0);
    pay(&mut game, 0, &["Plains"]);
    empty_stack(&mut game);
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
    empty_stack(&mut game);
    assert!(game.object_id(clue.card).is_none());
    assert_eq!(
        game.state.rules.libraries[&PlayerId(0)].len(),
        library_before - 1
    );
    checked(&game);
}

/// CR 608.2c, 701.16a: "investigate twice" is two investigates. Each Clue
/// is its own creation, with its own recorded origin (CR 111.1).
#[test]
fn investigate_twice_creates_two_clues_from_two_performances() {
    let mut scenario = board(&[WAVESIFTER]);
    scenario = add(scenario, "Wavesifter", 0, true);
    for land in ["Forest", "Forest", "Forest", "Forest", "Island"] {
        scenario = add(scenario, land, 0, false);
    }
    let mut game = Game::new(scenario.prepare());
    cast(&mut game, "Wavesifter", 0);
    // Cast for its mana cost, not evoked: no additional cost.
    let decision = choice(&mut game, Reason::AdditionalCosts);
    pick(&mut game, &decision, &[]);
    pay(
        &mut game,
        0,
        &["Forest", "Forest", "Forest", "Forest", "Island"],
    );
    empty_stack(&mut game);
    let clues: Vec<_> = tokens(&game)
        .into_iter()
        .filter(|id| {
            game.copiable_definition(*id)
                .is_ok_and(|d| d.name == "Clue Token")
        })
        .collect();
    assert_eq!(clues.len(), 2, "{clues:?}");
    let origins: Vec<_> = clues
        .iter()
        .map(|clue| {
            game.state.rules.tokens[&clue.card]
                .origin
                .clone()
                .expect("a created Clue records its origin")
        })
        .collect();
    assert_eq!(origins[0].stack_id, origins[1].stack_id);
    assert_eq!(origins[0].instruction, origins[1].instruction);
    assert_ne!(origins[0].path, origins[1].path);
    assert_recoverable((&game).into());
    checked(&game);
}

#[test]
fn populate_copies_the_chosen_token_including_flying_without_temporary_stats() {
    let mut scenario = board(&[EYES_IN_THE_SKIES, WAKE_THE_REFLECTIONS]);
    for (name, hand) in [
        ("Eyes in the Skies", true),
        ("Wake the Reflections", true),
        ("Wake the Reflections", true),
        ("Giant Growth", true),
        ("Grizzly Bears", false),
        ("Forest", false),
    ] {
        scenario = add(scenario, name, 0, hand);
    }
    for _ in 0..6 {
        scenario = add(scenario, "Plains", 0, false);
    }
    let mut game = Game::new(scenario.prepare());
    cast(&mut game, "Wake the Reflections", 0);
    pay(&mut game, 0, &["Plains"]);
    empty_stack(&mut game);
    assert!(game.state.rules.tokens.is_empty());

    cast(&mut game, "Eyes in the Skies", 0);
    pay(&mut game, 0, &["Plains", "Plains", "Plains", "Plains"]);
    let decision = choice(&mut game, Reason::ResolveObjectChoice);
    let [Candidate::Object { object: first }] = decision.candidates.as_slice() else {
        panic!("expected only the newly created Bird: {decision:?}");
    };
    let first = *first;
    checked(&game);
    assert_recoverable((&game).into());
    pick(&mut game, &decision, &[Candidate::Object { object: first }]);
    empty_stack(&mut game);
    assert_eq!(game.state.rules.tokens.len(), 2);

    cast(&mut game, "Giant Growth", 0);
    Driver::pick_object(&mut game, first);
    pay(&mut game, 0, &["Forest"]);
    empty_stack(&mut game);
    assert_eq!(game.characteristics(first).unwrap().power, Some(4.into()));

    cast(&mut game, "Wake the Reflections", 0);
    pay(&mut game, 0, &["Plains"]);
    let decision = choice(&mut game, Reason::ResolveObjectChoice);
    assert_eq!(decision.candidates.len(), 2);
    assert_recoverable((&game).into());
    pick(&mut game, &decision, &[Candidate::Object { object: first }]);
    empty_stack(&mut game);
    assert_eq!(game.state.rules.tokens.len(), 3);
    let copied = game.state.rules.objects[game.state.rules.tokens.last_key_value().unwrap().0].id;
    assert_eq!(game.characteristics(copied).unwrap().power, Some(1.into()));
    assert!(
        game.current_keywords(copied)
            .contains(&KeywordAbility::Flying)
    );
    checked(&game);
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
    let mut scenario = board(&[
        PROLOGUE_TO_PHYRESIS,
        CONTENTIOUS_PLAN,
        TUNE_THE_NARRATIVE,
        TITANIAS_BOON,
    ]);
    for (name, seat, hand) in [
        ("Prologue to Phyresis", 0, true),
        ("Tune the Narrative", 1, true),
        ("Titania's Boon", 0, true),
        ("Contentious Plan", 0, true),
        ("Grizzly Bears", 0, false),
        ("Grizzly Bears", 1, false),
        ("Island", 1, false),
    ] {
        scenario = add(scenario, name, seat, hand);
    }
    for _ in 0..4 {
        scenario = add(scenario, "Island", 0, false);
        scenario = add(scenario, "Forest", 0, false);
    }
    let mut game = Game::with_trace(scenario.prepare(), TraceMode::Detailed);
    cast(&mut game, "Prologue to Phyresis", 0);
    pay(&mut game, 0, &["Island", "Island"]);
    Driver::pass(&mut game);
    cast(&mut game, "Tune the Narrative", 1);
    pay(&mut game, 1, &["Island"]);
    empty_stack(&mut game);

    cast(&mut game, "Titania's Boon", 0);
    pay(&mut game, 0, &["Forest", "Forest", "Forest", "Forest"]);
    empty_stack(&mut game);
    let permanent = card(&game, "Grizzly Bears", 0, false);
    let no_counters = card(&game, "Grizzly Bears", 1, false);

    cast(&mut game, "Contentious Plan", 0);
    pay(&mut game, 0, &["Island", "Island"]);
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
    checked(&game);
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
    checked(&game);
    empty_stack(&mut game);
    assert_eq!(
        game.state.rules.objects[&permanent.card].plus_one_counters,
        2.into()
    );
    assert_eq!(
        game.characteristics(permanent).unwrap().power,
        Some(4.into())
    );
    assert_eq!(
        game.state.rules.objects[&no_counters.card].plus_one_counters,
        0.into()
    );
    assert_eq!(game.state.rules.players[1].poison_counters, 2.into());
    assert_eq!(game.state.rules.players[1].energy_counters, 3.into());
    assert_eq!(game.state.rules.players[2].poison_counters, 1.into());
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
    checked(&game);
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
    let mut scenario = add(
        board(&[PROLOGUE_TO_PHYRESIS, CONTENTIOUS_PLAN]),
        "Contentious Plan",
        0,
        true,
    );
    for _ in 0..9 {
        scenario = add(scenario, "Prologue to Phyresis", 0, true);
    }
    for _ in 0..20 {
        scenario = add(scenario, "Island", 0, false);
    }
    let mut game = Game::new(scenario.prepare());
    for _ in 0..9 {
        cast(&mut game, "Prologue to Phyresis", 0);
        pay(&mut game, 0, &["Island", "Island"]);
        empty_stack(&mut game);
    }
    assert_eq!(game.state.rules.players[1].poison_counters, 9.into());
    assert_eq!(game.state.rules.players[2].poison_counters, 9.into());
    cast(&mut game, "Contentious Plan", 0);
    pay(&mut game, 0, &["Island", "Island"]);
    // Player-only: no permanent has a counter, so only the player pick is
    // asked, and it offers every poisoned opponent.
    crate::proliferate(
        &mut game,
        0,
        &[],
        Some((&[PlayerId(1), PlayerId(2), PlayerId(3)], &[PlayerId(1)])),
    );
    empty_stack(&mut game);
    assert_eq!(
        game.live_players(),
        vec![PlayerId(0), PlayerId(2), PlayerId(3)]
    );
    assert_eq!(game.state.rules.players[2].poison_counters, 9.into());
    checked(&game);
}

/// CR 701.34a, 800.4a: players who have left are not offered; the one
/// remaining player with a counter is still asked, and choosing no player
/// adds nothing.
#[test]
fn proliferate_asks_about_one_live_player_and_allows_choosing_none() {
    let mut scenario = add(
        board(&[PROLOGUE_TO_PHYRESIS, CONTENTIOUS_PLAN]),
        "Prologue to Phyresis",
        0,
        true,
    );
    scenario = add(scenario, "Contentious Plan", 0, true);
    for _ in 0..4 {
        scenario = add(scenario, "Island", 0, false);
    }
    let mut game = Game::new(scenario.prepare());
    cast(&mut game, "Prologue to Phyresis", 0);
    pay(&mut game, 0, &["Island", "Island"]);
    empty_stack(&mut game);
    game.concede(PlayerId(2)).unwrap();
    game.concede(PlayerId(3)).unwrap();
    empty_stack(&mut game);
    assert_eq!(game.live_players(), vec![PlayerId(0), PlayerId(1)]);
    cast(&mut game, "Contentious Plan", 0);
    pay(&mut game, 0, &["Island", "Island"]);
    crate::proliferate(&mut game, 0, &[], Some((&[PlayerId(1)], &[])));
    empty_stack(&mut game);
    assert_eq!(game.state.rules.players[1].poison_counters, 1.into());
    checked(&game);
}

fn battlefield(game: &Game, name: &str, player: u8) -> Vec<ObjectId> {
    let mut found: Vec<_> = game
        .state
        .rules
        .objects
        .values()
        .filter(|object| {
            object.zone == Zone::Battlefield
                && object.controller == PlayerId(player)
                && game
                    .copiable_definition(object.id)
                    .is_ok_and(|d| d.name == name)
        })
        .map(|object| object.id)
        .collect();
    found.sort_by_key(|id| id.card.0);
    found
}

fn counters(game: &Game, object: ObjectId) -> (Quantity, Quantity) {
    let current = game.current(object).unwrap();
    (
        current.plus_one_counters.clone(),
        current.counter_count(&mtg_contracts::kir::CounterKind::MinusOneMinusOne),
    )
}

/// Contagion Engine, "Proliferate twice": CR 608.2c, 701.34a. Each pass is a
/// whole proliferate, the second choosing anew and seeing the counters the
/// first gave; nothing is checked between them (CR 704.3), so a creature
/// the first pass leaves at 0 toughness is still there to be chosen again,
/// and dies only once the ability has resolved (CR 704.5f).
#[test]
fn contagion_engine_proliferates_twice_each_pass_whole() {
    let mut scenario = board(&[PROLOGUE_TO_PHYRESIS, TITANIAS_BOON, CONTAGION_ENGINE]);
    for (name, seat, hand) in [
        ("Prologue to Phyresis", 0, true),
        ("Titania's Boon", 0, true),
        ("Contagion Engine", 0, true),
        ("Grizzly Bears", 0, false),
        ("Grizzly Bears", 0, false),
        ("Grizzly Bears", 0, false),
        ("Grizzly Bears", 1, false),
    ] {
        scenario = add(scenario, name, seat, hand);
    }
    for _ in 0..12 {
        scenario = add(scenario, "Island", 0, false);
    }
    for _ in 0..4 {
        scenario = add(scenario, "Forest", 0, false);
    }
    let mut game = Game::with_trace(scenario.prepare(), TraceMode::Detailed);
    cast(&mut game, "Prologue to Phyresis", 0);
    pay(&mut game, 0, &["Island", "Island"]);
    empty_stack(&mut game);
    cast(&mut game, "Titania's Boon", 0);
    pay(&mut game, 0, &["Forest", "Forest", "Forest", "Forest"]);
    empty_stack(&mut game);
    cast(&mut game, "Contagion Engine", 0);
    pay(&mut game, 0, &["Island"; 6]);
    let targets = loop {
        let request = Driver::request(&mut game, 1);
        if matches!(request.reason, Reason::Targets { .. }) {
            break request;
        }
        assert_eq!(request.reason, Reason::Priority, "{request:?}");
        Driver::pass(&mut game);
    };
    pick(
        &mut game,
        &targets,
        &[Candidate::Player {
            player: PlayerId(1),
        }],
    );
    empty_stack(&mut game);
    let [both, first, neither] = battlefield(&game, "Grizzly Bears", 0)[..] else {
        panic!("three Bears for seat 0");
    };
    let [shrinking] = battlefield(&game, "Grizzly Bears", 1)[..] else {
        panic!("one Bears for seat 1");
    };
    for bears in [both, first, neither] {
        assert_eq!(counters(&game, bears), (1.into(), 0.into()));
    }
    assert_eq!(counters(&game, shrinking), (0.into(), 1.into()));
    let opponents = [PlayerId(1), PlayerId(2), PlayerId(3)];

    let engine = card(&game, "Contagion Engine", 0, false);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: engine,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    pay(&mut game, 0, &["Island"; 4]);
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
    let pending = Driver::request(&mut game, u64::MAX);
    assert_eq!(pending.reason, Reason::OptionalEffect, "{pending:?}");
    assert!(!game.state.rules.stack.is_empty());
    assert_eq!(counters(&game, both), (2.into(), 0.into()));
    assert_eq!(counters(&game, first), (2.into(), 0.into()));
    assert_eq!(counters(&game, neither), (1.into(), 0.into()));
    assert_eq!(counters(&game, shrinking), (0.into(), 2.into()));
    assert_eq!(
        game.characteristics(shrinking).unwrap().toughness,
        Some(0.into())
    );
    assert_eq!(game.state.rules.players[1].poison_counters, 2.into());
    checked(&game);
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
    empty_stack(&mut game);
    assert_eq!(counters(&game, both), (3.into(), 0.into()));
    assert_eq!(counters(&game, first), (2.into(), 0.into()));
    assert_eq!(counters(&game, neither), (1.into(), 0.into()));
    // CR 704.5f: the 0-toughness Bears dies once the ability has resolved.
    assert!(battlefield(&game, "Grizzly Bears", 1).is_empty());
    assert_eq!(game.state.rules.players[1].poison_counters, 3.into());
    assert_eq!(game.state.rules.players[2].poison_counters, 1.into());
    assert_eq!(game.state.rules.players[3].poison_counters, 1.into());
    assert_recoverable((&game).into());
    checked(&game);
}

/// "proliferate, then proliferate again" lowers to the same two whole
/// passes, each with its own bound names.
#[test]
fn roalesk_dies_trigger_lowers_as_two_separate_proliferates() {
    let mtg_compiler::CompileResult::Lowered { definition } = compile(ROALESK) else {
        panic!("Roalesk lowers whole");
    };
    let rendered = serde_json::to_value(&definition.triggered)
        .unwrap()
        .to_string();
    assert_eq!(
        rendered
            .matches("\"verb\":\"add_existing_counters\"")
            .count(),
        2,
        "{rendered}"
    );
}

#[test]
fn keyword_action_allowlist_preserves_residual_clauses() {
    assert!(matches!(
        compile(KARN_S_BASTION),
        mtg_compiler::CompileResult::Lowered { .. }
    ));
    assert!(matches!(
        compile(CONSULATE_SURVEILLANCE),
        mtg_compiler::CompileResult::Unsupported { .. }
    ));
}

/// CR 122.1a, 613.4c, 701.34a: the counter stays on a land after its
/// animation wears off, and proliferate can still choose the land.
#[test]
fn proliferate_can_choose_an_unanimated_permanent_with_a_counter() {
    let mut scenario = board(&[
        record!("09a1ab1b-d9f0-4a2a-a448-3190f85006e4"), // Natural Affinity
        record!("1ba59349-a162-4444-b3e0-cddfc01ef03b"), // Rubblebelt Maverick
        KARN_S_BASTION,
    ])
    .card(
        "Rubblebelt Maverick",
        0,
        0,
        Zone::Graveyard { owner: PlayerId(0) },
    );
    scenario = add(scenario, "Natural Affinity", 0, true);
    scenario = add(scenario, "Karn's Bastion", 0, false);
    for _ in 0..8 {
        scenario = add(scenario, "Forest", 0, false);
    }
    let mut game = Game::new(scenario.prepare());
    let land = card(&game, "Forest", 0, false);
    let maverick = game
        .state
        .rules
        .objects
        .values()
        .find(|o| o.zone == (Zone::Graveyard { owner: PlayerId(0) }))
        .unwrap()
        .id;
    cast(&mut game, "Natural Affinity", 0);
    pay(&mut game, 0, &["Forest", "Forest", "Forest"]);
    empty_stack(&mut game);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: maverick,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pick_object(&mut game, land);
    pay(&mut game, 0, &["Forest"]);
    empty_stack(&mut game);
    assert_eq!(game.characteristics(land).unwrap().power, Some(3.into()));

    let first_turn = game.state.rules.turn.number;
    for _ in 0..60 {
        let decision = Driver::request(&mut game, 1);
        match decision.reason {
            Reason::Priority
                if game.state.rules.turn.number > first_turn && decision.player == PlayerId(0) =>
            {
                break;
            }
            Reason::Priority => Driver::pass(&mut game),
            Reason::Attackers => {
                let answer = decision.attack(vec![]);
                game.respond(decision.player, decision.id, answer).unwrap();
            }
            reason => panic!("unexpected turn boundary {reason:?}"),
        }
    }
    assert!(game.state.rules.turn.number > first_turn);
    assert_eq!(game.characteristics(land).unwrap().power, None);
    let bastion = card(&game, "Karn's Bastion", 0, false);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: bastion,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    pay(&mut game, 0, &["Forest", "Forest", "Forest", "Forest"]);
    crate::proliferate(&mut game, 0, &[(land, true)], None);
    empty_stack(&mut game);
    assert_eq!(game.characteristics(land).unwrap().power, None);
    assert_eq!(
        game.state.rules.objects[&land.card].plus_one_counters,
        2.into()
    );
    checked(&game);
}

/// CR 701.36, 707.2: an animated Clue can be chosen. The resulting Clue
/// retains its printed activated ability and enters as a noncreature.
#[test]
fn populate_copies_an_animated_clues_artifact_values() {
    let mut scenario = board(&[
        THRABEN_INSPECTOR,
        WAKE_THE_REFLECTIONS,
        record!("4acacdd2-a736-43a2-ad67-891b9bd124f8"), // Alloy Animist
    ]);
    for (name, hand) in [
        ("Thraben Inspector", true),
        ("Wake the Reflections", true),
        ("Alloy Animist", false),
    ] {
        scenario = add(scenario, name, 0, hand);
    }
    for _ in 0..4 {
        scenario = add(scenario, "Plains", 0, false);
    }
    for _ in 0..3 {
        scenario = add(scenario, "Forest", 0, false);
    }
    let mut game = Game::new(scenario.prepare());
    cast(&mut game, "Thraben Inspector", 0);
    pay(&mut game, 0, &["Plains"]);
    empty_stack(&mut game);
    let original = card(&game, "Clue Token", 0, false);
    let animist = card(&game, "Alloy Animist", 0, false);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: animist,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pick_object(&mut game, original);
    pay(&mut game, 0, &["Forest", "Forest", "Forest"]);
    empty_stack(&mut game);
    assert_eq!(
        game.characteristics(original).unwrap().power,
        Some(4.into())
    );

    cast(&mut game, "Wake the Reflections", 0);
    pay(&mut game, 0, &["Plains"]);
    let decision = choice(&mut game, Reason::ResolveObjectChoice);
    assert_eq!(
        decision.candidates,
        vec![Candidate::Object { object: original }]
    );
    pick(
        &mut game,
        &decision,
        &[Candidate::Object { object: original }],
    );
    empty_stack(&mut game);
    let copied = game.state.rules.objects[game.state.rules.tokens.last_key_value().unwrap().0].id;
    let printed = game.characteristics(copied).unwrap();
    assert_eq!(printed.kind, CardKind::Artifact);
    assert_eq!(printed.power, None);
    checked(&game);

    let library_before = game.state.rules.libraries[&PlayerId(0)].len();
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: copied,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    pay(&mut game, 0, &["Plains", "Plains"]);
    empty_stack(&mut game);
    assert!(game.object_id(copied.card).is_none());
    assert_eq!(
        game.state.rules.libraries[&PlayerId(0)].len(),
        library_before - 1
    );
    assert_eq!(
        game.characteristics(original).unwrap().power,
        Some(4.into())
    );
    checked(&game);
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

/// Cast `creature`, then put Oltec Matterweaver's cast trigger on the
/// stack with `mask`, targeting `target` for the copy mode.
fn cast_with_oltec(
    game: &mut Game,
    creature: &str,
    lands: &[&str],
    mask: u8,
    target: Option<ObjectId>,
) -> Decision<Rules> {
    cast(game, creature, 0);
    pay(game, 0, lands);
    let modes = choice(game, Reason::ChooseModes);
    let mode = modes
        .candidates
        .iter()
        .find(|c| matches!(c, Candidate::Modes { mask: offered, .. } if *offered == mask))
        .unwrap_or_else(|| panic!("mode {mask} not offered: {modes:?}"))
        .clone();
    game.respond(modes.player, modes.id, modes.pick_one(&mode).unwrap())
        .unwrap();
    if let Some(target) = target {
        let targets = Driver::request(game, 1);
        assert!(
            matches!(targets.reason, Reason::Targets { .. }),
            "{targets:?}"
        );
        game.respond(
            targets.player,
            targets.id,
            targets
                .pick_one(&Candidate::Object { object: target })
                .unwrap(),
        )
        .unwrap();
    }
    modes
}

#[test]
fn copy_of_target_artifact_token_copies_a_clue_and_a_copy_of_it() {
    let mut scenario = board(&[OLTEC_MATTERWEAVER, THRABEN_INSPECTOR]);
    scenario = add(scenario, "Oltec Matterweaver", 0, false);
    scenario = add(scenario, "Thraben Inspector", 0, true);
    for _ in 0..3 {
        scenario = add(scenario, "Grizzly Bears", 0, true);
    }
    scenario = add(scenario, "Plains", 0, false);
    for _ in 0..8 {
        scenario = add(scenario, "Forest", 0, false);
    }
    let mut game = Game::with_trace(scenario.prepare(), TraceMode::Detailed);

    // CR 115.1, 700.2a: with no artifact token, the copy mode has no legal
    // target and is not offered.
    let modes = cast_with_oltec(&mut game, "Thraben Inspector", &["Plains"], 1, None);
    assert!(
        !modes
            .candidates
            .iter()
            .any(|c| matches!(c, Candidate::Modes { mask: 2, .. })),
        "{modes:?}"
    );
    empty_stack(&mut game);
    let [gnome, clue] = tokens(&game)[..] else {
        panic!("expected a Gnome and a Clue: {:?}", tokens(&game));
    };
    let clue_types = game.characteristics(clue).unwrap();
    assert_eq!(clue_types.kind, CardKind::Artifact);
    assert!(!clue_types.additional_types.contains(&CardKind::Creature));

    // CR 608.2b: an original that left before resolution is not copied.
    let mut departed = game.fork();
    cast_with_oltec(
        &mut departed,
        "Grizzly Bears",
        &["Forest", "Forest"],
        2,
        Some(clue),
    );
    Driver::action(
        &mut departed,
        Action::ActivateAbility {
            object: clue,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    pay(&mut departed, 0, &["Forest", "Forest"]);
    empty_stack(&mut departed);
    assert_eq!(tokens(&departed), vec![gnome]);
    checked(&departed);
    assert_recoverable((&departed).into());

    // CR 111.1, 707.2: the copy is a Clue with the original's copiable
    // values, created by Oltec Matterweaver's controller.
    cast_with_oltec(
        &mut game,
        "Grizzly Bears",
        &["Forest", "Forest"],
        2,
        Some(clue),
    );
    assert_recoverable((&game).into());
    empty_stack(&mut game);
    let [_, _, copy] = tokens(&game)[..] else {
        panic!("expected one copied Clue: {:?}", tokens(&game));
    };
    let original = game.copiable_definition(clue).unwrap().clone();
    let copied = game.copiable_definition(copy).unwrap().clone();
    assert_eq!(copied.name, original.name);
    assert_eq!(copied.characteristics, original.characteristics);
    assert_eq!(copied.activated, original.activated);
    assert_eq!(game.state.rules.objects[&copy.card].controller, PlayerId(0));
    checked(&game);

    // CR 707.2-3: a copy of the copy has the same copiable values.
    cast_with_oltec(
        &mut game,
        "Grizzly Bears",
        &["Forest", "Forest"],
        2,
        Some(copy),
    );
    empty_stack(&mut game);
    let [_, _, _, second] = tokens(&game)[..] else {
        panic!("expected a copy of the copy: {:?}", tokens(&game));
    };
    let twice = game.copiable_definition(second).unwrap().clone();
    assert_eq!(twice.name, original.name);
    assert_eq!(twice.characteristics, original.characteristics);
    assert_eq!(twice.activated, original.activated);
    checked(&game);
    assert_recoverable((&game).into());

    // A copy recorded for a source with no copy recipe is refused.
    reject(
        &game,
        |state| {
            state["tokens"][clue.card.0.to_string()]["spec"] =
                serde_json::json!({ "original": gnome });
        },
        "token copy provenance",
    );
}

/// The synthetic creator has convoke so that the copy witness distinguishes a
/// canonical token recipe from a clone of its creator (CR 111.3, 707.2).
#[test]
fn matterweaver_copies_bloods_activation_and_no_creator_traits() {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [BLOOD_FOUNTAIN, OLTEC_MATTERWEAVER] {
        let mtg_compiler::CompileResult::Lowered { mut definition } = compile(raw) else {
            panic!("expected lowered copy witness");
        };
        if definition.name == "Blood Fountain" {
            definition.convoke = true;
            definition.capabilities = definition.requirements();
        }
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut scenario = Board::new(catalog, "blood-copy-witness")
        .step(TurnStep::PrecombatMain)
        .libraries("Forest", 6);
    for name in [
        "Blood Fountain",
        "Oltec Matterweaver",
        "Grizzly Bears",
        "Island",
    ] {
        scenario = add(scenario, name, 0, true);
    }
    scenario = add(scenario, "Swamp", 0, false);
    scenario = add(scenario, "Plains", 0, false);
    for _ in 0..5 {
        scenario = add(scenario, "Forest", 0, false);
    }
    let mut game = Game::with_trace(scenario.prepare(), TraceMode::Detailed);
    cast(&mut game, "Blood Fountain", 0);
    pay(&mut game, 0, &["Swamp"]);
    empty_stack(&mut game);
    let source = card(&game, "Blood Fountain", 0, false);
    let original = card(&game, "Blood Token", 0, false);
    assert!(game.copiable_definition(source).unwrap().convoke);
    cast(&mut game, "Oltec Matterweaver", 0);
    pay(&mut game, 0, &["Plains", "Forest", "Forest"]);
    empty_stack(&mut game);
    cast_with_oltec(
        &mut game,
        "Grizzly Bears",
        &["Forest", "Forest"],
        2,
        Some(original),
    );
    empty_stack(&mut game);
    let [first, copy] = tokens(&game)[..] else {
        panic!("expected original and copied Blood");
    };
    assert_eq!(first, original);
    assert_ne!(copy, original);
    for token in [original, copy] {
        let c = game.characteristics(token).unwrap();
        assert_eq!(c.kind, CardKind::Artifact);
        assert!(c.additional_types.is_empty());
        assert_eq!(c.subtypes, ["Blood"]);
        assert_eq!(
            game.state.rules.objects[&token.card].controller,
            PlayerId(0)
        );
        assert_eq!(game.state.rules.cards[&token.card].owner, PlayerId(0));
        let definition = game.copiable_definition(token).unwrap();
        assert!(!definition.convoke);
        assert_eq!(
            *definition,
            PredefinedToken::Blood.definition(format!("token:{}", token.card.0)),
        );
    }
    assert_recoverable((&game).into());
    let discard = card(&game, "Island", 0, true);
    let library_before = game.state.rules.libraries[&PlayerId(0)].len();
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: copy,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    pay(&mut game, 0, &["Forest"]);
    let choice = Driver::request(&mut game, 1);
    assert_eq!(
        choice.reason,
        Reason::ChosenObjectCost {
            action: CostChoiceAction::Discard
        }
    );
    Driver::pick_object(&mut game, discard);
    let order = Driver::request(&mut game, 1);
    assert_eq!(order.reason, Reason::OrderCosts);
    pick(
        &mut game,
        &order,
        &[Candidate::CostTerm {
            order: vec![0, 1, 2],
        }],
    );
    empty_stack(&mut game);
    assert_eq!(tokens(&game), [original]);
    assert_eq!(
        game.state.rules.graveyards[0],
        [Driver::object(&game, discard.card.0)]
    );
    assert_eq!(
        game.state.rules.libraries[&PlayerId(0)].len(),
        library_before - 1
    );
    assert_recoverable((&game).into());
}

#[test]
fn matterweaver_treasure_copy_reverses_its_exile_with_rest_in_peace() {
    let mut scenario = board(&[OLTEC_MATTERWEAVER, RAPACIOUS_DRAGON, REST_IN_PEACE]);
    for name in ["Rapacious Dragon", "Grizzly Bears", "Murder"] {
        scenario = add(scenario, name, 0, true);
    }
    scenario = add(scenario, "Oltec Matterweaver", 0, false);
    scenario = add(scenario, "Rest in Peace", 1, false);
    scenario = add(scenario, "Grizzly Bears", 1, false);
    scenario = add(scenario, "Mountain", 0, false);
    for _ in 0..6 {
        scenario = add(scenario, "Forest", 0, false);
    }
    let mut game = Game::with_trace(scenario.prepare(), TraceMode::Detailed);
    cast_with_oltec(
        &mut game,
        "Rapacious Dragon",
        &["Mountain", "Forest", "Forest", "Forest", "Forest"],
        1,
        None,
    );
    empty_stack(&mut game);
    let original = card(&game, "Treasure Token", 0, false);
    cast_with_oltec(
        &mut game,
        "Grizzly Bears",
        &["Forest", "Forest"],
        2,
        Some(original),
    );
    empty_stack(&mut game);
    let copy = *tokens(&game).last().unwrap();
    assert_ne!(original, copy);
    let before = game.current(copy).unwrap().clone();
    let history = game.state.rules.history.clone();
    let pending = game.state.rules.pending_triggers.clone();
    let mana = game.state.rules.players[0].mana.clone();

    cast(&mut game, "Murder", 0);
    let victim = card(&game, "Grizzly Bears", 1, false);
    Driver::pick_object(&mut game, victim);
    let payment = Driver::request(&mut game, 1);
    let source = payment
        .index(&Candidate::Action {
            action: Action::ActivateMana { object: copy },
        })
        .unwrap();
    Driver::answer(
        &mut game,
        1,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    );
    let color = Driver::request(&mut game, 1);
    pick(&mut game, &color, &[Candidate::Color { color: Color::B }]);
    Driver::request(&mut game, 1);
    assert_eq!(game.state.rules.objects[&copy.card].zone, Zone::Exile);
    assert_recoverable_pending(&game);
    Driver::pay(&mut game, &[]);
    empty_stack(&mut game);
    assert_eq!(game.current(copy).unwrap(), &before);
    assert_eq!(game.state.rules.history, history);
    assert_eq!(game.state.rules.pending_triggers, pending);
    assert_eq!(game.state.rules.players[0].mana, mana);
    assert_recoverable((&game).into());
}

#[test]
fn populate_with_doubling_season_creates_two_copies() {
    let mut scenario = board(&[EYES_IN_THE_SKIES, WAKE_THE_REFLECTIONS, DOUBLING_SEASON]);
    scenario = add(scenario, "Doubling Season", 0, false);
    scenario = add(scenario, "Eyes in the Skies", 0, true);
    scenario = add(scenario, "Wake the Reflections", 0, true);
    for _ in 0..5 {
        scenario = add(scenario, "Plains", 0, false);
    }
    let mut game = Game::new(scenario.prepare());
    cast(&mut game, "Eyes in the Skies", 0);
    pay(&mut game, 0, &["Plains", "Plains", "Plains", "Plains"]);
    let decision = choice(&mut game, Reason::ResolveObjectChoice);
    assert_eq!(decision.candidates.len(), 2);
    let bird = decision.candidates[0].clone();
    pick(&mut game, &decision, &[bird]);
    empty_stack(&mut game);
    // CR 614.1a: the replacement doubles each creation, the copy included.
    assert_eq!(tokens(&game).len(), 4);

    cast(&mut game, "Wake the Reflections", 0);
    pay(&mut game, 0, &["Plains"]);
    let decision = choice(&mut game, Reason::ResolveObjectChoice);
    assert_eq!(decision.candidates.len(), 4);
    let first = decision.candidates[0].clone();
    pick(&mut game, &decision, &[first]);
    empty_stack(&mut game);
    assert_eq!(tokens(&game).len(), 6);
    checked(&game);
    assert_recoverable((&game).into());
}

#[test]
fn copies_of_nontoken_or_modified_originals_reject_by_name() {
    let result = compile(ELECTRODUPLICATE);
    let mtg_compiler::CompileResult::Unsupported { reason, .. } = &result else {
        panic!("expected a located rejection: {result:?}");
    };
    assert_eq!(reason, "operand:token:copy_of:except");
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
    empty_stack(game);
}

fn populate(game: &mut Game, original: ObjectId, offered: usize) {
    cast(game, "Wake the Reflections", 0);
    pay(game, 0, &["Plains"]);
    let decision = choice(game, Reason::ResolveObjectChoice);
    assert_eq!(decision.candidates.len(), offered, "{decision:?}");
    pick(game, &decision, &[Candidate::Object { object: original }]);
    empty_stack(game);
}

/// CR 701.36a, 707.8a, 712.18: Jin-Gitaxias copies a Thraben Gargoyle
/// spell into a token, which transforms. Populating that token creates a
/// double-faced token with both faces that enters back face up; a copy of
/// that copy does too. A front-up copy made before the transform keeps its
/// values and can transform itself. Each copy survives restore after its
/// original has ceased to exist (CR 704.5d).
#[test]
fn populate_copies_a_transformed_token_back_face_up_with_both_faces() {
    // Murder ("Destroy target creature.") is in the witness catalog.
    let mut scenario = board(&[WAKE_THE_REFLECTIONS, JIN_GITAXIAS, THRABEN_GARGOYLE]);
    scenario = add(scenario, "Jin-Gitaxias, Progress Tyrant", 0, false);
    scenario = add(scenario, "Thraben Gargoyle", 0, true);
    for _ in 0..3 {
        scenario = add(scenario, "Wake the Reflections", 0, true);
    }
    scenario = add(scenario, "Murder", 0, true);
    for _ in 0..16 {
        scenario = add(scenario, "Plains", 0, false);
    }
    for _ in 0..3 {
        scenario = add(scenario, "Swamp", 0, false);
    }
    let mut game = Game::with_trace(scenario.prepare(), TraceMode::Detailed);
    let (gargoyle, stonewing) = (
        "Thraben Gargoyle".to_string(),
        Some("Stonewing Antagonizer".to_string()),
    );

    // CR 707.10: Jin-Gitaxias copies the artifact spell; the copy resolves
    // into a token Gargoyle with both faces, front face up.
    cast(&mut game, "Thraben Gargoyle", 0);
    pay(&mut game, 0, &["Plains"]);
    empty_stack(&mut game);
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

    // CR 712.18: the original transforms; the earlier copy keeps its values.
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
    checked(&game);
    assert_recoverable((&game).into());

    // CR 707.2-3: a copy of that copy is the same, back face up.
    populate(&mut game, back_copy, 3);
    let [_, _, _, copy_of_copy] = tokens(&game)[..] else {
        panic!("expected a copy of the copy: {:?}", tokens(&game));
    };
    assert_eq!(faces(&game, copy_of_copy), faces(&game, back_copy));

    // CR 712.18: the front-up copy has both faces and transforms itself.
    transform(&mut game, front_copy);
    assert_eq!(faces(&game, front_copy).0, CardFace::Back);

    // CR 704.5d: the transformed original ceases to exist; its copies keep
    // their values and restore.
    cast(&mut game, "Murder", 0);
    Driver::pick_object(&mut game, first);
    pay(&mut game, 0, &["Swamp", "Swamp", "Swamp"]);
    empty_stack(&mut game);
    assert!(game.object_id(first.card).is_none());
    assert_eq!(faces(&game, back_copy).0, CardFace::Back);
    checked(&game);
    assert_recoverable((&game).into());
}
