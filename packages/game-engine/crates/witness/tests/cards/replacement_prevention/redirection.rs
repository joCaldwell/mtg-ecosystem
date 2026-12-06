//! CR 614.9, 615.7, 616.1–2 and 120.3: redirect the same damage occurrence
//! and settle it against its final recipient.
use super::*;
use mtg_contracts::kir::{StaticEffect, StaticRule};

const PARIAH: &str = record!("2c5c8250-1860-42a1-a335-071f54830d37");
const PARIAHS_SHIELD: &str = record!("f2103ab8-a183-4db8-98dd-4146217b5125");
const ARCHANGEL: &str = record!("3a105959-dfce-4202-b37f-ae635dfcb30b");
const DEFEND: &str = record!("1dd64972-5713-4c25-b7a5-a35a56886ef4");
const COMMENCEMENT: &str = record!("56ea8f6b-a765-44e7-bf0e-4d4a2405684b");
const RIOT: &str = record!("a189e20f-1072-4608-9e50-da2a9d7a7ee3");
const COURSER: &str = record!("2f5bf099-2e01-4e1c-9ebf-0ce0ac66939e");
const MISSION: &str = record!("11bf211c-95a3-4e7f-bd08-13f979d54e73");
const NIGHTHAWK: &str = record!("feb244f8-bcb1-44cf-9940-2719221a7309");
const DREADMAW: &str = record!("08c7db90-c0cf-4482-b7ee-bb033e5996d2");
const ISAMARU: &str = record!("cfb756dd-6fe1-430a-8f04-8b10cac62a86");
const BOLT: &str = record!("4457ed35-7c10-48c8-9776-456485fdf070");
const BRUSHLAND: &str = record!("5eb8b497-ec9a-4a89-ad29-1ec3ca82da7c");
const FLICKER: &str = record!("ad0070db-6454-41cb-861f-8f5b8fc2a3b8");

fn catalog(rows: &[&str]) -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in rows {
        let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile_pinned(raw)
        else {
            panic!("redirection witness card did not lower");
        };
        if !catalog
            .definitions
            .iter()
            .any(|d| d.oracle_id == definition.oracle_id)
        {
            catalog.definitions.push(*definition);
        }
    }
    catalog
}

fn target(g: &Game, card: u32) -> TargetEntity {
    TargetEntity::Object {
        object: object(g, card),
    }
}

fn player(seat: PlayerId) -> TargetEntity {
    TargetEntity::Player { player: seat }
}

fn cast_paid(g: &mut Game, card: u32, targets: Vec<TargetEntity>, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    if !targets.is_empty() {
        let decision = Driver::request(g, u64::MAX);
        let answer = match &decision.shape {
            Shape::Pick { slots, .. } if slots.len() == 1 && targets.len() > 1 => Answer::Pick {
                picks: vec![
                    targets
                        .into_iter()
                        .map(|target| {
                            let candidate = match target {
                                TargetEntity::Object { object } => Candidate::Object { object },
                                TargetEntity::Player { player } => Candidate::Player { player },
                            };
                            decision.index(&candidate).unwrap()
                        })
                        .collect(),
                ],
            },
            _ => decision.entity_targets(targets),
        };
        g.respond(decision.player, decision.id, answer).unwrap();
    }
    Driver::pay(g, lands);
    resolve(g, None);
}

fn pass_to_main(g: &mut Game, seat: PlayerId) {
    for _ in 0..100 {
        let decision = Driver::request(g, u64::MAX);
        if decision.reason == Reason::Priority
            && decision.player == seat
            && g.state.rules.turn_owner == seat
            && g.state.rules.turn.step == TurnStep::PrecombatMain
        {
            return;
        }
        let answer = match decision.reason {
            Reason::Priority => mtg_witness::temporary::pass(&decision),
            Reason::Attackers => decision.attack(vec![]),
            Reason::Blockers => decision.block(vec![]),
            other => panic!("unexpected turn decision: {other:?}"),
        };
        g.respond(decision.player, decision.id, answer).unwrap();
    }
    panic!("main phase did not arrive");
}

