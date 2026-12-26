//! Entry-triggered keyword lowerers and paired entry statics: hideaway,
//! ravenous, graft, fabricate, evolve, squad, partner with, token equipment (CR 702).
use super::*;
use crate::operands::{Printed, Thing};

/// "This permanent enters with [amount] [kind] counters on it" (CR 122.6a).
pub(super) fn enters_with(kind: kir::CounterKind, amount: Amount) -> StaticAbility {
    StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: kir::StaticEffect::EntersWithCounters {
            affects: kir::Scope::Source,
            kind,
            amount,
            condition: None,
            keywords: vec![],
            instead: false,
        },
    }
}

/// Whether its printed number is "X".
pub(super) fn is_x(keyword: &ast::KeywordInstance) -> bool {
    matches!(
        keyword.amount.as_deref(),
        Some(ast::KeywordInstanceAmount::X)
    )
}

/// CR 702.54a-b: "If an opponent was dealt damage this turn, this permanent
/// enters with N +1/+1 counters on it"; with X, as many as that damage.
pub(super) fn bloodthirst(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    use kir::{HistoryAggregate, HistoryQuery};
    let fixed = |n: u32| Amount::fixed(i64::from(n));
    let total = HistoryAggregate::Sum {
        field: kir::HistoryField::Amount {},
    };
    let (n, when) = match is_x(i.keyword) {
        true => (HistoryQuery::damage_to_opponents(total).amount(), None),
        false => {
            let damaged = HistoryQuery::damage_to_opponents(HistoryAggregate::Exists {});
            (
                fixed(i.n()?),
                Some(damaged.compare(kir::Cmp::AtLeast, 1.into())),
            )
        }
    };
    let mut entry = enters_with(kir::CounterKind::PlusOnePlusOne, n);
    if let kir::StaticEffect::EntersWithCounters { condition, .. } = &mut entry.effect {
        *condition = when;
    }
    Ok(vec![Piece::Static(entry)])
}

/// CR 702.136a: "You may have this permanent enter with an additional +1/+1
/// counter on it. If you don't, it gains haste." CR 702.98a: the first half
/// alone, and "this permanent can't block as long as it has a +1/+1 counter
/// on it."
pub(super) fn counters_or(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    use kir::{CombatAct, CombatRule, Cond, CounterKind::PlusOnePlusOne, Ref, StaticEffect};
    let riot = i.keyword.keyword == "riot";
    let mut entry = enters_with(PlusOnePlusOne, Amount::fixed(1));
    if let StaticEffect::EntersWithCounters {
        keywords, instead, ..
    } = &mut entry.effect
    {
        *instead = true;
        keywords.extend(riot.then(|| KeywordAbility::Haste.into()));
    }
    let mut pieces = vec![Piece::Static(entry)];
    if !riot {
        let grown = Cond::Compare {
            left: Amount::CountersOn {
                object: Ref::Source,
                counter: Some(PlusOnePlusOne),
            },
            cmp: kir::Cmp::AtLeast,
            right: Amount::fixed(1),
        };
        pieces.push(Piece::Static(StaticAbility {
            functioning_zone: FunctioningZone::Battlefield,
            effect: StaticEffect::Rule {
                rule: kir::Rule::Combat {
                    affects: kir::Scope::Source.into(),
                    rules: vec![CombatRule::cant(CombatAct::Block)],
                },
                condition: Some(grown),
            },
        }));
    }
    Ok(pieces)
}

/// CR 702.82a, c: "As this object enters, you may sacrifice any number of
/// creatures. This permanent enters with N +1/+1 counters on it for each
/// creature sacrificed this way", or of permanents with its quality.
pub(super) fn devour(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let filter = match i.keyword.filter.as_deref() {
        None => Pred::creatures(),
        Some(filter) => Printed::cost().describe(filter, Thing::Permanent)?,
    };
    let cost = kir::Things::new(kir::Act::Sacrifice, filter, 1).number(CostN::Any);
    given_for_counters(i, cost)
}

