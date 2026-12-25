//! Activated keyword abilities: crew, equip, cycling, ninjutsu, graveyard copies (CR 702).
use super::*;
use crate::operands::{Printed, Thing};

/// An ability with this cost and program, with no other term of its own.
fn activation(
    functioning_zone: FunctioningZone,
    cost: Cost,
    program: SpellProgram,
) -> ActivatedAbility {
    ActivatedAbility {
        keyword: None,
        name: None,
        modal: None,
        cost_changes: vec![],
        functioning_zone,
        restriction: None,
        price: cost.into(),
        program,
    }
}

fn made(ability: ActivatedAbility) -> Result<Vec<Piece>, Failure> {
    Ok(vec![Piece::Activated(ability)])
}

/// CR 702.122a: crew uses the stack and adds artifact and creature types
/// until cleanup. CR 301.7b supplies printed stats independently in layer 7.
/// "This permanent becomes an artifact creature" holds of any holder.
pub(super) fn crew(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    let tapped = CostTerm::Things(kir::Things::crewed_by(i.n()?));
    let paid = Cost::of(None, vec![tapped]);
    program.instructions.push(Instruction::Kernel {
        source_block: i.block,
        node: kir::Node::Do(kir::Verb::Continuous(kir::Lasting {
            hold: kir::Fixed {
                what: kir::SetExpr::One {
                    object: kir::Ref::Source,
                },
                until: kir::Until::EndOfTurn,
            }, // CR 702.122a, 205.1b: an artifact creature, keeping its types.
            changes: vec![kir::Change::AddTypes {
                kinds: vec![CardKind::Artifact, CardKind::Creature],
            }],
        })),
    });
    made(activation(FunctioningZone::Battlefield, paid, program))
}

/// CR 702.171a: "Tap any number of other untapped creatures you control with
/// total power N or greater: This permanent becomes saddled until end of
/// turn. Activate only as a sorcery."
pub(super) fn saddle(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let mut program = SpellProgram::instructions(SpellTiming::MainPhase);
    let saddled = kir::Verb::give_mark(SetExpr::source(), kir::MarkName::Saddled);
    (program.instructions).push(kernel(kir::Node::Do(saddled), i.block));
    let tapped = CostTerm::Things(kir::Things::crewed_by(i.n()?));
    let paid = Cost::of(None, vec![tapped]);
    made(activation(FunctioningZone::Battlefield, paid, program))
}

/// CR 702.184a: "Tap another untapped creature you control: Put a number of
/// charge counters on this permanent equal to the tapped creature's power.
/// Activate only as a sorcery."
pub(super) fn station(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let power = Amount::StatOf {
        object: Ref::Past {
            of: kir::Past::COST,
            role: kir::StepRole::Objects,
            side: Some(kir::Side::Was),
        },
        stat: kir::Stat::Power,
    };
    let charge = kir::CounterKind::Named {
        name: "charge".into(),
    };
    let mut program = SpellProgram::instructions(SpellTiming::MainPhase);
    program.instructions.push(kernel(
        kir::Node::Do(kir::Verb::put_counters(SetExpr::source(), charge, power)),
        i.block,
    ));
    let tapped = kir::Things::new(kir::Act::Tap, Pred::creatures(), 1).another(true);
    let paid = Cost::of(None, vec![CostTerm::Things(tapped)]);
    made(activation(FunctioningZone::Battlefield, paid, program))
}

/// CR 702.6a,c: the implicit target and timing belong to the equip
/// activation, and its quality constrains that target alone.
pub(super) fn equip(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let quality = match i.keyword.filter.as_deref() {
        None => None,
        Some(filter) => {
            let quality = equip_quality(filter).ok_or_else(|| i.refuse("qualification"))?;
            Some(quality.1)
        }
    };
    let mut program = SpellProgram::instructions(SpellTiming::MainPhase);
    // CR 702.6a: "target creature you control".
    let mut creature = Pred::creatures();
    creature.0.extend(quality);
    creature.0.push(kir::Atom::ControlledBy {
        player: kir::PlayerExpr::you(Context::Activated),
    });
    program
        .targets
        .push(TargetSpec::enchant(kir::TargetKind::permanent(creature)));
    program.instructions.push(Instruction::Kernel {
        source_block: i.block,
        node: kir::Node::Do(kir::Verb::Attach {
            what: kir::SetExpr::source(),
            to: kir::Ref::Target {
                slot: 0,
                member: None,
            },
        }),
    });
    let changes = i.keyword.cost_modifications.iter().flatten();
    made(ActivatedAbility {
        restriction: i.restriction()?,
        cost_changes: changes
            .map(crate::rules::activation_cost_change)
            .collect::<Result<_, _>>()?,
        ..activation(FunctioningZone::Battlefield, i.cost()?, program)
    })
}

