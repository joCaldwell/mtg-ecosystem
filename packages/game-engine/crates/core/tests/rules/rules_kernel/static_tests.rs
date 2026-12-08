//! CR 305.2, 508.1c–d, 509.1b, 514.1, 601.2f, 611.3, 613 and 700.5.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{
    Atom, Change, ChangeOp, Cmp, CombatRequirement, Cond, Pred, Scope, SpellCostChange, StaticRule,
    ZoneExpr,
};

fn board(abilities: Vec<(&str, StaticEffect)>) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for (name, effect) in abilities {
        let definition = catalog
            .definitions
            .iter_mut()
            .find(|d| d.name == name)
            .unwrap();
        definition.source_labels = None;
        definition.static_abilities.push(StaticAbility {
            functioning_zone: FunctioningZone::Battlefield,
            effect,
        });
        definition.capabilities = definition.requirements();
    }
    Board::new(catalog, "static-rules")
}

fn hand(owner: u8) -> Zone {
    Zone::Hand {
        owner: PlayerId(owner),
    }
}

fn creatures() -> Scope {
    Scope::matching(Pred::creatures())
}

fn characteristics(game: &Game, card: u32) -> Characteristics {
    game.characteristics(Driver::object(game, card)).unwrap()
}

fn pass_round(game: &mut Game) {
    for _ in 0..4 {
        Driver::pass(game);
    }
    let _ = Driver::request(game, u64::MAX);
}

#[test]
fn static_layers_reapply_in_order_and_later_timestamps_win() {
    let blue = Scope::matching(Pred(vec![
        Atom::Type {
            kind: CardKind::Creature,
        },
        Atom::Color { color: Color::U },
    ]));
    let mut game = Game::new(
        board(vec![
            (
                "Darksteel Relic",
                StaticEffect::continuous(
                    creatures(),
                    vec![
                        Change::Colors {
                            op: ChangeOp::Set,
                            colors: mtg_contracts::kir::ColorsValue::Listed {
                                colors: vec![Color::R],
                            },
                        },
                        Change::SetPowerToughness {
                            power: Some(Amount::fixed(3)),
                            toughness: Some(Amount::fixed(4)),
                        },
                    ],
                ),
            ),
            (
                "Sol Ring",
                StaticEffect::continuous(
                    creatures(),
                    vec![
                        Change::Colors {
                            op: ChangeOp::Set,
                            colors: mtg_contracts::kir::ColorsValue::Listed {
                                colors: vec![Color::U],
                            },
                        },
                        Change::SetPowerToughness {
                            power: Some(Amount::fixed(5)),
                            toughness: Some(Amount::fixed(6)),
                        },
                    ],
                ),
            ),
            (
                "Icy Manipulator",
                StaticEffect::continuous(
                    blue,
                    vec![
                        Change::PowerToughness {
                            power: Amount::fixed(2),
                            toughness: Amount::fixed(-1),
                        },
                        Change::AddKeywords {
                            keywords: vec![KeywordAbility::Flying],
                        },
                    ],
                ),
            ),
        ])
        .card("Grizzly Bears", 0, 0, Zone::Battlefield)
        .card("Icy Manipulator", 0, 0, Zone::Battlefield)
        .card("Darksteel Relic", 0, 0, hand(0))
        .card("Sol Ring", 0, 0, hand(0))
        .card("Forest", 0, 0, Zone::Battlefield)
        .empty_libraries()
        .prepare(),
    );

    Driver::cast(&mut game, CardId(2));
    Driver::pay(&mut game, &[]);
    pass_round(&mut game);
    let red = characteristics(&game, 0);
    assert_eq!(
        (red.colors, red.power, red.toughness),
        (vec![Color::R], Some(3.into()), Some(4.into()))
    );

    Driver::cast(&mut game, CardId(3));
    Driver::pay(&mut game, &[4]);
    pass_round(&mut game);
    let blue = characteristics(&game, 0);
    assert_eq!(
        (blue.colors, blue.power, blue.toughness),
        (vec![Color::U], Some(7.into()), Some(5.into()))
    );
    assert!(
        game.current_keywords(Driver::object(&game, 0))
            .contains(&KeywordAbility::Flying)
    );
}

