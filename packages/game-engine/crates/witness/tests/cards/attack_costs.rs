//! Costs to attack (CR 508.1d, 508.1f-k): "creatures can't attack you
//! [or planeswalkers you control] unless their controller pays [cost] for
//! each creature they control that's attacking you". The declaration's
//! total is locked in, the chosen attackers are tapped while it is paid, and
//! an unpaid declaration returns the game to the declaration (CR 508.1,
//! 733.1). Witnessed from pinned Oracle text; every decision replays in all
//! trace modes at quanta 1 and u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{StaticEffect, StaticRule, Tiers, definition_tiers};
use mtg_contracts::{Color, Definition, ManaCost};
use mtg_core::testkit::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const PROPAGANDA: &str = r7!("ea9709b6-4c37-4d5a-b04d-cd4c42e4f9dd");
const GHOSTLY_PRISON: &str = r7!("e828b189-0e8f-43b8-b909-4c23e742e028");
const WINDBORN_MUSE: &str = r7!("75e09ac6-d789-4c4d-9aca-845d68f3899f");
const BAIRD: &str = r7!("69aa6809-5468-413a-94c9-562e6de93957");
const SPHERE_OF_SAFETY: &str = r7!("92f6c063-a740-4c3c-a60a-569fd298854d");
const NORNS_ANNEX: &str = r7!("9a1fbe72-4a17-42be-8e23-d7d30a5e59c1");
const SPRINGLEAF_DRUM: &str = r7!("bdeb440d-a714-40e8-9038-f651e6ae45fb");
const PHYREXIAN_TOWER: &str = r7!("1861e642-21d5-4232-89f3-b5557f2946c1");
const ANGELIC_FIELD_MARSHAL: &str = r7!("502575f4-7c56-44bc-a77f-ae28d66c8e1f");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn lowered(card: &str) -> Definition {
    let result = mtg_witness::compile_pinned(card);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("attack-cost witness failed to lower: {result:?}");
    };
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    *definition
}

fn board(cards: &[&str]) -> Board {
    board_with(cards.iter().map(|card| lowered(card)).collect())
}

fn board_with(definitions: Vec<Definition>) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.extend(definitions);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "attack-costs")
        .step(TurnStep::BeginningCombat)
        .seed([31; 32])
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

fn attack_cost(definition: &Definition) -> &StaticRule {
    definition
        .static_abilities
        .iter()
        .find_map(|a| match &a.effect {
            StaticEffect::Rule { rule, .. } if matches!(rule, StaticRule::AttackCost { .. }) => {
                Some(rule)
            }
            _ => None,
        })
        .expect("attack cost rule")
}

fn generic(n: i64) -> ManaCost {
    ManaCost {
        generic: n.into(),
        colored: vec![],
    }
}

/// Pass priority until the attack declaration.
fn attackers(g: &mut Game) -> Decision<Rules> {
    for _ in 0..16 {
        let d = Driver::request(g, u64::MAX);
        if d.reason == Reason::Attackers {
            return d;
        }
        assert_eq!(d.reason, Reason::Priority);
        Driver::pass(g);
    }
    panic!("no attack declaration");
}

fn declare(g: &mut Game, d: &Decision<Rules>, answer: Answer) {
    g.respond(d.player, d.id, answer).unwrap();
}

/// Attack `defender`'s planeswalker `object` with `attacker`.
fn at_planeswalker(d: &Decision<Rules>, attacker: ObjectId, object: ObjectId) -> Answer {
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("expected pick")
    };
    let subject = d.index(&Candidate::Object { object: attacker }).unwrap();
    let target = d.index(&Candidate::Object { object }).unwrap();
    Answer::Pick {
        picks: slots
            .iter()
            .map(|s| {
                if s.subject == Some(subject) {
                    vec![target]
                } else {
                    vec![]
                }
            })
            .collect(),
    }
}

fn attacking(g: &Game) -> Vec<ObjectId> {
    g.state.rules.combat.iter().map(|a| a.attacker).collect()
}

