//! "As long as this creature is enchanted/equipped" statics (slice 4): the
//! condition reads whether an Aura or Equipment is attached to the source
//! now, and an effect's "it" the block account resolves to the source applies
//! to the source. CR 301.5a/c, 303.4b, 604.1, 608.2c, 609.4, 611.3a,
//! 700.7, 702.3b, 704.5m-n.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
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

const PATRIOT: &str = fixture!("6c44d62f-52de-446c-9824-6b474534a612");
const ENCHANTMENTIZE: &str = fixture!("c1ad6624-ec54-48ce-b874-528a62e593a9");
const PACIFISM: &str = fixture!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const SWIFTFOOT_BOOTS: &str = fixture!("c8b143ad-43ec-4e0d-a440-e348daa31391");
const NOVICE_KNIGHT: &str = fixture!("916d2a0d-1c3e-4102-958d-524b6b4df509");
const BEQUEATHAL: &str = fixture!("2a9054ce-7276-4030-901a-cf6aa18f2b62");
const GOLEM_SKIN_GAUNTLETS: &str = fixture!("2a956224-8bdb-40d8-8405-2aa29eb228e0");

pub(super) fn host(g: &Game, attachment: ObjectId) -> Option<AttachmentHost> {
    g.current(attachment).unwrap().attached_to
}

fn power(g: &Game, id: ObjectId) -> Option<mtg_contracts::Quantity> {
    g.characteristics(id).unwrap().power
}

/// The creatures offered as attackers at this turn's declaration.
fn offered_attackers(g: &mut Game) -> Vec<ObjectId> {
    let r = attackers(g);
    let Shape::Pick { slots, .. } = &r.shape else {
        panic!("attack shape")
    };
    checked(g);
    slots
        .iter()
        .map(|s| match &r.candidates[s.subject.unwrap() as usize] {
            Candidate::Object { object } => *object,
            other => panic!("attacker {other:?}"),
        })
        .collect()
}

fn equip(g: &mut Game, gear: ObjectId, creature: ObjectId) {
    equip_with(g, gear, 0, creature);
}

/// Activate `gear`'s printed Equip ability `index` targeting `creature`.
pub(super) fn equip_with(g: &mut Game, gear: ObjectId, index: u32, creature: ObjectId) {
    Driver::action(
        g,
        Action::ActivateAbility {
            object: gear,
            ability: ActivatedAbilityIdentity::Printed { index },
        },
    );
    let r = Driver::request(g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![creature]))
        .unwrap();
    mtg_witness::equipped::pay_and_resolve(g, u64::MAX, vec![]);
    checked(g);
}

