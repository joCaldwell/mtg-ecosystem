//! CR 701.3, 702.61, 702.92, 702.107, 702.163, 702.182.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::CounterKind;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const HUSK: &str = r7!("5cfdfcac-57fb-4507-a97a-cccbac2d1327");
const SKINWING: &str = r7!("100c877d-4cce-4b96-8f21-a4f8a43e7d84");
const BATTERFIST: &str = r7!("93c2b91d-7d4e-483c-a11f-4a525f881503");
const HELM: &str = r7!("4c35f41a-55e4-49ca-b211-f57d7b1b90f6");
const BOW: &str = r7!("4aceb786-960d-4719-9de8-79dffd491a51");
const SWORD: &str = r7!("a339961e-3555-467f-a4f8-c5eaac7e7ed1");
const LIVES: &str = r7!("84dc94b2-95fb-4d53-aaa2-191cb645639f");
const GRIP: &str = r7!("3e39224c-72ce-4ecc-aa17-12c071ea1f3e");
const SHOCK: &str = r7!("7b139231-dcd2-4b03-bcf2-fcb040617b69");
const WIPE: &str = r7!("ad9b6737-22c4-45cc-976b-32743ed48462");
const ANCESTOR: &str = r7!("192603a4-720e-4c53-bee5-4f2826c1ed7f");
const PATROL: &str = r7!("b101943b-23f1-450f-a722-13761dc33419");
const FALCONER: &str = r7!("8b972819-507a-40a9-ab1f-1a674ea56083");
const GREATSWORD: &str = r7!("eda09ed4-7509-4d1e-b169-2b7c1c87e936");

fn fixture(rows: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in rows {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            let name =
                serde_json::from_str::<serde_json::Value>(raw).unwrap()["source"]["name"].clone();
            panic!("{name} failed to lower: {result:?}");
        };
        assert!(definition_tiers(&definition).is_ok());
        catalog.definitions.push(*definition);
    }
    board_with_catalog(&[], catalog)
}

fn lands(board: Board, name: &str, count: u32) -> Board {
    (0..count).fold(board, |b, _| b.permanent_or_hand(name, 0, 0, false))
}

fn game(board: Board) -> Game {
    Game::with_trace(board.libraries("Island", 4).prepare(), TraceMode::Detailed)
}

fn token_ids(game: &Game) -> Vec<ObjectId> {
    game.state
        .rules
        .objects
        .values()
        .filter(|row| {
            row.zone == Zone::Battlefield && game.state.rules.tokens.contains_key(&row.id.card)
        })
        .map(|row| row.id)
        .collect()
}

#[test]
fn equipment_creates_and_attaches_before_state_based_actions() {
    for (raw, name, land, mana, printed, expected) in [
        (HUSK, "Flayer Husk", "Plains", 1, "Germ", (1, 1)),
        (SKINWING, "Skinwing", "Plains", 4, "Germ", (2, 2)),
        (
            BATTERFIST,
            "Barbed Batterfist",
            "Mountain",
            2,
            "Rebel",
            (3, 1),
        ),
        (HELM, "Goldwarden's Helm", "Plains", 3, "Rebel", (2, 3)),
        (BOW, "Bard's Bow", "Forest", 3, "Hero", (3, 3)),
        (SWORD, "Warrior's Sword", "Mountain", 4, "Hero", (4, 3)),
    ] {
        let board = fixture(&[raw]).permanent_or_hand(name, 0, 0, true);
        let mut game = game(lands(board, land, mana));
        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, &(1..=mana).collect::<Vec<_>>());
        settle(&mut game);
        let [token] = token_ids(&game).try_into().unwrap();
        let c = game.characteristics(token).unwrap();
        assert!(c.subtypes.iter().any(|subtype| subtype == printed));
        assert_eq!(
            (c.power, c.toughness),
            (Some(expected.0.into()), Some(expected.1.into()))
        );
        assert_eq!(
            game.state.rules.objects[&CardId(0)].attached_to,
            Some(AttachmentHost::Object(token))
        );
    }
}

#[test]
fn token_replacement_requires_a_choice_between_the_created_creatures() {
    let board = fixture(&[HUSK, LIVES])
        .permanent_or_hand("Flayer Husk", 0, 0, true)
        .permanent_or_hand("Parallel Lives", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false);
    let mut game = game(board);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[3]);
    let decision = loop {
        let decision = Driver::request(&mut game, 1);
        if decision.reason == Reason::ResolveObjectChoice {
            break decision;
        }
        assert_eq!(decision.reason, Reason::Priority);
        Driver::pass(&mut game);
    };
    let [first, second] = token_ids(&game).try_into().unwrap();
    assert_eq!(decision.candidates.len(), 2);
    assert!(
        decision
            .index(&Candidate::Object { object: first })
            .is_some()
    );
    assert!(
        decision
            .index(&Candidate::Object { object: second })
            .is_some()
    );
    checked(&game);
    assert_recoverable((&game).into());
    Driver::pick_object(&mut game, second);
    settle(&mut game);
    assert_eq!(token_ids(&game), [second]);
    assert_eq!(
        game.state.rules.objects[&CardId(0)].attached_to,
        Some(AttachmentHost::Object(second))
    );
}

