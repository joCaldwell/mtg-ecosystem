//! Track 3A wave W3 mana base: complete archived dual, pain, "could produce",
//! any-one-color, Signet, life-cost and life-gain mana sources in private
//! configurations, driven only by accepted decisions.
//! Pinned CR 106.1a, 106.7, 118.3, 119.4, 120.3a, 305.6, 601.2g-h, 605.1a,
//! 605.3a-b, 608.2c, 734.1:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_core::ManaAbilityIdentity;

const MANIFEST: &str = mtg_witness::CURRENT_MANIFEST;
const SOURCES: [&str; 11] = [
    include_str!("../../../../../tests/fixtures/cards/14d2979d-5728-42d7-a027-0eb1f754655d.json"),
    include_str!("../../../../../tests/fixtures/cards/40b36bc6-c185-4bda-99e7-0118953c2c97.json"),
    include_str!("../../../../../tests/fixtures/cards/27b047e3-0d41-45e2-98e9-9391d7923a1e.json"),
    include_str!("../../../../../tests/fixtures/cards/67f43ac6-2a58-4b53-b5d7-0330e2a252e2.json"),
    include_str!("../../../../../tests/fixtures/cards/9a02a9a7-39d9-4763-85d3-747a0540b60b.json"),
    include_str!("../../../../../tests/fixtures/cards/2fda4fe7-8b0c-489c-a000-6d358e614e34.json"),
    include_str!("../../../../../tests/fixtures/cards/d0ee5bdc-2b69-4b73-9a20-ffcc18783b29.json"),
    include_str!("../../../../../tests/fixtures/cards/1b3d7fce-e9fe-4176-9d9a-472415826cdd.json"),
    include_str!("../../../../../tests/fixtures/cards/7190debf-708b-4f41-9714-0d0a5bd5a74e.json"),
    include_str!("../../../../../tests/fixtures/cards/2cc8c24f-cca8-462c-a5ad-1f8662e69a8a.json"),
    include_str!("../../../../../tests/fixtures/cards/0895c9b7-ae7d-4bb3-af17-3b75deb50a25.json"),
];
const LIFE: i64 = 20;

/// The witness catalog carries every W3 source; each still lowers to
/// exactly its committed definition.
fn catalog() -> Catalog {
    let catalog = FixtureCatalog::Witness.get().clone();
    for raw in SOURCES {
        let mtg_compiler::CompileResult::Lowered { definition } =
            mtg_witness::compile(MANIFEST, raw)
        else {
            panic!("complete W3 mana source must lower");
        };
        // CR 605.1a: every printed mana ability lowers to a mana ability.
        assert!(!definition.mana_abilities.is_empty() && definition.activated.is_empty());
        assert_eq!(
            catalog.definition_by_oracle_id(&definition.oracle_id),
            Some(definition.as_ref())
        );
    }
    catalog
}

/// Cards are numbered in order: `(name, controller, in hand)`.
fn prepared(cards: &[(&str, u8, bool)]) -> Prepared {
    prepared_with(LIFE, cards)
}

fn prepared_with(life: i64, cards: &[(&str, u8, bool)]) -> Prepared {
    let mut board =
        Board::new(catalog(), "w3-mana-base-private-witness").step(TurnStep::PrecombatMain);
    for seat in 0..4 {
        board = board.life(PlayerId(seat), if seat == 0 { life } else { LIFE }.into());
    }
    for (name, seat, hand) in cards {
        board = board.permanent_or_hand(name, *seat, *seat, *hand);
    }
    board.libraries("Forest", 4).prepare()
}

fn life(g: &Game, seat: u8) -> Quantity {
    g.state.rules.players[usize::from(seat)].life.clone()
}

fn pool(g: &Game, seat: u8) -> BTreeMap<Color, Quantity> {
    g.state.rules.players[usize::from(seat)]
        .mana
        .iter()
        .filter(|(_, n)| **n > Quantity::zero())
        .map(|(c, n)| (*c, n.clone()))
        .collect()
}

/// State validation and an exact snapshot round trip at a boundary.
fn checked(g: &Game) {
    assert_restorable(g);
}

fn activate(g: &mut Game, card: u32) {
    let object = Driver::object(g, card);
    Driver::answer(g, u64::MAX, g.next_test_decision().activate_mana(object));
}

