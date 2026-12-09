//! Quoted mana abilities granted by battlefield statics: Chromatic Lantern,
//! Gemhide Sliver and Abundant Growth from exact current-cut source. A granted
//! ability belongs to its recipient, which taps itself; "you" is the player
//! who activates it. Pinned CR 106.7, 109.5, 113.10, 113.10a, 302.6,
//! 605.1a, 605.3a, 613.1f, 613.7a:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{Change, GrantedAbility, StaticEffect};
use mtg_core::{GrantedAbilityId, ManaAbilityIdentity};

const LANTERN: &str =
    include_str!("../../../../../tests/fixtures/cards/539f5396-d99a-417d-a84c-dff7930b5900.json");
const GEMHIDE: &str =
    include_str!("../../../../../tests/fixtures/cards/2c09ca09-8e62-4fe3-9b3d-61573dd2ffbc.json");
const GROWTH: &str =
    include_str!("../../../../../tests/fixtures/cards/947a2665-2f4d-4193-8768-118f85334549.json");

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen granted-mana witness must lower: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

/// "Creatures you control have \"{T}: Add one mana of any color.\""
const CRYPTOLITH_RITE: &str =
    include_str!("../../../../../tests/fixtures/cards/043f869d-b11c-4c0d-9591-2bf0df7bde55.json");
/// "Whenever you cast an artifact, instant, or sorcery spell, copy that
/// spell. ... This ability triggers only once each turn. (A copy of a
/// permanent spell becomes a token.)"
const JIN_GITAXIAS: &str =
    include_str!("../../../../../tests/fixtures/cards/f5daadc1-98ff-480a-82bb-fe7bfaa7b60e.json");
/// "Destroy target artifact or enchantment."
const DISENCHANT: &str =
    include_str!("../../../../../tests/fixtures/cards/a7e97fa9-4b72-4548-b854-5be5f18a6f1a.json");
/// "All creatures lose all abilities and have base power and toughness 1/1."
const HUMILITY: &str =
    include_str!("../../../../../tests/fixtures/cards/ed7bdb3e-5c51-4547-9266-76a791e0b2b0.json");
/// "When this creature enters, tap target creature an opponent controls. It
/// loses all abilities until end of turn."
const MERFOLK_TRICKSTER: &str =
    include_str!("../../../../../tests/fixtures/cards/f712aed5-d6e0-45d3-ae20-518b765ce9da.json");

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.extend(
        [
            LANTERN,
            GEMHIDE,
            GROWTH,
            CRYPTOLITH_RITE,
            DISENCHANT,
            JIN_GITAXIAS,
            HUMILITY,
            MERFOLK_TRICKSTER,
        ]
        .map(lowered),
    );
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    catalog
}

