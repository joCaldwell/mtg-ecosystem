//! Keyword-expanded triggered, static, activated, and continuous-change ability builders.
use crate::kir::Context;
use crate::{
    ActivatedAbility, ActivationCost, BeginningStep, CardKind, CastOptionKey, FunctioningZone,
    Instruction, KeywordAbility, ManaCost, PaidOptions, Quantity, SpellProgram, SpellTiming,
    StaticAbility, TriggerCondition, TriggeredAbility, kir,
};

impl TriggeredAbility {
    /// CR 702.21a: ward, whether printed, granted or part of face-down values.
    pub fn ward(payment: kir::ResolutionCost, block: u32) -> Self {
        use kir::{Node, PlayerExpr, Pred, Ref, TargetingKind, Verb};
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        program.instructions.push(Instruction::Kernel {
            source_block: block,
            node: Node::UnlessPays {
                payer: PlayerExpr::ControllerOf {
                    object: Ref::EventStackObject,
                },
                payment,
                times: None,
                node: Box::new(Node::Do(Verb::Counter {
                    what: Ref::EventStackObject,
                })),
            },
        });
        Self {
            chapter: None,
            modal: None,
            functioning_zone: FunctioningZone::Battlefield,
            condition: TriggerCondition::on(kir::EventPattern::BecomesTarget {
                object: Pred::source(),
                by: PlayerExpr::opponents(Context::Triggered),
                kind: TargetingKind::SpellOrAbility,
            }),
            program,
        }
    }

    /// CR 702.74a: "When this permanent enters, if its evoke cost was paid,
    /// its controller sacrifices it." The keyword line `block` prints it.
    pub fn evoke_sacrifice(block: u32, evoke: CastOptionKey) -> Self {
        let sacrifice = kir::Verb::Sacrifice {
            player: kir::PlayerExpr::ControllerOf {
                object: kir::Ref::Source,
            },
            count: Some(kir::Amount::fixed(1)),
            up_to: false,
            what: kir::SetExpr::source(),
        };
        Self::if_paid(block, kir::EventPattern::self_enters(), evoke, sacrifice)
    }

    /// CR 702.152a: "When this permanent is put into a graveyard from the
    /// battlefield, draw a card," which it has if its blitz cost was paid.
    pub fn blitz_draw(block: u32, blitz: CastOptionKey) -> Self {
        let draw = kir::Verb::Draw {
            player: kir::PlayerExpr::you(Context::Triggered),
            amount: kir::Amount::fixed(1),
        };
        Self::if_paid(block, kir::EventPattern::self_dies(), blitz, draw)
    }

    /// CR 603.4, 607.2i: `verb` when `pattern` happens to this permanent, if
    /// its option `paid` was.
    fn if_paid(
        block: u32,
        pattern: kir::EventPattern,
        paid: CastOptionKey,
        verb: kir::Verb,
    ) -> Self {
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        program.instructions.push(Instruction::Kernel {
            source_block: block,
            node: kir::Node::Do(verb),
        });
        Self {
            chapter: None,
            modal: None,
            functioning_zone: FunctioningZone::Battlefield,
            condition: TriggerCondition::Event {
                pattern,
                intervening_if: Some(was_paid(paid)),
                match_if: None,
                once_each_turn: false,
                action_once_each_turn: false,
                turn: None,
            },
            program,
        }
    }
}

/// "Sacrifice this permanent", of a triggered ability.
fn sacrifice_this() -> kir::Verb {
    kir::Verb::Sacrifice {
        player: kir::PlayerExpr::you(Context::Triggered),
        count: Some(kir::Amount::fixed(1)),
        up_to: false,
        what: kir::SetExpr::source(),
    }
}

/// How many `kind` counters this permanent has.
fn counters_on_this(kind: kir::CounterKind) -> kir::Amount {
    kir::Amount::CountersOn {
        object: kir::Ref::Source,
        counter: Some(kind),
    }
}

/// The permanent "has a time counter on it".
fn has_time_counter() -> kir::Cond {
    has_counter(kir::CounterKind::Time)
}

fn has_counter(kind: kir::CounterKind) -> kir::Cond {
    kir::Cond::Compare {
        left: counters_on_this(kind),
        cmp: kir::Cmp::AtLeast,
        right: kir::Amount::fixed(1),
    }
}