/// The pending decision offers exactly `expected`, then picks `choice`.
fn pick(
    g: &mut Game,
    reason: impl Fn(&Reason<Rules>) -> bool,
    expected: &[Candidate<Rules>],
    choice: Candidate<Rules>,
) {
    let d = Driver::request(g, u64::MAX);
    assert!(reason(&d.reason), "unexpected decision {:?}", d.reason);
    assert_eq!(d.candidates, expected);
    let answer = d.pick_one(&choice).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

fn printed(index: u32) -> Candidate<Rules> {
    Candidate::ManaAbility {
        ability: ManaAbilityIdentity::Printed { index },
    }
}

fn color(color: Color) -> Candidate<Rules> {
    Candidate::Color { color }
}

fn colors(list: &[Color]) -> Vec<Candidate<Rules>> {
    list.iter().map(|c| color(*c)).collect()
}

fn priority(g: &mut Game) {
    assert!(matches!(
        Driver::request(g, u64::MAX),
        Decision {
            reason: Reason::Priority,
            player: PlayerId(0),
            ..
        }
    ));
}

/// CR 605.3a, 106.1a, 120.3a: the player chooses which printed ability; the
/// colored one adds the chosen color and then deals 1 damage to its
/// controller, while the colorless one only adds {C}.
fn pain_source(name: &str) {
    let mut g = Game::new(prepared(&[(name, 0, false)]));
    activate(&mut g, 0);
    pick(
        &mut g,
        |r| matches!(r, Reason::ManaAbility { .. }),
        &[printed(0), printed(1)],
        printed(1),
    );
    let (a, b) = match name {
        "Talisman of Creativity" => (Color::U, Color::R),
        _ => (Color::G, Color::U),
    };
    pick(
        &mut g,
        |r| matches!(r, Reason::ManaColor { .. }),
        &colors(&[a, b]),
        color(b),
    );
    priority(&mut g);
    assert_eq!(pool(&g, 0), BTreeMap::from([(b, 1.into())]));
    assert_eq!(life(&g, 0), Quantity::from(LIFE - 1));
    assert!(g.current(Driver::object(&g, 0)).unwrap().tapped);
    checked(&g);

    let mut g = Game::new(prepared(&[(name, 0, false)]));
    activate(&mut g, 0);
    pick(
        &mut g,
        |r| matches!(r, Reason::ManaAbility { .. }),
        &[printed(0), printed(1)],
        printed(0),
    );
    priority(&mut g);
    assert_eq!(pool(&g, 0), BTreeMap::from([(Color::C, 1.into())]));
    assert_eq!(life(&g, 0), Quantity::from(LIFE));
    checked(&g);
}

#[test]
fn talisman_selects_its_colored_ability_and_damages_its_controller() {
    pain_source("Talisman of Creativity");
}

/// CR 106.1a: three mana of the one chosen color.
#[test]
fn gilded_lotus_adds_three_mana_of_one_chosen_color() {
    let mut g = Game::new(prepared(&[("Gilded Lotus", 0, false)]));
    activate(&mut g, 0);
    pick(
        &mut g,
        |r| matches!(r, Reason::ManaColor { .. }),
        &colors(&[Color::W, Color::U, Color::B, Color::R, Color::G]),
        color(Color::G),
    );
    priority(&mut g);
    assert_eq!(pool(&g, 0), BTreeMap::from([(Color::G, 3.into())]));
    checked(&g);
}

/// CR 106.7: an opponent's basic lands define the colors, and so does the
/// opponent's own Exotic Orchard, which could produce what its opponent's
/// Forest could; the cycle between the two Orchards adds nothing more.
#[test]
fn exotic_orchard_offers_colors_opponents_lands_could_produce() {
    let mut g = Game::new(prepared(&[
        ("Exotic Orchard", 0, false),
        ("Forest", 0, false),
        ("Mountain", 1, false),
        ("Swamp", 1, false),
        ("Exotic Orchard", 1, false),
    ]));
    activate(&mut g, 0);
    pick(
        &mut g,
        |r| matches!(r, Reason::ManaColor { .. }),
        &colors(&[Color::B, Color::R, Color::G]),
        color(Color::G),
    );
    priority(&mut g);
    assert_eq!(pool(&g, 0), BTreeMap::from([(Color::G, 1.into())]));
    checked(&g);
}

/// CR 106.7: "any type" includes colorless; a pain land's {C}, {G} and {U}
/// abilities and an Island define the types, ignoring the pain land's cost.
#[test]
fn reflecting_pool_offers_every_type_its_controllers_lands_could_produce() {
    let mut g = Game::new(prepared(&[
        ("Reflecting Pool", 0, false),
        ("Yavimaya Coast", 0, false),
        ("Island", 0, false),
        ("Mountain", 1, false),
    ]));
    activate(&mut g, 0);
    pick(
        &mut g,
        |r| matches!(r, Reason::ManaColor { .. }),
        &colors(&[Color::U, Color::G, Color::C]),
        color(Color::C),
    );
    priority(&mut g);
    assert_eq!(pool(&g, 0), BTreeMap::from([(Color::C, 1.into())]));
    checked(&g);
}

/// CR 605.3a, 601.2g-h: the Signet's {1} is paid with a nested mana
/// activation before it adds {U}{R}.
#[test]
fn signet_pays_its_mana_cost_through_a_nested_activation() {
    let mut g = Game::new(prepared(&[
        ("Izzet Signet", 0, false),
        ("Forest", 0, false),
    ]));
    activate(&mut g, 0);
    let d = Driver::request(&mut g, u64::MAX);
    assert!(matches!(d.reason, Reason::Mana { .. }), "{:?}", d.reason);
    activate(&mut g, 1);
    Driver::answer(
        &mut g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    Driver::answer(
        &mut g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Spend {
                unrestricted: BTreeMap::from([(Color::G, 1.into())]),
            },
        },
    );
    priority(&mut g);
    assert_eq!(
        pool(&g, 0),
        BTreeMap::from([(Color::U, 1.into()), (Color::R, 1.into())])
    );
    assert!(g.current(Driver::object(&g, 0)).unwrap().tapped);
    assert!(g.current(Driver::object(&g, 1)).unwrap().tapped);
    checked(&g);
}

/// CR 118.3, 119.4: "Pay 1 life" is loss of life and is payable only with
/// at least 1 life.
#[test]
fn mana_confluence_pays_one_life_for_any_color() {
    let mut g = Game::new(prepared(&[("Mana Confluence", 0, false)]));
    activate(&mut g, 0);
    pick(
        &mut g,
        |r| matches!(r, Reason::ManaColor { .. }),
        &colors(&[Color::W, Color::U, Color::B, Color::R, Color::G]),
        color(Color::W),
    );
    priority(&mut g);
    assert_eq!(pool(&g, 0), BTreeMap::from([(Color::W, 1.into())]));
    assert_eq!(life(&g, 0), Quantity::from(LIFE - 1));
    checked(&g);

    let mut board = Board::new(catalog(), "w3-mana-base-private-witness")
        .step(TurnStep::PrecombatMain)
        .life(PlayerId(0), 0.into())
        .life(PlayerId(1), LIFE.into());
    board = board.permanent_or_hand("Mana Confluence", 0, 0, false);
    let mut g = Game::new(board.libraries("Forest", 4).prepare());
    let d = Driver::request(&mut g, u64::MAX);
    let confluence = Driver::object(&g, 0);
    assert!(
        d.index(&Candidate::Action {
            action: Action::ActivateMana { object: confluence }
        })
        .is_none()
    );
}

/// CR 734.1: reversing an unpayable cast may reverse its mana abilities.
/// Undo restores a plain land; an activation that dealt damage is kept, and
/// with it the whole set.
#[test]
fn reversal_keeps_a_damaging_activation_and_undoes_a_plain_one() {
    for kept in [false, true] {
        let mut cards = vec![("Colossal Dreadmaw", 0, true), ("Forest", 0, false)];
        if kept {
            cards.push(("Yavimaya Coast", 0, false));
        }
        let mut g = Game::new(prepared(&cards));
        Driver::cast(&mut g, CardId(0));
        activate(&mut g, 1);
        if kept {
            activate(&mut g, 2);
            pick(
                &mut g,
                |r| matches!(r, Reason::ManaAbility { .. }),
                &[printed(0), printed(1)],
                printed(1),
            );
            pick(
                &mut g,
                |r| matches!(r, Reason::ManaColor { .. }),
                &colors(&[Color::G, Color::U]),
                color(Color::G),
            );
        }
        Driver::answer(
            &mut g,
            u64::MAX,
            Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: true,
                },
            },
        );
        priority(&mut g);
        assert!(g.state.rules.stack.is_empty());
        assert_eq!(
            g.current(Driver::object(&g, 0)).unwrap().zone,
            Zone::Hand { owner: PlayerId(0) }
        );
        let forest = g.current(Driver::object(&g, 1)).unwrap().tapped;
        if kept {
            assert!(forest);
            assert_eq!(pool(&g, 0), BTreeMap::from([(Color::G, 2.into())]));
            assert_eq!(life(&g, 0), Quantity::from(LIFE - 1));
        } else {
            assert!(!forest);
            assert!(pool(&g, 0).is_empty());
            assert_eq!(life(&g, 0), Quantity::from(LIFE));
        }
        checked(&g);
    }
}