fn pass_until_cast(g: &mut Game, card: u32) {
    let action = Candidate::Action {
        action: Action::Cast {
            card: object(g, card),
        },
    };
    for _ in 0..8 {
        let decision = Driver::request(g, u64::MAX);
        assert_eq!(
            decision.reason,
            Reason::Priority,
            "card {card} is unavailable"
        );
        if decision.index(&action).is_some() {
            return;
        }
        g.respond(
            decision.player,
            decision.id,
            mtg_witness::temporary::pass(&decision),
        )
        .unwrap();
    }
    panic!("card {card} is unavailable");
}

fn attack(
    g: &mut Game,
    attacks: &[(u32, TargetEntity)],
    choose_replacement: impl FnMut(&Game, &Decision<Rules>) -> usize,
) -> (usize, usize) {
    attack_at_quantum(g, attacks, u64::MAX, choose_replacement)
}

fn attack_at_quantum(
    g: &mut Game,
    attacks: &[(u32, TargetEntity)],
    quantum: u64,
    mut choose_replacement: impl FnMut(&Game, &Decision<Rules>) -> usize,
) -> (usize, usize) {
    let (mut choices, mut draws) = (0, 0);
    for _ in 0..80 {
        let decision = Driver::request(g, quantum);
        let answer = match &decision.reason {
            Reason::Attackers => {
                let Shape::Pick { slots, .. } = &decision.shape else {
                    panic!("missing attacker slots");
                };
                let assignments = attacks
                    .iter()
                    .map(|(attacker, to)| {
                        let attacker = decision
                            .index(&Candidate::Object {
                                object: object(g, *attacker),
                            })
                            .unwrap();
                        let defender = match *to {
                            TargetEntity::Player { player } => Candidate::Player { player },
                            TargetEntity::Object { object } => Candidate::Object { object },
                        };
                        (attacker, decision.index(&defender).unwrap())
                    })
                    .collect::<Vec<_>>();
                Answer::Pick {
                    picks: slots
                        .iter()
                        .map(|slot| {
                            assignments
                                .iter()
                                .find(|(attacker, _)| Some(*attacker) == slot.subject)
                                .map_or_else(Vec::new, |(_, defender)| vec![*defender])
                        })
                        .collect(),
                }
            }
            Reason::Blockers => decision.block(vec![]),
            Reason::OptionalEffect => {
                draws += 1;
                decision
                    .pick_one(&Candidate::Flag { flag: Flag::Accept })
                    .unwrap()
            }
            Reason::Replacement { .. } => {
                choices += 1;
                g.validate_state().unwrap();
                assert_recoverable_pending(g);
                decision.select(decision.candidates[choose_replacement(g, &decision)].clone())
            }
            Reason::Priority if g.state.rules.turn.step == TurnStep::PostcombatMain => {
                checked(g);
                return (choices, draws);
            }
            Reason::Priority => mtg_witness::temporary::pass(&decision),
            reason => panic!("unexpected combat decision: {reason:?}"),
        };
        g.respond(decision.player, decision.id, answer).unwrap();
    }
    panic!("combat did not finish");
}

fn simultaneous_redirect_board(defender: PlayerId, double: bool) -> Game {
    let attacker = PlayerId(1 - defender.0);
    let mut rows = vec![PARIAH, DREADMAW, NIGHTHAWK, COURSER, SHIELDMATES_BLESSING];
    let mut cards = vec![
        ("Pariah", defender.0, hand(defender)),
        ("Plains", defender.0, bf()),
        ("Plains", defender.0, bf()),
        ("Plains", defender.0, bf()),
        ("Colossal Dreadmaw", attacker.0, bf()),
        ("Vampire Nighthawk", attacker.0, bf()),
        ("Centaur Courser", attacker.0, bf()),
        ("Shieldmate's Blessing", attacker.0, hand(attacker)),
        ("Plains", attacker.0, bf()),
    ];
    if double {
        rows.push(DICTATE);
        cards.push(("Dictate of the Twin Gods", attacker.0, bf()));
    }
    let mut g = with_catalog(catalog(&rows), 2, &cards);
    pass_to_main(&mut g, defender);
    let host = target(&g, 4);
    cast(&mut g, 0, vec![host]);
    pass_to_main(&mut g, attacker);
    cast(&mut g, 7, vec![host]);
    g
}

