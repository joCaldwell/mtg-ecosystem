//! CR 701.3, 702.61, 702.92, 702.107, 702.163, 702.182.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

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
const SHOCK: &str = r7!("7b139231-dcd2-4b03-bcf2-fcb040617b69");
const PATROL: &str = r7!("b101943b-23f1-450f-a722-13761dc33419");
const FALCONER: &str = r7!("8b972819-507a-40a9-ab1f-1a674ea56083");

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
