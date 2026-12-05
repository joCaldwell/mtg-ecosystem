//! CR 400.7, 514.2, 614.4–6, 616.1, 700.4 and 903.9a.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;
use mtg_witness::equipped::{cast, pay_to_priority};

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const LAVA_COIL: &str = record!("fa71db44-5181-4c51-8b24-7fbedf36e3ca");
const MAGMA_SPRAY: &str = record!("fe16f1ab-58b4-4452-abe4-cbd9addd348f");
const DRAGONFIRE: &str = record!("d14f313c-fea6-49c4-8197-5b74ee584a6b");
const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
const ENSOUL: &str = record!("02628058-c9d8-4265-afd1-3fb697ec89f7");
const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
const FLICKER: &str = record!("ad0070db-6454-41cb-861f-8f5b8fc2a3b8");
const ISAMARU: &str = record!("cfb756dd-6fe1-430a-8f04-8b10cac62a86");
const VERDICT: &str = record!("0230de18-8d15-4cfa-9d42-7ccddd9f9570");
const LIFES_LEGACY: &str = record!("cb7baa46-7963-4d45-9a6e-e3c34db3c0e6");
const MAYHEM_DEVIL: &str = record!("4709f11c-aef8-45ac-b2bf-e640c568dfac");
const BLOOD_ARTIST: &str = record!("310f141c-7f37-4729-aed6-dd9c09db448d");
const MENDING_TOUCH: &str = record!("e3172ac0-213c-4da4-8b7a-8f84bc237cde");
const RAISE_THE_ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const SKULLCRACK: &str = record!("a6fc0b0c-9ba2-47f2-ab92-26fd20d0f86d");
const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const Q: u64 = u64::MAX;

fn board(records: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for record in [LAVA_COIL, MAGMA_SPRAY, DRAGONFIRE, JACE]
        .iter()
        .chain(records)
    {
        let result = mtg_witness::compile_pinned(record);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("{result:?}");
        };
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "installed-move-replacement")
        .step(TurnStep::PrecombatMain)
        .seats(2)
}

fn game(board: Board) -> Game {
    let mut g = Game::with_trace(board.libraries("Island", 10).prepare(), TraceMode::Detailed);
    Driver::request(&mut g, Q);
    g
}

fn observe(g: &Game, viewer: PlayerId) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(obs)) =
        g.observe(viewer, Budget::unlimited())
    else {
        panic!("expected observation");
    };
    obs
}

fn replacement(g: &Game, viewer: PlayerId) -> VisibleEffect {
    let effects = observe(g, viewer).view.effects;
    let mut rows = effects
        .into_iter()
        .filter(|row| matches!(row, VisibleEffect::MoveReplacement { .. }));
    let row = rows.next().expect("installed move replacement");
    assert!(rows.next().is_none());
    row
}

fn target(g: &Game, id: u32) -> TargetEntity {
    TargetEntity::Object {
        object: Driver::object(g, id),
    }
}

