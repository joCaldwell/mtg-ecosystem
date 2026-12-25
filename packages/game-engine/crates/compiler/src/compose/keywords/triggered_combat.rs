//! Combat-triggered keyword lowerers: bushido, exalted, dethrone, training,
//! rampage, battle cry, myriad, melee, afflict, annihilator, mentor, flanking,
//! decayed (CR 702).
use super::*;

/// CR 702.116a-b, 802.2a: one independent choice of opponents per trigger.
fn myriad(block: u32) -> TriggeredAbility {
    use kir::{Node, Pred, Ref, SetExpr, Verb};
    let players = PlayerExpr::Where {
        players: Box::new(PlayerExpr::opponents(Context::Triggered)),
        var: 0,
        condition: Box::new(kir::Cond::Not {
            condition: Box::new(kir::Cond::Among {
                player: PlayerExpr::Is {
                    who: Ref::BoundVar { id: 0 },
                },
                players: PlayerExpr::event(kir::EventPlayerRole::DefendingPlayer),
            }),
        }),
    };
    let choose = Node::Choose {
        var: 1,
        chooser: kir::ChoiceBy::decision(PlayerExpr::you(Context::Triggered)),
        domain: kir::ChoiceDomain::Players {
            minimum: Amount::fixed(0),
            maximum: Amount::CountPlayers {
                players: players.clone(),
            },
            players,
        },
        body: Box::new(Node::ForEach {
            var: 2,
            over: kir::Domain::players(PlayerExpr::Is {
                who: Ref::BoundVar { id: 1 },
            }),
            body: Box::new(source_copy(
                Context::Triggered,
                Amount::fixed(1),
                true,
                Some(kir::AttackEntry::Chosen {
                    player: Some(Ref::BoundVar { id: 2 }),
                }),
                vec![],
            )),
        }),
        keep: None,
    };
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions = vec![
        kernel(choose.keep(0), block),
        delayed_created(
            block,
            BeginningStep::EndOfCombat,
            0,
            Verb::Move {
                what: SetExpr::kept(0),
                to: Destination::exile(),
            },
        ),
    ];
    trigger_on(
        EventPattern::Attacks {
            attacker: Pred::source(),
            defender: None,
        },
        program,
    )
}

/// CR 702.134a: "Whenever this creature attacks, put a +1/+1 counter
/// on target attacking creature with power less than this creature's
/// power." The bound is read at announcement and again at resolution,
/// from last known information once the source has left (CR 608.2b).
fn mentor(block: u32) -> TriggeredAbility {
    use kir::{Atom, Node, Pred, SetExpr, Verb};
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.targets.push(TargetSpec::new(
        0,
        "mentor-creature",
        vec![kir::TargetKind::permanent(Pred(vec![
            Atom::Type {
                kind: CardKind::Creature,
            },
            Atom::Attacking { defender: None },
            Atom::Power {
                cmp: kir::Cmp::AtMost,
                value: kir::Amount::Difference {
                    minuend: Box::new(kir::Amount::StatOf {
                        object: kir::Ref::Source,
                        stat: kir::Stat::Power,
                    }),
                    subtrahend: Box::new(kir::Amount::fixed(1)),
                },
                base: false,
            },
        ]))],
    ));
    program.instructions.push(kernel(
        Node::Do(Verb::put_counters(
            SetExpr::target(0),
            kir::CounterKind::PlusOnePlusOne,
            kir::Amount::fixed(1),
        )),
        block,
    ));
    trigger_on(
        EventPattern::Attacks {
            attacker: Pred::source(),
            defender: None,
        },
        program,
    )
}