/// CR 702.151a: two activated abilities, each at sorcery speed. That it stops
/// being a creature (CR 702.151b) comes with the attaching, whatever does it.
pub(super) fn reconfigure(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let ability = |target: Option<TargetSpec>, verb, restriction| -> Result<Piece, Failure> {
        let mut program = SpellProgram::instructions(SpellTiming::MainPhase);
        program.targets.extend(target);
        program.instructions.push(Instruction::Kernel {
            source_block: i.block,
            node: kir::Node::Do(verb),
        });
        Ok(Piece::Activated(ActivatedAbility {
            restriction,
            ..activation(FunctioningZone::Battlefield, i.cost()?, program)
        }))
    };
    let mut creature = Pred::creatures();
    creature.0.push(kir::Atom::ControlledBy {
        player: kir::PlayerExpr::you(Context::Activated),
    });
    creature.0.push(kir::Atom::IsNot {
        object: kir::Ref::Source,
    });
    let attached = ActivationRestriction {
        window: None,
        limit: None,
        condition: Some(kir::Cond::Satisfies {
            object: kir::Ref::AttachedTo,
            filter: Pred::creatures(),
        }),
    };
    Ok(vec![
        ability(
            Some(TargetSpec::enchant(kir::TargetKind::permanent(creature))),
            kir::Verb::Attach {
                what: kir::SetExpr::source(),
                to: kir::Ref::Target {
                    slot: 0,
                    member: None,
                },
            },
            None,
        )?,
        ability(
            None,
            kir::Verb::ClearStatus {
                what: kir::SetExpr::source(),
                status: kir::ClearedStatus::Attachment,
            },
            Some(attached),
        )?,
    ])
}

/// The words of "equip [quality]" and what they ask of the creature.
pub(in crate::compose) fn equip_quality(filter: &ast::ObjectFilter) -> Option<(String, kir::Atom)> {
    // CR 702.6c: "A, B, or C".
    if let Some(any) = recipes::alternatives(filter) {
        let any = any.iter().map(equip_quality).collect::<Option<Vec<_>>>()?;
        let (mut words, atoms): (Vec<_>, Vec<_>) = any.into_iter().unzip();
        let last = words.pop()?;
        let comma = if words.len() > 1 { "," } else { "" };
        let alternatives = atoms.into_iter().map(|a| kir::Pred(vec![a])).collect();
        return Some((
            format!("{}{comma} or {last}", words.join(", ")),
            kir::Atom::AnyOf { alternatives },
        ));
    }
    let named = |words: &str, atom| Some((words.to_owned(), atom));
    match present_fields(filter)[..] {
        ["commander"] => named(
            "commander",
            kir::Atom::CommanderOf {
                player: kir::PlayerExpr::EachPlayer,
            },
        ),
        ["types", "supertypes"]
            if strings(&filter.supertypes) == ["legendary"]
                && strings(&filter.types) == ["creature"] =>
        {
            named(
                "legendary creature",
                kir::Atom::Supertype {
                    supertype: kir::Supertype::Legendary,
                },
            )
        }
        ["cls", "types"] | ["types", "cls"]
            if filter.cls == Some(ast::ObjectFilterCls::Token)
                && strings(&filter.types) == ["creature"] =>
        {
            named("creature token", kir::Atom::Token)
        }
        ["subtypes"] => {
            let [subtype] = strings(&filter.subtypes) else {
                return None;
            };
            let atom = kir::Atom::Subtype {
                subtype: subtype.clone(),
            };
            kir::is_creature_subtype(subtype).then(|| (subtype.clone(), atom))
        }
        _ => None,
    }
}