fn checkpoint(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

#[test]
fn installed_move_replacement_exiles_lethal_creatures_and_zero_loyalty_planeswalkers() {
    for (spell, name) in [
        ("Lava Coil", "Grizzly Bears"),
        ("Scorching Dragonfire", "Jace Beleren"),
    ] {
        let mut g = game(
            board(&[])
                .permanent_or_hand(spell, 0, 0, true)
                .permanent_or_hand(name, 1, 1, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false),
        );
        let TargetEntity::Object { object } = target(&g, 1) else {
            unreachable!()
        };
        let before = observe(&g, P0);
        let announced = before
            .view
            .objects
            .iter()
            .find(|row| {
                row.names
                    .as_ref()
                    .is_some_and(|names| names.iter().any(|candidate| candidate == name))
            })
            .expect("visible target")
            .handle
            .clone();
        cast(&mut g, Q, 0, vec![TargetEntity::Object { object }]);
        assert_eq!(g.zone(Driver::object(&g, 1)), Some(Zone::Exile));
        let VisibleEffect::MoveReplacement { target, origin, .. } = replacement(&g, P0) else {
            unreachable!()
        };
        assert_eq!(target.announced, announced);
        assert_eq!(target.current, None);
        assert_eq!(origin.source.current, None);
        checkpoint(&g);
    }
}

#[test]
fn installed_move_replacement_commander_choice_follows_exile() {
    let mut g = game(
        board(&[ISAMARU])
            .permanent_or_hand("Lava Coil", 0, 0, true)
            .permanent_or_hand("Isamaru, Hound of Konda", 1, 1, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .commander(CardId(1)),
    );
    let selected = target(&g, 1);
    Driver::cast(&mut g, CardId(0));
    pay_to_priority(&mut g, Q, vec![selected]);
    let decision = loop {
        let d = Driver::request(&mut g, Q);
        if d.reason != Reason::Priority {
            break d;
        }
        let answer = mtg_witness::temporary::pass(&d);
        g.respond(d.player, d.id, answer).unwrap();
    };
    assert_eq!(decision.player, P1);
    assert!(matches!(
        decision.reason,
        Reason::CommanderReturn {
            destination: Zone::Exile,
            ..
        }
    ));
    assert_eq!(g.zone(Driver::object(&g, 1)), Some(Zone::Exile));
    checkpoint(&g);
    let answer = decision
        .pick_one(&Candidate::Flag {
            flag: Flag::CommandZone,
        })
        .unwrap();
    g.respond(decision.player, decision.id, answer).unwrap();
    Driver::request(&mut g, Q);
    assert_eq!(
        g.zone(Driver::object(&g, 1)),
        Some(Zone::Command { owner: P1 })
    );
    checkpoint(&g);
}

#[test]
fn installed_move_replacement_follows_identity_after_animation_ends() {
    let mut g = game(
        board(&[ENSOUL, DISENCHANT])
            .permanent_or_hand("Ensoul Artifact", 0, 0, true)
            .permanent_or_hand("Magma Spray", 0, 0, true)
            .permanent_or_hand("Disenchant", 0, 0, true)
            .permanent_or_hand("Disenchant", 0, 0, true)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false),
    );
    let ring = target(&g, 4);
    cast(&mut g, Q, 0, vec![ring]);
    cast(&mut g, Q, 1, vec![ring]);
    let VisibleEffect::MoveReplacement { target: live, .. } = replacement(&g, P0) else {
        unreachable!()
    };
    assert_eq!(live.current, Some(live.announced.clone()));
    let raw = g.snapshot().unwrap();
    let snapshot: serde_json::Value = serde_json::from_str(&raw).unwrap();
    checkpoint(&g);
    for field in ["target", "duration"] {
        let mut forged = snapshot.clone();
        let effect = &mut forged["state"]["effects"][0];
        if field == "target" {
            let incarnation = &mut effect["kind"]["target"]["incarnation"];
            *incarnation = (incarnation.as_u64().unwrap() + 1).into();
        } else {
            let turn = &mut effect["duration"]["turn"];
            *turn = (turn.as_u64().unwrap() + 1).into();
        }
        forged["state_sha256"] = mtg_contracts::digest(&forged["state"]).unwrap().into();
        assert!(Game::restore(g.prepared.as_ref().clone(), &forged.to_string()).is_err());
    }
    let ensoul = target(&g, 0);
    cast(&mut g, Q, 2, vec![ensoul]);
    assert_eq!(
        replacement(&g, P0),
        replacement(&restore_snapshot(&g, &g.snapshot().unwrap()), P0)
    );
    assert_eq!(target(&g, 4), ring);
    cast(&mut g, Q, 3, vec![ring]);
    assert_eq!(g.zone(Driver::object(&g, 4)), Some(Zone::Exile));
    let VisibleEffect::MoveReplacement {
        target: retired, ..
    } = replacement(&g, P0)
    else {
        unreachable!()
    };
    assert_eq!(retired.announced, live.announced);
    assert_eq!(retired.current, None);
    checkpoint(&g);
}

#[test]
fn installed_move_replacement_stays_with_the_original_incarnation_after_blink() {
    let mut g = game(
        board(&[FLICKER])
            .permanent_or_hand("Magma Spray", 0, 0, true)
            .permanent_or_hand("Ghostly Flicker", 0, 0, true)
            .permanent_or_hand("Colossal Dreadmaw", 0, 0, false)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false),
    );
    let old = target(&g, 2);
    cast(&mut g, Q, 0, vec![old]);
    let VisibleEffect::MoveReplacement { target: live, .. } = replacement(&g, P0) else {
        unreachable!()
    };
    Driver::cast(&mut g, CardId(1));
    let ask = Driver::request(&mut g, Q);
    let picks = [2, 3].map(|id| {
        ask.index(&Candidate::Object {
            object: Driver::object(&g, id),
        })
        .unwrap()
    });
    g.respond(
        ask.player,
        ask.id,
        Answer::Pick {
            picks: vec![picks.to_vec()],
        },
    )
    .unwrap();
    Driver::pay(&mut g, &[5, 6, 7]);
    pass_to_resolution(&mut g);
    assert_ne!(target(&g, 2), old);
    let VisibleEffect::MoveReplacement {
        target: retired, ..
    } = replacement(&g, P0)
    else {
        unreachable!()
    };
    assert_eq!(retired.announced, live.announced);
    assert_eq!(retired.current, None);
    assert_eq!(g.zone(Driver::object(&g, 2)), Some(Zone::Battlefield));
    checkpoint(&g);
}