/// CR 702.38a: "As this object enters, reveal any number of cards from your
/// hand that share a creature type with it. This permanent enters with N
/// +1/+1 counters on it for each card revealed this way."
pub(super) fn amplify(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let shares = Pred(vec![kir::Atom::SharesValue {
        characteristic: kir::SharedCharacteristic::CreatureType,
        set: kir::SetExpr::source(),
    }]);
    let cost = kir::Things::new(kir::Act::Reveal, shares, 1).number(CostN::Any);
    given_for_counters(i, cost)
}

fn given_for_counters(i: &Instance<'_>, cost: kir::Things) -> Result<Vec<Piece>, Failure> {
    Ok(vec![Piece::Static(StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: kir::StaticEffect::GiveToEnter {
            cost,
            optional: false,
            each: Some(kir::EntryCounter {
                counter: kir::CounterKind::PlusOnePlusOne,
                amount: Amount::fixed(i64::from(i.n()?)),
                only: None,
            }),
        },
    })])
}

/// CR 702.72a: "When this permanent enters, sacrifice it unless you exile
/// another [object] you control" and "When this permanent leaves the
/// battlefield, return the exiled card to the battlefield under its owner's
/// control", linked (CR 607.2k).
pub(super) fn champion(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    use kir::{Destination, Node, SetExpr, Verb};
    let filter = (i.keyword.filter.as_deref()).ok_or_else(|| i.refuse("filter"))?;
    let mut another = Printed::cost().describe(filter, Thing::Permanent)?;
    let you = PlayerExpr::you(Context::Triggered);
    another.0.extend([
        kir::Atom::ControlledBy {
            player: you.clone(),
        },
        kir::Atom::IsNot {
            object: kir::Ref::Source,
        },
    ]);
    let exile = Node::Choose {
        var: 0,
        chooser: kir::ChoiceBy::decision(you),
        domain: kir::ChoiceDomain::Objects {
            set: SetExpr::battlefield(another),
            minimum: Amount::fixed(0),
            maximum: Amount::fixed(1),
            together: None,
        },
        body: Box::new(Node::Do(Verb::Move {
            what: SetExpr::Pool {
                pool: kir::Ref::BoundVar { id: 0 },
            },
            to: Destination::exile(),
        })),
        keep: None,
    };
    let sacrifice = Node::If {
        condition: kir::Cond::Not {
            condition: Box::new(kir::Cond::Past {
                of: kir::Past::Step { id: 0 },
                is: kir::StepDecision::Accepted,
            }),
        },
        then: Box::new(Node::Do(kir::Verb::sacrifice_this())),
        otherwise: None,
    };
    let program = |nodes: Vec<Node>| {
        SpellProgram::instructions(SpellTiming::Instant)
            .with_instructions(nodes.into_iter().map(|node| kernel(node, i.block)))
    };
    let enters = program(vec![exile.keep(0), sacrifice]);
    let leaves = program(vec![Node::Do(Verb::ReturnFromLinkedExile)]);
    let left = EventPattern::LeavesBattlefield {
        object: Pred::source(),
        without_dying: false,
        to: None,
    };
    Ok(vec![
        Piece::Triggered(trigger_on(EventPattern::self_enters(), enters)),
        Piece::Triggered(trigger_on(left, leaves)),
    ])
}

/// CR 702.165a: "When this creature enters, put N +1/+1 counters on target
/// creature." What a card prints below it, that creature also gains
/// ([`Backup`]); a gained backup gives nothing (CR 702.165c).
pub(super) fn backup(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let creature = kir::TargetKind::permanent(Pred::creatures());
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program
        .targets
        .push(TargetSpec::new(0, "backup-creature", vec![creature]));
    let put = kir::Verb::put_counters(
        kir::SetExpr::target(0),
        kir::CounterKind::PlusOnePlusOne,
        Amount::fixed(i64::from(i.n()?)),
    );
    program
        .instructions
        .push(kernel(kir::Node::Do(put), i.block));
    Ok(vec![Piece::Triggered(trigger_on(
        EventPattern::self_enters(),
        program,
    ))])
}

