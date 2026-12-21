//! Cast-triggered keyword lowerers: storm, demonstrate, cascade, extort, prowess (CR 702).
use super::*;

/// CR 702.40a: copy the frozen source spell for each spell cast before it.
fn storm_copies() -> kir::Node {
    let casts = kir::HistoryQuery::casts(
        kir::HistoryWindow::EventPrefix,
        kir::HistoryPlayer::Any,
        kir::HistoryCast::default(),
    )
    .amount();
    kir::Node::Do(kir::Verb::CopyStackObject {
        what: kir::Ref::EventStackObject,
        copier: PlayerExpr::you(Context::Triggered),
        count: kir::Amount::Difference {
            minuend: Box::new(casts),
            subtrahend: Box::new(kir::Amount::fixed(1)),
        },
        may_retarget: true,
    })
}

/// CR 601.2i, 702.40a, 702.85a: the spell's own cast trigger of a cast
/// keyword, printed or granted (CR 113.10), which functions on the stack.
/// Storm is defined for instant and sorcery spells only; `None` for any
/// other keyword or a permanent spell's storm.
pub(crate) fn cast_keyword_trigger(
    keyword: &str,
    permanent: bool,
    block: u32,
) -> Option<TriggeredAbility> {
    use kir::{Atom, Pred, Ref};
    let you = PlayerExpr::you(Context::Triggered);
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    match keyword {
        "storm" if !permanent => program.instructions.push(kernel(storm_copies(), block)),
        // CR 702.144a: "When you cast this spell, you may copy it and you may
        // choose new targets for the copy. If you copy the spell, choose an
        // opponent. That player copies the spell and may choose new targets
        // for that copy."
        "demonstrate" if !permanent => {
            let copy = |copier| {
                kir::Node::Do(kir::Verb::CopyStackObject {
                    what: Ref::EventStackObject,
                    copier,
                    count: kir::Amount::fixed(1),
                    may_retarget: true,
                })
            };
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
    Some(trigger_on(
        EventPattern::Cast {
            caster: you,
            spell: Pred::source(),
            targets_source: false,
            target: Pred::default(),
            from: None,
            not_from: None,
        },
        program,
    ))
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
    if let Some(trigger) = cast_keyword_trigger(&keyword.keyword, permanent, block) {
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
        _ => return None,
    };
    Some(trigger_on(pattern, program))
}