/// CR 607.2i: this permanent's option `paid` was paid.
fn was_paid(paid: CastOptionKey) -> kir::Cond {
    kir::HistoryQuery::paid_cost(PaidOptions::Own(vec![paid])).compare(kir::Cmp::AtLeast, 1.into())
}

/// CR 702.176a: "this permanent's impending cost was paid and it has a time
/// counter on it".
fn impending_counters(paid: CastOptionKey) -> kir::Cond {
    kir::Cond::All {
        conditions: vec![was_paid(paid), has_time_counter()],
    }
}

impl StaticAbility {
    /// CR 702.176a: "If you chose to pay this permanent's impending cost, it
    /// enters with N time counters on it," and "As long as this permanent's
    /// impending cost was paid and it has a time counter on it, it's not a
    /// creature."
    pub fn impending(count: u32, paid: CastOptionKey) -> [Self; 2] {
        [
            kir::StaticEffect::EntersWithCounters {
                affects: kir::Scope::Source,
                kind: kir::CounterKind::Time,
                amount: kir::Amount::fixed(i64::from(count)),
                condition: Some(was_paid(paid)),
                otherwise: None,
            },
            kir::StaticEffect::Continuous(kir::Lasting {
                hold: kir::Open {
                    scope: kir::Scope::Source,
                    condition: Some(impending_counters(paid)),
                },
                changes: vec![kir::Change::RemoveCardTypes {
                    kinds: vec![CardKind::Creature],
                }],
            }),
        ]
        .map(|effect| Self {
            functioning_zone: FunctioningZone::Battlefield,
            effect,
        })
    }
}

impl TriggeredAbility {
    /// CR 702.30a: "At the beginning of your upkeep, if this permanent came
    /// under your control since the beginning of your last upkeep, sacrifice
    /// it unless you pay [cost]." The keyword line `block` prints it.
    pub fn echo(block: u32, payment: kir::ResolutionCost) -> Self {
        let you = kir::PlayerExpr::you(Context::Triggered);
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        program.instructions.push(Instruction::Kernel {
            source_block: block,
            node: kir::Node::UnlessPays {
                payer: you,
                payment,
                times: None,
                node: Box::new(kir::Node::Do(sacrifice_this())),
            },
        });
        Self {
            chapter: None,
            modal: None,
            functioning_zone: FunctioningZone::Battlefield,
            condition: TriggerCondition::Event {
                pattern: kir::EventPattern::your_upkeep(),
                intervening_if: Some(kir::Cond::Compare {
                    left: kir::Amount::UpkeepsInControl {
                        object: kir::Ref::Source,
                        player: kir::PlayerExpr::you(Context::Triggered),
                    },
                    cmp: kir::Cmp::AtMost,
                    right: kir::Amount::fixed(1),
                }),
                match_if: None,
                once_each_turn: false,
                action_once_each_turn: false,
                turn: None,
            },
            program,
        }
    }

    /// CR 702.24a: "At the beginning of your upkeep, if this permanent is on
    /// the battlefield, put an age counter on this permanent. Then you may pay
    /// [cost] for each age counter on it. If you don't, sacrifice it."
    pub fn cumulative_upkeep(block: u32, payment: kir::ResolutionCost) -> Self {
        let age = kir::CounterKind::Named { name: "age".into() };
        let put =
            kir::Verb::put_counters(kir::SetExpr::source(), age.clone(), kir::Amount::fixed(1));
        let unless = kir::Node::UnlessPays {
            payer: kir::PlayerExpr::you(Context::Triggered),
            payment,
            times: Some(counters_on_this(age)),
            node: Box::new(kir::Node::Do(sacrifice_this())),
        };
        let program = SpellProgram::instructions(SpellTiming::Instant).with_instructions([
            Instruction::act(put, block),
            Instruction::Kernel {
                source_block: block,
                node: unless,
            },
        ]);
        Self::zone_trigger(
            FunctioningZone::Battlefield,
            kir::EventPattern::your_upkeep(),
            Some(kir::Cond::Exists {
                set: kir::SetExpr::source(),
            }),
            program,
        )
    }

