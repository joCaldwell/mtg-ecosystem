//! Death- and upkeep-triggered keyword lowerers: afterlife, persist, undying,
//! modular, soulshift, echo (CR 702).
use super::*;

/// CR 702.24a: "Cumulative upkeep [cost]" is the upkeep trigger
/// [`TriggeredAbility::cumulative_upkeep`]. "{W} or {U}" is a choice made for
/// each age counter, as a hybrid symbol is.
pub(super) fn cumulative_upkeep(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let payment = match i.keyword.cost.as_deref() {
        Some([ast::Cost::Choice(choice)]) => {
            let symbol = |option: &Vec<ast::Cost>| match option.as_slice() {
                [ast::Cost::Mana(mana)] if mana.multiplier.is_none() => {
                    let mana = crate::ingest::activation_mana(&mana.symbols, "keyword").ok()?;
                    match (mana.base.generic.is_zero(), mana.base.colored.as_slice()) {
                        (true, [color]) if mana.hybrid.is_empty() && mana.xs == 0 => {
                            Some(mtg_contracts::HybridPayment::Mana(*color))
                        }
                        _ => None,
                    }
                }
                _ => None,
            };
            let [a, b] = choice.options.as_slice() else {
                return Err(i.refuse("resolving:cost"));
            };
            let colors = (symbol(a).zip(symbol(b))).ok_or_else(|| i.refuse("resolving:cost"))?;
            kir::Price::from(kir::ManaPrice {
                hybrid: vec![mtg_contracts::ColorHybridSymbol {
                    colors: vec![colors.0, colors.1],
                }],
                ..Default::default()
            })
        }
        _ => i.payment()?,
    };
    let trigger = TriggeredAbility::cumulative_upkeep(i.block, payment);
    Ok(vec![Piece::Triggered(trigger)])
}

/// CR 702.30a: "Echo [cost]" is the upkeep trigger
/// [`TriggeredAbility::echo`].
pub(super) fn echo(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    Ok(vec![Piece::Triggered(TriggeredAbility::echo(
        i.block,
        i.payment()?,
    ))])
}

/// CR 702.59a: "When a creature is put into your graveyard from the
/// battlefield, you may pay [cost]. If you do, return this card from your
/// graveyard to your hand. Otherwise, exile this card."
pub(super) fn recover(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    use kir::{Destination, Node, SetExpr, Verb};
    let you = PlayerExpr::you(Context::Triggered);
    let to = |to| {
        let what = SetExpr::source();
        Box::new(Node::Do(Verb::Move { what, to }))
    };
    let pay = Node::Pay(kir::Pay::may(you.clone(), i.payment()?)).keep(0);
    let then = Node::If {
        condition: kir::Cond::Past {
            of: kir::Past::Step { id: 0 },
            is: kir::StepDecision::Accepted,
        },
        then: to(Destination::OwnerHand),
        otherwise: Some(to(Destination::Exile {
            counters: vec![],
            face_down: false,
        })),
    };
    let program = SpellProgram::instructions(SpellTiming::Instant)
        .with_instructions([pay, then].map(|node| kernel(node, i.block)));
    let mut object = Pred::creatures();
    // This card, dying with it, was no graveyard card (CR 603.10a).
    object.0.extend([
        Atom::OwnedBy { player: you },
        Atom::IsNot {
            object: kir::Ref::Source,
        },
    ]);
    let mut trigger = trigger_on(EventPattern::Dies { object }, program);
    trigger.functioning_zone = FunctioningZone::Graveyard;
    Ok(vec![Piece::Triggered(trigger)])
}