#[test]
fn equipment_removed_in_response_still_creates_its_token() {
    let board = fixture(&[BATTERFIST, WIPE])
        .permanent_or_hand("Barbed Batterfist", 0, 0, true)
        .permanent_or_hand("Wipe Away", 0, 0, true);
    let mut game = game(lands(lands(board, "Mountain", 2), "Island", 3));
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[2, 3]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    expect(&mut game, 0, Reason::Priority);
    let equipment = Driver::object(&game, 0);
    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, equipment);
    Driver::pay(&mut game, &[4, 5, 6]);
    settle(&mut game);
    assert_eq!(zone(&game, 0), Some(Zone::Hand { owner: PlayerId(0) }));
    let [token] = token_ids(&game).try_into().unwrap();
    let c = game.characteristics(token).unwrap();
    assert_eq!((c.power, c.toughness), (Some(2.into()), Some(2.into())));
}

#[test]
fn stack_static_prohibits_spells_and_nonmana_abilities_beneath_a_trigger() {
    let board = fixture(&[SHOCK, GUTTERSNIPE, GREED])
        .permanent_or_hand("Sudden Shock", 0, 0, true)
        .permanent_or_hand("Lightning Bolt", 0, 0, true)
        .permanent_or_hand("Guttersnipe", 0, 0, false)
        .permanent_or_hand("Greed", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false);
    let mut game = game(board);
    let cast = Action::Cast {
        card: Driver::object(&game, 1),
    };
    let activate = Action::ActivateAbility {
        object: Driver::object(&game, 3),
        ability: ActivatedAbilityIdentity::Printed { index: 0 },
    };
    let mana = Action::ActivateMana {
        object: Driver::object(&game, 6),
    };
    assert!(actions(&mut game).contains(&cast));
    assert!(actions(&mut game).contains(&activate));
    Driver::cast(&mut game, CardId(0));
    let decision = Driver::request(&mut game, 1);
    game.respond(
        decision.player,
        decision.id,
        decision.entity_targets(vec![TargetEntity::Player {
            player: PlayerId(1),
        }]),
    )
    .unwrap();
    Driver::pay(&mut game, &[4, 5]);
    let offered = actions(&mut game);
    assert_eq!(game.state.rules.stack.len(), 2);
    assert!(!offered.contains(&cast));
    assert!(!offered.contains(&activate));
    assert!(offered.contains(&mana));
    checked(&game);
    assert_recoverable((&game).into());
    settle(&mut game);
    assert_eq!(life(&game, 1), Quantity::from(36));
    assert!(actions(&mut game).contains(&cast));
    assert!(actions(&mut game).contains(&activate));
}

#[test]
fn outlast_uses_sorcery_timing_and_pays_its_tap_and_mana_before_resolution() {
    for (raw, name, land) in [
        (ANCESTOR, "Disowned Ancestor", "Swamp"),
        (PATROL, "Salt Road Patrol", "Plains"),
    ] {
        let board = fixture(&[raw])
            .permanent_or_hand(name, 0, 0, false)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false);
        let mut game = game(lands(board, land, 2));
        let object = Driver::object(&game, 0);
        let action = Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        };
        assert!(actions(&mut game).contains(&action));
        Driver::cast(&mut game, CardId(1));
        let decision = Driver::request(&mut game, 1);
        game.respond(
            decision.player,
            decision.id,
            decision.entity_targets(vec![TargetEntity::Player {
                player: PlayerId(1),
            }]),
        )
        .unwrap();
        Driver::pay(&mut game, &[2]);
        assert!(!actions(&mut game).contains(&action));
        settle(&mut game);
        Driver::action(&mut game, action.clone());
        Driver::pay(&mut game, &[3, 4]);
        assert!(game.state.rules.objects[&object.card].tapped);
        assert_eq!(
            game.current(object)
                .unwrap()
                .counter_count(&CounterKind::PlusOnePlusOne),
            Quantity::zero()
        );
        settle(&mut game);
        assert_eq!(
            game.current(object)
                .unwrap()
                .counter_count(&CounterKind::PlusOnePlusOne),
            Quantity::from(1)
        );
        assert!(!actions(&mut game).contains(&action));
    }
}

#[test]
fn outlast_counter_changes_the_active_keyword_grant() {
    let board = fixture(&[FALCONER, PATROL])
        .permanent_or_hand("Salt Road Patrol", 0, 0, false)
        .permanent_or_hand("Abzan Falconer", 0, 0, false);
    let mut game = game(lands(board, "Plains", 2));
    let object = Driver::object(&game, 0);
    assert!(
        !game
            .current_keywords(object)
            .contains(&KeywordAbility::Flying)
    );
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut game, &[2, 3]);
    settle(&mut game);
    assert!(
        game.current_keywords(object)
            .contains(&KeywordAbility::Flying)
    );
}

#[test]
fn split_second_does_not_change_the_spells_targets() {
    let board = fixture(&[GRIP])
        .permanent_or_hand("Krosan Grip", 0, 0, true)
        .permanent_or_hand("Sol Ring", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false);
    let mut game = game(lands(board, "Forest", 3));
    Driver::cast(&mut game, CardId(0));
    let decision = Driver::request(&mut game, 1);
    assert_eq!(
        decision.candidates,
        [Candidate::Object {
            object: Driver::object(&game, 1)
        }]
    );
    let ring = Driver::object(&game, 1);
    Driver::pick_object(&mut game, ring);
    Driver::pay(&mut game, &[3, 4, 5]);
    settle(&mut game);
    assert_eq!(zone(&game, 1), Some(Zone::Graveyard { owner: PlayerId(1) }));
}

#[test]
fn unsupported_equip_companion_prevents_partial_equipment_lowering() {
    let result = mtg_witness::compile_pinned(GREATSWORD);
    assert!(
        matches!(&result, mtg_compiler::CompileResult::Unsupported { path, .. }
        if !path.is_empty()),
        "{result:?}"
    );
}
