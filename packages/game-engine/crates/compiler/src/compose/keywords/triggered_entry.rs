//! Entry-triggered keyword lowerers and paired entry statics: hideaway,
//! ravenous, graft, fabricate, evolve, squad, partner with, token equipment (CR 702).
use super::*;

/// CR 607.2a: the triggered keyword's own exile is linked to its source
/// ([`triggered`] lowers it so), the one exile "the exiled card" reads.
pub(in crate::compose) fn exiles_linked(keyword: &ast::KeywordInstance) -> bool {
    keyword.keyword == "hideaway"
}

/// The static ability a triggered keyword defines beside its [`triggered`]
/// row, once per instance (CR 702.43b, 702.58b).
pub(in crate::compose) fn triggered_static(
    keyword: &ast::KeywordInstance,
) -> Option<StaticAbility> {
    match keyword.keyword.as_str() {
        // CR 702.43a, 702.58a: this permanent enters with N +1/+1 counters.
        "modular" | "graft" => Some(enters_with(
            kir::CounterKind::PlusOnePlusOne,
            Amount::fixed(i64::from(amount(keyword)?)),
        )),
        "ravenous" => Some(ravenous()),
        // CR 702.75a: "The player who controls the permanent that exiled
        // this card may look at this card in the exile zone."
        "hideaway" => Some(StaticAbility {
            functioning_zone: FunctioningZone::Battlefield,
            effect: kir::StaticEffect::Rule {
                rule: kir::StaticRule::LinkedExileLook,
                condition: None,
            },
        }),
        _ => None,
    }
}

/// "This permanent enters with [amount] [kind] counters on it" (CR 122.6a).
fn enters_with(kind: kir::CounterKind, amount: Amount) -> StaticAbility {
    StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: kir::StaticEffect::EntersWithCounters {
            affects: kir::Scope::Source,
            kind,
            amount,
            condition: None,
        },
    }
}

/// CR 702.44a: a counter for each color of mana spent to cast this, +1/+1
/// counters on a card printed as a creature and charge counters on any other.
pub(in crate::compose) fn sunburst(holder: Holder, text: &str) -> Result<StaticAbility, Failure> {
    if !holder.permanent || text != "Sunburst" {
        return Err(unsupported("keyword", "keyword:sunburst:source"));
    }
    let kind = if holder.creature {
        kir::CounterKind::PlusOnePlusOne
    } else {
        kir::CounterKind::Named {
            name: "charge".into(),
        }
    };
    Ok(enters_with(
        kind,
        kir::HistoryQuery::colors_spent().amount(),
    ))
}

/// CR 702.63a: "Vanishing N" enters with N time counters and has the two
/// triggers of [`TriggeredAbility::vanishing`].
pub(in crate::compose) fn vanishing(
    holder: Holder,
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<(StaticAbility, [TriggeredAbility; 2]), Failure> {
    let n = amount(keyword)
        .filter(|n| holder.permanent && text == format!("Vanishing {n}"))
        .ok_or_else(|| unsupported("keyword", "keyword:vanishing:source"))?;
    Ok((
        enters_with(kir::CounterKind::Time, Amount::fixed(i64::from(n))),
        TriggeredAbility::vanishing(block),
    ))
}

/// CR 702.156a: ravenous's "enters with X +1/+1 counters"; its draw
/// trigger is a [`triggered`] row.
fn ravenous() -> StaticAbility {
    StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: kir::StaticEffect::EntersWithAnnouncedXCounters {
            kind: kir::CounterKind::PlusOnePlusOne,
        },
    }
}