    /// CR 702.32a: "At the beginning of your upkeep, remove a fade counter
    /// from this permanent. If you can't, sacrifice the permanent."
    pub fn fading(block: u32) -> Self {
        let fade = kir::CounterKind::Named {
            name: "fade".into(),
        };
        let node = kir::Node::If {
            condition: has_counter(fade.clone()),
            then: Box::new(kir::Node::Do(kir::Verb::RemoveCounters {
                from: kir::SetExpr::source(),
                counter: Some(fade),
                amount: Some(Quantity::from(1)),
            })),
            otherwise: Some(Box::new(kir::Node::Do(sacrifice_this()))),
        };
        let program = SpellProgram::instructions(SpellTiming::Instant).with_instructions([
            Instruction::Kernel {
                source_block: block,
                node,
            },
        ]);
        Self::zone_trigger(
            FunctioningZone::Battlefield,
            kir::EventPattern::your_upkeep(),
            None,
            program,
        )
    }

    /// CR 702.62a: "At the beginning of your upkeep, if this card is
    /// suspended, remove a time counter from it." It functions in exile;
    /// "your" is its owner's. The keyword line `block` prints it.
    pub fn suspend_upkeep(block: u32) -> Self {
        Self::upkeep_time_counter(
            FunctioningZone::Exile,
            kir::Cond::Satisfies {
                object: kir::Ref::Source,
                filter: kir::Pred::suspended(),
            },
            block,
        )
    }

    /// CR 702.176a: "At the beginning of your end step, if this permanent's
    /// impending cost was paid and it has a time counter on it, remove a time
    /// counter from it."
    pub fn impending(block: u32, paid: CastOptionKey) -> Self {
        Self::step_time_counter(
            FunctioningZone::Battlefield,
            crate::BeginningStep::End,
            impending_counters(paid),
            block,
        )
    }

    /// "At the beginning of your upkeep, if [condition], remove a time
    /// counter from it" (CR 702.62a, 702.63a).
    fn upkeep_time_counter(zone: FunctioningZone, condition: kir::Cond, block: u32) -> Self {
        Self::step_time_counter(zone, crate::BeginningStep::Upkeep, condition, block)
    }

    fn step_time_counter(
        zone: FunctioningZone,
        step: crate::BeginningStep,
        condition: kir::Cond,
        block: u32,
    ) -> Self {
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        program.instructions.push(Instruction::act(
            kir::Verb::RemoveCounters {
                from: kir::SetExpr::source(),
                counter: Some(kir::CounterKind::Time),
                amount: Some(Quantity::from(1)),
            },
            block,
        ));
        let pattern = kir::EventPattern::StepBegins {
            step,
            active: kir::PlayerExpr::you(Context::Triggered),
        };
        Self::zone_trigger(zone, pattern, Some(condition), program)
    }

    /// CR 702.63a: vanishing's two triggers, "At the beginning of your
    /// upkeep, if this permanent has a time counter on it, remove a time
    /// counter from it" and "When the last time counter is removed from this
    /// permanent, sacrifice it."
    pub fn vanishing(block: u32) -> [Self; 2] {
        let program = SpellProgram::instructions(SpellTiming::Instant)
            .with_instructions([Instruction::act(sacrifice_this(), block)]);
        [
            Self::upkeep_time_counter(FunctioningZone::Battlefield, has_time_counter(), block),
            Self::zone_trigger(
                FunctioningZone::Battlefield,
                kir::EventPattern::last_time_counter(),
                None,
                program,
            ),
        ]
    }

    /// CR 702.62a: "When the last time counter is removed from this card,
    /// if it's exiled, you may play it without paying its mana cost if able.
    /// ... If you cast a creature spell this way, it gains haste until you
    /// lose control of the spell or the permanent it becomes." The exiled source is absent once it leaves
    /// exile (CR 400.7). Haste goes to the spell it became (CR 400.7h) and
    /// follows it onto the battlefield (CR 400.7a).
    pub fn suspend_last_counter(block: u32) -> Self {
        let you = kir::PlayerExpr::you(Context::Triggered);
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        program.instructions.push(Instruction::Kernel {
            source_block: block,
            node: kir::Node::Do(kir::Verb::Play {
                what: kir::SetExpr::source(),
                action: kir::PlayAction::Play,
                spell: kir::Pred::default(),
                cost: kir::PlayCost::Free,
                any_number: false,
                graveyard_exile: false,
            })
            .keep(0),
        });
        program.instructions.push(Instruction::act(
            kir::Verb::continuous(
                kir::SetExpr::Past {
                    of: kir::Past::Kept { id: 0 },
                    reached: Some(kir::ZoneExpr::Stack),
                    filter: kir::Pred(vec![kir::Atom::Type {
                        kind: CardKind::Creature,
                    }]),
                },
                kir::Until::AsLongAs {
                    cond: kir::Cond::Satisfies {
                        object: kir::Ref::Recipient,
                        filter: kir::Pred(vec![kir::Atom::ControlledBy { player: you }]),
                    },
                },
                vec![kir::Change::AddKeywords {
                    keywords: vec![KeywordAbility::Haste.into()],
                }],
            ),
            block,
        ));
        Self::zone_trigger(
            FunctioningZone::Exile,
            kir::EventPattern::last_time_counter(),
            // CR 400.7, 603.4: the source incarnation exists only while
            // still in the zone in which the ability triggered.
            Some(kir::Cond::Exists {
                set: kir::SetExpr::source(),
            }),
            program,
        )
    }