/// CR 106.6: Castle Garenbrig's "Spend this mana only to cast creature
/// spells or activate abilities of creatures." lowers from the proved
/// account as one rule over both uses; its {T}: Add {G} stays unrestricted.
#[test]
fn castle_garenbrig_restricts_its_six_mana_to_creature_spells_and_abilities() {
    let raw = include_str!(
        "../../../../../tests/fixtures/cards/de75e5dd-8a52-406c-b55c-96d686885500.json"
    );
    let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile(MANIFEST, raw)
    else {
        panic!("Castle Garenbrig must lower")
    };
    let creature = || {
        mtg_contracts::kir::Pred(vec![mtg_contracts::kir::Atom::Type {
            kind: CardKind::Creature,
        }])
    };
    let [plain, six] = definition.mana_abilities.as_slice() else {
        panic!("two mana abilities")
    };
    assert_eq!(plain.spend_restriction, None);
    assert_eq!(
        six.spend_restriction,
        Some(ManaUnitRule::new(
            vec![
                ManaSpendPermit::Spell { filter: creature() },
                ManaSpendPermit::Activation {
                    source: creature(),
                    battlefield: true,
                },
            ],
            None,
        ))
    );
}

/// The witness catalog plus Omen Hawker ("{T}: Add {C}{U}. Spend this mana
/// only to activate abilities.").
fn hawker_catalog() -> Catalog {
    let mut catalog = catalog();
    let raw = include_str!(
        "../../../../../tests/fixtures/cards/215fd0b4-5817-4335-a0ed-1694e44bde41.json"
    );
    let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile(MANIFEST, raw)
    else {
        panic!("Omen Hawker must lower")
    };
    catalog.definitions.push(*definition);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

#[test]
fn activation_only_mana_pays_the_signet_and_leaves_the_other_unit() {
    let mut game = Game::new(
        Board::new(hawker_catalog(), "nested restricted mana")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Omen Hawker", 0, 0, false)
            .permanent_or_hand("Izzet Signet", 0, 0, false)
            .libraries("Forest", 4)
            .prepare(),
    );
    activate(&mut game, 0);
    activate(&mut game, 1);
    Driver::answer(
        &mut game,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    let decision = Driver::request(&mut game, u64::MAX);
    let Shape::Pay {
        pool: offered,
        step: PayStep::Spend,
        ..
    } = &decision.shape
    else {
        panic!("expected the Signet's spending window")
    };
    let selected = offered
        .restricted
        .iter()
        .find(|unit| unit.color == Color::C)
        .unwrap()
        .clone();
    game.respond(
        decision.player,
        decision.id,
        Answer::Pay {
            pay: PayAnswer::SpendRestricted {
                unrestricted: BTreeMap::new(),
                restricted: vec![selected],
            },
        },
    )
    .unwrap();
    priority(&mut game);
    assert_eq!(
        pool(&game, 0),
        BTreeMap::from([(Color::U, 1.into()), (Color::R, 1.into())])
    );
    assert_eq!(game.state.rules.players[0].restricted_mana.len(), 1);
    assert_eq!(
        game.state.rules.players[0].restricted_mana[0].color,
        Color::U
    );
    checked(&game);
}