/// CR 702.39a: "Whenever this creature attacks, you may have target creature
/// defending player controls block this creature this combat if able. If you
/// do, untap that creature."
fn provoke(block: u32) -> TriggeredAbility {
    use kir::{Atom, CombatAct, CombatOther, CombatRule, Node, Pred, Ref, Rule, Subject};
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.targets.push(TargetSpec::new(
        0,
        "provoked-creature",
        vec![kir::TargetKind::permanent(Pred(vec![
            Atom::Type {
                kind: CardKind::Creature,
            },
            Atom::ControlledBy {
                player: PlayerExpr::event(kir::EventPlayerRole::DefendingPlayer),
            },
        ]))],
    ));
    let block_this = Verb::InstallRule {
        rule: Rule::Combat {
            affects: Subject::held(Ref::target(0)),
            rules: vec![CombatRule::must(
                CombatAct::Block,
                CombatOther::Creature {
                    object: Ref::Source,
                },
            )],
        },
        until: kir::Until::EndOfCombat,
    };
    program.instructions.push(kernel(
        Node::Optional {
            chooser: PlayerExpr::you(Context::Triggered),
            up_to: false,
            node: Box::new(Node::Seq(vec![
                Node::Do(block_this),
                Node::Do(Verb::Untap {
                    what: SetExpr::target(0),
                }),
            ])),
        },
        block,
    ));
    trigger_on(this_attacks(), program)
}

/// CR 702.181a: "Whenever this creature attacks, create N 1/1 red Warrior
/// creature tokens. Those tokens enter tapped and attacking. Sacrifice them
/// at the beginning of the next end step."
fn mobilize(n: Amount, block: u32) -> TriggeredAbility {
    use kir::{Node, SetExpr};
    let you = PlayerExpr::you(Context::Triggered);
    let one = || Quantity::from(1);
    let tokens = Node::Do(Verb::CreateTokens {
        controller: you.clone(),
        parts: vec![kir::TokenPart {
            count: n,
            token: kir::TokenSpec::Recipe(TokenRecipe::creature(
                vec![Color::R],
                vec!["Warrior".into()],
                one(),
                one(),
            )),
        }],
        tapped: true,
        attacking: Some(kir::AttackEntry::Chosen { player: None }),
        counters: vec![],
        attached: None,
    });
    let sacrifice = Verb::Sacrifice {
        player: you,
        what: SetExpr::kept(0),
        count: None,
        up_to: false,
    };
    let program = SpellProgram::instructions(SpellTiming::Instant).with_instructions([
        kernel(tokens.keep(0), block),
        delayed_created(block, BeginningStep::End, 0, sacrifice),
    ]);
    trigger_on(this_attacks(), program)
}

fn this_attacks() -> EventPattern {
    EventPattern::Attacks {
        attacker: kir::Pred::source(),
        defender: None,
    }
}