/// CR 702.92a, 702.163a, 702.182a: each creates its own token and then
/// attaches this Equipment to a creature from that creation.
pub(in crate::compose) fn token_equipment(
    card: &Card<'_>,
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
    source: &crate::ingest::Source,
) -> Result<TriggeredAbility, Failure> {
    use kir::{Node, Verb};

    let (printed, colors, subtypes, size) = match keyword.keyword.as_str() {
        "living weapon" => (
            "Living weapon",
            vec![Color::B],
            vec!["Phyrexian", "Germ"],
            0,
        ),
        "for mirrodin!" => ("For Mirrodin!", vec![Color::R], vec!["Rebel"], 2),
        "job select" => ("Job select", vec![], vec!["Hero"], 1),
        _ => unreachable!("only reviewed Equipment token keywords reach this lowerer"),
    };
    if !card.has_type(CardKind::Artifact) || card.subtypes != ["Equipment"] {
        return Err(unsupported(
            "keyword",
            format!("keyword:{}:source", keyword.keyword),
        ));
    }
    if text != printed
        || !source
            .keywords()
            .is_some_and(|names| names.iter().any(|name| name.eq_ignore_ascii_case(printed)))
    {
        return Err(unsupported(
            "keyword",
            format!("keyword:{}:printed", keyword.keyword),
        ));
    }
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    // CR 701.3a, 608.2c: "attach this Equipment to it" names the token
    // the first step created; a replacement that created more leaves a
    // choice among them (core reads the live result as the choice).
    let host = 0;
    program.instructions = vec![kernel(
        Node::Seq(vec![
            Node::Do(Verb::CreateTokens {
                controller: PlayerExpr::you(Context::Triggered),
                parts: vec![kir::TokenPart {
                    count: kir::Amount::fixed(1),
                    token: kir::TokenSpec::Recipe(TokenRecipe::creature(
                        colors,
                        subtypes.into_iter().map(str::to_owned).collect(),
                        Quantity::from(size),
                        Quantity::from(size),
                    )),
                }],
                tapped: false,
                attacking: None,
                counters: vec![],
            })
            .keep(0),
            crate::rules::attach_to_result(kir::Ref::Source, host, kir::SetExpr::kept(0)),
        ]),
        block,
    )];
    Ok(TriggeredAbility {
        chapter: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition: TriggerCondition::on(EventPattern::self_enters()),
        modal: None,
        program,
    })
}

/// CR 702.124j: "Partner with [name]" also means "When this permanent
/// enters, target player may search their library for a card named [name],
/// reveal it, put it into their hand, then shuffle." The rule's text, not
/// the printed reminder. The search may find nothing (CR 701.23b).
pub(in crate::compose) fn partner_with(
    keyword: &ast::KeywordInstance,
    block: u32,
) -> Result<TriggeredAbility, Failure> {
    use kir::{Node, Verb};

    let name = keyword
        .paired_with
        .clone()
        .ok_or_else(|| unsupported("keyword", "keyword:partner with:field:missing_parameter"))?;
    let player = PlayerExpr::target(0);
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.targets = vec![TargetSpec {
        selection_id: "partner-with-player".into(),
        ..TargetSpec::enchant(kir::TargetKind::player(PlayerExpr::EachPlayer))
    }];
    program.instructions = vec![kernel(
        Node::Optional {
            chooser: player.clone(),
            up_to: false,
            node: Box::new(Node::Seq(vec![
                Node::Do(Verb::Search {
                    player: player.clone(),
                    search: kir::SearchSpec {
                        group: None,
                        filter: Pred(vec![Atom::Named { name }]),
                        maximum: kir::Amount::fixed(1),
                        to: Destination::OwnerHand,
                        reveal: true,
                        from: kir::SelectionZone::Library,
                        optional: false,
                    },
                }),
                Node::Do(Verb::Shuffle { player }),
            ])),
        },
        block,
    )];
    Ok(TriggeredAbility {
        chapter: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition: TriggerCondition::on(EventPattern::self_enters()),
        modal: None,
        program,
    })
}

/// CR 702.157a, 702.175a, 603.4: when this permanent enters, if `cost` was
/// paid, create a token copy for each payment. An offspring token is 1/1.
/// CR 113.7a, 608.2h: the recipe reads last known copiable values.
pub(in crate::compose) fn paid_tokens(
    keyword: CastKeyword,
    cost: &CastOption,
    block: u32,
) -> TriggeredAbility {
    let exceptions = if keyword == CastKeyword::Offspring {
        vec![kir::CopyException::BasePowerToughness {
            power: 1.into(),
            toughness: 1.into(),
        }]
    } else {
        vec![]
    };
    let tokens = source_copy(
        Context::Triggered,
        payments(keyword, cost),
        false,
        None,
        exceptions,
    );
    trigger_on_if(
        EventPattern::self_enters(),
        Some(was_paid(keyword)),
        SpellProgram::instructions(SpellTiming::Instant).with_instructions([kernel(tokens, block)]),
    )
}