/// CR 702.87a, 702.107a: both place one counter at sorcery speed.
/// Only outlast taps the source.
pub(super) fn counter_activation(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let mut paid = i.cost()?;
    let counter = if i.keyword.keyword == "outlast" {
        paid.terms.push(CostTerm::Tap);
        kir::CounterKind::PlusOnePlusOne
    } else {
        kir::CounterKind::Level
    };
    let mut program = SpellProgram::instructions(SpellTiming::MainPhase);
    program.instructions.push(kernel(
        kir::Node::Do(kir::Verb::put_counters(
            kir::SetExpr::One {
                object: kir::Ref::Source,
            },
            counter,
            kir::Amount::fixed(1),
        )),
        i.block,
    ));
    made(activation(FunctioningZone::Battlefield, paid, program))
}

/// CR 702.29a: "Cycling [cost]" means "[Cost], Discard this card: Draw a
/// card." It functions only while the card is in its owner's hand
/// (CR 113.6, 602.2a) and is activated at instant speed.
pub(super) fn cycling(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(Instruction::act(
        kir::Verb::Draw {
            player: kir::PlayerExpr::you(Context::Activated),
            amount: kir::Amount::fixed(1),
        },
        i.block,
    ));
    discard_this(i, "Cycling", program)
}

/// CR 702.49a: "Ninjutsu [cost]" means "[Cost], Reveal this card from your
/// hand, Return an unblocked attacking creature you control to its owner's
/// hand: Put this card onto the battlefield from your hand tapped and
/// attacking." CR 702.49c: it attacks what the returned creature attacked.
/// It functions only from hand (CR 113.6) at instant speed (CR 602.5).
pub(super) fn ninjutsu(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    use kir::{Atom, Destination, Pred, Ref, SetExpr, StepRole, Verb};
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(Instruction::act(
        Verb::Move {
            what: SetExpr::One {
                object: Ref::Source,
            },
            to: Destination::Battlefield {
                face: kir::EntryFace::Front,
                controller: kir::PlayerExpr::you(Context::Activated),
                tapped: true,
                counters: vec![],
                attacking: Some(kir::AttackEntry::SameAs {
                    object: Ref::Past {
                        of: kir::Past::COST,
                        role: StepRole::Objects,
                        side: None,
                    },
                }),
                attached: None,
                changes: vec![],
            },
        },
        i.block,
    ));
    let mut paid = i.cost()?;
    paid.terms.extend([
        costs::source(kir::Act::Reveal),
        CostTerm::Things(kir::Things::new(
            kir::Act::Return,
            Pred(vec![
                Atom::Type {
                    kind: CardKind::Creature,
                },
                Atom::Attacking { defender: None },
                Atom::Unblocked,
            ]),
            1,
        )),
    ]);
    made(ActivatedAbility {
        name: Some("Ninjutsu".into()),
        ..activation(FunctioningZone::Hand, paid, program)
    })
}

/// CR 702.29e-f: typecycling uses the same hand cost as cycling. A
/// successful search reveals the card, then the library is always shuffled.
pub(super) fn typecycling(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    use kir::Atom;
    let reject = || i.refuse("filter");
    let filter = i.keyword.filter.as_deref().ok_or_else(reject)?;
    // "Basic landcycling": `{"types": ["land"], "supertypes": ["basic"]}`.
    let basic = present_fields(filter) == ["types", "supertypes"]
        && strings(&filter.types) == ["land"]
        && strings(&filter.supertypes) == ["basic"];
    let (name, atoms) = if basic {
        (
            "Basic landcycling".into(),
            vec![
                Atom::Type {
                    kind: CardKind::Land,
                },
                Atom::BASIC,
            ],
        )
    } else {
        let subtype = [
            "Plains", "Island", "Swamp", "Mountain", "Forest", "Halfling", "Sliver", "Wizard",
        ]
        .into_iter()
        .find(|subtype| only(filter, "subtypes", &filter.subtypes, &[subtype]))
        .ok_or_else(reject)?;
        (
            format!("{subtype}cycling"),
            vec![Atom::Subtype {
                subtype: subtype.into(),
            }],
        )
    };
    let program = SpellProgram::instructions(SpellTiming::Instant)
        .with_instructions(search_to_hand(atoms, i.block));
    discard_this(i, &name, program)
}

/// "[Cost], Discard this card: [program]", a hand ability shown as `name`
/// (CR 702.29a, 702.53a, 702.77a).
fn discard_this(
    i: &Instance<'_>,
    name: &str,
    program: SpellProgram,
) -> Result<Vec<Piece>, Failure> {
    let mut paid = i.cost()?;
    paid.terms.push(costs::source(kir::Act::Discard));
    made(ActivatedAbility {
        name: Some(name.into()),
        ..activation(FunctioningZone::Hand, paid, program)
    })
}

