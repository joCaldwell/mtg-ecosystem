//! "Gets an emblem with ..." (CR 114.1-114.4).
use super::*;
use crate::rules::statics::QuotedAbility;
use mtg_contracts::FunctioningZone;

/// CR 114.1, 114.4: the denoted player gets an emblem whose abilities are
/// the quoted ones, functioning from the command zone. Each ability is a
/// quoted triggered or static ability, lowered at the block's site
/// (`compose::resolving_quoted`); any other ability is refused by name.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    step_ast: &ast::EffectGetEmblem,
) -> Result<Instruction, Failure> {
    let player = pilot_player(cx, &step_ast.who)?;
    let (mut triggered, mut statics) = (vec![], vec![]);
    for ability in &step_ast.abilities {
        let ast::GainedAbility::Quoted(quote) = ability else {
            return Err(step("get-emblem", "ability:unquoted"));
        };
        match crate::compose::resolving_quoted(&quote.ability)? {
            QuotedAbility::Triggered(mut a) => {
                a.functioning_zone = FunctioningZone::Command;
                triggered.push(a);
            }
            // CR 604.3a: only the effect creating a token grants it a
            // characteristic-defining ability.
            QuotedAbility::Static(lowered) => {
                for mut a in lowered {
                    if matches!(a.effect, kir::StaticEffect::DefinePowerToughness { .. }) {
                        return Err(step("get-emblem", "ability:characteristic-pt"));
                    }
                    a.functioning_zone = FunctioningZone::Command;
                    statics.push(a);
                }
            }
            QuotedAbility::Activated(_) | QuotedAbility::Mana(_) => {
                return Err(step("get-emblem", "ability:activated"));
            }
        }
    }
    Ok(cx.act(Verb::CreateEmblem {
        printed: None,
        player,
        triggered,
        statics,
    }))
}

/// CR 701.54a-e: a named grant precedes the mandatory choice. Completing the
/// action remains outside the choice, even when there are no legal objects.
pub(super) fn tempt(cx: &StepCx<'_>) -> Instruction {
    use kir::{ChoiceBy, ChoiceDomain, Node, ObjectDesignation};
    let acting = cx.vars.bind();
    let chosen = cx.vars.bind();
    let var = chosen.id();
    let you = PlayerExpr::you(cx.context);
    let mut filter = Pred::creatures();
    filter.0.push(Atom::ControlledBy {
        player: you.clone(),
    });
    let choose = Node::Choose {
        var,
        chooser: ChoiceBy::decision(you.clone()),
        domain: ChoiceDomain::Objects {
            set: SetExpr::battlefield(filter),
            minimum: Amount::fixed(1),
            maximum: Amount::fixed(1),
        },
        body: Box::new(Node::Do(Verb::DesignateObjects {
            on: SetExpr::Pool {
                pool: Ref::BoundVar { id: var },
            },
            designation: ObjectDesignation::RingBearer,
        })),
    };
    Instruction::Kernel {
        source_block: cx.source_block,
        node: Node::Seq(vec![
            Node::Do(ring(you, cx.source_block)),
            Node::Perform {
                actor: acting.id(),
                participant: Ref::controller(cx.context),
                action: kir::KeywordAction::Tempt,
                body: Box::new(choose),
            },
        ]),
    }
}