fn pass_to_resolution(g: &mut Game) {
    for _ in 0..16 {
        let decision = Driver::request(g, Q);
        assert_eq!(decision.reason, Reason::Priority, "{decision:?}");
        if g.state.rules.stack.is_empty() {
            return;
        }
        let answer = mtg_witness::temporary::pass(&decision);
        g.respond(decision.player, decision.id, answer).unwrap();
    }
    panic!("stack did not resolve");
}

#[test]
fn installed_move_replacement_is_settled_once_per_simultaneous_departure() {
    for rest_in_peace in [false, true] {
        let mut setup = board(&[VERDICT, super::move_replacements::RIP])
            .permanent_or_hand("Magma Spray", 0, 0, true)
            .permanent_or_hand("Supreme Verdict", 0, 0, true)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Mountain", 0, 0, false);
        for land in ["Plains", "Plains", "Island", "Island"] {
            setup = setup.permanent_or_hand(land, 0, 0, false);
        }
        if rest_in_peace {
            setup = setup.permanent_or_hand("Rest in Peace", 1, 1, false);
        }
        let mut g = game(setup);
        let marked = target(&g, 2);
        cast(&mut g, Q, 0, vec![marked]);
        checkpoint(&g);
        cast(&mut g, Q, 1, vec![]);
        let graveyard = Zone::Graveyard { owner: P1 };
        let expected_bears = if rest_in_peace {
            Zone::Exile
        } else {
            graveyard
        };
        for (id, expected) in [(2, Zone::Exile), (3, expected_bears)] {
            let moves: Vec<_> = g
                .trace()
                .occurrences()
                .filter_map(|row| row.actual.movement.as_ref())
                .filter(|movement| movement.previous.card == CardId(id))
                .collect();
            assert_eq!(moves.len(), 1);
            assert_eq!(moves[0].from, Zone::Battlefield);
            assert_eq!(moves[0].destination, expected);
            assert_eq!(g.zone(Driver::object(&g, id)), Some(expected));
        }
        if !rest_in_peace {
            assert_applied_key_is_private_and_authenticated(&g);
        }
        checkpoint(&g);
    }
}

fn assert_applied_key_is_private_and_authenticated(g: &Game) {
    fn applied(node: &mut serde_json::Value) -> Option<&mut serde_json::Value> {
        match node {
            serde_json::Value::Object(fields) => {
                if fields.get("kind").and_then(serde_json::Value::as_str) == Some("resolved")
                    && fields.get("effect").is_some_and(serde_json::Value::is_u64)
                {
                    return fields.get_mut("effect");
                }
                fields.values_mut().find_map(applied)
            }
            serde_json::Value::Array(children) => children.iter_mut().find_map(applied),
            _ => None,
        }
    }
    let raw = g.snapshot().unwrap();
    let mut forged: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let key = applied(&mut forged["trace"]).expect("trusted move replacement key");
    *key = key.as_u64().unwrap().checked_add(1).unwrap().into();
    let error = Game::restore(g.prepared.as_ref().clone(), &forged.to_string())
        .err()
        .unwrap();
    assert!(error.contains("snapshot is not reachable"), "{error}");
    for viewer in [P0, P1] {
        let mut observation = serde_json::to_value(observe(g, viewer)).unwrap();
        assert!(applied(&mut observation).is_none());
    }
}