#[test]
fn static_cost_modification_freezes_total_and_preserves_printed_mana_value() {
    let caster = PlayerExpr::static_controller();
    let tax = StaticEffect::rule(StaticRule::SpellCost {
        affects: creatures(),
        caster: caster.clone(),
        change: SpellCostChange::Increase {
            mana: ManaCost {
                generic: 2.into(),
                colored: vec![Color::G],
            },
        },
        multiplier: None,
    });
    let reduction = StaticEffect::rule(StaticRule::SpellCost {
        affects: creatures(),
        caster,
        change: SpellCostChange::Reduce {
            mana: ManaCost {
                generic: 10.into(),
                colored: vec![Color::W],
            },
            floor: false,
        },
        multiplier: None,
    });
    let mut game = Game::new(
        board(vec![("Darksteel Relic", tax), ("Sol Ring", reduction)])
            .card("Darksteel Relic", 0, 0, Zone::Battlefield)
            .card("Sol Ring", 0, 0, Zone::Battlefield)
            .card("Grizzly Bears", 0, 0, hand(0))
            .card("Forest", 0, 0, Zone::Battlefield)
            .card("Forest", 0, 0, Zone::Battlefield)
            .empty_libraries()
            .prepare(),
    );
    Driver::cast(&mut game, CardId(2));
    let decision = Driver::request(&mut game, u64::MAX);
    assert!(matches!(decision.reason, Reason::Mana { .. }));
    let paid = ManaCost {
        generic: 0.into(),
        colored: vec![Color::G, Color::G],
    };
    assert_eq!(game.top().unwrap().total_cost, paid);
    assert_eq!(characteristics(&game, 2).printed_mana_value(), 2.into());
    Driver::pay(&mut game, &[3, 4]);
    assert_eq!(game.top().unwrap().paid, Some(paid));
    assert_recoverable(JournalCase::from(&game));
}

#[test]
fn static_combat_restrictions_override_attack_requirements() {
    let effect = |requirement| {
        StaticEffect::rule(StaticRule::Combat {
            affects: Scope::Source,
            requirement,
        })
    };
    let mut game = Game::new(
        board(vec![
            ("Grizzly Bears", effect(CombatRequirement::AttackEachCombat)),
            (
                "Isamaru, Hound of Konda",
                effect(CombatRequirement::AttackEachCombat),
            ),
            (
                "Isamaru, Hound of Konda",
                effect(CombatRequirement::CantAttack),
            ),
        ])
        .step(TurnStep::BeginningCombat)
        .card("Grizzly Bears", 0, 0, Zone::Battlefield)
        .card("Isamaru, Hound of Konda", 0, 0, Zone::Battlefield)
        .empty_libraries()
        .prepare(),
    );
    pass_round(&mut game);
    let choice = Driver::request(&mut game, u64::MAX);
    assert!(matches!(choice.reason, Reason::Attackers));
    assert!(
        game.respond(choice.player, choice.id, choice.attack(vec![]))
            .is_err()
    );
    let bear = Driver::object(&game, 0);
    Driver::answer(
        &mut game,
        u64::MAX,
        choice.attack(vec![(bear, PlayerId(1))]),
    );
    let _ = Driver::request(&mut game, u64::MAX);
    assert_eq!(game.state.rules.combat.len(), 1);
    assert_eq!(game.state.rules.combat[0].attacker, bear);
}

#[test]
fn static_type_changes_feed_layer_six_and_flash_permission_respects_caster() {
    let artifact_creatures = Scope::matching(Pred(vec![
        Atom::Type {
            kind: CardKind::Creature,
        },
        Atom::Type {
            kind: CardKind::Artifact,
        },
    ]));
    let mut game = Game::new(
        board(vec![
            (
                "Darksteel Relic",
                StaticEffect::continuous(
                    Scope::matching(Pred(vec![Atom::ControlledBy {
                        player: PlayerExpr::static_controller(),
                    }])),
                    vec![Change::AddTypes {
                        kinds: vec![CardKind::Artifact],
                    }],
                ),
            ),
            (
                "Darksteel Relic",
                StaticEffect::continuous(
                    artifact_creatures,
                    vec![Change::AddKeywords {
                        keywords: vec![KeywordAbility::Reach],
                    }],
                ),
            ),
            (
                "Darksteel Relic",
                StaticEffect::rule(StaticRule::CastAsThoughFlash {
                    affects: creatures(),
                    caster: PlayerExpr::static_controller(),
                }),
            ),
        ])
        .step(TurnStep::Upkeep)
        .card("Darksteel Relic", 0, 0, Zone::Battlefield)
        .card("Grizzly Bears", 0, 0, hand(0))
        .card("Forest", 0, 0, Zone::Battlefield)
        .card("Forest", 0, 0, Zone::Battlefield)
        .card("Grizzly Bears", 1, 1, hand(1))
        .empty_libraries()
        .prepare(),
    );
    assert!(!characteristics(&game, 1).has_type(CardKind::Artifact));
    Driver::cast(&mut game, CardId(1));
    Driver::pay(&mut game, &[2, 3]);
    Driver::pass(&mut game);
    let decision = Driver::request(&mut game, u64::MAX);
    assert_eq!(decision.player, PlayerId(1));
    assert!(
        decision
            .index(&Candidate::Action {
                action: Action::Cast {
                    card: Driver::object(&game, 4)
                },
            })
            .is_none()
    );
    for _ in 0..3 {
        Driver::pass(&mut game);
    }
    let _ = Driver::request(&mut game, u64::MAX);
    assert!(characteristics(&game, 1).has_type(CardKind::Artifact));
    assert!(
        game.current_keywords(Driver::object(&game, 1))
            .contains(&KeywordAbility::Reach)
    );
}