/// CR 701.54c supplies both the instructions and the public text of this
/// command-zone grant. Gates are read once at occurrence, never on resolution.
fn ring(player: PlayerExpr, block: u32) -> Verb {
    use kir::*;
    use mtg_contracts::{
        SpellResolution, SpellTiming, StaticAbility, TriggerCondition, TriggeredAbility,
    };
    let you = PlayerExpr::you(Context::Triggered);
    let bearer = |player| {
        Pred(vec![
            Atom::ControlledBy { player },
            Atom::Designated {
                designation: ObjectDesignation::RingBearer,
            },
        ])
    };
    let affects = Scope::Matching {
        filter: bearer(PlayerExpr::static_controller()),
        zone: ZoneExpr::Battlefield,
        member: None,
    };
    let command = |effect| StaticAbility {
        functioning_zone: FunctioningZone::Command,
        effect,
    };
    let statics = vec![
        command(StaticEffect::Continuous {
            affects: affects.clone(),
            condition: None,
            changes: vec![Change::AddSupertype {
                supertype: Supertype::Legendary,
            }],
        }),
        command(StaticEffect::Rule {
            condition: None,
            rule: StaticRule::Block {
                affects,
                restriction: BlockRestriction::Blockers {
                    only: true,
                    filter: Pred(vec![Atom::Power {
                        cmp: Cmp::AtMost,
                        value: Amount::SignedStatOf {
                            object: Ref::Recipient,
                            stat: Stat::Power,
                        },
                    }]),
                },
            },
        }),
    ];
    let program = |nodes: Vec<Node>| SpellProgram {
        optional_additional_costs: vec![],
        additional_costs: vec![],
        timing: SpellTiming::Instant,
        resolution: SpellResolution::Instructions,
        functioning_zone: FunctioningZone::Stack,
        variable_target_count: None,
        division: None,
        targets: vec![],
        instructions: nodes
            .into_iter()
            .map(|node| Instruction::Kernel {
                node,
                source_block: block,
            })
            .collect(),
    };
    let trigger = |n: i64, pattern, nodes| TriggeredAbility {
        chapter: None,
        modal: None,
        functioning_zone: FunctioningZone::Command,
        condition: TriggerCondition::Event {
            pattern,
            intervening_if: None,
            match_if: Some(HistoryQuery::temptations().compare(Cmp::AtLeast, Quantity::from(n))),
            once_each_turn: false,
            action_once_each_turn: false,
            your_turn: false,
        },
        program: program(nodes),
    };
    let triggered = vec![
        trigger(
            2,
            EventPattern::Attacks {
                attacker: bearer(you.clone()),
                defender: None,
            },
            vec![
                Node::Do(Verb::Draw {
                    player: you.clone(),
                    amount: Amount::fixed(1),
                }),
                Node::Do(Verb::Discard {
                    player: you.clone(),
                    amount: Some(Amount::fixed(1)),
                    random: false,
                    what: None,
                }),
            ],
        ),
        trigger(
            3,
            EventPattern::BlockingPair {
                subject: BlockingSubject::Attacker,
                attacker: bearer(you.clone()),
                blocker: Pred::creatures(),
            },
            vec![Node::Delayed {
                event: DelayedEvent::step(
                    BeginningStep::EndOfCombat,
                    PlayerExpr::EachPlayer,
                    false,
                ),
                capture_from: None,
                capture_event_object: Some(EventObjectRole::CombatCounterpart),
                capture_target: None,
                program: Box::new(program(vec![Node::Do(Verb::Sacrifice {
                    player: PlayerExpr::EachPlayer,
                    count: None,
                    what: SetExpr::Captured {},
                })])),
            }],
        ),
        trigger(
            4,
            EventPattern::DealsDamage {
                source: bearer(you),
                combat: true,
                recipient: Some(PlayerExpr::EachPlayer),
                permanent_recipient: None,
            },
            vec![Node::Do(Verb::LoseLife {
                player: PlayerExpr::opponents(Context::Triggered),
                amount: Amount::fixed(3),
            })],
        ),
    ];
    Verb::CreateEmblem { player, statics, triggered, printed:Some(Box::new(EmblemText {
        name:"The Ring".into(),
        continuous:"Your Ring-bearer is legendary and can’t be blocked by creatures with greater power.".into(),
        triggered:vec![
            "Whenever your Ring-bearer attacks, draw a card, then discard a card.".into(),
            "Whenever your Ring-bearer becomes blocked by a creature, the blocking creature’s controller sacrifices it at end of combat.".into(),
            "Whenever your Ring-bearer deals combat damage to a player, each opponent loses 3 life.".into(),
        ],
    }))}
}