/// CR 107.1b: one more than the source's signed power or toughness, the
/// bound of a strict "greater than this creature's" comparison.
fn source_stat_plus_one(stat: kir::Stat) -> kir::Amount {
    kir::Amount::Sum {
        terms: vec![
            kir::Amount::SignedStatOf {
                object: kir::Ref::Source,
                stat,
            },
            kir::Amount::fixed(1),
        ],
    }
}

fn hideaway(n: u32, block: u32) -> TriggeredAbility {
    use kir::{Node, Pred, SetExpr, Verb};
    let you = PlayerExpr::you(Context::Triggered);
    let (looked, chosen) = (0, 1);
    let revealed = |var, except| SetExpr::Revealed {
        var,
        filter: Pred::default(),
        except,
    };
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(kernel(
        Node::Inspect {
            var: looked,
            viewer: you.clone(),
            source: kir::InspectSource::LibraryTop {
                player: you.clone(),
                count: Amount::fixed(i64::from(n)),
                until: None,
            },
            visibility: kir::InspectVisibility::Private,
            body: Box::new(Node::Choose {
                var: chosen,
                chooser: kir::ChoiceBy::decision(you),
                domain: kir::ChoiceDomain::Objects {
                    set: revealed(looked, None),
                    minimum: Amount::fixed(1),
                    maximum: Amount::fixed(1),
                },
                body: Box::new(Node::Seq(vec![
                    Node::Do(Verb::Move {
                        what: revealed(chosen, None),
                        to: kir::Destination::ExileLinkedToSource { face_down: true },
                    }),
                    Node::Do(Verb::Move {
                        what: revealed(looked, Some(chosen)),
                        to: kir::Destination::OwnerLibraryBottomRandom,
                    }),
                ])),
            }),
        },
        block,
    ));
    trigger_on(EventPattern::self_enters(), program)
}

fn fabricate(n: u32, block: u32) -> Result<TriggeredAbility, Failure> {
    use kir::{Node, Ref, SetExpr, Verb};
    let count = Amount::fixed(i64::from(n));
    let controller = PlayerExpr::you(Context::Triggered);
    let counters = Node::Do(Verb::put_counters(
        SetExpr::One {
            object: Ref::Source,
        },
        kir::CounterKind::PlusOnePlusOne,
        count.clone(),
    ));
    let tokens = Node::Do(Verb::CreateTokens {
        controller: controller.clone(),
        parts: vec![kir::TokenPart {
            count,
            token: kir::TokenSpec::Recipe(TokenRecipe {
                additional_types: vec![CardKind::Artifact],
                ..TokenRecipe::creature(
                    vec![],
                    vec!["Servo".into()],
                    Quantity::from(1),
                    Quantity::from(1),
                )
            }),
        }],
        tapped: false,
        attacking: None,
        counters: vec![],
    });
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(kernel(
        control::optional_or(0, controller, counters, tokens)?,
        block,
    ));
    Ok(trigger_on(EventPattern::self_enters(), program))
}

fn evolve(block: u32) -> TriggeredAbility {
    use kir::{Atom, Node, Pred, Ref, SetExpr, Verb};
    let creature = || Atom::Type {
        kind: CardKind::Creature,
    };
    let greater = |stat| {
        Pred(vec![match stat {
            kir::Stat::Power => Atom::Power {
                cmp: kir::Cmp::AtLeast,
                value: source_stat_plus_one(stat),
                base: false,
            },
            _ => Atom::Toughness {
                cmp: kir::Cmp::AtLeast,
                value: source_stat_plus_one(stat),
                base: false,
            },
        }])
    };
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(kernel(
        Node::Do(Verb::put_counters(
            SetExpr::One {
                object: Ref::Source,
            },
            kir::CounterKind::PlusOnePlusOne,
            kir::Amount::fixed(1),
        )),
        block,
    ));
    let intervening = Some(kir::Cond::All {
        conditions: vec![
            kir::Cond::Satisfies {
                object: Ref::Source,
                filter: Pred(vec![creature()]),
            },
            kir::Cond::Satisfies {
                object: Ref::EventObject {
                    role: kir::EventObjectRole::Entered,
                },
                filter: Pred(vec![Atom::AnyOf {
                    alternatives: vec![greater(kir::Stat::Power), greater(kir::Stat::Toughness)],
                }]),
            },
        ],
    });
    trigger_on_if(
        EventPattern::Enters {
            from: None,
            created: false,
            object: Pred(vec![
                creature(),
                Atom::ControlledBy {
                    player: PlayerExpr::you(Context::Triggered),
                },
            ]),
        },
        intervening,
        program,
    )
}

