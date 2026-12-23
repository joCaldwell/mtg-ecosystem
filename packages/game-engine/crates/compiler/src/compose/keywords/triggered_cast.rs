//! Cast-triggered keyword lowerers: storm, gravestorm, replicate, casualty,
//! conspire, demonstrate, cascade, extort, prowess (CR 702).
use super::*;

/// CR 707.10: `copier` copies the frozen cast spell and may retarget the copies.
fn cast_copies(copier: PlayerExpr, count: Amount) -> kir::Node {
    kir::Node::Do(kir::Verb::CopyStackObject {
        what: kir::Ref::EventStackObject,
        copier,
        count,
        may_retarget: true,
    })
}

/// CR 702.40a: one copy for each spell cast before it this turn.
fn storm_count() -> Amount {
    let casts = kir::HistoryQuery::casts(
        kir::HistoryWindow::EventPrefix,
        kir::HistoryPlayer::Any,
        kir::HistoryCast::default(),
    );
    Amount::Difference {
        minuend: Box::new(casts.amount()),
        subtrahend: Box::new(Amount::fixed(1)),
    }
}

/// CR 702.69a, 608.2h: one copy for each permanent, tokens included, put into a
/// graveyard from the battlefield this turn, read as the trigger resolves.
fn gravestorm_count() -> Amount {
    kir::HistoryQuery::count(
        kir::HistoryWindow::Turn,
        kir::HistoryEvent::Move {
            from: kir::HistoryZone::Battlefield,
            to: kir::HistoryZone::Graveyard,
            object: Pred::default(),
            candidate: false,
        },
        kir::HistoryPlayer::Any,
    )
    .amount()
}

/// "When you cast this spell" (CR 601.2i).
fn own_cast() -> EventPattern {
    EventPattern::Cast {
        caster: PlayerExpr::you(Context::Triggered),
        spell: Pred::source(),
        targets_source: false,
        target: Pred::default(),
        from: None,
        not_from: None,
    }
}

/// CR 702.56a, 702.78a, 702.153a: when you cast this spell, if `cost` was paid, copy
/// it once for each payment. The count is the cast's, so it stands after the
/// spell leaves the stack.
pub(in crate::compose) fn paid_copies(
    keyword: CastKeyword,
    cost: &CastOption,
    block: u32,
) -> TriggeredAbility {
    let copies = cast_copies(PlayerExpr::you(Context::Triggered), payments(keyword, cost));
    trigger_on_if(
        own_cast(),
        Some(was_paid(keyword)),
        SpellProgram::instructions(SpellTiming::Instant).with_instructions([kernel(copies, block)]),
    )
}

/// The trigger of [`paid_copies`] for a cost a permanent gives the spell. The
/// gift triggers only if its own option was paid, so nothing is asked here.
pub(super) fn given_copies(cost: &CastOption, block: u32) -> TriggeredAbility {
    let count = if cost.repeats() {
        Amount::CostPayments {
            options: vec![mtg_contracts::CastOptionKey::Given],
        }
    } else {
        Amount::fixed(1)
    };
    let copies = cast_copies(PlayerExpr::you(Context::Triggered), count);
    trigger_on(
        own_cast(),
        SpellProgram::instructions(SpellTiming::Instant).with_instructions([kernel(copies, block)]),
    )
}

/// CR 601.2i, 702.40a, 702.85a: the spell's own cast trigger of a cast
/// keyword, printed or granted (CR 113.10), which functions on the stack.
/// A copy of a permanent spell becomes a token (CR 608.3f). `None` for any
/// other keyword.
pub(crate) fn cast_keyword_trigger(keyword: &str, block: u32) -> Option<TriggeredAbility> {
    use kir::{Atom, Pred, Ref};
    let you = PlayerExpr::you(Context::Triggered);
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    match keyword {
        "storm" => program
            .instructions
            .push(kernel(cast_copies(you, storm_count()), block)),
        "gravestorm" => program
            .instructions
            .push(kernel(cast_copies(you, gravestorm_count()), block)),
        // CR 702.144a: "When you cast this spell, you may copy it and you may
        // choose new targets for the copy. If you copy the spell, choose an
        // opponent. That player copies the spell and may choose new targets
        // for that copy."
        "demonstrate" => {
            let copy = |copier| cast_copies(copier, Amount::fixed(1));
            // "If you copy the spell" reads the optional's recorded decision
            // (CR 118.12); the opponent's copy is a separate choice.
            program.instructions.push(kernel(
                kir::Node::Seq(vec![
                    kir::Node::Optional {
                        chooser: you.clone(),
                        up_to: false,
                        node: Box::new(copy(you.clone())),
                    },
                    kir::Node::If {
                        condition: kir::Cond::Decision {
                            step: 0,
                            is: kir::StepDecision::Accepted,
                        },
                        then: Box::new(kir::Node::Choose {
                            var: 0,
                            chooser: kir::ChoiceBy::decision(you.clone()),
                            domain: kir::ChoiceDomain::Players {
                                minimum: kir::Amount::fixed(1),
                                maximum: kir::Amount::fixed(1),
                                players: PlayerExpr::opponents(Context::Triggered),
                            },
                            body: Box::new(kir::Node::ForEach {
                                var: 1,
                                over: kir::Domain::Players {
                                    players: PlayerExpr::Is {
                                        who: Ref::BoundVar { id: 0 },
                                    },
                                },
                                body: Box::new(copy(PlayerExpr::Is {
                                    who: Ref::BoundVar { id: 1 },
                                })),
                            }),
                        }),
                        otherwise: None,
                    },
                ]),
                block,
            ));
        }
        // CR 702.85a, 202.3e: exile until a nonland card with lesser mana
        // value than the cast spell; it may be cast free while the trigger
        // resolves (only its front face, so the resulting spell has that
        // card's mana value). Every card still exiled this way then goes to
        // the bottom in a random order. Each instance triggers (702.85c).
        "cascade" => {
            let found = Pred(vec![
                Atom::NotType {
                    kind: CardKind::Land,
                },
                Atom::ManaValue {
                    cmp: kir::Cmp::AtMost,
                    value: kir::Amount::Difference {
                        minuend: Box::new(kir::Amount::StatOf {
                            object: Ref::EventObject {
                                role: kir::EventObjectRole::CastSpell,
                            },
                            stat: kir::Stat::ManaValue,
                        }),
                        subtrahend: Box::new(kir::Amount::fixed(1)),
                    },
                },
            ]);
            program.instructions.push(kernel(
                crate::rules::exile_until_cast(you.clone(), found, false),
                block,
            ));
        }
        _ => return None,
    }
    Some(trigger_on(own_cast(), program))
}

