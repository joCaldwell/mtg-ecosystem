//! Builders and target-set helpers for [`SpellProgram`], delayed [`kir::Node`]s, and [`PermanentCompletion`].
use crate::kir::{Context, TargetKind};
use crate::{
    CardKind, CastKeyword, FunctioningZone, Instruction, KeywordAbility, PermanentCompletion,
    SpellProgram, SpellResolution, SpellTiming, TargetSpec, TriggeredAbility, kir,
};

impl SpellProgram {
    /// CR 601.2d: the group whose picks the announced division is among: the
    /// one whose shares are read.
    pub fn divided_group(&self) -> Option<&TargetSpec> {
        self.division.as_ref()?;
        let mut slot = None;
        for Instruction::Kernel { node, .. } in &self.instructions {
            kir::visit_verbs(node, &mut |verb| {
                slot = slot.or_else(|| verb.divided_slot())
            });
        }
        self.targets.get(slot? as usize)
    }
    /// CR 608.2: a spell that resolves by following its instructions, cast
    /// from and functioning on the stack, with no costs or targets yet.
    pub fn instructions(timing: SpellTiming) -> Self {
        Self {
            timing,
            resolution: SpellResolution::Instructions,
            functioning_zone: FunctioningZone::Stack,
            as_cast: vec![],
            division: None,
            targets: vec![],
            instructions: vec![],
        }
    }
    /// CR 302.1, 608.3: a permanent spell resolves onto the battlefield.
    pub fn permanent(timing: SpellTiming) -> Self {
        Self::instructions(timing).with_resolution(SpellResolution::Permanent)
    }
    /// CR 702.140a: this creature spell cast for its mutate cost, targeting a
    /// non-Human creature with the same owner as the spell.
    pub fn mutating(&self) -> Self {
        self.clone()
            .with_resolution(SpellResolution::Merge)
            .with_targets([TargetSpec::new(
                0,
                CastKeyword::Mutate.wire_name(),
                vec![TargetKind::permanent(kir::Pred(vec![
                    kir::Atom::Type {
                        kind: CardKind::Creature,
                    },
                    kir::Atom::isnt(kir::Atom::Subtype {
                        subtype: "Human".into(),
                    }),
                    kir::Atom::OwnedBy {
                        player: kir::PlayerExpr::OwnerOf {
                            object: kir::Ref::Source,
                        },
                    },
                ]))],
            )])
    }
    /// CR 702.103b: this permanent spell cast bestowed.
    pub fn bestowed(&self) -> Self {
        self.clone().with_targets([TargetSpec::enchant_creature()])
    }
    /// CR 702.113a-b: this spell cast for its awaken cost: one more target,
    /// a land you control, that gets `count` +1/+1 counters and becomes a
    /// 0/0 Elemental creature with haste that's still a land. The keyword
    /// line `block` prints it.
    pub fn awakened(&self, count: u32, block: u32) -> Self {
        let slot = self.targets.len() as u32;
        let land = kir::SetExpr::target(slot);
        let counters = kir::Verb::put_counters(
            land.clone(),
            kir::CounterKind::PlusOnePlusOne,
            kir::Amount::fixed(i64::from(count)),
        );
        let becomes = kir::Verb::continuous(
            land,
            kir::Until::Indefinite,
            vec![
                kir::Change::AddTypes {
                    kinds: vec![CardKind::Creature],
                },
                kir::Change::Subtypes {
                    op: kir::ChangeOp::Add,
                    family: kir::SubtypeFamily::Creature,
                    subtypes: kir::SubtypesValue::list(["Elemental"]),
                },
                kir::Change::AddKeywords {
                    keywords: vec![KeywordAbility::Haste.into()],
                },
                kir::Change::SetPowerToughness {
                    power: Some(kir::Amount::fixed(0)),
                    toughness: Some(kir::Amount::fixed(0)),
                },
            ],
        );
        self.clone()
            .with_targets([TargetSpec::new(
                slot,
                CastKeyword::Awaken.wire_name(),
                vec![TargetKind::permanent(kir::Pred::lands_you_control(
                    Context::Spell,
                ))],
            )])
            .with_instructions([
                Instruction::act(counters, block),
                Instruction::act(becomes, block),
            ])
    }
    /// Whether `changed` is this program [`Self::awakened`].
    pub fn awakens(&self, changed: &Self) -> bool {
        changed
            .instructions
            .get(self.instructions.len())
            .is_some_and(|Instruction::Kernel { node, source_block }| {
                let count = match node {
                    kir::Node::Do(verb) => verb.sole_counter_part(),
                    _ => None,
                };
                (count.and_then(|part| part.amount.as_fixed()?.to_u32())).is_some_and(|count| {
                    count > 0 && *changed == self.awakened(count, *source_block)
                })
            })
    }
    pub fn with_resolution(mut self, resolution: SpellResolution) -> Self {
        self.resolution = resolution;
        self
    }
    pub fn with_targets(mut self, targets: impl IntoIterator<Item = TargetSpec>) -> Self {
        self.targets.extend(targets);
        self
    }
    pub fn with_instructions(
        mut self,
        instructions: impl IntoIterator<Item = Instruction>,
    ) -> Self {
        self.instructions.extend(instructions);
        self
    }
}

