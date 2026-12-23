//! Activated keyword abilities: crew, equip, cycling, ninjutsu, graveyard copies (CR 702).
use super::*;

/// CR 702.122a: crew uses the stack and adds artifact and creature types
/// until cleanup. CR 301.7b supplies printed stats independently in layer 7.
/// "This permanent becomes an artifact creature" holds of any holder; that
/// a printed crew is a Vehicle's is the printed composer's check.
pub(in crate::compose) fn crew(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    let amount = amount(keyword)
        .filter(|n| *n > 0 && text == format!("Crew {n}"))
        .ok_or_else(|| unsupported("keyword", "keyword:crew:parameters"))?;
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(Instruction::Kernel {
        source_block: block,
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
    Ok(ActivatedAbility {
        keyword: Some(ActivationKeyword::Crew),
        name: None,
        x_mana: 0,
        tap_generic: false,
        hybrid_mana: vec![],
        modal: None,
        cost_changes: vec![],
        functioning_zone: FunctioningZone::Battlefield,
        restriction: None,
        cost: ActivationCost(vec![CostTerm::Object {
            cost: ObjectCost::Chosen(ChosenObjectCost {
                action: ChosenCostAction::Tap,
                filter: Pred::creatures(),
                count: CostQuantity::fixed(1),
                random: false,
                minimum_power: Some(amount),
                another: true,
            }),
        }]),
        program,
    })
}

// CR 702.6a: the implicit target and timing belong to the equip activation.
pub(in crate::compose) fn equip(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
    line: &SourceLine,
) -> Result<ActivatedAbility, Failure> {
    // Qualified, ability-word and granted equip retain their mana spelling.
    let (filter, cost) = if !matches!(keyword.cost.as_deref(), Some([ast::Cost::Mana(_)])) {
        (
            PermanentFilter::any().with_types([CardKind::Creature]),
            costs::keyword_activation(keyword, line)?,
        )
    } else {
        (
            equip_filter(keyword, text)?,
            costs::lower(keyword.cost.as_deref().unwrap_or_default())?,
        )
    };
    Ok(equip_ability(block, filter, cost))
}

pub(super) fn equip_ability(
    block: u32,
    filter: PermanentFilter,
    cost: ActivationCost<kir::Amount>,
) -> ActivatedAbility {
    let mut program = SpellProgram::instructions(SpellTiming::MainPhase);
    program.targets.push(target(
        TargetDomain::ControlledBattlefieldPermanent,
        Some(filter),
    ));
    program.instructions.push(Instruction::Kernel {
        source_block: block,
        node: kir::Node::Do(kir::Verb::Attach {
            what: kir::Ref::Source,
            to: kir::Ref::Target {
                slot: 0,
                member: None,
            },
        }),
    });
    ActivatedAbility {
        keyword: Some(ActivationKeyword::Equip),
        name: None,
        x_mana: 0,
        tap_generic: false,
        hybrid_mana: vec![],
        modal: None,
        cost_changes: vec![],
        functioning_zone: FunctioningZone::Battlefield,
        restriction: None,
        cost,
        program,
    }
}

/// CR 702.87a, 702.107a: both place one counter at sorcery speed.
/// Only outlast taps the source.
pub(in crate::compose) fn counter_activation(
    holder: Holder,
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    if !holder.permanent {
        return Err(unsupported(
            "keyword",
            format!("keyword:{}:source", keyword.keyword),
        ));
    }
    let (name, counter) = match keyword.keyword.as_str() {
        "outlast" => ("Outlast", kir::CounterKind::PlusOnePlusOne),
        "level up" => ("Level up", kir::CounterKind::Level),
        _ => return Err(unsupported("keyword", "keyword:counter-activation")),
    };
    let mut cost = vec![CostTerm::Mana {
        cost: keyword_mana(keyword, name, text)?,
    }];
    if keyword.keyword == "outlast" {
        cost.push(CostTerm::TapSource);
    }
    let mut program = SpellProgram::instructions(SpellTiming::MainPhase);
    program.instructions.push(kernel(
        kir::Node::Do(kir::Verb::put_counters(
            kir::SetExpr::One {
                object: kir::Ref::Source,
            },
            counter,
            kir::Amount::fixed(1),
        )),
        block,
    ));
    Ok(ActivatedAbility {
        keyword: None,
        name: None,
        x_mana: 0,
        tap_generic: false,
        hybrid_mana: vec![],
        modal: None,
        cost_changes: vec![],
        functioning_zone: FunctioningZone::Battlefield,
        restriction: None,
        cost: ActivationCost(cost),
        program,
    })
}

// CR 702.6c: the quality constrains the activation's target alone.
pub(super) fn equip_filter(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<PermanentFilter, Failure> {
    let (spelling, filter) = equip_spelling(keyword)?;
    if text != spelling {
        return Err(unsupported("keyword", "keyword:equip:qualification"));
    }
    Ok(filter)
}

/// An equip keyword's printed spelling, "Equip [quality] [cost]", and the
/// filter its quality puts on the target (CR 702.6a, 702.6c).
pub(super) fn equip_spelling(
    keyword: &ast::KeywordInstance,
) -> Result<(String, PermanentFilter), Failure> {
    let costs = keyword.cost.as_deref().unwrap_or_default();
    let [ast::Cost::Mana(mana)] = costs else {
        return Err(unsupported("keyword", "keyword:equip:cost"));
    };
    let ast::CostMana {
        symbols,
        multiplier: None,
    } = &**mana
    else {
        return Err(unsupported("keyword", "keyword:equip:cost"));
    };
    let reject = || unsupported("keyword", "keyword:equip:qualification");
    let (phrase, atom) = match keyword.filter.as_deref() {
        None => ("Equip".into(), None),
        Some(filter) if present_fields(filter) == ["commander"] => (
            "Equip commander".into(),
            Some(kir::Atom::CommanderOf {
                player: kir::PlayerExpr::EachPlayer,
            }),
        ),
        Some(filter)
            if present_fields(filter) == ["types", "supertypes"]
                && strings(&filter.supertypes) == ["legendary"]
                && strings(&filter.types) == ["creature"] =>
        {
            (
                "Equip legendary creature".into(),
                Some(kir::Atom::Legendary),
            )
        }
        Some(filter) if present_fields(filter) == ["subtypes"] => {
            let [subtype] = strings(&filter.subtypes) else {
                return Err(reject());
            };
            if !kir::is_creature_subtype(subtype) {
                return Err(reject());
            }
            (
                format!("Equip {subtype}"),
                Some(kir::Atom::Subtype {
                    subtype: subtype.clone(),
                }),
            )
        }
        Some(_) => return Err(reject()),
    };
    Ok((
        format!("{phrase} {}", printed_mana(symbols)),
        PermanentFilter {
            predicate: atom.map(|atom| kir::Pred(vec![atom])),
            ..PermanentFilter::any().with_types([CardKind::Creature])
        },
    ))
}

/// CR 702.29a: "Cycling [cost]" means "[Cost], Discard this card: Draw a
/// card." It functions only while the card is in its owner's hand
/// (CR 113.6, 602.2a) and is activated at instant speed.
pub(in crate::compose) fn cycling(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    let mana = keyword_mana(keyword, "Cycling", text)?;
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(Instruction::act(
        kir::Verb::Draw {
            player: kir::PlayerExpr::you(Context::Activated),
            amount: kir::Amount::fixed(1),
        },
        block,
    ));
    Ok(ActivatedAbility {
        keyword: Some(ActivationKeyword::Cycling),
        ..discard_this("Cycling", mana, program)
    })
}

/// CR 702.49a: "Ninjutsu [cost]" means "[Cost], Reveal this card from your
/// hand, Return an unblocked attacking creature you control to its owner's
/// hand: Put this card onto the battlefield from your hand tapped and
/// attacking." CR 702.49c: it attacks what the returned creature attacked.
/// It functions only from hand (CR 113.6) at instant speed (CR 602.5).
pub(in crate::compose) fn ninjutsu(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    use kir::{Atom, Destination, Pred, Ref, SetExpr, StepRole, Verb};
    let mana = keyword_mana(keyword, "Ninjutsu", text)?;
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
                        of: kir::Past::Cost,
                        role: StepRole::Objects,
                        side: None,
                    },
                }),
            },
        },
        block,
    ));
    Ok(ActivatedAbility {
        keyword: None,
        name: Some("Ninjutsu".into()),
        x_mana: 0,
        tap_generic: false,
        hybrid_mana: vec![],
        modal: None,
        cost_changes: vec![],
        functioning_zone: FunctioningZone::Hand,
        restriction: None,
        cost: ActivationCost(vec![
            CostTerm::Mana { cost: mana },
            CostTerm::Object {
                cost: ObjectCost::Source {
                    action: ChosenCostAction::Reveal,
                },
            },
            CostTerm::Object {
                cost: ObjectCost::Chosen(mtg_contracts::ChosenObjectCost {
                    action: ChosenCostAction::ReturnToHand,
                    filter: Pred(vec![
                        Atom::Type {
                            kind: CardKind::Creature,
                        },
                        Atom::Attacking { defender: None },
                        Atom::Unblocked,
                    ]),
                    count: CostQuantity::fixed(1),
                    random: false,
                    minimum_power: None,
                    another: false,
                }),
            },
        ]),
        program,
    })
}