pub(super) fn lower_entry_trigger(
    holder: Holder,
    keyword: &ast::KeywordInstance,
    n: u32,
    block: u32,
) -> Result<Option<TriggeredAbility>, Failure> {
    use kir::{Atom, Node, Pred, Ref, SetExpr, Verb};
    if !holder.permanent {
        return Ok(None);
    }
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    let intervening;
    let pattern = match keyword.keyword.as_str() {
        // CR 702.75a, 406.3, 607.2a: "When this permanent enters, look at the
        // top N cards of your library. Exile one of them face down and put
        // the rest on the bottom of your library in a random order." The
        // exile is linked to this permanent; its look grant is
        // [`triggered_static`].
        "hideaway" => return Ok(Some(hideaway(n, block))),
        // CR 702.156a, 107.3m, 603.4: "When this permanent enters, if X is
        // 5 or more, draw a card", X being the X of the spell that became
        // it. Its "enters with X +1/+1 counters" half is [`ravenous`].
        "ravenous" => {
            program.instructions.push(kernel(
                Node::Do(Verb::Draw {
                    player: PlayerExpr::you(Context::Triggered),
                    amount: kir::Amount::fixed(1),
                }),
                block,
            ));
            intervening = Some(kir::Cond::Compare {
                left: kir::Amount::announced_x(),
                cmp: kir::Cmp::AtLeast,
                right: kir::Amount::fixed(5),
            });
            EventPattern::self_enters()
        }
        // CR 702.58a, 603.4: check the source at both trigger and resolution.
        // CR 122.5 separately requires both endpoints to still be present.
        "graft" => {
            intervening = Some(kir::Cond::Compare {
                left: Amount::CountersOn {
                    object: Ref::Source,
                    counter: Some(kir::CounterKind::PlusOnePlusOne),
                },
                cmp: kir::Cmp::AtLeast,
                right: Amount::fixed(1),
            });
            program.instructions.push(kernel(
                control::optional(
                    PlayerExpr::you(Context::Triggered),
                    Box::new(Node::Do(Verb::TransferCounters {
                        from: Ref::Source,
                        to: SetExpr::One {
                            object: Ref::EventObject {
                                role: kir::EventObjectRole::Entered,
                            },
                        },
                        counter: kir::CounterSelection::Named(kir::CounterKind::PlusOnePlusOne),
                        amount: Amount::fixed(1),
                    })),
                )?,
                block,
            ));
            EventPattern::Enters {
                from: None,
                created: false,
                object: Pred(vec![
                    Atom::Type {
                        kind: CardKind::Creature,
                    },
                    Atom::IsNot {
                        object: Ref::Source,
                    },
                ]),
            }
        }
        // CR 702.123a-b: each instance has its own decision and fallback.
        "fabricate" => return Ok(Some(fabricate(n, block)?)),
        // CR 702.100a, 603.4: "Whenever a creature you control enters, if
        // that creature's power is greater than this creature's power and/or
        // that creature's toughness is greater than this creature's
        // toughness, put a +1/+1 counter on this creature." CR 702.100c: a
        // noncreature permanent is never exceeded, so the source must be a
        // creature at both checks.
        "evolve" => return Ok(Some(evolve(block))),
        _ => return Ok(None),
    };
    Ok(Some(trigger_on_if(pattern, intervening, program)))
}