#[test]
fn installed_move_replacement_redirects_sacrifice_cost_without_a_death_trigger() {
    let mut g = game(
        board(&[LIFES_LEGACY, MAYHEM_DEVIL, BLOOD_ARTIST])
            .permanent_or_hand("Magma Spray", 0, 0, true)
            .permanent_or_hand("Life's Legacy", 0, 0, true)
            .permanent_or_hand("Colossal Dreadmaw", 0, 0, false)
            .permanent_or_hand("Mayhem Devil", 0, 0, false)
            .permanent_or_hand("Blood Artist", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false),
    );
    let dreadmaw = Driver::object(&g, 2);
    cast(
        &mut g,
        Q,
        0,
        vec![TargetEntity::Object { object: dreadmaw }],
    );
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[6, 7]);
    let sacrifice = Driver::request(&mut g, Q);
    assert_eq!(sacrifice.reason, Reason::SacrificeCost);
    checkpoint(&g);
    g.respond(P0, sacrifice.id, sacrifice.pick_objects(vec![dreadmaw]))
        .unwrap();
    let damage = Driver::request(&mut g, Q);
    assert!(
        matches!(damage.reason, Reason::Targets { .. }),
        "{damage:?}"
    );
    assert_eq!(g.zone(Driver::object(&g, 2)), Some(Zone::Exile));
    checkpoint(&g);
    let answer = damage.entity_targets(vec![TargetEntity::Player { player: P1 }]);
    g.respond(P0, damage.id, answer).unwrap();
    pass_to_resolution(&mut g);
    let collected: Vec<_> = g
        .trace()
        .diagnostics()
        .filter_map(|event| match event {
            Event::TriggerCollected { source, .. } => *source,
            _ => None,
        })
        .collect();
    assert_eq!(collected, [Driver::object(&g, 3)]);
    assert!(
        matches!(replacement(&g, P0), VisibleEffect::MoveReplacement { target, .. } if target.current.is_none())
    );
    checkpoint(&g);
}

#[test]
fn installed_move_replacement_does_not_make_an_illegal_target_legal() {
    let mut g = game(
        board(&[])
            .permanent_or_hand("Magma Spray", 0, 0, true)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false),
    );
    let old = target(&g, 2);
    Driver::cast(&mut g, CardId(0));
    pay_to_priority(&mut g, Q, vec![old]);
    cast(&mut g, Q, 1, vec![old]);
    assert_eq!(
        g.zone(Driver::object(&g, 2)),
        Some(Zone::Hand { owner: P1 })
    );
    assert!(observe(&g, P0).view.effects.is_empty());
    checkpoint(&g);
}

#[test]
fn installed_move_replacement_waits_for_an_actual_move() {
    for (creature, regenerate) in [("Darksteel Myr", false), ("Grizzly Bears", true)] {
        let mut g = game(
            board(&[MENDING_TOUCH])
                .permanent_or_hand("Lava Coil", 0, 0, true)
                .permanent_or_hand("Mending Touch", 0, 0, true)
                .permanent_or_hand(creature, 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false),
        );
        let selected = target(&g, 2);
        Driver::cast(&mut g, CardId(0));
        pay_to_priority(&mut g, Q, vec![selected]);
        if regenerate {
            cast(&mut g, Q, 1, vec![selected]);
        } else {
            pass_to_resolution(&mut g);
        }
        assert_eq!(g.zone(Driver::object(&g, 2)), Some(Zone::Battlefield));
        assert!(
            matches!(replacement(&g, P0), VisibleEffect::MoveReplacement { target, .. } if target.current.is_some())
        );
        checkpoint(&g);
        let turn = g.state.rules.turn.number;
        for _ in 0..64 {
            let decision = Driver::request(&mut g, Q);
            if g.state.rules.turn.number > turn {
                break;
            }
            let answer = match decision.reason {
                Reason::Priority => mtg_witness::temporary::pass(&decision),
                Reason::Attackers => decision.attack(vec![]),
                _ => panic!("{decision:?}"),
            };
            g.respond(decision.player, decision.id, answer).unwrap();
        }
        assert!(g.state.rules.turn.number > turn);
        assert!(observe(&g, P0).view.effects.is_empty());
        checkpoint(&g);
    }
}