/// Each case builds its own board, so each is its own test: libtest runs
/// them on separate threads.
mod redirection_groups_simultaneous_hits_before_a_budget_shield {
    use super::*;

    #[test]
    fn p0_shield_on_courser() {
        case(P0, false);
    }

    #[test]
    fn p0_shield_on_lifelink() {
        case(P0, true);
    }

    #[test]
    fn p1_shield_on_courser() {
        case(P1, false);
    }

    #[test]
    fn p1_shield_on_lifelink() {
        case(P1, true);
    }

    fn case(defender: PlayerId, shield_on_lifelink: bool) {
        let attacker = PlayerId(1 - defender.0);
        let mut g = simultaneous_redirect_board(defender, false);
        let host = target(&g, 4);
        let (choices, _) = attack(
            &mut g,
            &[(5, player(defender)), (6, player(defender))],
            |g, d| {
                let group = g.pending_damage().unwrap();
                assert_eq!(d.player, attacker);
                assert_eq!(d.candidates.len(), 2);
                assert_eq!(group.applications.len(), 2);
                assert!(
                    group
                        .applications
                        .iter()
                        .all(|a| a.recipient_after.is_some() && a.prevented == Quantity::zero())
                );
                d.candidates.iter().position(|choice| {
                matches!(choice, Candidate::Replacement {
                    choice: ReplacementOption::Damage { damage, .. },
                } if (group.entries[damage.0 as usize].source.object.card == CardId(5)) == shield_on_lifelink)
            }).unwrap()
            },
        );
        assert_eq!(choices, 1);
        assert_eq!(
            life(&g, attacker),
            if shield_on_lifelink { 40 } else { 42 }.into()
        );
        assert_eq!(life(&g, defender), 40.into());
        let host = match host {
            TargetEntity::Object { object } => object,
            _ => unreachable!(),
        };
        let dealt = g
            .trace()
            .occurrences()
            .filter_map(|row| row.actual.damage.as_ref())
            .flat_map(|settlement| &settlement.hits)
            .find(|hit| hit.recipient == DamageRecipient::Permanent { object: host })
            .expect("one hit on the redirected recipient");
        assert_eq!(dealt.amount, 2.into());
        assert_eq!(
            zone(&g, 4),
            if shield_on_lifelink {
                bf()
            } else {
                Zone::Graveyard { owner: attacker }
            }
        );
    }
}

/// Each case builds its own board, so each is its own test: libtest runs
/// them on separate threads.
mod chosen_redirects_preserve_the_simultaneous_shield_choice {
    use super::*;

    #[test]
    fn p0_quantum_one_lifelink_first() {
        case(P0, 1, true);
    }

    #[test]
    fn p0_quantum_one_lifelink_second() {
        case(P0, 1, false);
    }

    #[test]
    fn p0_quantum_max_lifelink_first() {
        case(P0, u64::MAX, true);
    }

    #[test]
    fn p0_quantum_max_lifelink_second() {
        case(P0, u64::MAX, false);
    }

    #[test]
    fn p1_quantum_one_lifelink_first() {
        case(P1, 1, true);
    }

    #[test]
    fn p1_quantum_one_lifelink_second() {
        case(P1, 1, false);
    }

    #[test]
    fn p1_quantum_max_lifelink_first() {
        case(P1, u64::MAX, true);
    }

    #[test]
    fn p1_quantum_max_lifelink_second() {
        case(P1, u64::MAX, false);
    }