pub(super) fn lower_cast_trigger(
    holder: Holder,
    keyword: &ast::KeywordInstance,
    block: u32,
) -> Option<TriggeredAbility> {
    use kir::{Atom, Node, Pred, Ref, SetExpr, Verb};
    let Holder {
        creature,
        permanent,
    } = holder;
    if let Some(trigger) = cast_keyword_trigger(&keyword.keyword, block) {
        return Some(trigger);
    }
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    let this = SetExpr::One {
        object: Ref::Source,
    };
    let pattern = match keyword.keyword.as_str() {
        // CR 702.101a–b: one white or black mana per trigger, followed by
        // simultaneous loss and gain from the amount actually lost.
        "extort" if permanent => {
            let you = PlayerExpr::you(Context::Triggered);
            program.instructions.push(kernel(
                Node::IfPays {
                    payer: you.clone(),
                    payment: kir::ResolutionCost::mana(kir::ManaRequirement {
                        generic: kir::Amount::fixed(0),
                        colored: vec![],
                        hybrid_mana: vec![mtg_contracts::ColorHybridSymbol {
                            colors: [
                                mtg_contracts::HybridPayment::Mana(Color::W),
                                mtg_contracts::HybridPayment::Mana(Color::B),
                            ],
                        }],
                        contains_x: false,
                    }),
                    required: false,
                    x: None,
                    node: Box::new(Node::Seq(vec![
                        Node::Do(Verb::LoseLife {
                            player: PlayerExpr::opponents(Context::Triggered),
                            amount: kir::Amount::fixed(1),
                        }),
                        Node::Do(Verb::GainLife {
                            player: you.clone(),
                            amount: kir::Amount::Var {
                                of: Ref::StepResult {
                                    step: 0,
                                    role: kir::StepRole::Amount,
                                },
                            },
                        }),
                    ])),
                },
                block,
            ));
            EventPattern::Cast {
                caster: you,
                spell: Pred::default(),
                targets_source: false,
                target: Pred::default(),
                from: None,
                not_from: None,
            }
        }
        // CR 702.108a: "Whenever you cast a noncreature spell, this
        // creature gets +1/+1 until end of turn."
        "prowess" if creature => {
            program.instructions.push(kernel(pump(this, 1, 1), block));
            EventPattern::Cast {
                caster: PlayerExpr::you(Context::Triggered),
                spell: Pred(vec![Atom::NotType {
                    kind: CardKind::Creature,
                }]),
                targets_source: false,
                target: Pred::default(),
                from: None,
                not_from: None,
            }
        }
        // CR 702.191a: "Whenever you cast a spell, if this permanent is a
        // creature and the amount of mana spent to cast that spell is greater
        // than this creature's power or this creature's toughness, put a
        // +1/+1 counter on this creature."
        "increment" if creature => {
            program.instructions.push(kernel(
                Node::Do(Verb::put_counters(
                    this,
                    kir::CounterKind::PlusOnePlusOne,
                    kir::Amount::fixed(1),
                )),
                block,
            ));
            let within = |stat| kir::Cond::Compare {
                left: kir::HistoryQuery::mana_spent(mtg_contracts::ManaTest::ANY).amount(),
                cmp: kir::Cmp::AtMost,
                right: Amount::SignedStatOf {
                    object: Ref::Source,
                    stat,
                },
            };
            let intervening = kir::Cond::All {
                conditions: vec![
                    kir::Cond::Satisfies {
                        object: Ref::Source,
                        filter: Pred(vec![Atom::Type {
                            kind: CardKind::Creature,
                        }]),
                    },
                    kir::Cond::Not {
                        condition: Box::new(kir::Cond::All {
                            conditions: vec![
                                within(kir::Stat::Power),
                                within(kir::Stat::Toughness),
                            ],
                        }),
                    },
                ],
            };
            let cast = EventPattern::Cast {
                caster: PlayerExpr::you(Context::Triggered),
                spell: Pred::default(),
                targets_source: false,
                target: Pred::default(),
                from: None,
                not_from: None,
            };
            return Some(trigger_on_if(cast, Some(intervening), program));
        }
        _ => return None,
    };
    Some(trigger_on(pattern, program))
}