/// CR 613.1, 613.8a: a layer-4 effect's gate ("as long as you control five
/// or more artifacts") is read against the layer-4 state it would apply to.
/// Izzet Signet's own effect makes it a land, so the count is four and the
/// gate is false whichever of the two has the later timestamp: the gated
/// effect depends on the Signet's and applies after it.
#[test]
fn a_layer_four_gate_counts_after_the_effects_it_depends_on() {
    let controller = PlayerExpr::static_controller();
    let artifacts = |other: bool| {
        let mut atoms = vec![
            Atom::Type {
                kind: CardKind::Artifact,
            },
            Atom::ControlledBy {
                player: controller.clone(),
            },
        ];
        if other {
            atoms.push(Atom::IsNot {
                object: Ref::Source,
            });
        }
        Pred(atoms)
    };
    let gated = StaticEffect::Continuous {
        affects: Scope::matching(artifacts(true)),
        changes: vec![
            Change::AddTypes {
                kinds: vec![CardKind::Creature],
            },
            Change::SetPowerToughness {
                power: Some(Amount::fixed(2)),
                toughness: Some(Amount::fixed(2)),
            },
        ],
        condition: Some(Cond::Compare {
            left: Amount::Count {
                set: SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter: artifacts(false),
                },
            },
            cmp: Cmp::AtLeast,
            right: Amount::fixed(5),
        }),
    };
    let land = StaticEffect::continuous(
        Scope::Source,
        vec![Change::SetCardTypes {
            kinds: vec![CardKind::Land],
        }],
    );
    // Both constructed statics pass the kernel checker.
    for (name, effect) in [("Icy Manipulator", &gated), ("Izzet Signet", &land)] {
        let catalog = FixtureCatalog::Witness.get();
        let mut definition = catalog
            .definitions
            .iter()
            .find(|d| d.name == name)
            .unwrap()
            .clone();
        definition.source_labels = None;
        definition.static_abilities.push(StaticAbility {
            functioning_zone: FunctioningZone::Battlefield,
            effect: effect.clone(),
        });
        definition.capabilities = definition.requirements();
        definition.validate().unwrap();
    }
    let statics = || {
        board(vec![
            ("Icy Manipulator", gated.clone()),
            ("Izzet Signet", land.clone()),
        ])
    };
    let relics = |game: &Game, cards: &[u32]| {
        cards
            .iter()
            .map(|card| {
                let c = characteristics(game, *card);
                (c.has_type(CardKind::Creature), c.power)
            })
            .collect::<Vec<_>>()
    };
    // The gated effect is older; the Signet enters later.
    let mut game = Game::new(
        statics()
            .card("Icy Manipulator", 0, 0, Zone::Battlefield)
            .card("Darksteel Relic", 0, 0, Zone::Battlefield)
            .card("Darksteel Relic", 0, 0, Zone::Battlefield)
            .card("Darksteel Relic", 0, 0, Zone::Battlefield)
            .card("Izzet Signet", 0, 0, hand(0))
            .card("Forest", 0, 0, Zone::Battlefield)
            .card("Forest", 0, 0, Zone::Battlefield)
            .libraries("Forest", 2)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(4));
    Driver::pay(&mut game, &[5, 6]);
    pass_round(&mut game);
    let signet = characteristics(&game, 4);
    assert!(signet.has_type(CardKind::Land) && !signet.has_type(CardKind::Artifact));
    assert_eq!(relics(&game, &[1, 2, 3]), vec![(false, None); 3]);
    // The gated effect enters later.
    let mut game = Game::new(
        statics()
            .card("Izzet Signet", 0, 0, Zone::Battlefield)
            .card("Darksteel Relic", 0, 0, Zone::Battlefield)
            .card("Darksteel Relic", 0, 0, Zone::Battlefield)
            .card("Darksteel Relic", 0, 0, Zone::Battlefield)
            .card("Icy Manipulator", 0, 0, hand(0))
            .card("Forest", 0, 0, Zone::Battlefield)
            .card("Forest", 0, 0, Zone::Battlefield)
            .card("Forest", 0, 0, Zone::Battlefield)
            .card("Forest", 0, 0, Zone::Battlefield)
            .libraries("Forest", 2)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(4));
    Driver::pay(&mut game, &[5, 6, 7, 8]);
    pass_round(&mut game);
    assert!(game.current(Driver::object(&game, 4)).unwrap().zone == Zone::Battlefield);
    assert_eq!(relics(&game, &[1, 2, 3]), vec![(false, None); 3]);
    // A fifth artifact meets the gate: the other artifacts are 2/2
    // creatures, and the Signet, a land, is not among them.
    let game = Game::new(
        statics()
            .card("Izzet Signet", 0, 0, Zone::Battlefield)
            .card("Darksteel Relic", 0, 0, Zone::Battlefield)
            .card("Darksteel Relic", 0, 0, Zone::Battlefield)
            .card("Darksteel Relic", 0, 0, Zone::Battlefield)
            .card("Darksteel Relic", 0, 0, Zone::Battlefield)
            .card("Icy Manipulator", 0, 0, Zone::Battlefield)
            .libraries("Forest", 2)
            .prepare(),
    );
    assert_eq!(
        relics(&game, &[1, 2, 3, 4]),
        vec![(true, Some(2.into())); 4]
    );
    assert!(!characteristics(&game, 0).has_type(CardKind::Creature));
}