    fn case(defender: PlayerId, quantum: u64, lifelink_first: bool) {
        let attacker = PlayerId(1 - defender.0);
        let mut g = simultaneous_redirect_board(defender, true);
        let (choices, _) = attack_at_quantum(
            &mut g,
            &[(5, player(defender)), (6, player(defender))],
            quantum,
            |g, decision| {
                let group = g.pending_damage().unwrap();
                let done = group.applications.len();
                let redirect = done < 2;
                assert_eq!(decision.player, if redirect { defender } else { attacker });
                if done == 2 {
                    // Both original hits can take the same budget shield, and
                    // doubling can still be ordered before or after it.
                    assert_eq!(decision.candidates.len(), 4);
                    for hit in &group.entries {
                        assert!(decision.candidates.iter().any(|candidate| {
                            matches!(candidate, Candidate::Replacement {
                                choice: ReplacementOption::Damage {
                                    effect: EffectKey::Resolved { .. }, damage,
                                },
                            } if *damage == hit.id)
                        }));
                    }
                }
                let card = CardId(match done {
                    0 => 5,
                    1 => 6,
                    2 => {
                        if lifelink_first {
                            5
                        } else {
                            6
                        }
                    }
                    3 if lifelink_first => 6,
                    _ => panic!("unexpected extra damage choice"),
                });
                decision
                    .candidates
                    .iter()
                    .position(|candidate| {
                        let Candidate::Replacement {
                            choice: ReplacementOption::Damage { effect, damage },
                        } = candidate
                        else {
                            return false;
                        };
                        let effect_matches = if redirect {
                            matches!(effect, EffectKey::StaticAbility { source, .. }
                            if source.card == CardId(0))
                        } else {
                            matches!(effect, EffectKey::Resolved { .. })
                        };
                        effect_matches
                            && group.entries[damage.0 as usize].source.object.card == card
                    })
                    .unwrap()
            },
        );
        assert_eq!(choices, if lifelink_first { 4 } else { 3 });
        assert_eq!(
            life(&g, attacker),
            if lifelink_first { 40 } else { 44 }.into()
        );
        assert_eq!(life(&g, defender), 40.into());
        assert_eq!(
            zone(&g, 4),
            if lifelink_first {
                bf()
            } else {
                Zone::Graveyard { owner: attacker }
            }
        );
    }
}

#[test]
fn redirection_preserves_deathtouch_and_lifelink() {
    let mut archangel = with_catalog(
        catalog(&[ARCHANGEL, NIGHTHAWK]),
        2,
        &[
            ("Empyrial Archangel", 1, bf()),
            ("Vampire Nighthawk", 0, bf()),
        ],
    );
    attack(&mut archangel, &[(1, player(P1))], no_choice);
    assert_eq!(zone(&archangel, 0), Zone::Graveyard { owner: P1 });
    assert_eq!(life(&archangel, P0), 42.into());
    assert_eq!(life(&archangel, P1), 40.into());

    let mut shielded = with_catalog(
        catalog(&[PARIAH, NIGHTHAWK, DREADMAW, SHIELDMATES_BLESSING]),
        2,
        &[
            ("Pariah", 0, hand(P0)),
            ("Plains", 0, bf()),
            ("Plains", 0, bf()),
            ("Plains", 0, bf()),
            ("Plains", 0, bf()),
            ("Colossal Dreadmaw", 0, bf()),
            ("Vampire Nighthawk", 1, bf()),
            ("Shieldmate's Blessing", 0, hand(P0)),
        ],
    );
    let host = target(&shielded, 5);
    cast(&mut shielded, 0, vec![host]);
    pass_to_main(&mut shielded, P1);
    pass_until_cast(&mut shielded, 7);
    cast(&mut shielded, 7, vec![host]);
    attack(&mut shielded, &[(6, player(P0))], no_choice);
    assert_eq!(damage(&shielded, 5), 0.into());
    assert_eq!(life(&shielded, P1), 40.into());
}