// CR 301.5a, 604.1: Patriot's static reads whether an Equipment is
// attached to it. An Aura does not count, and Patriot is not "other".
// CR 301.5c, 704.5n: once Enchantmentize makes Patriot a noncreature, the
// Equipment becomes unattached but stays on the battlefield, so the bonus
// ends. The restore check in `checked` runs while Patriot is equipped.
#[test]
fn patriot_pumps_other_creatures_only_while_an_equipment_is_attached() {
    let mut g = with(
        board(&[PATRIOT, ENCHANTMENTIZE, PACIFISM, SWIFTFOOT_BOOTS]),
        &[
            ("Patriot, Young Avenger", 0, false),
            ("Grizzly Bears", 0, false),
            ("Swiftfoot Boots", 0, false),
            ("Pacifism", 0, true),
            ("Enchantmentize", 0, true),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Plains", 0, false),
        ],
    );
    let [patriot, bears, boots] = [0, 1, 2].map(|card| object(&g, card));
    assert_eq!(power(&g, bears), Some(2.into()));

    cast_on(&mut g, 3, &[target(patriot)], &[5, 6]);
    assert_eq!(
        host(&g, object(&g, 3)),
        Some(AttachmentHost::Object(patriot))
    );
    assert_eq!(power(&g, bears), Some(2.into()));
    let own = power(&g, patriot);

    equip(&mut g, boots, patriot);
    assert_eq!(host(&g, boots), Some(AttachmentHost::Object(patriot)));
    assert_eq!(power(&g, bears), Some(3.into()));
    assert_eq!(power(&g, patriot), own);

    cast_on(&mut g, 4, &[target(patriot)], &[8, 9, 10, 11]);
    assert_eq!(
        host(&g, object(&g, 4)),
        Some(AttachmentHost::Object(patriot))
    );
    assert!(
        !g.characteristics(patriot)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    assert_eq!(host(&g, boots), None);
    assert_eq!(g.zone(boots), Some(Zone::Battlefield));
    assert_eq!(power(&g, bears), Some(2.into()));
    checked(&g);
}

// CR 303.4b, 604.1: Gate Hound's static reads whether an Aura is attached
// to it; an Equipment does not count. Enchantmentize ("Enchant creature or
// enchantment") stays on Gate Hound once it is a noncreature enchantment,
// while Pacifism ("Enchant creature") goes to the graveyard (704.5m) and the
// Equipment becomes unattached (704.5n). Gate Hound is still enchanted, so
// creatures its controller controls keep vigilance.
// CR 608.2c, 700.7: Kitesail Apprentice's "it" is the creature itself, so
// the bonus applies to it only while an Equipment is attached. CR 301.5c,
// 704.5n: once Enchantmentize makes it a noncreature, the Equipment becomes
// unattached and the bonus ends.
/// A defender creature beside Grizzly Bears, Swiftfoot Boots, Bequeathal in
/// hand, a Forest and a Plains.
fn defender_board(raw: &str, name: &str) -> Game {
    with(
        board(&[raw, BEQUEATHAL, SWIFTFOOT_BOOTS]),
        &[
            (name, 0, false),
            ("Grizzly Bears", 0, false),
            ("Swiftfoot Boots", 0, false),
            ("Bequeathal", 0, true),
            ("Forest", 0, false),
            ("Plains", 0, false),
        ],
    )
}

/// Whether the defender creature is offered as an attacker after `attach`
/// (unattached, enchanted by Bequeathal, or equipped with Swiftfoot Boots).
fn defender_attacks(raw: &str, name: &str, attach: Option<bool>) -> bool {
    let mut g = defender_board(raw, name);
    let [creature, bears, boots] = [0, 1, 2].map(|card| object(&g, card));
    match attach {
        Some(true) => {
            cast_on(&mut g, 3, &[target(creature)], &[4]);
            assert_eq!(
                host(&g, object(&g, 3)),
                Some(AttachmentHost::Object(creature))
            );
        }
        Some(false) => {
            equip(&mut g, boots, creature);
            assert_eq!(host(&g, boots), Some(AttachmentHost::Object(creature)));
        }
        None => {}
    }
    let offered = offered_attackers(&mut g);
    assert!(offered.contains(&bears));
    offered.contains(&creature)
}

// CR 608.2c, 609.4, 702.3b: Novice Knight's "it" is the Knight, so it can
// attack while an Aura or an Equipment is attached to it, and not otherwise.
#[test]
fn novice_knight_attacks_only_while_enchanted_or_equipped() {
    let attacks = |attach| defender_attacks(NOVICE_KNIGHT, "Novice Knight", attach);
    assert!(!attacks(None));
    assert!(attacks(Some(true)));
    assert!(attacks(Some(false)));
}

// CR 608.2c, 609.4, 702.3b: Pillar of War can attack only while an Aura is
// attached to it; an Equipment does not count.
fn pt(g: &Game, id: ObjectId) -> (Option<Quantity>, Option<Quantity>) {
    let c = g.characteristics(id).unwrap();
    (c.power, c.toughness)
}

fn sized(p: i64, t: i64) -> (Option<Quantity>, Option<Quantity>) {
    (Some(p.into()), Some(t.into()))
}

// CR 301.5, 303.4, 613.4c: Graceblade Artisan counts the Auras attached to
// it as the layer applies: one Aura, two, then one again once Disperse
// returns Pacifism to its owner's hand.
// CR 301.5, 613.4c: Golem-Skin Gauntlets counts the Equipment attached to
// the creature it equips, itself included. Moving Swiftfoot Boots to
// another creature lowers only the Gauntlets' holder.
#[test]
fn golem_skin_gauntlets_count_the_equipment_on_the_equipped_creature() {
    let mut g = with(
        board(&[GOLEM_SKIN_GAUNTLETS, SWIFTFOOT_BOOTS]),
        &[
            ("Grizzly Bears", 0, false),
            ("Golem-Skin Gauntlets", 0, false),
            ("Swiftfoot Boots", 0, false),
            ("Grizzly Bears", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
        ],
    );
    let [bears, gauntlets, boots, other] = [0, 1, 2, 3].map(|card| object(&g, card));
    equip(&mut g, gauntlets, bears);
    assert_eq!(pt(&g, bears), sized(3, 2));
    equip(&mut g, boots, bears);
    assert_eq!(pt(&g, bears), sized(4, 2));
    equip(&mut g, boots, other);
    assert_eq!(host(&g, boots), Some(AttachmentHost::Object(other)));
    assert_eq!(pt(&g, bears), sized(3, 2));
    assert_eq!(pt(&g, other), sized(2, 2));
    checked(&g);
}

// CR 208.3, 301.5c, 704.5n: Myr Adapter counts its Equipment. Once
// Enchantmentize makes it a noncreature, the Boots become unattached, the
// count is zero and it has no power or toughness.
