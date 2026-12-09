//! Private source-backed configurations. No pool or consumer admission.
//! CR 702.12a-c,701.8a-b,704.5f-h,701.21a,120.3,514.2,614.17c:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
fn prepared(rows: &[(&str, bool)]) -> Prepared {
    let mut c = FixtureCatalog::Witness.get().clone();
    for raw in [
        include_str!(
            "../../../../../tests/fixtures/cards/f90fe86c-5cca-483b-93c2-6e856fa01c88.json"
        ),
        include_str!(
            "../../../../../tests/fixtures/cards/2bda1fb1-528c-4e66-89f1-bb1a85e9181e.json"
        ),
        include_str!(
            "../../../../../tests/fixtures/cards/6ad8011d-3471-4369-9d68-b264cc027487.json"
        ),
    ] {
        let mtg_compiler::CompileResult::Lowered { definition } =
            mtg_witness::compile(mtg_witness::CURRENT_MANIFEST, raw)
        else {
            panic!("source")
        };
        if let Some(existing) = c.definition_by_oracle_id(&definition.oracle_id) {
            assert_eq!(existing, definition.as_ref());
        } else {
            c.definitions.push(*definition);
        }
    }
    c.definitions.sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    c.validate().unwrap();
    let mut board = Board::new(c, "intrinsic-indestructible-private").step(TurnStep::PrecombatMain);
    for &(name, hand) in rows {
        board = board.permanent_or_hand(name, 0, 0, hand);
    }
    board.libraries("Forest", 6).prepare()
}
fn cast(g: &mut Game, q: u64, id: u32, targets: Vec<TargetEntity>) {
    let obj = Driver::object(g, id);
    Driver::answer(g, q, g.next_test_decision().cast(obj.card));
    loop {
        let r = Driver::request(g, q);
        let response = match &r {
            Decision {
                reason: Reason::Targets { .. },
                ..
            } => r.entity_targets(targets.clone()),
            Decision {
                shape: Shape::Pay { cost, .. },
                reason: Reason::Mana { .. },
                ..
            } => {
                let enough = g.payment_pool(r.player, cost).is_ok();
                if enough {
                    Answer::Pay {
                        pay: PayAnswer::Finish {
                            undo_on_failure: false,
                        },
                    }
                } else {
                    let land = g
                        .state
                        .rules
                        .objects
                        .values()
                        .find(|o| {
                            o.controller == r.player
                                && o.zone == Zone::Battlefield
                                && !o.tapped
                                && g.definition(o.id.card).unwrap().characteristics.kind
                                    == CardKind::Land
                        })
                        .unwrap();
                    r.activate_mana(land.id)
                }
            }
            Decision {
                shape:
                    Shape::Pay {
                        cost,
                        pool:
                            ManaPool {
                                unrestricted: available,
                                ..
                            },
                        ..
                    },
                reason: Reason::SpendMana { .. },
                ..
            } => {
                let mut rest = available.clone();
                let mut spending = BTreeMap::<Color, Quantity>::new();
                for c in &cost.colored {
                    rest.get_mut(c).unwrap().subtract(&1.into());
                    spending.entry(*c).or_default().add(&1.into());
                }
                let mut generic = cost.generic.clone();
                for (c, n) in rest {
                    let used = n.min(generic.clone());
                    generic.subtract(&used);
                    if used > Quantity::zero() {
                        spending.entry(c).or_default().add(&used);
                    }
                }
                assert_eq!(generic, Quantity::zero());
                Answer::Pay {
                    pay: PayAnswer::Spend {
                        unrestricted: spending,
                    },
                }
            }
            Decision {
                reason: Reason::Priority,
                ..
            } => break,
            x => panic!("cast request {x:?}"),
        };
        g.respond(r.player, r.id, response).unwrap();
    }
    while !g.state.rules.stack.is_empty() {
        Driver::answer(
            g,
            q,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
        Driver::request(g, q);
    }
}

#[test]
fn indestructible_paid_myr_and_zero_relic_survive_damage_cleanup() {
    mtg_witness::equipped::exercise(
        prepared(&[
            ("Darksteel Myr", true),
            ("Darksteel Relic", true),
            ("Lightning Bolt", true),
            ("Mountain", false),
            ("Mountain", false),
            ("Mountain", false),
            ("Mountain", false),
        ]),
        |g, q| {
            let r = Driver::request(g, q);
            let before = g.snapshot().unwrap();
            assert!(
                g.respond(r.player, r.id, g.next_test_decision().cast(CardId(999)))
                    .is_err()
            );
            assert_eq!(before, g.snapshot().unwrap());
            cast(g, q, 0, vec![]);
            cast(g, q, 1, vec![]);
            let myr = Driver::object(g, 0);
            let relic = Driver::object(g, 1);
            assert_eq!(g.current(myr).unwrap().zone, Zone::Battlefield);
            assert_eq!(g.current(relic).unwrap().zone, Zone::Battlefield);
            assert_eq!(
                g.state.rules.objects.values().filter(|o| o.tapped).count(),
                3
            );
            let QueryResult::Complete(QueryValue::Observation(view)) =
                g.observe(PlayerId(0), Budget::unlimited())
            else {
                panic!("observation");
            };
            let view = serde_json::to_value(view).unwrap();
            assert!(view.to_string().matches("indestructible").count() >= 2);
            for permanent in [myr, relic] {
                assert_eq!(
                    g.visible_object(PlayerId(0), g.current(permanent).unwrap())
                        .unwrap()
                        .unwrap()
                        .keywords,
                    [KeywordAbility::Indestructible]
                );
            }
            cast(g, q, 2, vec![TargetEntity::Object { object: myr }]);
            assert_eq!(g.current(myr).unwrap().marked_damage, 3.into());

            for _ in 0..200 {
                if g.current(myr).unwrap().marked_damage == Quantity::zero() {
                    break;
                }
                let r = Driver::request(g, q);
                let a = match r.clone() {
                    Decision {
                        reason: Reason::Priority,
                        ..
                    } => Answer::Pick {
                        picks: vec![vec![0]],
                    },
                    Decision {
                        reason: Reason::Attackers,
                        ..
                    } => r.attack(vec![]),
                    Decision {
                        reason: Reason::Blockers,
                        ..
                    } => r.block(vec![]),
                    x => panic!("{x:?}"),
                };
                Driver::answer(g, q, a);
            }
            assert_eq!(g.current(myr).unwrap().marked_damage, Quantity::zero());
        },
    );
}
#[test]
fn indestructible_zero_toughness_dies() {
    mtg_witness::equipped::exercise(
        prepared(&[
            ("Darksteel Myr", false),
            ("Disfigure", true),
            ("Swamp", false),
        ]),
        |g, q| {
            let myr = Driver::object(g, 0);
            cast(g, q, 1, vec![TargetEntity::Object { object: myr }]);
            assert!(matches!(
                g.current(Driver::object(g, 0)).unwrap().zone,
                Zone::Graveyard { .. }
            ));
        },
    );
}