/// CR 702.29e-f: typecycling uses the same hand cost as cycling. A
/// successful search reveals the card, then the library is always shuffled.
pub(in crate::compose) fn typecycling(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    use kir::Atom;
    let reject = || unsupported("keyword", "keyword:typecycling:filter");
    let filter = keyword.filter.as_deref().ok_or_else(reject)?;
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
                Atom::Basic,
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
    let mana = keyword_mana(keyword, &name, text)?;
    let program = SpellProgram::instructions(SpellTiming::Instant)
        .with_instructions(search_to_hand(atoms, block));
    Ok(ActivatedAbility {
        keyword: Some(ActivationKeyword::Cycling),
        ..discard_this(&name, mana, program)
    })
}

/// "[Cost], Discard this card: [program]", a hand ability shown as `name`
/// (CR 702.29a, 702.53a, 702.77a).
fn discard_this(name: &str, mana: ManaCost, program: SpellProgram) -> ActivatedAbility {
    ActivatedAbility {
        keyword: None,
        name: Some(name.into()),
        x_mana: 0,
        tap_generic: false,
        hybrid_mana: vec![],
        modal: None,
        cost_changes: vec![],
        functioning_zone: FunctioningZone::Hand,
        restriction: None,
        cost: ActivationCost(vec![
            CostTerm::Mana { cost: mana },
            CostTerm::Object {
                cost: ObjectCost::Source {
                    action: ChosenCostAction::Discard,
                },
            },
        ]),
        program,
    }
}