fn tap_occurrences(g: &Game, target: ObjectId) -> usize {
    g.actual_journal
        .as_ref()
        .unwrap()
        .actuals
        .iter()
        .filter(|a| {
            matches!(a.facet(FacetKind::TapStatus), Some(Facet::TapStatus { object, tapped: true, .. }) if *object == target)
        })
        .count()
}

fn activate_mana(g: &mut Game, object: ObjectId) {
    let d = Driver::request(g, 1);
    let source = d
        .index(&Candidate::Action {
            action: Action::ActivateMana { object },
        })
        .unwrap();
    declare(
        g,
        &d,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    );
}

/// Propaganda, Ghostly Prison and Windborn Muse: attacking their
/// controller costs {2} per attacker, quoted by the engine; paying it
/// declares the attack, and the payment frame replays in every mode.
#[test]
fn each_attacker_pays_the_tax_to_attack_its_controller() {
    for (card, name) in [
        (PROPAGANDA, "Propaganda"),
        (GHOSTLY_PRISON, "Ghostly Prison"),
        (WINDBORN_MUSE, "Windborn Muse"),
    ] {
        let definition = lowered(card);
        assert!(
            matches!(attack_cost(&definition), StaticRule::AttackCost { mana, multiplier: None, planeswalkers: false, .. } if *mana == generic(2)),
            "{name}"
        );
        let mut g = Game::new(
            board(&[card])
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand(name, 1, 1, false)
                .libraries("Plains", 4)
                .prepare(),
        );
        let bears = [Driver::object(&g, 0), Driver::object(&g, 1)];
        g.actual_journal = Some(Box::default());
        let d = attackers(&mut g);
        let both = d.attack(bears.iter().map(|b| (*b, P1)).collect());
        assert_eq!(
            g.quote_attack_cost(P0, &both).unwrap(),
            generic(4),
            "{name}"
        );
        let one = d.attack(vec![(bears[0], P1)]);
        assert_eq!(g.quote_attack_cost(P0, &one).unwrap(), generic(2), "{name}");
        assert_eq!(
            g.quote_attack_cost(P0, &d.attack(vec![])).unwrap(),
            generic(0)
        );
        assert!(g.quote_attack_cost(P1, &one).is_err());
        declare(&mut g, &d, both);
        let d = Driver::request(&mut g, 1);
        assert!(matches!(&d.shape, Shape::Pay { cost, .. } if *cost == generic(4)));
        crate::payment_advice::assert_no_advice(&g, d.player);
        // CR 508.1f: the chosen attackers are tapped while the cost is paid.
        assert!(attacking(&g).is_empty());
        assert!(bears.iter().all(|b| g.current(*b).unwrap().tapped));
        assert_eq!(tap_occurrences(&g, bears[0]), 0);
        checked(&g);
        Driver::pay(&mut g, &[2, 3, 4, 5]);
        assert_eq!(attacking(&g), bears.to_vec(), "{name}");
        assert!(bears.iter().all(|b| g.current(*b).unwrap().tapped));
        assert!(bears.iter().all(|b| tap_occurrences(&g, *b) == 1));
        assert!((2..6).all(|n| g.current(Driver::object(&g, n)).unwrap().tapped));
        checked(&g);
    }
}

/// CR 508.1, 733.1: a declaration whose cost can't be paid is illegal; the
/// game returns to the declaration, the activated mana is undone, and a free
/// declaration (attacking nobody taxed) is then made.
#[test]
fn an_unpaid_declaration_returns_to_the_declaration() {
    let mut g = Game::new(
        board(&[PROPAGANDA])
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Propaganda", 1, 1, false)
            .libraries("Plains", 4)
            .prepare(),
    );
    let (bears, plains) = (Driver::object(&g, 0), Driver::object(&g, 1));
    let d = attackers(&mut g);
    declare(&mut g, &d, d.attack(vec![(bears, P1)]));
    Driver::pay(&mut g, &[1]);
    let d = Driver::request(&mut g, 1);
    assert_eq!(d.reason, Reason::Attackers);
    assert!(attacking(&g).is_empty());
    assert!(!g.current(bears).unwrap().tapped);
    assert!(!g.current(plains).unwrap().tapped);
    assert_eq!(
        g.state.rules.players[0]
            .mana
            .values()
            .filter(|n| **n > Quantity::zero())
            .count(),
        0
    );
    checked(&g);
    declare(&mut g, &d, d.attack(vec![]));
    assert!(attacking(&g).is_empty());
    checked(&g);
}

