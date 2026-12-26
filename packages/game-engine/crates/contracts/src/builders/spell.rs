//! Builders and target-set helpers for [`SpellProgram`], delayed [`kir::Node`]s, and [`PermanentCompletion`].
use crate::kir::{Context, TargetKind};
use crate::{
    CardKind, CastKeyword, FunctioningZone, Instruction, KeywordAbility, PermanentCompletion,
    SpellProgram, SpellResolution, SpellTiming, TargetRoute, TargetSpec, TriggeredAbility, kir,
};

impl SpellProgram {
    /// CR 115.3, 608.2b: one instruction acts on every pick of the target
    /// groups it names as one set ("destroy target A and up to one other
    /// target B"). An unchosen or illegal pick leaves the set smaller; it
    /// does not skip the instruction. A sequence's one step that reads
    /// targets may be that action: the other steps read its result, which
    /// may be empty (CR 608.2c, 608.2h).
    pub fn whole_target_set(&self, node: &kir::Node) -> bool {
        let node = match node.unnamed() {
            kir::Node::Seq(steps) => match kir::Node::sole_target_reader(steps) {
                Some(step) => step,
                None => return false,
            },
            _ => node,
        };
        let shuffler = Self::target_shuffler(node);
        kir::target_slots(node).iter().all(|&slot| {
            self.targets.get(slot as usize).is_some_and(|target| {
                shuffler == Some(slot)
                    || target.permanent().is_some()
                    || target.route() == Some(TargetRoute::Object)
                    // CR 115.4, 120.3: only damage acts on players and
                    // permanents alike.
                    || target.route() == Some(TargetRoute::Entity)
                        && matches!(node.verb(), Some(kir::Verb::Damage { .. }))
            })
        }) && node.batches_targets()
    }

    /// CR 701.24c: the target player a move tells to shuffle cards in.
    fn target_shuffler(node: &kir::Node) -> Option<u32> {
        match node.verb()? {
            kir::Verb::Move { to, .. } => to.shuffles()?.target_slot(),
            _ => None,
        }
    }

    /// CR 608.2b: an instruction that needs a pick which was not chosen, or
    /// is now an illegal target, does nothing. Any other still executes, and
    /// its own actions on that pick do nothing. A player who is an illegal
    /// target performs no action, so shuffles no card in.
    pub fn skips_without(&self, node: &kir::Node, target: kir::TargetUse) -> bool {
        Self::target_shuffler(node) == Some(target.slot)
            || !self.whole_target_set(node)
                && !node.acts_without_target(target)
                && kir::requires_target(node, target)
    }

    /// CR 608.2b-c: whether an instruction does exactly its other work when
    /// this pick is absent, by [`Self::skips_without`] or because each
    /// action that reads the pick acts on it alone.
    pub fn survives_without(&self, node: &kir::Node, target: kir::TargetUse) -> bool {
        if !kir::target_uses(node).contains(&target)
            || self.whole_target_set(node)
            || node.acts_without_target(target)
            || kir::requires_target(node, target)
        {
            return true;
        }
        let survives = |node: &kir::Node| self.survives_without(node, target);
        match node.unnamed() {
            kir::Node::Seq(steps) => steps.iter().all(survives),
            // CR 608.2h: a condition on an absent target doesn't hold, and
            // its opposite doesn't either.
            kir::Node::If {
                condition,
                then,
                otherwise,
            } => {
                let free = kir::target_free_condition(condition);
                let nothing = |node: &kir::Node| kir::requires_target(node, target);
                let neither = otherwise.as_deref().is_none_or(nothing);
                (free || neither && condition.fails_without(target))
                    && survives(then)
                    && otherwise.as_deref().is_none_or(survives)
            }
            kir::Node::Optional { node, .. } => survives(node),
            // CR 608.2d: an option is chosen only when it is possible.
            kir::Node::Choose {
                chooser,
                domain:
                    kir::ChoiceDomain::Instructions {
                        options,
                        may_be_impossible: false,
                    },
                ..
            } => {
                let needs = |option| kir::requires_target(option, target);
                let you = chooser.decider().is_some_and(kir::PlayerExpr::is_you);
                options.iter().all(needs)
                    || you
                        && options
                            .iter()
                            .all(|option| needs(option) || survives(option))
            }
            // CR 608.2d: the same choice is made, unless it reads the target.
            kir::Node::Choose {
                domain: kir::ChoiceDomain::Objects { .. },
                body,
                ..
            } => !kir::target_uses(&node.bare()).contains(&target) && survives(body),
            // CR 118.12: the target only says who pays: with it gone, no one.
            kir::Node::Pay(pay) => {
                let others = kir::Pay {
                    who: kir::PlayerExpr::you(kir::Context::Spell),
                    ..pay.clone()
                };
                !kir::target_uses(&kir::Node::Pay(others)).contains(&target)
            }
            // CR 608.2f: the members that are there act.
            kir::Node::ForEach { over, body, .. } => {
                let group = matches!(
                    over,
                    kir::Domain::Objects {
                        set: kir::SetExpr::Targets { .. },
                    }
                );
                (group || !kir::target_uses(&node.bare()).contains(&target)) && survives(body)
            }
            _ => false,
        }
    }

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
                kir::EventPattern::StepBegins { step, active },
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