/// Cards are numbered in order: `(name, controller, in hand)`.
fn game(cards: &[(&str, u8, bool)]) -> Game {
    let mut board = Board::new(catalog(), "granted-mana-witness").step(TurnStep::PrecombatMain);
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    let mut g = Game::with_trace(board.libraries("Forest", 4).prepare(), TraceMode::Detailed);
    Driver::request(&mut g, u64::MAX);
    g
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// The grant of card `grantor`'s printed mana-granting static (CR 113.10a,
/// 613.1f): the grantor object, the static's index and the change's index.
fn grant_of(g: &Game, grantor: u32) -> GrantedAbilityId<ObjectId, mtg_core::EffectKey> {
    let d = g.definition(CardId(grantor)).unwrap();
    let (static_ability, change) = d
        .static_abilities
        .iter()
        .enumerate()
        .find_map(|(s, a)| match &a.effect {
            StaticEffect::Continuous { changes, .. } => changes
                .iter()
                .position(|c| matches!(c, Change::GrantAbility { .. }))
                .map(|c| (s as u32, c as u32)),
            _ => None,
        })
        .expect("a mana grant");
    GrantedAbilityId::Static {
        grantor: Driver::object(g, grantor),
        static_ability,
        change,
    }
}

fn granted(g: &Game, grantor: u32) -> Candidate<Rules> {
    Candidate::ManaAbility {
        ability: ManaAbilityIdentity::Granted {
            grant: grant_of(g, grantor),
        },
    }
}

fn any_color() -> Vec<Candidate<Rules>> {
    [Color::W, Color::U, Color::B, Color::R, Color::G]
        .map(|color| Candidate::Color { color })
        .to_vec()
}

fn pick(g: &mut Game, expected: &[Candidate<Rules>], choice: Candidate<Rules>) {
    let d = Driver::request(g, u64::MAX);
    assert_eq!(d.player, PlayerId(0));
    assert_eq!(d.candidates, expected, "{:?}", d.reason);
    let answer = d.pick_one(&choice).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

fn pool(g: &Game, seat: usize) -> BTreeMap<Color, Quantity> {
    g.state.rules.players[seat]
        .mana
        .iter()
        .filter(|(_, n)| **n > Quantity::zero())
        .map(|(c, n)| (*c, n.clone()))
        .collect()
}

/// CR 113.10a, 605.3a, 106.7: the Forest chooses between its intrinsic {G}
/// and the granted ability, taps itself for blue, and the blue pays for a
/// spell. The opponent's Island gains nothing.
#[test]
fn lantern_land_taps_itself_for_granted_mana_and_spends_it() {
    let mut g = game(&[
        ("Chromatic Lantern", 0, false),
        ("Forest", 0, false),
        ("Island", 1, false),
        ("Storm Crow", 0, true),
        ("Forest", 0, false),
    ]);
    let forest = Driver::object(&g, 1);
    let island = Driver::object(&g, 2);
    assert_eq!(
        g.granted_mana_abilities(forest)
            .into_iter()
            .map(|(key, _)| key)
            .collect::<Vec<_>>(),
        vec![grant_of(&g, 0)]
    );
    assert!(g.granted_mana_abilities(island).is_empty());
    // The Lantern is not a land: it keeps only its printed ability.
    assert!(g.granted_mana_abilities(Driver::object(&g, 0)).is_empty());
    assert_eq!(g.mana_abilities(island).unwrap(), vec![Color::U]);
    assert_eq!(
        g.mana_abilities(forest).unwrap(),
        vec![Color::G, Color::W, Color::U, Color::B, Color::R]
    );

    Driver::cast(&mut g, CardId(3));
    for (land, color) in [(1, Color::U), (4, Color::B)] {
        let object = Driver::object(&g, land);
        let d = Driver::request(&mut g, u64::MAX);
        let source = d
            .index(&Candidate::Action {
                action: Action::ActivateMana { object },
            })
            .unwrap();
        g.respond(
            d.player,
            d.id,
            Answer::Pay {
                pay: PayAnswer::Activate { source },
            },
        )
        .unwrap();
        let lantern = granted(&g, 0);
        pick(
            &mut g,
            &[
                Candidate::ManaAbility {
                    ability: ManaAbilityIdentity::Intrinsic { color: Color::G },
                },
                lantern.clone(),
            ],
            lantern,
        );
        pick(&mut g, &any_color(), Candidate::Color { color });
        assert!(g.current(object).unwrap().tapped);
        Driver::request(&mut g, u64::MAX);
    }
    assert_eq!(
        pool(&g, 0),
        BTreeMap::from([(Color::U, 1.into()), (Color::B, 1.into())])
    );
    Driver::answer(
        &mut g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    g.complete_test_mana();
    assert!(pool(&g, 0).is_empty());
    assert_eq!(g.state.rules.stack.len(), 1);
    for _ in g.live_players() {
        Driver::pass(&mut g);
    }
    Driver::request(&mut g, u64::MAX);
    assert_eq!(
        g.current(Driver::object(&g, 3)).unwrap().zone,
        Zone::Battlefield
    );
    checked(&g);
}

/// CR 302.6, 109.5: each Gemhide grants every Sliver an ability; a Sliver
/// taps only once its controller has controlled it since the turn began,
/// and the mana goes to the player who activates it. An opponent's Sliver
/// has the abilities too and publishes them.
#[test]
fn gemhide_slivers_grant_every_sliver_and_respect_summoning_sickness() {
    let mut g = game(&[("Gemhide Sliver", 0, false), ("Gemhide Sliver", 1, false)]);
    let mine = Driver::object(&g, 0);
    let theirs = Driver::object(&g, 1);
    assert_eq!(g.granted_mana_abilities(mine).len(), 2);
    assert_eq!(g.granted_mana_abilities(theirs).len(), 2);
    let QueryResult::Complete(QueryValue::Observation(view)) =
        g.observe(PlayerId(0), Budget::unlimited())
    else {
        panic!("observation");
    };
    // Each published grant names its grantor's handle and printed static,
    // and carries the granted ability.
    let handles: Vec<_> = [mine, theirs]
        .map(|o| {
            g.visible_object(PlayerId(0), g.current(o).unwrap())
                .unwrap()
                .unwrap()
                .handle
        })
        .to_vec();
    for o in view
        .view
        .objects
        .iter()
        .filter(|o| o.zone == Zone::Battlefield)
    {
        let grantors: Vec<_> = o
            .granted_abilities
            .iter()
            .filter_map(|a| a.id.grantor())
            .collect();
        assert_eq!(grantors, handles.iter().collect::<Vec<_>>());
        for a in &o.granted_abilities {
            assert_eq!(
                a.ability,
                GrantedAbility::Mana(g.granted_mana_abilities(mine)[0].1.clone())
            );
            assert_eq!(
                a.id.clone().map_handles(|_| (), |_| ()),
                grant_of(&g, 0).map_handles(|_| (), |_| ())
            );
        }
    }
    let mut sick = g.fork();
    sick.state
        .rules
        .objects
        .get_mut(&CardId(0))
        .unwrap()
        .attack_ready = false;
    assert!(
        !sick
            .next_test_decision()
            .candidates
            .contains(&Candidate::Action {
                action: Action::ActivateMana { object: mine }
            })
    );
    let answer = g.next_test_decision().activate_mana(mine);
    Driver::answer(&mut g, u64::MAX, answer);
    let (first, second) = (granted(&g, 0), granted(&g, 1));
    pick(&mut g, &[first, second.clone()], second);
    pick(&mut g, &any_color(), Candidate::Color { color: Color::R });
    Driver::request(&mut g, u64::MAX);
    assert_eq!(pool(&g, 0), BTreeMap::from([(Color::R, 1.into())]));
    assert!(pool(&g, 1).is_empty());
    assert!(g.current(mine).unwrap().tapped && !g.current(theirs).unwrap().tapped);
    checked(&g);
}

/// CR 303.4, 613.1f: the enchanted land has the ability, the other land
/// does not, and the draw trigger resolves.
#[test]
fn abundant_growth_grants_only_its_enchanted_land() {
    let mut g = game(&[
        ("Abundant Growth", 0, true),
        ("Forest", 0, false),
        ("Plains", 0, false),
        ("Mountain", 0, false),
    ]);
    let plains = Driver::object(&g, 2);
    let mountain = Driver::object(&g, 3);
    let hand = |g: &Game| {
        g.state
            .rules
            .objects
            .values()
            .filter(|o| o.zone == Zone::Hand { owner: PlayerId(0) })
            .count()
    };
    Driver::cast(&mut g, CardId(0));
    let r = Driver::request(&mut g, u64::MAX);
    assert!(r.objects_offered().contains(&plains));
    g.respond(r.player, r.id, r.targets(vec![plains])).unwrap();
    Driver::pay(&mut g, &[1]);
    let before = hand(&g);
    while !g.state.rules.stack.is_empty() || !g.state.rules.pending_triggers.is_empty() {
        Driver::pass(&mut g);
        Driver::request(&mut g, u64::MAX);
    }
    assert_eq!(hand(&g), before + 1);
    assert_eq!(
        g.current(Driver::object(&g, 0)).unwrap().attached_to,
        Some(AttachmentHost::Object(plains))
    );
    assert_eq!(g.granted_mana_abilities(plains).len(), 1);
    assert!(g.granted_mana_abilities(mountain).is_empty());
    let answer = g.next_test_decision().activate_mana(plains);
    Driver::answer(&mut g, u64::MAX, answer);
    let grant = granted(&g, 0);
    pick(
        &mut g,
        &[
            Candidate::ManaAbility {
                ability: ManaAbilityIdentity::Intrinsic { color: Color::W },
            },
            grant.clone(),
        ],
        grant,
    );
    pick(&mut g, &any_color(), Candidate::Color { color: Color::G });
    Driver::request(&mut g, u64::MAX);
    assert_eq!(pool(&g, 0), BTreeMap::from([(Color::G, 1.into())]));
    checked(&g);
}

/// The granted mana abilities each battlefield object publishes to seat 0.
fn published(g: &Game, object: ObjectId) -> usize {
    let QueryResult::Complete(QueryValue::Observation(view)) =
        g.observe(PlayerId(0), Budget::unlimited())
    else {
        panic!("observation");
    };
    let handle = g
        .visible_object(PlayerId(0), g.current(object).unwrap())
        .unwrap()
        .unwrap()
        .handle;
    view.view
        .objects
        .iter()
        .find(|o| o.handle == handle)
        .map_or(0, |o| o.granted_abilities.len())
}

/// CR 613.7: Humility's removal takes Cryptolith Rite's grant when the
/// Rite is earlier, and the Rite's grant survives when it is later. The
/// later card is cast, so its timestamp is the later one.
#[test]
fn humility_takes_an_earlier_rite_grant_and_not_a_later_one() {
    for (first, later, lands, expected) in [
        ("Cryptolith Rite", "Humility", "Plains", 0),
        ("Humility", "Cryptolith Rite", "Forest", 1),
    ] {
        let mut g = game(&[
            (first, 0, false),
            ("Grizzly Bears", 0, false),
            (later, 0, true),
            (lands, 0, false),
            (lands, 0, false),
            (lands, 0, false),
            (lands, 0, false),
        ]);
        let bears = Driver::object(&g, 1);
        Driver::cast(&mut g, CardId(2));
        let cost = if later == "Humility" { 4 } else { 2 };
        Driver::pay(&mut g, &[3, 4, 5, 6][..cost]);
        for _ in g.live_players() {
            Driver::pass(&mut g);
        }
        Driver::request(&mut g, u64::MAX);
        assert!(g.state.rules.stack.is_empty(), "{later}");
        assert_eq!(g.characteristics(bears).unwrap().power, Some(1.into()));
        assert_eq!(g.granted_mana_abilities(bears).len(), expected, "{later}");
        assert_eq!(published(&g, bears), expected, "{later}");
        checked(&g);
    }
}

/// CR 113.7a, 608.2h, 800.4a: an activated granted mana ability exists
/// apart from its grant. Seat 1 owns the Cryptolith Rite that seat 0
/// controls. Seat 0 taps Grizzly Bears for the Rite's granted mana, and
/// seat 1 concedes while seat 0 chooses the color. The Rite leaves the
/// game, and the activation still adds the chosen mana.
#[test]
fn a_granted_mana_activation_outlives_its_departed_grantor() {
    let board = Board::new(catalog(), "granted-mana-witness")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Cryptolith Rite", 1, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false);
    let mut g = Game::with_trace(board.libraries("Forest", 4).prepare(), TraceMode::Detailed);
    Driver::request(&mut g, u64::MAX);
    let (rite, bears) = (Driver::object(&g, 0), Driver::object(&g, 1));
    assert_eq!(
        g.granted_mana_abilities(bears)
            .into_iter()
            .map(|(key, _)| key)
            .collect::<Vec<_>>(),
        vec![grant_of(&g, 0)]
    );
    let answer = g.next_test_decision().activate_mana(bears);
    Driver::answer(&mut g, u64::MAX, answer);
    assert_eq!(Driver::request(&mut g, u64::MAX).candidates, any_color());

    g.concede(PlayerId(1)).unwrap();
    pick(&mut g, &any_color(), Candidate::Color { color: Color::G });
    Driver::request(&mut g, u64::MAX);
    assert!(!g.is_live(PlayerId(1)));
    assert!(g.current(rite).is_err());
    assert_eq!(pool(&g, 0), BTreeMap::from([(Color::G, 1.into())]));
    assert!(g.current(bears).unwrap().tapped);
    checked(&g);
}
