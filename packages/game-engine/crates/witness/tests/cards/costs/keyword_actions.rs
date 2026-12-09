//! CR 701.3, 702.61, 702.92, 702.107, 702.163, 702.182.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

use mtg_witness::record as r7;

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
        let board = fixture(&[raw]).hand(0, name);
        let mut game = board
            .battlefield_n(0, land, mana as usize)
            .libraries("Island", 4)
            .game(TraceMode::Detailed);
        game.play_spell(0)
            .pay(&(1..=mana).collect::<Vec<_>>())
            .to_priority();
        game.settle_and_recover();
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
        .hand(0, "Sudden Shock")
        .hand(0, "Lightning Bolt")
        .battlefield(0, "Guttersnipe")
        .battlefield(0, "Greed")
        .battlefield_n(0, "Mountain", 2)
        .battlefield(0, "Swamp");
    let mut game = board.libraries("Island", 4).game(TraceMode::Detailed);
    let cast = Action::Cast { card: game.obj(1) };
    let activate = Action::ActivateAbility {
        object: game.obj(3),
        ability: ActivatedAbilityIdentity::Printed { index: 0 },
    };
    let mana = Action::ActivateMana {
        object: game.obj(6),
    };
    assert!(game.priority_actions().contains(&cast));
    assert!(game.priority_actions().contains(&activate));
    Driver::cast(&mut game, CardId(0));
    let decision = Driver::request(&mut game, 1);
    game.reply(
        &decision,
        decision.entity_targets(vec![TargetEntity::Player {
            player: PlayerId(1),
        }]),
    );
    Driver::pay(&mut game, &[4, 5]);
    let offered = game.priority_actions();
    assert_eq!(game.state.rules.stack.len(), 2);
    assert!(!offered.contains(&cast));
    assert!(!offered.contains(&activate));
    assert!(offered.contains(&mana));
    assert_restorable(&game);
    assert_recoverable((&game).into());
    game.settle_and_recover();
    assert_eq!(game.life(1), Quantity::from(36));
    assert!(game.priority_actions().contains(&cast));
    assert!(game.priority_actions().contains(&activate));
}

#[test]
fn outlast_counter_changes_the_active_keyword_grant() {
    let board = fixture(&[FALCONER, PATROL])
        .battlefield(0, "Salt Road Patrol")
        .battlefield(0, "Abzan Falconer");
    let mut game = board
        .battlefield_n(0, "Plains", 2)
        .libraries("Island", 4)
        .game(TraceMode::Detailed);
    let object = game.obj(0);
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
    game.settle_and_recover();
    assert!(
        game.current_keywords(object)
            .contains(&KeywordAbility::Flying)
    );
}