impl kir::Node {
    /// CR 603.7: at the beginning of the next `step`, move the permanent
    /// `from` supplies.
    pub fn delayed_permanent_move(
        block: u32,
        step: crate::BeginningStep,
        from: kir::Past,
        to: kir::Destination,
    ) -> Self {
        let what = kir::SetExpr::kept(0);
        Self::delayed_act(
            block,
            (step, kir::PlayerExpr::EachPlayer),
            from,
            vec![kir::Node::Do(kir::Verb::Move { what, to })],
        )
    }

    /// CR 603.7: at the beginning of the next `step` of `active`, `body`,
    /// which reads what the trigger takes as entry 0.
    fn delayed_act(
        block: u32,
        (step, active): (crate::BeginningStep, kir::PlayerExpr),
        from: kir::Past,
        body: Vec<kir::Node>,
    ) -> Self {
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        (program.instructions).extend(body.into_iter().map(|node| Instruction::Kernel {
            source_block: block,
            node,
        }));
        kir::Node::Delayed {
            ability: Box::new(TriggeredAbility::created(
                kir::EventPattern::step(step, active),
                program,
            )),
            waits: kir::Waits::next(),
            take: vec![kir::Take {
                id: 0,
                from,
                is: kir::Pred::default(),
            }],
        }
    }

    /// CR 702.131a: ascend on an instant or sorcery, checked once.
    pub fn ascend() -> Self {
        let you = || kir::PlayerExpr::you(kir::Context::Spell);
        let set = kir::SetExpr::Matching {
            filter: kir::Pred(vec![kir::Atom::ControlledBy { player: you() }]),
            zone: kir::ZoneExpr::Battlefield,
        };
        Self::If {
            condition: kir::Cond::Compare {
                left: kir::Amount::Count { set },
                cmp: kir::Cmp::AtLeast,
                right: kir::Amount::fixed(10),
            },
            then: Box::new(kir::Node::Do(kir::Verb::Mark {
                on: kir::MarkHolder::Player(you()),
                name: kir::MarkName::CitysBlessing,
                change: kir::MarkChange::Give,
            })),
            otherwise: None,
        }
    }
    /// CR 702.88a: "At the beginning of your next upkeep, you may cast this
    /// card from exile without paying its mana cost." Printed and granted
    /// instances have exactly this same trigger (CR 702.88c).
    pub fn rebound() -> &'static Self {
        static TRIGGER: std::sync::LazyLock<kir::Node> = std::sync::LazyLock::new(|| {
            let you = kir::PlayerExpr::you(kir::Context::Triggered);
            let play = kir::Node::Do(kir::Verb::Play {
                permit: kir::Permit::cast_one(
                    kir::SetExpr::kept(0),
                    you.clone(),
                    kir::PlayPrice::free(),
                ),
            });
            let upkeep = (crate::BeginningStep::Upkeep, you);
            kir::Node::delayed_act(
                0,
                upkeep,
                kir::Past::Next {
                    of: kir::Next::Resolving,
                },
                vec![play],
            )
        });
        &TRIGGER
    }
}

impl PermanentCompletion {
    /// CR 702.109a: haste, and back to its owner's hand at the beginning of
    /// the next end step.
    pub fn dash(block: u32) -> Self {
        let to = kir::Destination::OwnerHand;
        let what = kir::SetExpr::kept(0);
        Self::until_end_step(
            block,
            true,
            vec![kir::Node::Do(kir::Verb::Move { what, to })],
        )
    }

    /// CR 702.152a: haste, and sacrificed at the beginning of the next end
    /// step.
    pub fn blitz(block: u32) -> Self {
        let sacrifice = kir::Verb::Sacrifice {
            player: kir::PlayerExpr::you(Context::Triggered),
            count: None,
            up_to: false,
            what: kir::SetExpr::kept(0),
        };
        Self::until_end_step(block, true, vec![kir::Node::Do(sacrifice)])
    }

    /// CR 702.185a: exiled at the beginning of the next end step, and warped
    /// from then on.
    pub fn warp(block: u32) -> Self {
        let exile = kir::Verb::Move {
            what: kir::SetExpr::kept(0),
            to: kir::Destination::exile(),
        };
        let warped = kir::Verb::MarkExiled {
            on: kir::SetExpr::Past {
                of: kir::Past::Step { id: 1 },
                reached: Some(kir::ZoneExpr::Exile),
                filter: kir::Pred::default(),
            },
            designation: crate::ExileDesignation::Warped,
        };
        let body = vec![kir::Node::Do(exile).keep(1), kir::Node::Do(warped)];
        Self::until_end_step(block, false, body)
    }

    /// What `body` does to the permanent at the beginning of the next end
    /// step.
    fn until_end_step(block: u32, grant_haste: bool, body: Vec<kir::Node>) -> Self {
        let end = (crate::BeginningStep::End, kir::PlayerExpr::EachPlayer);
        Self {
            grant_haste,
            attacking: false,
            delayed: Some(kir::Node::delayed_act(
                block,
                end,
                kir::Past::Next {
                    of: kir::Next::Resolving,
                },
                body,
            )),
        }
    }

    /// CR 702.190b: tapped and attacking.
    pub fn sneak() -> Self {
        Self {
            grant_haste: false,
            attacking: true,
            delayed: None,
        }
    }
}
