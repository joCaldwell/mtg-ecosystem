//! "As long as this creature is enchanted/equipped" statics (slice 4): the
//! condition reads whether an Aura or Equipment is attached to the source
//! now, and an effect's "it" the block account resolves to the source applies
//! to the source. CR 301.5a/c, 303.4b, 604.1, 608.2c, 609.4, 611.3a,
//! 700.7, 702.3b, 704.5m-n.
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

const PATRIOT: &str = fixture!("6c44d62f-52de-446c-9824-6b474534a612");
const GATE_HOUND: &str = fixture!("762e01d8-c16a-44b8-8ba0-052d1a2f312f");
const ENCHANTMENTIZE: &str = fixture!("c1ad6624-ec54-48ce-b874-528a62e593a9");
const PACIFISM: &str = fixture!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const SWIFTFOOT_BOOTS: &str = fixture!("c8b143ad-43ec-4e0d-a440-e348daa31391");
const KITESAIL_APPRENTICE: &str = fixture!("c2157f2c-a3a4-47aa-b33e-b2c65e11c2e5");
const PILLAR_OF_WAR: &str = fixture!("50b931f9-f843-4129-a4c8-2bb7a051c063");
const NOVICE_KNIGHT: &str = fixture!("916d2a0d-1c3e-4102-958d-524b6b4df509");
const BEQUEATHAL: &str = fixture!("2a9054ce-7276-4030-901a-cf6aa18f2b62");

fn host(g: &Game, attachment: ObjectId) -> Option<AttachmentHost> {
    g.current(attachment).unwrap().attached_to
}

fn power(g: &Game, id: ObjectId) -> Option<mtg_contracts::Quantity> {
    g.characteristics(id).unwrap().power
}

fn vigilant(g: &Game, id: ObjectId) -> bool {
    keywords(g, id).contains(&KeywordAbility::Vigilance)
}

fn flying(g: &Game, id: ObjectId) -> bool {
    keywords(g, id).contains(&KeywordAbility::Flying)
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
    Driver::action(
        g,
        Action::ActivateAbility {
            object: gear,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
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
        board(&[PATRIOT, ENCHANTMENTIZE, PACIFISM, SWIFTFOOT_BOOTS]).seats(2),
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
#[test]
fn gate_hound_grants_vigilance_while_any_aura_is_attached_even_as_a_noncreature() {
    let mut g = with(
        board(&[GATE_HOUND, ENCHANTMENTIZE, PACIFISM, SWIFTFOOT_BOOTS]).seats(2),
        &[
            ("Gate Hound", 0, false),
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
    let [hound, bears, boots] = [0, 1, 2].map(|card| object(&g, card));
    assert!(!vigilant(&g, bears));

    equip(&mut g, boots, hound);
    assert!(!vigilant(&g, bears) && !vigilant(&g, hound));

    cast_on(&mut g, 3, &[target(hound)], &[6, 11]);
    assert!(vigilant(&g, bears) && vigilant(&g, hound));

    cast_on(&mut g, 4, &[target(hound)], &[7, 8, 9, 10]);
    assert!(
        !g.characteristics(hound)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    assert_eq!(host(&g, object(&g, 4)), Some(AttachmentHost::Object(hound)));
    assert_eq!(
        g.zone(object(&g, 3)),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    assert_eq!(host(&g, boots), None);
    assert!(vigilant(&g, bears));
    checked(&g);
}

// CR 608.2c, 700.7: Kitesail Apprentice's "it" is the creature itself, so
// the bonus applies to it only while an Equipment is attached. CR 301.5c,
// 704.5n: once Enchantmentize makes it a noncreature, the Equipment becomes
// unattached and the bonus ends.
#[test]
fn kitesail_apprentice_gets_its_bonus_only_while_equipped() {
    let mut g = with(
        board(&[KITESAIL_APPRENTICE, ENCHANTMENTIZE, SWIFTFOOT_BOOTS]).seats(2),
        &[
            ("Kitesail Apprentice", 0, false),
            ("Swiftfoot Boots", 0, false),
            ("Enchantmentize", 0, true),
            ("Plains", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
        ],
    );
    let [kitesail, boots] = [0, 1].map(|card| object(&g, card));
    assert_eq!(power(&g, kitesail), Some(1.into()));
    assert!(!flying(&g, kitesail));

    equip(&mut g, boots, kitesail);
    assert_eq!(host(&g, boots), Some(AttachmentHost::Object(kitesail)));
    assert_eq!(power(&g, kitesail), Some(2.into()));
    assert!(flying(&g, kitesail));

    cast_on(&mut g, 2, &[target(kitesail)], &[4, 5, 6, 7]);
    assert!(
        !g.characteristics(kitesail)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    assert_eq!(host(&g, boots), None);
    assert_eq!(g.zone(boots), Some(Zone::Battlefield));
    assert!(!flying(&g, kitesail));
    checked(&g);
}

/// A defender creature beside Grizzly Bears, Swiftfoot Boots, Bequeathal in
/// hand, a Forest and a Plains.
fn defender_board(raw: &str, name: &str) -> Game {
    with(
        board(&[raw, BEQUEATHAL, SWIFTFOOT_BOOTS]).seats(2),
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
#[test]
fn pillar_of_war_attacks_only_while_enchanted() {
    let attacks = |attach| defender_attacks(PILLAR_OF_WAR, "Pillar of War", attach);
    assert!(!attacks(None));
    assert!(attacks(Some(true)));
    assert!(!attacks(Some(false)));
}