    /// CR 702.35a: "When this card is exiled this way, its owner may cast
    /// it by paying [cost] rather than paying its mana cost. If that player
    /// doesn't, they put this card into their graveyard." `ability` indexes
    /// the discard replacement ([`StaticAbility::madness`]). The move finds
    /// only that exiled object: a card cast, or one that left exile, is a
    /// new object (CR 400.7).
    pub fn madness(ability: u32, mana: ManaCost, block: u32) -> Self {
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        program.instructions.push(Instruction::Kernel {
            source_block: block,
            node: kir::Node::Seq(vec![
                kir::Node::Do(kir::Verb::Play {
                    what: kir::SetExpr::source(),
                    action: kir::PlayAction::Cast,
                    spell: kir::Pred::default(),
                    cost: kir::PlayCost::Alternative { mana },
                    any_number: false,
                    graveyard_exile: false,
                }),
                kir::Node::Do(kir::Verb::Move {
                    what: kir::SetExpr::source(),
                    to: kir::Destination::OwnerGraveyard,
                }),
            ]),
        });
        Self::zone_trigger(
            FunctioningZone::Exile,
            kir::EventPattern::LinkedStaticApplied { ability },
            None,
            program,
        )
    }

    /// CR 702.94a: "When you reveal this card this way, you may cast it by
    /// paying [cost] rather than its mana cost." `ability` indexes the
    /// reveal static ([`StaticAbility::miracle`]); the card is cast only
    /// while it is still that hand object (CR 400.7).
    pub fn miracle(ability: u32, mana: ManaCost, block: u32) -> Self {
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        program.instructions.push(Instruction::Kernel {
            source_block: block,
            node: kir::Node::Do(kir::Verb::Play {
                what: kir::SetExpr::source(),
                action: kir::PlayAction::Cast,
                spell: kir::Pred::default(),
                cost: kir::PlayCost::Alternative { mana },
                any_number: false,
                graveyard_exile: false,
            }),
        });
        Self::zone_trigger(
            FunctioningZone::Hand,
            kir::EventPattern::LinkedStaticApplied { ability },
            None,
            program,
        )
    }

    fn zone_trigger(
        functioning_zone: FunctioningZone,
        pattern: kir::EventPattern,
        intervening_if: Option<kir::Cond>,
        program: SpellProgram,
    ) -> Self {
        Self {
            chapter: None,
            modal: None,
            functioning_zone,
            condition: TriggerCondition::Event {
                pattern,
                intervening_if,
                match_if: None,
                once_each_turn: false,
                action_once_each_turn: false,
                turn: None,
            },
            program,
        }
    }

    /// CR 702.25a: "Whenever this creature becomes blocked by a creature
    /// without flanking, the blocking creature gets -1/-1 until end of turn."
    pub fn flanking(block: u32) -> Self {
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        program.instructions.push(Instruction::Kernel {
            source_block: block,
            node: kir::Node::Do(kir::Verb::continuous(
                kir::SetExpr::One {
                    object: kir::Ref::EventObject {
                        role: kir::EventObjectRole::CombatCounterpart,
                    },
                },
                kir::Until::EndOfTurn,
                vec![kir::Change::PowerToughness {
                    power: kir::Amount::fixed(-1),
                    toughness: kir::Amount::fixed(-1),
                }],
            )),
        });
        Self {
            chapter: None,
            modal: None,
            functioning_zone: FunctioningZone::Battlefield,
            condition: TriggerCondition::on(kir::EventPattern::BlockingPair {
                subject: kir::BlockingSubject::Attacker,
                attacker: kir::Pred::source(),
                blocker: kir::Pred(vec![
                    kir::Atom::Type {
                        kind: CardKind::Creature,
                    },
                    kir::Atom::NotKeyword {
                        keyword: KeywordAbility::Flanking,
                    },
                ]),
            }),
            program,
        }
    }