/// Interaction (CR 508.1f with CR 106.4): a chosen attacker is tapped while
/// the cost is paid, so Llanowar Elves attacking past Ghostly Prison can't
/// tap for the mana; Grizzly Bears attacking alone can be paid by the Elves.
#[test]
fn a_chosen_attacker_cannot_tap_to_pay_its_own_tax() {
    let mut g = Game::new(
        board(&[GHOSTLY_PRISON])
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Ghostly Prison", 1, 1, false)
            .libraries("Plains", 4)
            .prepare(),
    );
    let (elves, bears) = (Driver::object(&g, 0), Driver::object(&g, 1));
    let d = attackers(&mut g);
    declare(&mut g, &d, d.attack(vec![(elves, P1)]));
    let d = Driver::request(&mut g, 1);
    let elves_mana = Candidate::Action {
        action: Action::ActivateMana { object: elves },
    };
    assert!(d.index(&elves_mana).is_none());
    assert!(
        d.index(&Candidate::Action {
            action: Action::ActivateMana {
                object: Driver::object(&g, 2)
            }
        })
        .is_some()
    );
    checked(&g);
    Driver::pay(&mut g, &[2]);
    let d = Driver::request(&mut g, 1);
    assert_eq!(d.reason, Reason::Attackers);
    declare(&mut g, &d, d.attack(vec![(bears, P1)]));
    let d = Driver::request(&mut g, 1);
    assert!(d.index(&elves_mana).is_some());
    Driver::pay(&mut g, &[0, 2]);
    assert_eq!(attacking(&g), vec![bears]);
    assert!(g.current(elves).unwrap().tapped);
    checked(&g);
}