/// CR 702.104b: the word of an opponent who pays tribute.
const PAID: &str = "Pay tribute";

/// CR 702.104a: "choose an opponent. That player may ...": what is chosen from.
pub(crate) fn tribute_choices() -> [kir::ChoiceDomain; 2] {
    let opponents = PlayerExpr::opponents_of(PlayerExpr::static_controller());
    [
        kir::ChoiceDomain::player(opponents),
        kir::ChoiceDomain::Words {
            words: vec![PAID.into(), "Don't pay tribute".into()],
        },
    ]
}

/// CR 702.104b: whether tribute was paid.
pub(crate) fn tribute_paid() -> Option<kir::Cond> {
    crate::operands::kept_word(PAID)
}

/// CR 702.104a: "As this creature enters, choose an opponent. That player may
/// put an additional N +1/+1 counters on it as it enters."
pub(super) fn tribute(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let [opponent, answer] = tribute_choices();
    let link = |domain: &kir::ChoiceDomain| {
        crate::operands::kept_link(domain).ok_or_else(|| i.refuse("link"))
    };
    let (named, word) = (link(&opponent)?, link(&answer)?);
    let chosen = kir::EntryChoice::yours(named, opponent);
    let answered = kir::EntryChoice {
        link: word,
        chooser: kir::ChoiceBy::decision(PlayerExpr::chosen(named)),
        domain: answer,
    };
    let amount = Amount::fixed(i64::from(i.n()?));
    let mut counters = enters_with(kir::CounterKind::PlusOnePlusOne, amount);
    if let kir::StaticEffect::EntersWithCounters { condition, .. } = &mut counters.effect {
        *condition = tribute_paid();
    }
    let choose = |choice| StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: kir::StaticEffect::ChooseOnEntry { choice },
    };
    Ok([choose(chosen), choose(answered), counters]
        .map(Piece::Static)
        .into())
}

/// CR 702.44a: a counter for each color of mana spent to cast this, +1/+1
/// counters on a creature and charge counters on anything else.
pub(super) fn sunburst(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let kind = if i.holder.creature {
        kir::CounterKind::PlusOnePlusOne
    } else {
        kir::CounterKind::Named {
            name: "charge".into(),
        }
    };
    let amount = kir::HistoryQuery::colors_spent().amount();
    Ok(vec![Piece::Static(enters_with(kind, amount))])
}

/// CR 702.155b, 715.3b: "As this Saga enters, choose a number between one and
/// this Saga's final chapter number" and "This Saga enters with the chosen
/// number of lore counters on it". [`final_chapter`] says the greatest number.
pub(super) fn read_ahead(_: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let link = crate::operands::next_link();
    let choice = kir::EntryChoice::yours(
        link,
        kir::ChoiceDomain::value(kir::ValueDomain::Number {
            minimum: 1,
            maximum: None,
        }),
    );
    let chosen = Amount::Var {
        of: Ref::linked(link),
    };
    Ok(vec![
        Piece::Static(StaticAbility {
            functioning_zone: FunctioningZone::Battlefield,
            effect: kir::StaticEffect::ChooseOnEntry { choice },
        }),
        Piece::Static(enters_with(kir::CounterKind::Lore, chosen)),
    ])
}

