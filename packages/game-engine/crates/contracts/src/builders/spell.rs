//! Builders and target-set helpers for [`SpellProgram`], delayed [`kir::Node`]s, and [`PermanentCompletion`].
use crate::kir::Context;
use crate::{
    CardKind, CastKeyword, Chooser, EvaluationStage, FunctioningZone, Instruction, KeywordAbility,
    PermanentCompletion, PermanentFilter, SpellProgram, SpellResolution, SpellTiming,
    TargetAnnouncement, TargetDomain, TargetSpec, kir,
};

impl SpellProgram {
    pub fn has_optional_targets(&self) -> bool {
        self.targets
            .iter()
            .any(|target| target.announcement.optional)
    }

    /// CR 601.2c: every mandatory occurrence requires a pick, even after an optional one.
    pub fn minimum_target_count(&self) -> usize {
        self.targets
            .iter()
            .filter(|target| !target.announcement.optional)
            .count()
    }

    /// CR 115.3, 608.2b: one instruction acts on every announced
    /// target as one set ("destroy target A and up to one other target B").
    /// An unchosen or illegal optional slot leaves the set smaller; it does
    /// not skip the instruction. With a variable number of targets, a
    /// sequence's one step that reads them may be that action: the other
    /// steps read its result, which may be empty (CR 608.2c, 608.2h).
    pub fn whole_target_set(&self, node: &kir::Node) -> bool {
        let node = match node {
            kir::Node::Seq(steps) if self.variable_target_count.is_some() => {
                let Some(step) = kir::Node::sole_target_reader(steps) else {
                    return false;
                };
                step
            }
            node => node,
        };
        // CR 401.4, 701.24d: cards of your graveyard go to your library
        // together, which is still shuffled when none were chosen.
        let library = matches!(
            node.verb(),
            Some(kir::Verb::Move {
                to: kir::Destination::Library { .. },
                ..
            })
        );
        // CR 608.2f: creature cards returned from your graveyard to the
        // battlefield enter together.
        let reanimate = matches!(
            node.verb(),
            Some(kir::Verb::Move {
                to: kir::Destination::Battlefield { .. },
                ..
            })
        );
        // CR 608.2d, 608.2g: cards in any graveyard are cast one at a time,
        // or enter together once chosen among the targets.
        let graveyard = matches!(node, kir::Node::Choose { .. })
            || matches!(node.verb(), Some(kir::Verb::Play { .. }));
        // CR 115.4, 120.3: only damage acts on players and permanents alike.
        let damage = self.variable_target_count.is_some()
            && matches!(node.verb(), Some(kir::Verb::Damage { .. }));
        self.targets.iter().all(|target| {
            target.domain.is_battlefield_permanent()
                || library
                    && matches!(
                        target.domain,
                        TargetDomain::OwnGraveyardCard | TargetDomain::OwnGraveyardCreatureCard
                    )
                || reanimate && target.domain == TargetDomain::OwnGraveyardCreatureCard
                || graveyard && matches!(target.domain, TargetDomain::GraveyardCard { .. })
                || damage && target.domain == TargetDomain::AnyDamageTarget
        }) && node.batches_targets(self.targets.len())
    }

    /// The variable bound for a single simultaneous target occurrence.
    pub fn variable_target_count(&self) -> Option<&kir::VariableTargetCount> {
        self.variable_target_count.as_ref()
    }

    /// CR 601.2c: the player set of a per-player occurrence, one optional
    /// pick per member.
    pub fn per_player_targets(&self) -> Option<&kir::PlayerExpr> {
        match &self.variable_target_count {
            Some(kir::VariableTargetCount::PerPlayer { players }) => Some(players),
            _ => None,
        }
    }

    /// CR 601.2c, 115.6: the fewest and most objects the program announces
    /// for its targets, with `eligible` legal objects and the announced X.
    /// A counted or independent program announces its required slots and
    /// at most every slot; a variable occurrence reads
    /// [`kir::VariableTargetCount`]. `None` when an X it needs is
    /// unannounced; an X past `u32` saturates, a negative X reads zero
    /// (CR 107.1b). The one minimum every seat, copy and search reads.
    pub fn target_count_bounds(
        &self,
        eligible: u32,
        x: Option<&crate::Quantity>,
    ) -> Option<(u32, u32)> {
        let required = self.minimum_target_count() as u32;
        let x = x.map(|x| match x.to_u32() {
            Some(x) => x,
            None if x.is_negative() => 0,
            None => u32::MAX,
        });
        Some(match &self.variable_target_count {
            Some(kir::VariableTargetCount::Any) => (required, eligible),
            Some(kir::VariableTargetCount::X) if required == 0 => (0, x?.min(eligible)),
            Some(kir::VariableTargetCount::X) => (x?, x?),
            // Each pick is optional; one per player is checked per pick.
            Some(kir::VariableTargetCount::PerPlayer { .. }) => (0, eligible),
            // CR 601.2c: announcement caps the pick at the computed count
            // (core `target_decision`); afterwards any announced tuple of an
            // optional occurrence holds. An exact count is at least what no
            // payment announces; core reads the payments.
            Some(kir::VariableTargetCount::Computed { count }) => {
                let least = count.per_payment().map_or(0, |count| count.base);
                (if required == 0 { 0 } else { least }, eligible)
            }
            None => (required, self.targets.len() as u32),
        })
    }