#[test]
fn installed_move_replacement_keeps_the_alias_of_a_token_that_ceases() {
    let mut g = game(
        board(&[RAISE_THE_ALARM])
            .permanent_or_hand("Raise the Alarm", 0, 0, true)
            .permanent_or_hand("Magma Spray", 0, 0, true)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false),
    );
    cast(&mut g, Q, 0, vec![]);
    let token = g
        .state
        .rules
        .objects
        .values()
        .find(|object| {
            object.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&object.id.card)
        })
        .unwrap()
        .id;
    cast(&mut g, Q, 1, vec![TargetEntity::Object { object: token }]);
    assert_eq!(g.zone(token), None);
    assert!(
        g.trace()
            .occurrences()
            .filter_map(|row| row.actual.movement.as_ref())
            .any(|movement| movement.previous == token && movement.destination == Zone::Exile)
    );
    assert!(
        matches!(replacement(&g, P0), VisibleEffect::MoveReplacement { target, .. } if target.current.is_none())
    );
    checkpoint(&g);
}

#[test]
fn installed_move_replacement_projection_ignores_private_effect_and_hidden_card_numbers() {
    fn setup(hidden: [&str; 2], first_effect: u64) -> Game {
        let mut board = board(&[SKULLCRACK])
            .permanent_or_hand("Magma Spray", 0, 0, true)
            .permanent_or_hand("Skullcrack", 0, 0, true)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false);
        for name in hidden {
            board = board.library_card(name, 1);
        }
        let mut game = game(board);
        game.state.rules.next_effect_id = first_effect;
        game
    }
    fn published(game: &Game, viewer: PlayerId) -> SearchContext {
        let QueryResult::Complete(QueryValue::SearchContext(context)) =
            game.search_context(viewer, "paired-effect-order".into(), Budget::unlimited())
        else {
            panic!("expected permitted history");
        };
        context
    }
    fn same_observations(left: &Game, right: &Game) {
        for viewer in [P0, P1] {
            let left = published(left, viewer);
            let right = published(right, viewer);
            assert_eq!(left.permitted_history, right.permitted_history);
            assert_eq!(left.observation, right.observation);
            let encoded = serde_json::to_string(&left.observation).unwrap();
            assert_eq!(
                serde_json::from_str::<Observation>(&encoded).unwrap(),
                left.observation
            );
        }
    }
    let mut left = setup(["Island", "Forest"], 10);
    let mut right = setup(["Forest", "Island"], 10_000);
    same_observations(&left, &right);
    for (id, choose) in [
        (0, target(&left, 2)),
        (1, TargetEntity::Player { player: P1 }),
    ] {
        for game in [&mut left, &mut right] {
            cast(game, Q, id, vec![choose]);
            game.validate_state().unwrap();
        }
        same_observations(&left, &right);
    }
    assert_ne!(
        left.state.rules.effects[0].id,
        right.state.rules.effects[0].id
    );
    let observation = observe(&left, P0);
    assert!(matches!(
        observation.view.effects.as_slice(),
        [
            VisibleEffect::MoveReplacement { .. },
            VisibleEffect::PlayerRestriction { .. },
            VisibleEffect::DamageCantBePrevented { .. },
        ]
    ));
}

#[test]
fn installed_move_replacement_restores_when_the_targets_owner_leaves() {
    let mut g = game(
        board(&[])
            .seats(3)
            .permanent_or_hand("Magma Spray", 0, 0, true)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
            .permanent_or_hand("Mountain", 0, 0, false),
    );
    let marked = target(&g, 1);
    cast(&mut g, Q, 0, vec![marked]);
    g.concede(P1).unwrap();
    Driver::request(&mut g, Q);
    assert!(
        matches!(replacement(&g, P0), VisibleEffect::MoveReplacement { target, .. } if target.current.is_none())
    );
    checkpoint(&g);
}