/// CR 702.155b, 715.2d: a Saga with read ahead asks for no number past its
/// final chapter's.
pub(in crate::compose) fn final_chapter(definition: &mut Definition) {
    if !definition.keywords.has(KeywordAbility::ReadAhead) {
        return;
    }
    let last = (definition.triggered.iter())
        .filter_map(|ability| ability.chapter)
        .max();
    for ability in &mut definition.static_abilities {
        if let kir::StaticEffect::ChooseOnEntry { choice } = &mut ability.effect
            && let kir::ChoiceDomain::Value {
                kind:
                    kir::ValueDomain::Number {
                        minimum: 1,
                        maximum: maximum @ None,
                    },
            } = &mut choice.domain
        {
            *maximum = last;
        }
    }
}

/// CR 702.63a: "Vanishing N" enters with N time counters and has the two
/// triggers of [`TriggeredAbility::vanishing`].
pub(super) fn vanishing(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let entry = enters_with(kir::CounterKind::Time, Amount::fixed(i64::from(i.n()?)));
    Ok(std::iter::once(Piece::Static(entry))
        .chain(TriggeredAbility::vanishing(i.block).map(Piece::Triggered))
        .collect())
}

/// CR 702.32a: "Fading N" enters with N fade counters and has the trigger of
/// [`TriggeredAbility::fading`].
pub(super) fn fading(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let kind = kir::CounterKind::Named {
        name: "fade".into(),
    };
    Ok(vec![
        Piece::Static(enters_with(kind, Amount::fixed(i64::from(i.n()?)))),
        Piece::Triggered(TriggeredAbility::fading(i.block)),
    ])
}

/// CR 702.89a.
pub(super) fn umbra_armor(_: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    Ok(vec![Piece::Static(StaticAbility::umbra_armor())])
}

/// CR 702.92a, 702.163a, 702.182a: each creates its own token and then
/// attaches this Equipment to a creature from that creation.
pub(super) fn token_equipment(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    use kir::{Node, Verb};

    let (colors, subtypes, size) = match i.keyword.keyword.as_str() {
        "living weapon" => (vec![Color::B], vec!["Phyrexian", "Germ"], 0),
        "for mirrodin!" => (vec![Color::R], vec!["Rebel"], 2),
        "job select" => (vec![], vec!["Hero"], 1),
        _ => return Err(i.refuse("source")),
    };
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
                attached: None,
            })
            .keep(0),
            crate::rules::attach_to_result(kir::Ref::Source, host, kir::SetExpr::kept(0)),
        ]),
        i.block,
    )];
    Ok(vec![Piece::Triggered(trigger_on(
        EventPattern::self_enters(),
        program,
    ))])
}