/// "Search your library for a [quality] card, reveal it, put it into your
/// hand, then shuffle" (CR 702.29e, 702.53a).
fn search_to_hand(quality: Vec<kir::Atom>, block: u32) -> [Instruction; 2] {
    let player = PlayerExpr::you(Context::Activated);
    [
        Instruction::act(
            Verb::Search {
                player: player.clone(),
                search: kir::SearchSpec {
                    group: None,
                    filter: Pred(quality),
                    maximum: Amount::fixed(1),
                    to: kir::Destination::OwnerHand,
                    reveal: true,
                    from: kir::SelectionZone::Library,
                    optional: false,
                },
            },
            block,
        ),
        Instruction::act(Verb::Shuffle { player }, block),
    ]
}

/// CR 702.53a: "Transmute [cost]" searches for a card with the discarded
/// card's mana value, `mana_value`, as a sorcery.
pub(in crate::compose) fn transmute(
    keyword: &ast::KeywordInstance,
    mana_value: Quantity,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    let quality = vec![kir::Atom::ManaValue {
        cmp: kir::Cmp::Exactly,
        value: Amount::Fixed { value: mana_value },
    }];
    Ok(discard_this(
        "Transmute",
        keyword_mana(keyword, "Transmute", text)?,
        SpellProgram::instructions(SpellTiming::MainPhase)
            .with_instructions(search_to_hand(quality, block)),
    ))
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
    program.targets.push(target(
        TargetDomain::BattlefieldPermanent,
        Some(PermanentFilter::any().with_types([CardKind::Creature])),
    ));
    program
}

/// CR 702.77a: "Reinforce N—[cost]" puts N counters at instant speed.
pub(in crate::compose) fn reinforce(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    let n = amount(keyword).ok_or_else(|| unsupported("keyword", "keyword:reinforce:amount"))?;
    Ok(discard_this(
        "Reinforce",
        spelled_keyword_mana(keyword, &format!("Reinforce {n}—"), text)?,
        counters_on_target(SpellTiming::Instant, Amount::fixed(i64::from(n)), block),
    ))
}

/// CR 702.97a: "Scavenge [cost]" puts counters equal to the exiled card's
/// power, as it last was in the graveyard (CR 608.2h), as a sorcery.
pub(in crate::compose) fn scavenge(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    let power = Amount::StatOf {
        object: Ref::Source,
        stat: kir::Stat::Power,
    };
    Ok(ActivatedAbility {
        name: Some("Scavenge".into()),
        ..exile_this(
            keyword_mana(keyword, "Scavenge", text)?,
            counters_on_target(SpellTiming::MainPhase, power, block),
        )
    })
}