    /// CR 702.147a, 508.3a, 603.7a-c: resolving the attack trigger
    /// schedules the sacrifice of that attacker at end of combat.
    pub fn decayed(block: u32) -> Self {
        let sacrifice = Instruction::act(
            kir::Verb::Sacrifice {
                player: kir::PlayerExpr::EachPlayer,
                count: None,
                up_to: false,
                what: kir::SetExpr::kept(0),
            },
            block,
        );
        let delayed = kir::Node::Delayed {
            event: kir::DelayedEvent::step(
                BeginningStep::EndOfCombat,
                kir::PlayerExpr::EachPlayer,
                None,
            ),
            take: vec![kir::Take {
                id: 0,
                from: kir::TakeFrom::Event {
                    role: kir::EventObjectRole::Attacked,
                },
            }],
            program: Box::new(
                SpellProgram::instructions(SpellTiming::Instant).with_instructions([sacrifice]),
            ),
        };
        Self {
            chapter: None,
            modal: None,
            functioning_zone: FunctioningZone::Battlefield,
            condition: TriggerCondition::on(kir::EventPattern::Attacks {
                attacker: kir::Pred::source(),
                defender: None,
            }),
            program: SpellProgram::instructions(SpellTiming::Instant).with_instructions([
                Instruction::Kernel {
                    source_block: block,
                    node: delayed,
                },
            ]),
        }
    }
}

impl kir::EventPattern {
    /// "When the last time counter is removed from this" (CR 702.62a, 702.63a).
    fn last_time_counter() -> Self {
        Self::CounterThreshold {
            object: kir::Pred::source(),
            counter: kir::CounterKind::Time,
            threshold: 1,
            increasing: false,
        }
    }
}

impl StaticAbility {
    /// CR 702.35a: "If you would discard this card, discard it, but exile it
    /// instead of putting it into your graveyard." It functions in hand.
    pub fn madness() -> Self {
        Self {
            functioning_zone: FunctioningZone::Hand,
            effect: kir::StaticEffect::Rule {
                rule: kir::StaticRule::Replacement {
                    replacement: kir::Replacement::each(
                        kir::ReplacedEvent::Move {
                            object: kir::Scope::Source,
                            from: None,
                            to: Some(kir::ZoneExpr::Graveyards),
                            cause: Some(kir::MoveCause::Discard { by: None }),
                        },
                        kir::EventChange::Destination {
                            to: kir::Destination::exile(),
                            reveal: false,
                        },
                    ),
                },
                condition: None,
            },
        }
    }

    /// CR 702.89a: "If enchanted permanent would be destroyed, instead
    /// remove all damage marked on it and destroy this Aura."
    pub fn umbra_armor() -> Self {
        Self::battlefield_replacement(kir::Replacement::umbra_armor())
    }

    /// CR 701.19b: "If this permanent would be destroyed, regenerate it."
    pub fn static_regeneration() -> Self {
        Self::battlefield_replacement(kir::Replacement::regeneration(kir::Scope::Source))
    }

    fn battlefield_replacement(replacement: kir::Replacement) -> Self {
        Self {
            functioning_zone: FunctioningZone::Battlefield,
            effect: kir::StaticEffect::Rule {
                rule: kir::StaticRule::Replacement { replacement },
                condition: None,
            },
        }
    }

    /// CR 702.94a: "You may reveal this card the first time you draw it."
    /// It functions in hand.
    pub fn miracle() -> Self {
        Self {
            functioning_zone: FunctioningZone::Hand,
            effect: kir::StaticEffect::Rule {
                rule: kir::StaticRule::RevealAsDrawn,
                condition: None,
            },
        }
    }
}

