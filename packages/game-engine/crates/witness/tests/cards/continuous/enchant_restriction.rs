//! Qualified enchant restrictions (slice 4 PR 2): "Enchant land you
//! control" and "Enchant creature you control" decide announcement,
//! attachment and the 704.5m check with the Aura's current controller as
//! "you". CR 109.5, 303.4a/c/e, 611.2b, 613.1d, 704.5m.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

macro_rules! fixture {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const HOT_SPRINGS: &str = fixture!("123880ad-7b54-4ab0-82eb-c78b12ab89a7");
const SETESSAN_TRAINING: &str = fixture!("3ff3b9c4-80ec-44d9-99ec-6fea3a86468b");
const ROOTWATER_MATRIARCH: &str = fixture!("1d260526-db57-486d-b0bc-d523139a0148");

fn host(g: &Game, aura: ObjectId) -> Option<AttachmentHost> {
    g.current(aura).unwrap().attached_to
}

fn in_graveyard(g: &Game, card: u32, owner: u8) -> bool {
    g.zone(object(g, card))
        == Some(Zone::Graveyard {
            owner: PlayerId(owner),
        })
}

/// Pass priority until `seat` holds it.
fn priority_to(g: &mut Game, seat: u8) {
    for _ in 0..8 {
        let r = Driver::request(g, u64::MAX);
        if r.player == PlayerId(seat) {
            return;
        }
        g.respond(r.player, r.id, mtg_witness::temporary::pass(&r))
            .unwrap();
    }
    panic!("seat {seat} never held priority");
}

// CR 303.4a, 303.4c: Hot Springs targets and attaches to a land its
// controller controls; an opponent's land and a creature are not offered.
#[test]
fn hot_springs_enchants_only_a_land_its_controller_controls() {
    let mut g = with(
        board(&[HOT_SPRINGS]).seats(2),
        &[
            ("Hot Springs", 0, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Island", 1, false),
            ("Grizzly Bears", 0, false),
        ],
    );
    let [forest, island, bears] = [1, 3, 4].map(|card| object(&g, card));
    Driver::cast(&mut g, CardId(0));
    let r = Driver::request(&mut g, u64::MAX);
    let offered = r.objects_offered();
    assert!(offered.contains(&forest) && offered.contains(&object(&g, 2)));
    assert!(!offered.contains(&island) && !offered.contains(&bears));
    g.respond(r.player, r.id, r.entity_targets(vec![target(forest)]))
        .unwrap();
    Driver::pay(&mut g, &[1, 2]);
    settle(&mut g, &[]);
    assert_eq!(
        host(&g, object(&g, 0)),
        Some(AttachmentHost::Object(forest))
    );
    checked(&g);
}

// CR 704.5m, 611.2b: Rootwater Matriarch takes a creature enchanted by
// Setessan Training. The creature is no longer one the Aura's controller
// controls, so the Aura goes to its owner's graveyard; with no Aura left
// the duration ends and the creature returns.
#[test]
fn setessan_training_falls_off_a_creature_another_player_takes() {
    let mut g = with(
        board(&[SETESSAN_TRAINING, ROOTWATER_MATRIARCH]).seats(2),
        &[
            ("Setessan Training", 0, true),
            ("Grizzly Bears", 0, false),
            ("Rootwater Matriarch", 1, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
        ],
    );
    let (bears, matriarch) = (object(&g, 1), object(&g, 2));
    cast_on(&mut g, 0, &[target(bears)], &[3, 4]);
    assert_eq!(host(&g, object(&g, 0)), Some(AttachmentHost::Object(bears)));
    let power = g.characteristics(bears).unwrap().power;
    assert_eq!(power, Some(3.into()));
    priority_to(&mut g, 1);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: matriarch,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    settle(&mut g, &[target(bears)]);
    assert!(in_graveyard(&g, 0, 0));
    assert_eq!(g.current(bears).unwrap().controller, PlayerId(0));
    assert_eq!(g.characteristics(bears).unwrap().power, Some(2.into()));
    checked(&g);
}

// CR 109.5, 704.5m: "you" is the Aura's current controller. When the Aura
// changes controller and its creature does not, it goes to the graveyard.
// The control grant is injected; no admitted card takes an Aura alone.
#[test]
fn setessan_training_falls_off_when_its_own_controller_changes() {
    let mut g = with(
        board(&[SETESSAN_TRAINING]).seats(2),
        &[
            ("Setessan Training", 0, true),
            ("Grizzly Bears", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
        ],
    );
    let bears = object(&g, 1);
    cast_on(&mut g, 0, &[target(bears)], &[2, 3]);
    let training = object(&g, 0);
    assert_eq!(host(&g, training), Some(AttachmentHost::Object(bears)));
    let grant = g.force_control_grant(training, PlayerId(1));
    g.reconcile_controllers().unwrap();
    assert_eq!(g.current(training).unwrap().controller, PlayerId(1));
    // CR 117.5: the check runs before the next player receives priority.
    Driver::pass(&mut g);
    Driver::request(&mut g, u64::MAX);
    assert!(in_graveyard(&g, 0, 0));
    assert_eq!(g.current(bears).unwrap().controller, PlayerId(0));
    g.state.rules.effects.retain(|e| e.id != grant);
    g.validate_state().unwrap();
}

// CR 303.4c, 613.1d: an animated Celestial Colonnade is still a land, so
// Hot Springs stays. Setessan Training enchants it as a creature its
// controller controls and goes to the graveyard when the animation ends.
#[test]
fn an_animated_land_keeps_its_land_aura_and_loses_its_creature_aura() {
    let mut g = with(
        board(&[HOT_SPRINGS, SETESSAN_TRAINING, CELESTIAL_COLONNADE]).seats(2),
        &[
            ("Celestial Colonnade", 0, false),
            ("Hot Springs", 0, true),
            ("Setessan Training", 0, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Plains", 0, false),
            ("Island", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
        ],
    );
    let colonnade = object(&g, 0);
    cast_on(&mut g, 1, &[target(colonnade)], &[3, 4]);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: colonnade,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[7, 8, 9, 10, 11]);
    settle(&mut g, &[]);
    let facts = g.characteristics(colonnade).unwrap();
    assert!(facts.has_type(CardKind::Creature) && facts.has_type(CardKind::Land));
    cast_on(&mut g, 2, &[target(colonnade)], &[5, 6]);
    let [springs, training] = [1, 2].map(|card| object(&g, card));
    for aura in [springs, training] {
        assert_eq!(host(&g, aura), Some(AttachmentHost::Object(colonnade)));
    }
    checked(&g);

    next_turn(&mut g);
    assert!(
        !g.characteristics(colonnade)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    assert_eq!(host(&g, springs), Some(AttachmentHost::Object(colonnade)));
    assert!(in_graveyard(&g, 2, 0));
    checked(&g);
}