/// CR 508.1f, 508.1i, 302.6, 733.1: the attacker is already tapped
/// when Drum asks for a creature. Its tap is undone with the declaration,
/// independently of the player's decision to keep or undo the mana ability.
#[test]
fn drum_cannot_tap_a_nonvigilant_attacker_during_payment() {
    for undo_on_failure in [true, false] {
        let mut g = Game::new(
            board(&[SPRINGLEAF_DRUM, GHOSTLY_PRISON])
                .permanent_or_hand("Springleaf Drum", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Llanowar Elves", 0, 0, false)
                .permanent_or_hand("Ghostly Prison", 1, 1, false)
                .libraries("Plains", 4)
                .prepare(),
        );
        let drum = Driver::object(&g, 0);
        let bears = Driver::object(&g, 1);
        let elves = Driver::object(&g, 2);
        g.actual_journal = Some(Box::default());
        let d = attackers(&mut g);
        declare(&mut g, &d, d.attack(vec![(bears, P1)]));
        activate_mana(&mut g, drum);
        let d = Driver::request(&mut g, 1);
        assert!(g.current(bears).unwrap().tapped);
        assert!(attacking(&g).is_empty());
        assert_eq!(d.candidates, vec![Candidate::Object { object: elves }]);
        let forged = Answer::Pick {
            picks: vec![vec![1]],
        };
        assert!(g.respond(d.player, d.id, forged).is_err());
        checked(&g);
        Driver::pick_object(&mut g, elves);
        let d = Driver::request(&mut g, 1);
        let answer = d.pick_one(&Candidate::Color { color: Color::G }).unwrap();
        declare(&mut g, &d, answer);

        let d = Driver::request(&mut g, 1);
        assert!(g.current(elves).unwrap().tapped);
        assert_eq!(
            g.state.rules.players[0].mana.get(&Color::G),
            Some(&1.into())
        );
        checked(&g);
        declare(
            &mut g,
            &d,
            Answer::Pay {
                pay: PayAnswer::Finish { undo_on_failure },
            },
        );
        assert_eq!(Driver::request(&mut g, 1).reason, Reason::Attackers);
        assert!(attacking(&g).is_empty());
        assert!(!g.current(bears).unwrap().tapped);
        assert_eq!(tap_occurrences(&g, bears), 0);
        assert_eq!(g.current(drum).unwrap().tapped, !undo_on_failure);
        assert_eq!(g.current(elves).unwrap().tapped, !undo_on_failure);
        assert_eq!(
            g.state.rules.players[0].mana.get(&Color::G) == Some(&1.into()),
            !undo_on_failure
        );
        checked(&g);
    }
}

#[test]
fn ending_the_game_in_a_nested_mana_choice_undoes_the_declaration_tap() {
    let mut g = Game::new(
        board(&[SPRINGLEAF_DRUM, GHOSTLY_PRISON])
            .permanent_or_hand("Springleaf Drum", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .permanent_or_hand("Ghostly Prison", 1, 1, false)
            .libraries("Plains", 4)
            .prepare(),
    );
    let drum = Driver::object(&g, 0);
    let bears = Driver::object(&g, 1);
    let d = attackers(&mut g);
    declare(&mut g, &d, d.attack(vec![(bears, P1)]));
    activate_mana(&mut g, drum);
    Driver::request(&mut g, 1);
    assert!(g.current(bears).unwrap().tapped);
    // Sparse witness boards still have four seats. Keep the attacked
    // player for last so the terminal concession cancels the declaration.
    for player in [PlayerId(2), PlayerId(3), P1] {
        g.concede(player).unwrap();
    }
    assert_eq!(Driver::settle(&mut g, 1), Advance::Finished { winner: P0 });
    assert!(!g.current(bears).unwrap().tapped);
    assert!(attacking(&g).is_empty());
    checked(&g);
}

/// CR 508.1h, 508.1k, 800.4e: the defender can leave during payment.
/// The fixed cost still applies and the creature still attacks. The
/// departed player neither chooses blockers nor takes combat damage.
#[test]
fn a_defender_can_leave_during_payment_without_cancelling_the_attack() {
    let mut g = Game::new(
        board(&[GHOSTLY_PRISON])
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Ghostly Prison", 1, 1, false)
            .libraries("Plains", 4)
            .prepare(),
    );
    let bears = Driver::object(&g, 0);
    let prison = Driver::object(&g, 3);
    let life = g.state.rules.players[1].life.clone();
    let d = attackers(&mut g);
    declare(&mut g, &d, d.attack(vec![(bears, P1)]));
    assert!(matches!(
        Driver::request(&mut g, 1).shape,
        Shape::Pay { .. }
    ));
    g.concede(P1).unwrap();
    let d = Driver::request(&mut g, 1);
    assert!(!g.live_players().contains(&P1));
    assert!(g.current(prison).is_err());
    assert!(matches!(&d.shape, Shape::Pay { cost, .. } if *cost == generic(2)));
    checked(&g);

    Driver::pay(&mut g, &[1, 2]);
    assert_eq!(attacking(&g), vec![bears]);
    assert_eq!(g.state.rules.combat[0].defender, P1);
    checked(&g);
    g.actual_journal = Some(Box::default());
    loop {
        let d = Driver::request(&mut g, 1);
        assert_eq!(d.reason, Reason::Priority);
        assert_ne!(d.player, P1);
        if g.state.rules.turn.step == TurnStep::EndCombat {
            break;
        }
        Driver::pass(&mut g);
    }
    assert_eq!(g.state.rules.players[1].life, life);
    assert!(g.actual_journal.take().unwrap().actuals.iter().all(|a| {
        !matches!(a.facet(FacetKind::Damage), Some(Facet::Damage { hit, .. })
            if hit.recipient == (DamageRecipient::Player { player: P1 }))
    }));
    checked(&g);
}

/// CR 702.20b, 508.1k: a vigilant chosen creature may help pay the
/// declaration's cost, and its legal mana tap doesn't prevent the attack.
#[test]
fn drum_taps_a_vigilant_attacker_without_removing_it_from_combat() {
    let mut g = Game::new(
        board(&[BAIRD, SPRINGLEAF_DRUM, GHOSTLY_PRISON])
            .permanent_or_hand("Baird, Steward of Argive", 0, 0, false)
            .permanent_or_hand("Springleaf Drum", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Ghostly Prison", 1, 1, false)
            .libraries("Plains", 4)
            .prepare(),
    );
    let baird = Driver::object(&g, 0);
    let drum = Driver::object(&g, 1);
    let d = attackers(&mut g);
    declare(&mut g, &d, d.attack(vec![(baird, P1)]));
    activate_mana(&mut g, drum);
    let d = Driver::request(&mut g, 1);
    assert!(!g.current(baird).unwrap().tapped);
    assert_eq!(d.candidates, vec![Candidate::Object { object: baird }]);
    checked(&g);
    Driver::pick_object(&mut g, baird);
    let d = Driver::request(&mut g, 1);
    let answer = d.pick_one(&Candidate::Color { color: Color::W }).unwrap();
    declare(&mut g, &d, answer);
    Driver::pay(&mut g, &[2]);
    assert_eq!(attacking(&g), vec![baird]);
    assert!(g.current(baird).unwrap().tapped);
    checked(&g);
}

/// CR 508.1f, 702.20b: losing vigilance during the mana window doesn't
/// retroactively tap an attacker that had vigilance when chosen.
#[test]
fn losing_vigilance_during_payment_does_not_add_a_declaration_tap() {
    let mut g = Game::new(
        board(&[ANGELIC_FIELD_MARSHAL, PHYREXIAN_TOWER, GHOSTLY_PRISON])
            .permanent_or_hand("Angelic Field Marshal", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Isamaru, Hound of Konda", 0, 0, false)
            .permanent_or_hand("Phyrexian Tower", 0, 0, false)
            .permanent_or_hand("Ghostly Prison", 1, 1, false)
            .commander(CardId(2))
            .libraries("Plains", 4)
            .prepare(),
    );
    let bears = Driver::object(&g, 1);
    let isamaru = Driver::object(&g, 2);
    let tower = Driver::object(&g, 3);
    let d = attackers(&mut g);
    declare(&mut g, &d, d.attack(vec![(bears, P1)]));
    Driver::request(&mut g, 1);
    checked(&g);
    activate_mana(&mut g, tower);
    let d = Driver::request(&mut g, 1);
    let answer = d
        .pick_one(&Candidate::ManaAbility {
            ability: mtg_core::ManaAbilityIdentity::Printed { index: 1 },
        })
        .unwrap();
    declare(&mut g, &d, answer);
    Driver::request(&mut g, 1);
    assert!(!g.current(bears).unwrap().tapped);
    checked(&g);
    Driver::pick_object(&mut g, isamaru);
    let d = Driver::request(&mut g, 1);
    assert!(matches!(d.reason, Reason::Mana { .. }));
    assert_eq!(
        g.state.rules.players[0].mana.get(&Color::B),
        Some(&2.into())
    );
    assert!(
        !g.visible_object(P0, g.current(bears).unwrap())
            .unwrap()
            .unwrap()
            .keywords
            .contains(&mtg_contracts::KeywordAbility::Vigilance)
    );
    assert!(!g.current(bears).unwrap().tapped);
    checked(&g);
    Driver::pay(&mut g, &[]);
    assert_eq!(attacking(&g), vec![bears]);
    assert!(!g.current(bears).unwrap().tapped);
    checked(&g);
}

/// Baird, Steward of Argive also taxes attacks on planeswalkers its
/// controller controls ({1} each); Propaganda does not, so attacking Jace
/// Beleren under Propaganda alone is free.
#[test]
fn planeswalker_attacks_pay_only_rules_that_name_planeswalkers() {
    assert!(matches!(
        attack_cost(&lowered(BAIRD)),
        StaticRule::AttackCost { planeswalkers: true, mana, .. } if *mana == generic(1)
    ));
    for (card, name, cost) in [
        (BAIRD, "Baird, Steward of Argive", 1),
        (PROPAGANDA, "Propaganda", 0),
    ] {
        let mut g = Game::new(
            board_with(vec![
                lowered(card),
                super::evasion::lowered(super::planeswalker::JACE),
            ])
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand(name, 1, 1, false)
            .permanent_or_hand("Jace Beleren", 1, 1, false)
            .libraries("Plains", 4)
            .prepare(),
        );
        let (bears, jace) = (Driver::object(&g, 0), Driver::object(&g, 3));
        let d = attackers(&mut g);
        let answer = at_planeswalker(&d, bears, jace);
        assert_eq!(
            g.quote_attack_cost(P0, &answer).unwrap(),
            generic(cost),
            "{name}"
        );
        declare(&mut g, &d, answer);
        if cost > 0 {
            checked(&g);
            Driver::pay(&mut g, &[1]);
        } else {
            Driver::settle(&mut g, u64::MAX);
        }
        assert_eq!(attacking(&g), vec![bears], "{name}");
        assert_eq!(g.state.rules.combat[0].planeswalker, Some(jace));
        checked(&g);
    }
}

/// Sphere of Safety's {X} counts the enchantments its controller controls
/// when the declaration is made (CR 508.1h); with Propaganda beside it the
/// two costs add: {2} + {2} for one attacker.
#[test]
fn sphere_of_safety_counts_enchantments_and_adds_to_other_taxes() {
    assert!(matches!(
        attack_cost(&lowered(SPHERE_OF_SAFETY)),
        StaticRule::AttackCost {
            planeswalkers: true,
            multiplier: Some(_),
            ..
        }
    ));
    for (with_propaganda, cost) in [(false, 1), (true, 4)] {
        let mut b = board(&[SPHERE_OF_SAFETY, PROPAGANDA])
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Sphere of Safety", 1, 1, false);
        if with_propaganda {
            b = b.permanent_or_hand("Propaganda", 1, 1, false);
        }
        let mut g = Game::new(b.libraries("Plains", 4).prepare());
        let bears = Driver::object(&g, 0);
        let d = attackers(&mut g);
        let answer = d.attack(vec![(bears, P1)]);
        assert_eq!(g.quote_attack_cost(P0, &answer).unwrap(), generic(cost));
        declare(&mut g, &d, answer);
        checked(&g);
    }
}

/// Negative neighbours: Norn's Annex's Phyrexian {W/P} cost is rejected,
/// not lowered as {W}; KIR refuses an attack cost with colorless symbols or
/// another defender.
#[test]
fn unsupported_attack_costs_reject() {
    assert!(!matches!(
        mtg_witness::compile_pinned(NORNS_ANNEX),
        mtg_compiler::CompileResult::Lowered { .. }
    ));
    let base = lowered(PROPAGANDA);
    let mutations: [fn(&mut StaticRule); 2] = [
        |rule| {
            if let StaticRule::AttackCost { mana, .. } = rule {
                mana.colored = vec![Color::C];
            }
        },
        |rule| {
            if let StaticRule::AttackCost { defender, .. } = rule {
                *defender = mtg_contracts::kir::PlayerExpr::opponents_of(
                    mtg_contracts::kir::PlayerExpr::static_controller(),
                );
            }
        },
    ];
    for mutate in mutations {
        let mut definition = base.clone();
        for ability in &mut definition.static_abilities {
            if let StaticEffect::Rule { rule, .. } = &mut ability.effect {
                mutate(rule);
            }
        }
        assert!(definition_tiers(&definition).is_err());
    }
}

/// CR 508.1d, 601.2f: a multiplied attack cost repeats its coloured
/// symbols. Propaganda changed to {W} for each attacker, times two, quotes
/// {W}{W}{W}{W} for two attackers, and four Plains pay it.
#[test]
fn a_multiplied_attack_cost_repeats_its_coloured_symbols() {
    let mut definition = lowered(PROPAGANDA);
    for ability in &mut definition.static_abilities {
        if let StaticEffect::Rule {
            rule: StaticRule::AttackCost {
                mana, multiplier, ..
            },
            ..
        } = &mut ability.effect
        {
            *mana = ManaCost {
                generic: 0.into(),
                colored: vec![Color::W],
            };
            *multiplier = Some(mtg_contracts::kir::Amount::Fixed { value: 2.into() });
        }
    }
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    let mut g = Game::new(
        board_with(vec![definition])
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Propaganda", 1, 1, false)
            .libraries("Plains", 4)
            .prepare(),
    );
    let bears = [Driver::object(&g, 0), Driver::object(&g, 1)];
    let d = attackers(&mut g);
    let both = d.attack(bears.iter().map(|b| (*b, P1)).collect());
    let four = ManaCost {
        generic: 0.into(),
        colored: vec![Color::W; 4],
    };
    assert_eq!(g.quote_attack_cost(P0, &both).unwrap(), four);
    declare(&mut g, &d, both);
    let d = Driver::request(&mut g, 1);
    assert!(matches!(&d.shape, Shape::Pay { cost, .. } if *cost == four));
    checked(&g);
    Driver::pay(&mut g, &[2, 3, 4, 5]);
    assert_eq!(attacking(&g), bears.to_vec());
    checked(&g);
}

/// Juggernaut, "attacks each combat if able" (pinned Oracle text).
const JUGGERNAUT: &str = include_str!(concat!(
    "../../../../tests/fixtures/cards/",
    "4ac9116f-36bc-4d71-b696-d6ee064e1d58.json"
));

/// The minimum of `attacker`'s attack slot and the defenders it may attack.
fn requirement(d: &Decision<Rules>, attacker: ObjectId) -> (u32, Vec<Candidate<Rules>>) {
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("expected pick")
    };
    let subject = d.index(&Candidate::Object { object: attacker }).unwrap();
    let slot = slots.iter().find(|s| s.subject == Some(subject)).unwrap();
    let allowed = slot
        .allowed
        .iter()
        .map(|&i| d.candidates[i as usize].clone())
        .collect();
    (slot.min, allowed)
}

/// Advance past a declaration that costs nothing: no payment is asked.
fn unpaid(g: &mut Game) {
    let next = Driver::request(g, u64::MAX);
    assert!(
        !matches!(next.shape, Shape::Pay { .. }),
        "{:?}",
        next.reason
    );
}

/// CR 508.1d: a creature that attacks each combat if able is not obliged
/// to attack when every defender it could attack costs something to
/// attack, since the player isn't required to pay. With a free defender
/// beside a taxed one it must still attack someone, and the free one
/// satisfies it.
#[test]
fn a_must_attack_creature_is_obliged_only_when_some_defender_is_free() {
    let opponents = [P1, PlayerId(2), PlayerId(3)];
    let setup =
        |taxing: &[PlayerId]| {
            let mut b = board_with(vec![lowered(PROPAGANDA), lowered(JUGGERNAUT)])
                .permanent_or_hand("Juggernaut", 0, 0, false);
            for seat in taxing {
                b = b.permanent_or_hand("Propaganda", seat.0, seat.0, false);
            }
            Game::new(b.libraries("Plains", 4).prepare())
        };
    let defenders: Vec<_> = opponents
        .iter()
        .map(|&player| Candidate::Player { player })
        .collect();

    // Every opponent has Propaganda: no defender is free to attack.
    let mut g = setup(&opponents);
    let jug = Driver::object(&g, 0);
    let d = attackers(&mut g);
    assert_eq!(requirement(&d, jug), (0, defenders.clone()));
    declare(&mut g, &d, d.attack(vec![]));
    unpaid(&mut g);
    assert!(attacking(&g).is_empty());
    checked(&g);

    // Only seat 1 has Propaganda: Juggernaut must attack, and the free
    // defenders satisfy the requirement without any payment.
    let mut g = setup(&[P1]);
    let jug = Driver::object(&g, 0);
    let d = attackers(&mut g);
    assert_eq!(requirement(&d, jug), (1, defenders));
    assert!(g.respond(d.player, d.id, d.attack(vec![])).is_err());
    let free = d.attack(vec![(jug, opponents[1])]);
    assert_eq!(g.quote_attack_cost(P0, &free).unwrap(), generic(0));
    declare(&mut g, &d, free);
    unpaid(&mut g);
    assert_eq!(attacking(&g), vec![jug]);
    checked(&g);
}
