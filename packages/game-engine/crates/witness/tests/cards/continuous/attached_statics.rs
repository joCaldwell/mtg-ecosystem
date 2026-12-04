//! "As long as this creature is enchanted/equipped" statics (slice 4): the
//! condition reads whether an Aura or Equipment is attached to the source
//! now. CR 301.5a/c, 303.4b, 604.1, 611.3a, 704.5m-n.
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

fn host(g: &Game, attachment: ObjectId) -> Option<AttachmentHost> {
    g.current(attachment).unwrap().attached_to
}

fn power(g: &Game, id: ObjectId) -> Option<mtg_contracts::Quantity> {
    g.characteristics(id).unwrap().power
}

fn vigilant(g: &Game, id: ObjectId) -> bool {
    keywords(g, id).contains(&KeywordAbility::Vigilance)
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