    /// CR 115.3, 601.2c: the number of objects one printed counted target
    /// occurrence ("two target", "up to three target") announces. Its slots
    /// share one domain and filter; slot zero keeps the archive selection
    /// identity and slot `k` appends `/k`. No other compiler route mints a
    /// `/` identity, so the shape alone identifies the group. A group is one
    /// decision whose picks are distinct objects. Its required slots come
    /// first ("one or two target creatures": one required, one optional).
    pub fn target_group(&self) -> Option<usize> {
        let [first, rest @ ..] = self.targets.as_slice() else {
            return None;
        };
        (!rest.is_empty()
            && !first.selection_id.contains('/')
            && rest.iter().enumerate().all(|(index, spec)| {
                spec.selection_id == format!("{}/{}", first.selection_id, index + 1)
                    && spec.domain == first.domain
                    && spec.filter == first.filter
                    && spec.chooser == first.chooser
                    && spec.stage == first.stage
                    && spec.announcement.distinct_from == first.announcement.distinct_from
            })
            && self
                .targets
                .windows(2)
                .all(|pair| pair[0].announcement.optional <= pair[1].announcement.optional))
        .then_some(self.targets.len())
    }
    /// CR 608.2: a spell that resolves by following its instructions, cast
    /// from and functioning on the stack, with no costs or targets yet.
    pub fn instructions(timing: SpellTiming) -> Self {
        Self {
            timing,
            resolution: SpellResolution::Instructions,
            functioning_zone: FunctioningZone::Stack,
            variable_target_count: None,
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
            .with_targets([TargetSpec {
                slot: 0,
                mode: None,
                selection_id: CastKeyword::Mutate.wire_name().into(),
                chooser: Chooser::Controller,
                stage: EvaluationStage::Announcement,
                domain: TargetDomain::BattlefieldPermanent,
                announcement: TargetAnnouncement::default(),
                filter: Some(PermanentFilter {
                    types: vec![CardKind::Creature],
                    non_types: vec![],
                    non_colors: vec![],
                    opponent: false,
                    tapped: false,
                    power: None,
                    predicate: Some(kir::Pred(vec![
                        kir::Atom::NotSubtype {
                            subtype: "Human".into(),
                        },
                        kir::Atom::OwnedBy {
                            player: kir::PlayerExpr::OwnerOf {
                                object: kir::Ref::Source,
                            },
                        },
                    ])),
                }),
            }])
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
                    keywords: vec![KeywordAbility::Haste],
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
                TargetDomain::ControlledBattlefieldPermanent,
            )
            .with_filter(PermanentFilter::any().with_types([CardKind::Land]))])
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
    /// CR 603.7: register a movement of the permanent `from` supplies.
    pub fn delayed_permanent_move(
        block: u32,
        event: kir::DelayedEvent,
        from: kir::TakeFrom,
        to: kir::Destination,
    ) -> Self {
        let what = kir::SetExpr::kept(0);
        Self::delayed_act(
            block,
            event,
            from,
            vec![kir::Node::Do(kir::Verb::Move { what, to })],
        )
    }

    /// CR 603.7: `body`, which reads what the trigger takes as entry 0.
    fn delayed_act(
        block: u32,
        event: kir::DelayedEvent,
        from: kir::TakeFrom,
        body: Vec<kir::Node>,
    ) -> Self {
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        (program.instructions).extend(body.into_iter().map(|node| Instruction::Kernel {
            source_block: block,
            node,
        }));
        kir::Node::Delayed {
            event,
            take: vec![kir::Take { id: 0, from }],
            program: Box::new(program),
        }
    }

    /// CR 702.88a: "At the beginning of your next upkeep, you may cast this
    /// card from exile without paying its mana cost." The keyword line
    /// `block` prints it; the card it takes is the exiled one (CR 400.7).
    pub fn rebound(block: u32) -> Self {
        let mut body = SpellProgram::instructions(SpellTiming::Instant);
        body.instructions.push(Instruction::Kernel {
            source_block: block,
            node: kir::Node::Do(kir::Verb::Play {
                what: kir::SetExpr::kept(0),
                action: kir::PlayAction::Cast,
                spell: kir::Pred::default(),
                cost: kir::PlayCost::Free,
                any_number: false,
                graveyard_exile: false,
            }),
        });
        kir::Node::Delayed {
            event: kir::DelayedEvent::step(
                crate::BeginningStep::Upkeep,
                kir::PlayerExpr::you(kir::Context::Triggered),
                None,
            ),
            take: vec![kir::Take {
                id: 0,
                from: kir::TakeFrom::Became,
            }],
            program: Box::new(body),
        }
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
        let warped = kir::Verb::DesignateObjects {
            on: kir::SetExpr::Past {
                of: kir::Past::Kept { id: 1 },
                reached: Some(kir::ZoneExpr::Exile),
                filter: kir::Pred::default(),
            },
            designation: kir::ObjectDesignation::Exiled {
                designation: crate::ExileDesignation::Warped,
            },
        };
        let body = vec![kir::Node::Do(exile).keep(1), kir::Node::Do(warped)];
        Self::until_end_step(block, false, body)
    }

    /// What `body` does to the permanent at the beginning of the next end
    /// step.
    fn until_end_step(block: u32, grant_haste: bool, body: Vec<kir::Node>) -> Self {
        let end =
            kir::DelayedEvent::step(crate::BeginningStep::End, kir::PlayerExpr::EachPlayer, None);
        Self {
            grant_haste,
            attacking: false,
            delayed: Some(kir::Node::delayed_act(
                block,
                end,
                kir::TakeFrom::Became,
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