/// CR 702.124j: "Partner with [name]" also means "When this permanent
/// enters, target player may search their library for a card named [name],
/// reveal it, put it into their hand, then shuffle." The rule's text, not
/// the printed reminder. The search may find nothing (CR 701.23b).
pub(super) fn partner_with(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    use kir::{Node, Verb};

    let block = i.block;
    let name =
        (i.keyword.paired_with.clone()).ok_or_else(|| i.refuse("field:missing_parameter"))?;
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
                kir::Search::library(player.clone(), Pred(vec![Atom::Named { name }]))
                    .revealed()
                    .put([0, 1, 2], Destination::OwnerHand),
                Node::Do(Verb::shuffle(player)),
            ])),
        },
        block,
    )];
    Ok(vec![Piece::Triggered(trigger_on(
        EventPattern::self_enters(),
        program,
    ))])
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
        vec![kir::CopyChange::base(1.into(), 1.into())]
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
            kir::Amount::StatOf {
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
    let revealed = |var, except: Option<u32>| {
        SetExpr::shown(var, Pred::default())
            .without(except.map(|var| SetExpr::shown(var, Pred::default())))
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
                    together: None,
                },
                body: Box::new(Node::Seq(vec![
                    Node::Do(Verb::Move {
                        what: revealed(chosen, None),
                        to: kir::Destination::Exile {
                            counters: vec![],
                            face_down: true,
                        },
                    }),
                    Node::Do(Verb::Move {
                        what: revealed(looked, Some(chosen)),
                        to: kir::Destination::bottom_at_random(),
                    }),
                ])),
                keep: None,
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
        attached: None,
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

/// CR 702.110a-b: "When this creature enters, you may sacrifice a creature."
/// The creature exploits the one sacrificed as this resolves.
fn exploit(block: u32) -> TriggeredAbility {
    use kir::{Node, Verb};
    let sacrifice = Node::Perform {
        actor: 0,
        participant: kir::Ref::Source,
        action: kir::KeywordAction::Exploit,
        body: Box::new(Node::Do(Verb::Sacrifice {
            player: PlayerExpr::you(Context::Triggered),
            count: Some(Amount::fixed(1)),
            up_to: true,
            what: kir::SetExpr::battlefield(Pred::creatures()),
        })),
    };
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(kernel(sacrifice, block));
    trigger_on(EventPattern::self_enters(), program)
}

pub(super) fn entry_trigger(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    use kir::{Atom, Node, Pred, Ref, SetExpr, Verb};
    let block = i.block;
    let n = amount(i.keyword).unwrap_or(1);
    let made = |trigger| Ok(vec![Piece::Triggered(trigger)]);
    let beside;
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    let intervening;
    let pattern = match i.keyword.keyword.as_str() {
        "soulbond" => {
            return Ok([false, true]
                .into_iter()
                .map(|another| {
                    let (event, condition, choice) = Node::pair_entry(another);
                    let mut program = SpellProgram::instructions(SpellTiming::Instant);
                    program.instructions.push(kernel(choice, block));
                    Piece::Triggered(trigger_on_if(event, Some(condition), program))
                })
                .collect());
        }
        // CR 702.75a, 406.3, 607.2a: "When this permanent enters, look at the
        // top N cards of your library. Exile one of them face down and put
        // the rest on the bottom of your library in a random order." The
        // exile is linked to this permanent. "The player who controls the
        // permanent that exiled this card may look at this card in the
        // exile zone."
        "hideaway" => {
            let look = StaticAbility {
                functioning_zone: FunctioningZone::Battlefield,
                effect: kir::StaticEffect::Rule {
                    rule: kir::Rule::LinkedExileLook,
                    condition: None,
                },
            };
            return Ok(vec![
                Piece::Triggered(hideaway(n, block)),
                Piece::Static(look),
            ]);
        }
        // CR 702.156a, 107.3m, 603.4: "When this permanent enters, if X is
        // 5 or more, draw a card", X being the X of the spell that became
        // it. It also enters with X +1/+1 counters.
        "ravenous" => {
            beside = StaticAbility {
                functioning_zone: FunctioningZone::Battlefield,
                effect: kir::StaticEffect::EntersWithCounters {
                    affects: kir::Scope::Source,
                    kind: kir::CounterKind::PlusOnePlusOne,
                    amount: kir::Amount::announced_x(),
                    condition: None,
                    keywords: vec![],
                    instead: false,
                },
            };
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
        // It also enters with N +1/+1 counters.
        "graft" => {
            beside = enters_with(
                kir::CounterKind::PlusOnePlusOne,
                Amount::fixed(i64::from(n)),
            );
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
                        counter: kir::CounterPick::Named(kir::CounterKind::PlusOnePlusOne),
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
        "fabricate" => return made(fabricate(n, block)?),
        // CR 702.100a, 603.4: "Whenever a creature you control enters, if
        // that creature's power is greater than this creature's power and/or
        // that creature's toughness is greater than this creature's
        // toughness, put a +1/+1 counter on this creature." CR 702.100c: a
        // noncreature permanent is never exceeded, so the source must be a
        // creature at both checks.
        "evolve" => return made(evolve(block)),
        "exploit" => return made(exploit(block)),
        _ => return Err(i.refuse("source")),
    };
    Ok(vec![
        Piece::Triggered(trigger_on_if(pattern, intervening, program)),
        Piece::Static(beside),
    ])
}