/// "[Cost], Exile this card from your graveyard: [program]" (CR 702.97a,
/// 702.128a, 702.141a).
fn exile_this(mana: ManaCost, program: SpellProgram) -> ActivatedAbility {
    ActivatedAbility {
        functioning_zone: FunctioningZone::Graveyard,
        cost: ActivationCost(vec![
            CostTerm::Mana { cost: mana },
            CostTerm::Object {
                cost: ObjectCost::Source {
                    action: ChosenCostAction::EXILE_FROM_GRAVEYARD,
                },
            },
        ]),
        program,
        x_mana: 0,
        tap_generic: false,
        hybrid_mana: vec![],
        restriction: None,
        modal: None,
        cost_changes: vec![],
        keyword: None,
        name: None,
    }
}

/// CR 702.84a: "Unearth [cost]" is the graveyard ability
/// [`ActivatedAbility::unearth`] paying its printed cost.
pub(in crate::compose) fn unearth(
    keyword: &ast::KeywordInstance,
    block: u32,
    line: &SourceLine,
) -> Result<ActivatedAbility, Failure> {
    Ok(ActivatedAbility::unearth(
        block,
        costs::keyword_activation(keyword, line)?,
    ))
}

/// CR 702.141a, 611.2a: the attack obligation expires at cleanup. Haste has no duration.
pub(in crate::compose) fn encore(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    use kir::{Change, CombatAct, CombatOther, CombatRule, CombatScope, Domain, Node, Until};
    let tokens = SetExpr::kept(0);
    let copies = Node::ForEach {
        var: 0,
        over: Domain::Players {
            players: PlayerExpr::opponents(Context::Activated),
        },
        body: Box::new(Node::Seq(vec![
            source_copy(Context::Activated, Amount::fixed(1), false, None, vec![]).keep(0),
            Node::Do(Verb::SetCombatRules {
                affects: CombatScope::Target {
                    target: tokens.clone(),
                },
                rules: vec![CombatRule::must(
                    CombatAct::Attack,
                    CombatOther::player(PlayerExpr::Is {
                        who: Ref::BoundVar { id: 0 },
                    }),
                )],
                until: Until::EndOfTurn,
            }),
            Node::Do(Verb::continuous(
                tokens,
                Until::Indefinite,
                vec![Change::AddKeywords {
                    keywords: vec![KeywordAbility::Haste],
                }],
            )),
        ])),
    };
    let delayed = delayed_created(
        block,
        BeginningStep::End,
        1,
        Verb::Sacrifice {
            player: PlayerExpr::you(Context::Triggered),
            what: SetExpr::kept(0),
            count: None,
            up_to: false,
        },
    );
    Ok(exile_this(
        keyword_mana(keyword, "Encore", text)?,
        SpellProgram::instructions(SpellTiming::MainPhase)
            .with_instructions([kernel(copies.keep(1), block), delayed]),
    ))
}

/// CR 702.128a, 702.129a: a graveyard copy keyword's printed name, the
/// color its token copy is, and the base power and toughness it sets.
pub(in crate::compose) type GraveyardCopy = (&'static str, Color, Option<i64>);
const GRAVEYARD_COPIES: [GraveyardCopy; 2] = [
    ("Embalm", Color::W, None),
    ("Eternalize", Color::B, Some(4)),
];

/// The graveyard copy entry `keyword` names, if any.
pub(in crate::compose) fn graveyard_copy_kind(keyword: &str) -> Option<GraveyardCopy> {
    GRAVEYARD_COPIES
        .into_iter()
        .find(|(name, ..)| name.eq_ignore_ascii_case(keyword))
}

/// CR 702.128a, 702.129a: "[Cost], Exile this card from your graveyard:
/// Create a token that's a copy of this card, except it's [color], [4/4,]
/// it has no mana cost, and it's a Zombie in addition to its other types.
/// Activate only as a sorcery."
pub(in crate::compose) fn graveyard_copy(
    keyword: &ast::KeywordInstance,
    (name, color, size): GraveyardCopy,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    let mut exceptions = vec![
        kir::CopyException::Colors {
            colors: vec![color],
        },
        kir::CopyException::NoManaCost {},
        kir::CopyException::Subtypes {
            add: vec!["Zombie".into()],
            set_creature_types: false,
        },
    ];
    if let Some(size) = size {
        exceptions.push(kir::CopyException::BasePowerToughness {
            power: Quantity::from(size),
            toughness: Quantity::from(size),
        });
    }
    let copy = source_copy(
        Context::Activated,
        Amount::fixed(1),
        false,
        None,
        exceptions,
    );
    Ok(exile_this(
        keyword_mana(keyword, name, text)?,
        SpellProgram::instructions(SpellTiming::MainPhase).with_instructions([kernel(copy, block)]),
    ))
}