/// "Search your library for a [quality] card, reveal it, put it into your
/// hand, then shuffle" (CR 702.29e, 702.53a).
fn search_to_hand(quality: Vec<kir::Atom>, block: u32) -> [Instruction; 2] {
    let player = PlayerExpr::you(Context::Activated);
    [
        Instruction::Kernel {
            node: kir::Search::library(player.clone(), Pred(quality))
                .revealed()
                .put([0, 1, 2], kir::Destination::OwnerHand),
            source_block: block,
        },
        Instruction::act(Verb::shuffle(player), block),
    ]
}

/// CR 702.53a: "Transmute [cost]" searches for a card with the discarded
/// card's mana value, as a sorcery.
pub(super) fn transmute(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let value = i.mana_value.ok_or_else(|| i.refuse("source"))?.clone();
    let quality = vec![kir::Atom::ManaValue {
        cmp: kir::Cmp::Exactly,
        value: Amount::Fixed { value },
    }];
    let program = SpellProgram::instructions(SpellTiming::MainPhase)
        .with_instructions(search_to_hand(quality, i.block));
    discard_this(i, "Transmute", program)
}

/// "Put [amount] +1/+1 counters on target creature" (CR 702.77a, 702.97a).
fn counters_on_target(timing: SpellTiming, amount: Amount, block: u32) -> SpellProgram {
    let mut program = SpellProgram::instructions(timing).with_instructions([Instruction::act(
        Verb::put_counters(
            SetExpr::One {
                object: Ref::Target {
                    slot: 0,
                    member: None,
                },
            },
            kir::CounterKind::PlusOnePlusOne,
            amount,
        ),
        block,
    )]);
    program.targets.push(TargetSpec::enchant_creature());
    program
}

/// CR 702.77a: "Reinforce N—[cost]" puts N counters at instant speed; "X" is
/// the one its cost announces (CR 107.3a).
pub(super) fn reinforce(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let amount = match super::is_x(i.keyword) && i.cost()?.announces_x() {
        true => Amount::announced_x(),
        false => Amount::fixed(i64::from(i.n()?)),
    };
    let program = counters_on_target(SpellTiming::Instant, amount, i.block);
    discard_this(i, "Reinforce", program)
}

/// CR 702.97a: "Scavenge [cost]" puts counters equal to the exiled card's
/// power, as it last was in the graveyard (CR 608.2h), as a sorcery.
pub(super) fn scavenge(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let power = Amount::StatOf {
        object: Ref::Source,
        stat: kir::Stat::Power,
    };
    let program = counters_on_target(SpellTiming::MainPhase, power, i.block);
    made(ActivatedAbility {
        name: Some("Scavenge".into()),
        ..exile_this(i, program)?
    })
}

/// "[Cost], Exile this card from your graveyard: [program]" (CR 702.97a,
/// 702.128a, 702.141a).
fn exile_this(i: &Instance<'_>, program: SpellProgram) -> Result<ActivatedAbility, Failure> {
    let mut paid = i.cost()?;
    paid.terms.push(costs::source(kir::Act::Exile));
    Ok(activation(FunctioningZone::Graveyard, paid, program))
}

/// CR 702.84a: "Unearth [cost]" is the graveyard ability
/// [`ActivatedAbility::unearth`] paying its printed cost.
pub(super) fn unearth(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    made(ActivatedAbility::unearth(i.block, i.cost()?.into()))
}