#[test]
fn redirection_changes_whether_commander_damage_and_player_hit_triggers_exist() {
    for redirected in [false, true] {
        let mut catalog = catalog(&[ISAMARU, MISSION, ARCHANGEL]);
        catalog
            .definitions
            .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
        let mut board = Board::new(catalog, "redirection-commander")
            .step(TurnStep::PrecombatMain)
            .seats(2)
            .card("Isamaru, Hound of Konda", 0, 0, bf())
            .commander(CardId(0))
            .card("Reconnaissance Mission", 0, 0, bf());
        if redirected {
            board = board.card("Empyrial Archangel", 1, 1, bf());
        }
        let mut g = Game::with_trace(board.libraries("Forest", 5).prepare(), TraceMode::Detailed);
        let (_, draws) = attack(&mut g, &[(0, player(P1))], no_choice);
        assert_eq!(draws, usize::from(!redirected));
        let commander = g.commander_ledger().history(CardId(0)).unwrap();
        assert_eq!(
            commander.combat_damage.get(&P1).cloned(),
            if redirected { None } else { Some(2.into()) }
        );
        assert_eq!(life(&g, P1), if redirected { 40 } else { 38 }.into());
        assert_eq!(
            turn_history(&g, 1)
                .filter(|fact| matches!(fact, HistoryFact::Damaged { combat: true, .. }))
                .count(),
            usize::from(!redirected)
        );
        if redirected {
            assert_eq!(damage(&g, 2), 2.into());
        }
    }
}

#[test]
fn redirection_can_be_ordered_with_player_prevention_and_remains_unpreventable() {
    for (unpreventable, redirect_first) in [(false, false), (false, true), (true, true)] {
        let mut g = with_catalog(
            catalog(&[PARIAH, DEFEND, DREADMAW, NIGHTHAWK, FRENZIED_BALOTH]),
            2,
            &[
                ("Pariah", 0, hand(P0)),
                ("Plains", 0, bf()),
                ("Plains", 0, bf()),
                ("Plains", 0, bf()),
                ("Forest", 0, bf()),
                ("Defend the Hearth", 0, hand(P0)),
                ("Colossal Dreadmaw", 0, bf()),
                ("Vampire Nighthawk", 1, bf()),
                (
                    if unpreventable {
                        "Frenzied Baloth"
                    } else {
                        "Forest"
                    },
                    1,
                    bf(),
                ),
                ("Forest", 0, bf()),
            ],
        );
        let host = target(&g, 6);
        cast(&mut g, 0, vec![host]);
        pass_to_main(&mut g, P1);
        pass_until_cast(&mut g, 5);
        cast_paid(&mut g, 5, vec![], &[4, 9]);
        let (choices, _) = attack(&mut g, &[(7, player(P0))], |g, d| {
            assert_eq!(d.player, P0);
            assert_eq!(d.candidates.len(), 2);
            let aura = object(g, 0);
            d.candidates
                .iter()
                .position(|candidate| {
                    matches!(candidate, Candidate::Replacement {
                    choice: ReplacementOption::Damage {
                        effect: EffectKey::StaticAbility { source, .. }, ..
                    },
                } if *source == aura)
                        == redirect_first
                })
                .unwrap()
        });
        assert_eq!(choices, usize::from(!unpreventable));
        assert_eq!(
            zone(&g, 6),
            if redirect_first {
                Zone::Graveyard { owner: P0 }
            } else {
                bf()
            }
        );
        assert_eq!(life(&g, P0), 40.into());
        assert_eq!(life(&g, P1), if redirect_first { 42 } else { 40 }.into());
    }
}

