//! CR 701.54c: the emblem The Ring. The rules make it, not a card, so its
//! abilities and text are here. Each trigger's count is read as its event
//! happens, never on resolution.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{
    Amount, Atom, BlockingSubject, Change, Cmp, CombatAct, CombatOther, CombatRule, CombatSays,
    Context, EventObjectRole, EventPattern, HistoryQuery, Lasting, Node, ObjectDesignation, Open,
    Past, PlayerExpr, Pred, Ref, Scope, SetExpr, Stat, StaticEffect, StaticRule, Supertype, Take,
    Verb, Waits, ZoneExpr,
};
use mtg_contracts::{BeginningStep, StaticAbility, TriggerCondition, TriggeredAbility};
use std::sync::LazyLock;

pub(super) const NAME: &str = "The Ring";
pub(super) const CONTINUOUS: &str =
    "Your Ring-bearer is legendary and can’t be blocked by creatures with greater power.";
/// The line of each triggered ability, in ability order.
pub(super) const TRIGGERED: [&str; 3] = [
    "Whenever your Ring-bearer attacks, draw a card, then discard a card.",
    "Whenever your Ring-bearer becomes blocked by a creature, the blocking creature’s controller sacrifices it at end of combat.",
    "Whenever your Ring-bearer deals combat damage to a player, each opponent loses 3 life.",
];

pub(super) fn abilities() -> (&'static [TriggeredAbility], &'static [StaticAbility]) {
    static ABILITIES: LazyLock<(Vec<TriggeredAbility>, Vec<StaticAbility>)> = LazyLock::new(build);
    (&ABILITIES.0, &ABILITIES.1)
}

fn build() -> (Vec<TriggeredAbility>, Vec<StaticAbility>) {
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
        command(StaticEffect::Continuous(Lasting {
            hold: Open {
                scope: affects.clone(),
                condition: None,
            },
            changes: vec![Change::AddSupertype {
                supertype: Supertype::Legendary,
            }],
        })),
        command(StaticEffect::Rule {
            condition: None,
            rule: StaticRule::Combat {
                affects,
                rules: vec![CombatRule::Declare {
                    act: CombatAct::BeBlocked,
                    other: CombatOther::Creatures {
                        filter: Pred(vec![Atom::Power {
                            cmp: Cmp::AtMost,
                            value: Amount::StatOf {
                                object: Ref::Recipient,
                                stat: Stat::Power,
                            },
                            base: false,
                        }]),
                        except: true,
                    },
                    says: CombatSays::Cant,
                }],
            },
        }),
    ];
    let program = |nodes: Vec<Node>| SpellProgram {
        timing: SpellTiming::Instant,
        resolution: SpellResolution::Instructions,
        functioning_zone: FunctioningZone::Stack,
        division: None,
        targets: vec![],
        instructions: nodes
            .into_iter()
            .map(|node| Instruction::Kernel {
                node,
                source_block: 0,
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
            turn: None,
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
                    up_to: false,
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
                ability: Box::new(TriggeredAbility::created(
                    EventPattern::StepBegins {
                        step: BeginningStep::EndOfCombat,
                        active: PlayerExpr::EachPlayer,
                    },
                    program(vec![Node::Do(Verb::Sacrifice {
                        player: PlayerExpr::EachPlayer,
                        count: None,
                        up_to: false,
                        what: SetExpr::kept(0),
                    })]),
                )),
                waits: Waits::next(),
                take: vec![Take {
                    id: 0,
                    from: Past::Event {
                        role: EventObjectRole::CombatCounterpart,
                    },
                    is: Pred::default(),
                }],
            }],
        ),
        trigger(
            4,
            EventPattern::DealsDamage {
                source: bearer(you),
                dealer: mtg_contracts::kir::DamageDealer::Permanent,
                kind: mtg_contracts::kir::DamageKindFilter::Combat,
                recipient: Some(PlayerExpr::EachPlayer),
                permanent_recipient: None,
            },
            vec![Node::Do(Verb::LoseLife {
                player: PlayerExpr::opponents(Context::Triggered),
                amount: Amount::fixed(3),
            })],
        ),
    ];
    (triggered, statics)
}