/// CR 702.141a, 611.2a: the attack obligation expires at cleanup. Haste has no duration.
pub(super) fn encore(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    use kir::{Change, CombatAct, CombatOther, CombatRule, Domain, Node, Rule, Subject, Until};
    let tokens = SetExpr::kept(0);
    let copies = Node::ForEach {
        var: 0,
        over: Domain::players(PlayerExpr::opponents(Context::Activated)),
        body: Box::new(Node::Seq(vec![
            source_copy(Context::Activated, Amount::fixed(1), false, None, vec![]).keep(0),
            Node::Do(Verb::InstallRule {
                rule: Rule::Combat {
                    affects: Subject::Held {
                        what: tokens.clone(),
                    },
                    rules: vec![CombatRule::must(
                        CombatAct::Attack,
                        CombatOther::player(PlayerExpr::Is {
                            who: Ref::BoundVar { id: 0 },
                        }),
                    )],
                },
                until: Until::EndOfTurn,
            }),
            Node::Do(Verb::continuous(
                tokens,
                Until::Indefinite,
                vec![Change::AddKeywords {
                    keywords: vec![KeywordAbility::Haste.into()],
                }],
            )),
        ])),
    };
    let delayed = delayed_created(
        i.block,
        BeginningStep::End,
        1,
        Verb::Sacrifice {
            player: PlayerExpr::you(Context::Triggered),
            what: SetExpr::kept(0),
            count: None,
            up_to: false,
        },
    );
    let program = SpellProgram::instructions(SpellTiming::MainPhase)
        .with_instructions([kernel(copies.keep(1), i.block), delayed]);
    made(exile_this(i, program)?)
}

/// CR 702.128a, 702.129a: embalm and eternalize, "[Cost], Exile this card
/// from your graveyard: Create a token that's a copy of this card, except
/// it's [color], [4/4,] it has no mana cost, and it's a Zombie in addition to
/// its other types. Activate only as a sorcery."
pub(super) fn graveyard_copy(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let eternal = i.keyword.keyword == "eternalize";
    let mut exceptions = vec![
        kir::CopyException::Colors {
            colors: vec![if eternal { Color::B } else { Color::W }],
        },
        kir::CopyException::NoManaCost {},
        kir::CopyException::Subtypes {
            add: vec!["Zombie".into()],
            set_creature_types: false,
        },
    ];
    if eternal {
        exceptions.push(kir::CopyException::BasePowerToughness {
            power: Quantity::from(4),
            toughness: Quantity::from(4),
        });
    }
    let copy = source_copy(
        Context::Activated,
        Amount::fixed(1),
        false,
        None,
        exceptions,
    );
    let program = SpellProgram::instructions(SpellTiming::MainPhase)
        .with_instructions([kernel(copy, i.block)]);
    made(exile_this(i, program)?)
}

/// CR 702.167a-b: "[Cost], Exile this permanent, Exile [materials] from among
/// permanents you control and/or cards in your graveyard: Return this card to
/// the battlefield transformed under its owner's control. Activate only as a
/// sorcery."
pub(super) fn craft(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let (_, filter, count) = materials(i.keyword).ok_or_else(|| i.refuse("materials"))?;
    let mut paid = i.cost()?;
    paid.terms.extend([
        CostTerm::Things(
            kir::Things::new(kir::Act::Exile, filter, count)
                .from(kir::CostCardZone::BattlefieldOrGraveyard)
                .another(true),
        ),
        costs::source(kir::Act::Exile),
    ]);
    let back = kir::Node::Do(kir::Verb::Move {
        what: SetExpr::One {
            object: kir::Ref::NEXT_OF_SOURCE,
        },
        to: kir::Destination::Battlefield {
            controller: PlayerExpr::OwnerOf {
                object: kir::Ref::Source,
            },
            face: kir::EntryFace::Transformed,
            tapped: false,
            counters: vec![],
            attacking: None,
            attached: None,
            changes: vec![],
        },
    });
    let program = SpellProgram::instructions(SpellTiming::MainPhase)
        .with_instructions([kernel(back, i.block)]);
    made(activation(FunctioningZone::Battlefield, paid, program))
}

/// The one printed material of a craft ability, a fixed number of one card
/// type or subtype: its words, what they mean and how many.
pub(in crate::compose) fn materials(keyword: &ast::KeywordInstance) -> Option<(String, Pred, u32)> {
    let [
        ast::CraftMaterial {
            count,
            filter,
            group_constraints: None,
        },
    ] = keyword.materials.as_deref()?
    else {
        return None;
    };
    let count = crate::operands::fixed_count(count).filter(|n| (1..=10).contains(n))?;
    let [name] = (match present_fields(filter)[..] {
        ["types"] => strings(&filter.types),
        ["subtypes"] => strings(&filter.subtypes),
        _ => return None,
    }) else {
        return None;
    };
    let words = match count {
        1 => name.clone(),
        _ => format!("{} {name}s", NUMBERS[count as usize - 2]),
    };
    let filter = Printed::cost().describe(filter, Thing::Card(None)).ok()?;
    Some((words, filter, count))
}