#[test]
fn player_prevention_keeps_planeswalker_damage_and_riot_controls_only_its_caster() {
    for prevention in [DEFEND, COMMENCEMENT] {
        let definition = lowered(prevention);
        let mut g = with_catalog(
            catalog(&[prevention, JACE_BELEREN, BOLT]),
            2,
            &[
                (&definition.name, 0, hand(P0)),
                ("Forest", 0, bf()),
                ("Forest", 0, bf()),
                ("Grizzly Bears", 0, bf()),
                ("Grizzly Bears", 0, bf()),
                ("Jace Beleren", 1, bf()),
                ("Lightning Bolt", 0, hand(P0)),
                ("Mountain", 0, bf()),
            ],
        );
        cast(&mut g, 0, vec![]);
        let walker = target(&g, 5);
        attack(&mut g, &[(3, player(P1)), (4, walker)], no_choice);
        assert_eq!(life(&g, P1), 40.into());
        assert_eq!(loyalty(&g, 5), 1.into());
        cast(&mut g, 6, vec![player(P1)]);
        assert_eq!(life(&g, P1), 37.into());
    }
    let mut g = with_catalog(
        catalog(&[RIOT, BOLT]),
        2,
        &[
            ("Riot Control", 0, hand(P0)),
            ("Plains", 0, bf()),
            ("Plains", 0, bf()),
            ("Plains", 0, bf()),
            ("Lightning Bolt", 0, hand(P0)),
            ("Lightning Bolt", 0, hand(P0)),
            ("Mountain", 0, bf()),
            ("Mountain", 0, bf()),
            ("Grizzly Bears", 1, bf()),
            ("Grizzly Bears", 1, bf()),
        ],
    );
    cast(&mut g, 0, vec![]);
    let [effect] = g.state.rules.effects.as_slice() else {
        panic!("Riot Control installs a prevention effect");
    };
    assert!(matches!(&effect.kind,
        ResolvedEffectKind::PreventDamage { to: Some(to), .. } if *to == [player(P0)]));
    cast(&mut g, 4, vec![player(P0)]);
    cast(&mut g, 5, vec![player(P1)]);
    assert_eq!(life(&g, P0), 42.into());
    assert_eq!(life(&g, P1), 37.into());
}

#[test]
fn redirection_checks_damageable_type_and_exact_equipped_incarnation() {
    let mut g = with_catalog(
        catalog(&[PARIAHS_SHIELD, DREADMAW, BOLT, FLICKER]),
        2,
        &[
            ("Pariah's Shield", 0, bf()),
            ("Colossal Dreadmaw", 0, bf()),
            ("Plains", 0, bf()),
            ("Plains", 0, bf()),
            ("Plains", 0, bf()),
            ("Lightning Bolt", 0, hand(P0)),
            ("Lightning Bolt", 0, hand(P0)),
            ("Lightning Bolt", 0, hand(P0)),
            ("Mountain", 0, bf()),
            ("Mountain", 0, bf()),
            ("Mountain", 0, bf()),
            ("Ghostly Flicker", 0, hand(P0)),
            ("Island", 0, bf()),
            ("Island", 0, bf()),
            ("Island", 0, bf()),
        ],
    );
    cast_paid(&mut g, 5, vec![player(P0)], &[8]);
    assert_eq!(life(&g, P0), 37.into());
    let gear = object(&g, 0);
    let old_host = object(&g, 1);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: gear,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pick_object(&mut g, old_host);
    Driver::pay(&mut g, &[2, 3, 4]);
    resolve(&mut g, None);
    cast_paid(&mut g, 6, vec![player(P0)], &[9]);
    assert_eq!(damage(&g, 1), 3.into());
    assert_eq!(life(&g, P0), 37.into());
    let host = target(&g, 1);
    let island = target(&g, 12);
    cast_paid(&mut g, 11, vec![host, island], &[13, 14, 12]);
    assert_eq!(zone(&g, 1), bf());
    assert_ne!(object(&g, 1), old_host);
    cast_paid(&mut g, 7, vec![player(P0)], &[10]);
    assert_eq!(life(&g, P0), 34.into());

    let redirect = lowered(ARCHANGEL)
        .static_abilities
        .into_iter()
        .find(|ability| {
            matches!(
                ability.effect,
                StaticEffect::Rule {
                    rule: StaticRule::RedirectDamage { .. },
                    ..
                }
            )
        })
        .unwrap();
    for (name, redirection_applies) in [("Jace Beleren", true), ("Sol Ring", false)] {
        let mut catalog = catalog(&[JACE_BELEREN, BOLT]);
        let definition = catalog
            .definitions
            .iter_mut()
            .find(|d| d.name == name)
            .unwrap();
        definition.static_abilities.push(redirect.clone());
        definition.capabilities = definition.requirements();
        definition.source_labels = None;
        let mut g = with_catalog(catalog, 2, &[(name, 1, bf()), ("Grizzly Bears", 0, bf())]);
        attack(&mut g, &[(1, player(P1))], no_choice);
        assert_eq!(
            life(&g, P1),
            if redirection_applies { 40 } else { 38 }.into()
        );
        assert_eq!(damage(&g, 0), 0.into());
        if redirection_applies {
            assert_eq!(loyalty(&g, 0), 1.into());
        }
    }
}