pub(super) fn death_trigger(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    use kir::{Atom, Node, Pred, Ref, SetExpr, Verb};
    let block = i.block;
    let n = amount(i.keyword).unwrap_or(1);
    let mut beside = None;
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    let mut intervening = None;
    let pattern = match i.keyword.keyword.as_str() {
        // CR 702.135a: "When this permanent is put into a graveyard from the
        // battlefield, create N 1/1 white and black Spirit creature tokens
        // with flying."
        "afterlife" => {
            program.instructions.push(kernel(
                Node::Do(Verb::CreateTokens {
                    controller: PlayerExpr::you(Context::Triggered),
                    parts: vec![kir::TokenPart {
                        count: kir::Amount::fixed(i64::from(n)),
                        token: kir::TokenSpec::Recipe(TokenRecipe {
                            abilities: PrintedAbilities {
                                keywords: vec![KeywordAbility::Flying.into()],
                                ..PrintedAbilities::default()
                            },
                            ..TokenRecipe::creature(
                                vec![Color::W, Color::B],
                                vec!["Spirit".into()],
                                Quantity::from(1),
                                Quantity::from(1),
                            )
                        }),
                    }],
                    tapped: false,
                    attacking: None,
                    counters: vec![],
                    attached: None,
                }),
                block,
            ));
            EventPattern::Dies {
                object: Pred::source(),
            }
        }
        // CR 702.79a, 702.93a: "When this permanent is put into a graveyard
        // from the battlefield, if it had no -1/-1 [+1/+1] counters on it,
        // return it to the battlefield under its owner's control with a
        // -1/-1 [+1/+1] counter on it." The counts are read as it died
        // (CR 603.4, 603.10a).
        "persist" | "undying" => {
            let counter = if i.keyword.keyword == "persist" {
                kir::CounterKind::MinusOneMinusOne
            } else {
                kir::CounterKind::PlusOnePlusOne
            };
            intervening = Some(kir::Cond::Compare {
                left: kir::Amount::CountersOn {
                    object: Ref::EventObject {
                        role: kir::EventObjectRole::Died,
                    },
                    counter: Some(counter.clone()),
                },
                cmp: kir::Cmp::Exactly,
                right: kir::Amount::fixed(0),
            });
            let card = Ref::EventObject {
                role: kir::EventObjectRole::ZoneChangeSuccessor,
            };
            program.instructions.push(kernel(
                Node::Do(Verb::Move {
                    what: SetExpr::One { object: card },
                    to: kir::Destination::Battlefield {
                        face: kir::EntryFace::Front,
                        controller: PlayerExpr::OwnerOf { object: card },
                        tapped: false,
                        counters: vec![kir::EntryCounter {
                            counter,
                            amount: kir::Amount::fixed(1),
                            only: None,
                        }],
                        attacking: None,
                        attached: None,
                        changes: vec![],
                    },
                }),
                block,
            ));
            EventPattern::Dies {
                object: Pred::source(),
            }
        }
        // CR 702.43a, 608.2h: measure the departed battlefield incarnation.
        // It also enters with N +1/+1 counters.
        "modular" => {
            beside = Some(enters_with(
                kir::CounterKind::PlusOnePlusOne,
                Amount::fixed(i64::from(n)),
            ));
            program.targets.push(TargetSpec::new(
                0,
                "artifact-creature",
                vec![kir::TargetKind::permanent(Pred(vec![
                    Atom::Type {
                        kind: CardKind::Creature,
                    },
                    Atom::Type {
                        kind: CardKind::Artifact,
                    },
                ]))],
            ));
            let count = Amount::CountersOn {
                object: Ref::EventObject {
                    role: kir::EventObjectRole::Died,
                },
                counter: Some(kir::CounterKind::PlusOnePlusOne),
            };
            program.instructions.push(kernel(
                control::optional(
                    PlayerExpr::you(Context::Triggered),
                    Box::new(Node::Do(Verb::put_counters(
                        SetExpr::target(0),
                        kir::CounterKind::PlusOnePlusOne,
                        count,
                    ))),
                )?,
                block,
            ));
            EventPattern::Dies {
                object: Pred::source(),
            }
        }
        // CR 702.46a: "When this permanent is put into a graveyard from the
        // battlefield, you may return target Spirit card with mana value N
        // or less from your graveyard to your hand."
        "soulshift" => {
            program.targets.push(TargetSpec::new(
                0,
                "soulshift-card",
                vec![kir::TargetKind::card(
                    kir::ZoneExpr::Graveyard {
                        of: PlayerExpr::you(Context::Triggered),
                    },
                    Pred(vec![
                        Atom::Subtype {
                            subtype: "Spirit".into(),
                        },
                        Atom::ManaValue {
                            cmp: kir::Cmp::AtMost,
                            value: kir::Amount::fixed(i64::from(n)),
                        },
                    ]),
                )],
            ));
            program.instructions.push(kernel(
                Node::Optional {
                    chooser: PlayerExpr::you(Context::Triggered),
                    up_to: false,
                    node: Box::new(Node::Do(Verb::Move {
                        what: SetExpr::One {
                            object: Ref::Target {
                                slot: 0,
                                member: None,
                            },
                        },
                        to: kir::Destination::OwnerHand,
                    })),
                },
                block,
            ));
            EventPattern::Dies {
                object: Pred::source(),
            }
        }
        _ => return Err(i.refuse("source")),
    };
    let trigger = trigger_on_if(pattern, intervening, program);
    Ok((beside.into_iter().map(Piece::Static))
        .chain([Piece::Triggered(trigger)])
        .collect())
}