impl ActivatedAbility {
    /// CR 702.84a: "Unearth [cost]" means "[Cost]: Return this card from
    /// your graveyard to the battlefield. It gains haste. Exile it at the
    /// beginning of the next end step. If it would leave the battlefield,
    /// exile it instead of putting it anywhere else. Activate only as a
    /// sorcery." The keyword line `block` prints it.
    pub fn unearth(block: u32, cost: ActivationCost<kir::Amount>) -> Self {
        let delayed = kir::Node::delayed_permanent_move(
            block,
            kir::DelayedEvent::step(crate::BeginningStep::End, kir::PlayerExpr::EachPlayer, None),
            kir::TakeFrom::Past {
                of: kir::Past::Kept { id: 0 },
            },
            kir::Destination::exile(),
        );
        let returned = kir::Scope::one(kir::Ref::kept(0, kir::StepRole::Objects));
        let program = SpellProgram::instructions(SpellTiming::MainPhase).with_instructions([
            Instruction::Kernel {
                source_block: block,
                node: kir::Node::Do(kir::Verb::Move {
                    what: kir::SetExpr::source(),
                    to: kir::Destination::Battlefield {
                        controller: kir::PlayerExpr::you(Context::Activated),
                        tapped: false,
                        counters: vec![],
                        attacking: None,
                        face: kir::EntryFace::Front,
                    },
                })
                .keep(0),
            },
            Instruction::act(
                kir::Verb::continuous(
                    kir::SetExpr::Past {
                        of: kir::Past::Kept { id: 0 },
                        reached: Some(kir::ZoneExpr::Battlefield),
                        filter: kir::Pred::default(),
                    },
                    kir::Until::Indefinite,
                    vec![kir::Change::AddKeywords {
                        keywords: vec![KeywordAbility::Haste.into()],
                    }],
                ),
                block,
            ),
            Instruction::act(
                kir::Verb::InstallReplacement {
                    replacement: kir::Replacement::each(
                        kir::ReplacedEvent::Move {
                            object: returned,
                            from: Some(kir::ZoneExpr::Battlefield),
                            to: None,
                            cause: None,
                        },
                        kir::EventChange::Destination {
                            to: kir::Destination::exile(),
                            reveal: false,
                        },
                    ),
                    until: kir::Until::Indefinite,
                },
                block,
            ),
            Instruction::Kernel {
                source_block: block,
                node: delayed,
            },
        ]);
        Self {
            keyword: None,
            name: None,
            functioning_zone: FunctioningZone::Graveyard,
            x_mana: 0,
            spend_only: None,
            tap_generic: false,
            hybrid_mana: vec![],
            restriction: None,
            cost,
            program,
            modal: None,
            cost_changes: vec![],
        }
    }
}

impl kir::Node {
    /// CR 701.44a–c: `object` explores: reveal in place. With no land (even
    /// an empty library) it gets its counter before the optional graveyard
    /// move. `actor` binds its controller and `var` the revealed card.
    pub fn explore(actor: u32, var: u32, object: kir::Ref) -> Self {
        use kir::{
            Amount, Atom, Cond, Destination, InspectSource, InspectVisibility, Node, PlayerExpr,
            Pred, Ref, SetExpr, Verb,
        };
        let viewer = PlayerExpr::Is {
            who: Ref::BoundVar { id: actor },
        };
        let shown = |filter| SetExpr::Revealed {
            var,
            filter,
            except: None,
        };
        let land = shown(Pred(vec![Atom::Type {
            kind: CardKind::Land,
        }]));
        let other = shown(Pred::default());
        let body = Node::Inspect {
            var,
            viewer: viewer.clone(),
            visibility: InspectVisibility::Public,
            source: InspectSource::LibraryTop {
                player: viewer.clone(),
                count: Amount::fixed(1),
                until: None,
            },
            body: Box::new(Node::If {
                condition: Cond::Exists { set: land.clone() },
                then: Box::new(Node::Do(Verb::Move {
                    what: land,
                    to: Destination::OwnerHand,
                })),
                otherwise: Some(Box::new(Node::Seq(vec![
                    Node::Do(Verb::put_counters(
                        SetExpr::One { object },
                        kir::CounterKind::PlusOnePlusOne,
                        Amount::fixed(1),
                    )),
                    Node::Optional {
                        chooser: viewer,
                        up_to: false,
                        node: Box::new(Node::Do(Verb::Move {
                            what: other,
                            to: Destination::OwnerGraveyard,
                        })),
                    },
                ]))),
            }),
        };
        Node::Perform {
            actor,
            participant: object,
            action: kir::KeywordAction::Explore,
            body: Box::new(body),
        }
    }
}