#[test]
fn redirection_to_an_attached_artifact_uses_its_current_damageable_type() {
    // Give the fixture Aura a legal artifact host before and after animation.
    // CR 614.9: the attached artifact cannot receive damage until it is a creature.
    let mut aura = lowered(PARIAH);
    aura.spell.as_mut().unwrap().targets[0].filter =
        Some(PermanentFilter::any().with_types([CardKind::Artifact]));
    aura.source_labels = None;
    aura.capabilities = aura.requirements();
    let mut catalog = catalog(&[BOLT, SKILLED_ANIMATOR]);
    catalog.definitions.push(aura);
    let mut g = with_catalog(
        catalog,
        2,
        &[
            ("Pariah", 0, hand(P0)),
            ("Sol Ring", 0, bf()),
            ("Lightning Bolt", 0, hand(P0)),
            ("Lightning Bolt", 0, hand(P0)),
            ("Skilled Animator", 0, hand(P0)),
            ("Plains", 0, bf()),
            ("Plains", 0, bf()),
            ("Plains", 0, bf()),
            ("Mountain", 0, bf()),
            ("Mountain", 0, bf()),
            ("Island", 0, bf()),
            ("Island", 0, bf()),
            ("Island", 0, bf()),
        ],
    );
    let ring = object(&g, 1);
    let host = TargetEntity::Object { object: ring };
    cast_paid(&mut g, 0, vec![host], &[5, 6, 7]);
    assert!(
        !g.characteristics(ring)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    cast_paid(&mut g, 2, vec![player(P0)], &[8]);
    assert_eq!(life(&g, P0), 37.into());
    assert_eq!(damage(&g, 1), 0.into());

    Driver::cast(&mut g, CardId(4));
    Driver::pay(&mut g, &[10, 11, 12]);
    resolve(&mut g, Some(ring));
    assert_eq!(object(&g, 1), ring);
    assert!(
        g.characteristics(ring)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    cast_paid(&mut g, 3, vec![player(P0)], &[9]);
    assert_eq!(life(&g, P0), 37.into());
    assert_eq!(damage(&g, 1), 3.into());
}

fn pick(g: &mut Game, decision: &Decision<Rules>, candidate: &Candidate<Rules>) {
    g.respond(
        decision.player,
        decision.id,
        decision.pick_one(candidate).unwrap(),
    )
    .unwrap();
}

fn named_replacement(g: &Game, decision: &Decision<Rules>, card: u32) -> Candidate<Rules> {
    decision
        .candidates
        .iter()
        .find(|candidate| {
            matches!(candidate, Candidate::Replacement {
        choice: ReplacementOption::Damage { effect: EffectKey::StaticAbility { source, .. }, .. },
    } if *source == object(g, card))
        })
        .expect("named damage replacement")
        .clone()
}

fn reject_forged_rider(g: &Game, field: &str, value: serde_json::Value) {
    let mut snapshot: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    let group = &mut snapshot["state"]["frame"]["batch"]["occurrences"][0]["group"];
    let edited = match field {
        "original_recipient" => &mut group["entries"][0][field],
        "recipient_after" | "prevented" => &mut group["applications"][0][field],
        _ => panic!("unexpected forgery {field}"),
    };
    assert!(!edited.is_null(), "{field}");
    *edited = value;
    snapshot["state_sha256"] = mtg_contracts::digest(&snapshot["state"]).unwrap().into();
    assert!(Game::restore(g.prepared.as_ref().clone(), &snapshot.to_string()).is_err());
}

#[test]
fn redirection_restores_a_painland_rider_before_and_after_the_redirect() {
    for quantum in [1, u64::MAX] {
        for redirect in [false, true] {
            let mut g = with_catalog(
                catalog(&[
                    PARIAH,
                    BRUSHLAND,
                    DREADMAW,
                    URZAS_ARMOR,
                    DICTATE,
                    SHIELDMATES_BLESSING,
                ]),
                2,
                &[
                    ("Pariah", 0, hand(P0)),
                    ("Brushland", 0, bf()),
                    ("Colossal Dreadmaw", 1, bf()),
                    ("Urza's Armor", 0, bf()),
                    ("Dictate of the Twin Gods", 1, bf()),
                    ("Shieldmate's Blessing", 0, hand(P0)),
                    ("Plains", 0, bf()),
                    ("Plains", 0, bf()),
                    ("Plains", 0, bf()),
                    ("Plains", 0, bf()),
                    ("Dictate of the Twin Gods", 1, bf()),
                ],
            );
            let host = target(&g, 2);
            cast_paid(&mut g, 0, vec![host], &[6, 7, 8]);
            cast_paid(&mut g, 5, vec![host], &[9]);
            let land = object(&g, 1);
            let decision = Driver::request(&mut g, quantum);
            g.respond(decision.player, decision.id, decision.activate_mana(land))
                .unwrap();
            let ability = Driver::request(&mut g, quantum);
            pick(
                &mut g,
                &ability,
                &Candidate::ManaAbility {
                    ability: ManaAbilityIdentity::Printed { index: 1 },
                },
            );
            let color = Driver::request(&mut g, quantum);
            pick(&mut g, &color, &Candidate::Color { color: Color::W });

            let original = Driver::request(&mut g, quantum);
            assert_eq!(original.player, P0);
            assert_eq!(original.candidates.len(), 4);
            checked(&g);
            let first = named_replacement(&g, &original, if redirect { 0 } else { 3 });
            pick(&mut g, &original, &first);
            if redirect {
                let modified = Driver::request(&mut g, quantum);
                assert_eq!(modified.player, P1);
                assert_eq!(modified.candidates.len(), 3);
                checked(&g);
                let group = g.pending_damage().unwrap();
                let [entry] = group.entries.as_slice() else {
                    panic!("one mana rider");
                };
                assert_eq!(entry.source.object, land);
                assert_eq!(
                    entry.original_recipient,
                    DamageRecipient::Player { player: P0 }
                );
                assert_eq!(
                    entry.recipient,
                    DamageRecipient::Permanent {
                        object: object(&g, 2)
                    }
                );
                reject_forged_rider(
                    &g,
                    "original_recipient",
                    serde_json::to_value(DamageRecipient::Player { player: P1 }).unwrap(),
                );
                reject_forged_rider(
                    &g,
                    "recipient_after",
                    serde_json::to_value(DamageRecipient::Permanent { object: land }).unwrap(),
                );
                reject_forged_rider(&g, "prevented", serde_json::json!("1"));
                let double = named_replacement(&g, &modified, 4);
                pick(&mut g, &modified, &double);
                let modified = Driver::request(&mut g, quantum);
                let double = named_replacement(&g, &modified, 10);
                pick(&mut g, &modified, &double);
            }
            assert_eq!(Driver::request(&mut g, quantum).reason, Reason::Priority);
            assert_eq!(life(&g, P0), 40.into());
            assert_eq!(damage(&g, 2), i64::from(redirect).into());
            let actual = g
                .trace()
                .occurrences()
                .filter_map(|row| row.actual.damage.as_ref())
                .flat_map(|settlement| &settlement.hits)
                .find(|hit| hit.source.object == land);
            assert_eq!(actual.is_some(), redirect);
            if let Some(hit) = actual {
                assert_eq!(
                    hit.recipient,
                    DamageRecipient::Permanent {
                        object: object(&g, 2)
                    }
                );
                assert_eq!(hit.amount, 1.into());
            }
            assert!(g.current(land).unwrap().tapped);
            assert_eq!(
                g.trace()
                    .occurrences()
                    .filter(|row| {
                        row.actual
                            .mana
                            .as_ref()
                            .and_then(|mana| mana.production.as_ref())
                            .is_some_and(|mana| mana.source == land)
                    })
                    .count(),
                1
            );
            checked(&g);
        }
    }
}