pub(super) fn combat_trigger(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    use kir::{Atom, Node, Pred, Ref, SetExpr, Verb};
    let block = i.block;
    let n = amount(i.keyword).unwrap_or(1);
    let made = |trigger| Ok(vec![Piece::Triggered(trigger)]);
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    let this = SetExpr::One {
        object: Ref::Source,
    };
    let mut intervening = None;
    let pattern = match i.keyword.keyword.as_str() {
        // CR 702.45a: "Whenever this creature blocks or becomes blocked, it
        // gets +N/+N until end of turn"; "it" is this creature.
        "bushido" => {
            program.instructions.push(kernel(pump(this, n, n), block));
            EventPattern::AnyOf {
                first: Box::new(EventPattern::Blocks {
                    blocker: Pred::source(),
                    attackers: None,
                }),
                second: Box::new(EventPattern::BecomesBlocked {
                    attacker: Pred::source(),
                    blockers: None,
                }),
            }
        }
        // CR 702.83a: "Whenever a creature you control attacks alone, that
        // creature gets +1/+1 until end of turn." CR 506.5: it attacks alone
        // when it is the only creature declared as an attacker.
        "exalted" => {
            program.instructions.push(kernel(
                pump(
                    SetExpr::One {
                        object: Ref::EventObject {
                            role: kir::EventObjectRole::Attacked,
                        },
                    },
                    1,
                    1,
                ),
                block,
            ));
            EventPattern::AttacksAlone {
                defender: None,
                attacker: Pred(vec![
                    Atom::Type {
                        kind: CardKind::Creature,
                    },
                    Atom::ControlledBy {
                        player: PlayerExpr::you(Context::Triggered),
                    },
                ]),
            }
        }
        // CR 702.105a: "Whenever this creature attacks the player with the
        // most life or tied for most life, put a +1/+1 counter on this
        // creature." CR 702.149a: "Whenever this creature and at least one
        // other creature with power greater than this creature's power
        // attack, put a +1/+1 counter on this creature."
        "dethrone" | "training" => {
            program.instructions.push(kernel(
                Node::Do(Verb::put_counters(
                    this,
                    kir::CounterKind::PlusOnePlusOne,
                    kir::Amount::fixed(1),
                )),
                block,
            ));
            let attacker = Pred::source();
            if i.keyword.keyword == "dethrone" {
                EventPattern::Attacks {
                    attacker,
                    defender: Some(kir::AttackDefenderTest {
                        player: Some(kir::AttackPlayerTest::MostLife),
                        planeswalker_controller: None,
                    }),
                }
            } else {
                EventPattern::AttacksWithGreaterPower { attacker }
            }
        }
        // CR 702.23a-b: "Whenever this creature becomes blocked, it gets
        // +N/+N until end of turn for each creature blocking it beyond the
        // first", counted once as the ability resolves.
        "rampage" => {
            let beyond = kir::Amount::BlockersOf {
                object: Ref::Source,
                beyond: 1,
            };
            program
                .instructions
                .push(kernel(counted_pump(this, times(n, beyond)), block));
            EventPattern::BecomesBlocked {
                attacker: Pred::source(),
                blockers: None,
            }
        }
        // CR 702.91a: "Whenever this creature attacks, each other attacking
        // creature gets +1/+0 until end of turn"; the set is read as the
        // ability resolves (CR 608.2h, 611.2c).
        "battle cry" => {
            program.instructions.push(kernel(
                Node::Do(Verb::continuous(
                    SetExpr::battlefield(Pred(vec![
                        Atom::Type {
                            kind: CardKind::Creature,
                        },
                        Atom::Attacking { defender: None },
                        Atom::IsNot {
                            object: Ref::Source,
                        },
                    ])),
                    kir::Until::EndOfTurn,
                    vec![kir::Change::PowerToughness {
                        power: kir::Amount::fixed(1),
                        toughness: kir::Amount::fixed(0),
                    }],
                )),
                block,
            ));
            EventPattern::Attacks {
                attacker: Pred::source(),
                defender: None,
            }
        }
        "myriad" => return made(myriad(block)),
        // CR 702.121a: "Whenever this creature attacks, it gets +1/+1 until
        // end of turn for each opponent you attacked with a creature this
        // combat", counted as the ability resolves.
        "melee" => {
            program.instructions.push(kernel(
                counted_pump(
                    this,
                    kir::HistoryQuery {
                        window: kir::HistoryWindow::Combat,
                        player: kir::HistoryPlayer::Controller,
                        event: kir::HistoryEvent::CombatDeclaration {
                            role: kir::HistoryCombatRole::Attacker,
                            participant: Pred::default(),
                            defender: Some(kir::HistoryPlayer::Opponents),
                            counterpart: None,
                            candidate: false,
                        },
                        aggregate: kir::HistoryAggregate::DistinctDefenders {},
                    }
                    .amount(),
                ),
                block,
            ));
            EventPattern::Attacks {
                attacker: Pred::source(),
                defender: None,
            }
        }
        // CR 702.130a: "Whenever this creature becomes blocked, defending
        // player loses N life."
        "afflict" => {
            program.instructions.push(kernel(
                Node::Do(Verb::LoseLife {
                    player: PlayerExpr::event(kir::EventPlayerRole::DefendingPlayer),
                    amount: kir::Amount::fixed(i64::from(n)),
                }),
                block,
            ));
            EventPattern::BecomesBlocked {
                attacker: Pred::source(),
                blockers: None,
            }
        }
        // CR 702.86a: "Whenever this creature attacks, defending player
        // sacrifices N permanents"; they choose, and sacrifice every
        // permanent they control if they control fewer (CR 609.3). The
        // defending player is the one it attacks (CR 508.5).
        "annihilator" => {
            program.instructions.push(kernel(
                Node::Do(Verb::Sacrifice {
                    player: PlayerExpr::event(kir::EventPlayerRole::DefendingPlayer),
                    count: Some(kir::Amount::fixed(i64::from(n))),
                    up_to: false,
                    what: SetExpr::battlefield(Pred::default()),
                }),
                block,
            ));
            EventPattern::Attacks {
                attacker: Pred::source(),
                defender: None,
            }
        }
        // CR 702.68a: "Whenever this creature attacks and isn't blocked, it
        // gets +N/+0 until end of turn."
        "frenzy" => {
            program.instructions.push(kernel(pump(this, n, 0), block));
            EventPattern::AttacksUnblocked {
                attacker: Pred::source(),
                defender: None,
            }
        }
        // CR 702.189a: "Whenever this creature attacks, add N {R}. Until end
        // of combat, you don't lose this mana as steps and phases end."
        "firebending" => {
            program.instructions.push(kernel(
                Node::Do(Verb::AddMana {
                    player: PlayerExpr::you(Context::Triggered),
                    production: ManaProduction::repeated([Color::R], i.number()?),
                    spend_restriction: None,
                    until: ManaUntil::Combat,
                }),
                block,
            ));
            this_attacks()
        }
        // CR 702.70a: "Whenever this creature deals combat damage to a
        // player, that player gets N poison counters." CR 702.115a: "...,
        // that player exiles the top card of their library."
        // CR 702.112a: "When this creature deals combat damage to a player,
        // if it isn't renowned, put N +1/+1 counters on it and it becomes
        // renowned."
        "poisonous" | "ingest" | "renown" => {
            let player = PlayerExpr::event(kir::EventPlayerRole::DamagedPlayer);
            let n = kir::Amount::fixed(i64::from(n));
            let steps = match i.keyword.keyword.as_str() {
                "ingest" => vec![Verb::ExileLibraryTop {
                    player,
                    amount: kir::Amount::fixed(1),
                    until: None,
                    linked: false,
                }],
                "poisonous" => vec![Verb::GiveCounters {
                    player,
                    counter: kir::PlayerCounterKind::Poison,
                    amount: n,
                }],
                _ => {
                    let marked = kir::Cond::Satisfies {
                        object: Ref::Source,
                        filter: Pred(vec![Atom::Marked {
                            name: kir::MarkName::Renowned,
                            is: None,
                        }]),
                    };
                    intervening = Some(kir::Cond::Not {
                        condition: Box::new(marked),
                    });
                    vec![
                        Verb::put_counters(this.clone(), kir::CounterKind::PlusOnePlusOne, n),
                        Verb::give_mark(this, kir::MarkName::Renowned),
                    ]
                }
            };
            (program.instructions).extend((steps.into_iter()).map(|v| kernel(Node::Do(v), block)));
            EventPattern::DealsDamage {
                source: Pred::source(),
                dealer: mtg_contracts::kir::DamageDealer::Permanent,
                kind: mtg_contracts::kir::DamageKindFilter::Combat,
                recipient: Some(PlayerExpr::EachPlayer),
                permanent_recipient: None,
            }
        }
        "mentor" => return made(mentor(block)),
        "mobilize" => return made(mobilize(i.number()?, block)),
        "provoke" => return made(provoke(block)),
        "flanking" => return made(TriggeredAbility::flanking(block)),
        "decayed" => return made(TriggeredAbility::decayed(block)),
        _ => return Err(i.refuse("source")),
    };
    made(trigger_on_if(pattern, intervening, program))
}
