//! Constructors for the IR structs that lowerers assemble most often.
//!
//! A struct literal names every field, so adding a field to `PermanentFilter`,
//! `TargetSpec` or `SpellProgram` touches every literal. These constructors
//! start from the value that imposes nothing beyond what the caller names; a
//! new field gets its neutral value here once. They are plain field setters:
//! serde shape, validation and runtime meaning stay with the types in `lib.rs`.
use super::*;

impl PermanentFilter {
    /// CR 115.1, 601.2c: no restriction; an empty type set means any permanent.
    pub fn any() -> Self {
        Self {
            types: vec![],
            non_types: vec![],
            non_colors: vec![],
            opponent: false,
            tapped: false,
            power: None,
            predicate: None,
        }
    }
    /// Adds alternative card types; a permanent of any listed type passes.
    pub fn with_types(mut self, types: impl IntoIterator<Item = CardKind>) -> Self {
        self.types.extend(types);
        self
    }
    /// Adds excluded card types ("nonland", "noncreature").
    pub fn with_non_types(mut self, non_types: impl IntoIterator<Item = CardKind>) -> Self {
        self.non_types.extend(non_types);
        self
    }
    /// Adds excluded colors ("nonblack").
    pub fn with_non_colors(mut self, non_colors: impl IntoIterator<Item = Color>) -> Self {
        self.non_colors.extend(non_colors);
        self
    }
    /// Requires an opponent to control the permanent.
    pub fn opponent(mut self) -> Self {
        self.opponent = true;
        self
    }
    /// Requires the current battlefield incarnation to be tapped (CR 110.5).
    pub fn tapped(mut self) -> Self {
        self.tapped = true;
        self
    }
    /// Requires derived creature power to satisfy `power` (CR 208.1, 608.2b).
    pub fn with_power(mut self, power: CreaturePowerFilter) -> Self {
        self.power = Some(power);
        self
    }
}

impl TargetSpec {
    /// The target filter's power, toughness and mana value bounds that
    /// are measured when the target is chosen and rechecked.
    pub fn computed_bounds(&self) -> impl Iterator<Item = &kir::Amount> {
        self.filter
            .iter()
            .filter_map(|filter| filter.predicate.as_ref())
            .flat_map(kir::Pred::computed_bounds)
    }

    pub(crate) fn has_announced_x_bound(&self) -> bool {
        self.computed_bounds().any(kir::bound_reads_announced_x)
    }

    /// CR 601.2b-c: how a graveyard target's mana value compares with X,
    /// when it needs an X of at least that mana value. Its cards supply a
    /// minimum for choosing X before announcing targets.
    pub fn announced_x_mana_value(&self) -> Option<kir::Cmp> {
        let graveyard = matches!(
            self.domain,
            TargetDomain::OwnGraveyardCard
                | TargetDomain::OwnGraveyardCreatureCard
                | TargetDomain::GraveyardCard { .. }
        );
        let predicate = self.filter.as_ref().filter(|_| graveyard)?;
        predicate
            .predicate
            .iter()
            .flat_map(|p| &p.0)
            .find_map(|atom| match atom {
                kir::Atom::ManaValue { cmp, value }
                    if *cmp != kir::Cmp::AtLeast && value.is_announced_x() =>
                {
                    Some(*cmp)
                }
                _ => None,
            })
    }

    /// CR 601.2c, 115.1: the controller announces one target for `slot` as the
    /// spell or ability is put on the stack, with no filter beyond `domain`.
    pub fn new(slot: u32, selection_id: impl Into<String>, domain: TargetDomain) -> Self {
        Self {
            slot,
            mode: None,
            selection_id: selection_id.into(),
            chooser: Chooser::Controller,
            stage: EvaluationStage::Announcement,
            domain,
            announcement: crate::TargetAnnouncement::default(),
            filter: None,
        }
    }
    pub fn with_chooser(mut self, chooser: Chooser) -> Self {
        self.chooser = chooser;
        self
    }
    pub fn with_stage(mut self, stage: EvaluationStage) -> Self {
        self.stage = stage;
        self
    }
    pub fn with_filter(mut self, filter: PermanentFilter) -> Self {
        self.filter = Some(filter);
        self
    }
}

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
        // CR 701.24d: a shuffle of cards in your graveyard still
        // names your library when no cards were chosen.
        let shuffle = matches!(
            node.verb(),
            Some(kir::Verb::Move {
                to: kir::Destination::OwnerLibraryShuffled,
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
                || shuffle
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

impl crate::PermanentCompletion {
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

/// The permanent "has a time counter on it".
fn has_time_counter() -> kir::Cond {
    kir::Cond::Compare {
        left: kir::Amount::CountersOn {
            object: kir::Ref::Source,
            counter: Some(kir::CounterKind::Time),
        },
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
    pub fn echo(block: u32, cost: ManaCost) -> Self {
        let you = kir::PlayerExpr::you(Context::Triggered);
        let payment = kir::ResolutionCost::mana(cost);
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        program.instructions.push(Instruction::Kernel {
            source_block: block,
            node: kir::Node::UnlessPays {
                payer: you.clone(),
                payment,
                node: Box::new(kir::Node::Do(kir::Verb::Sacrifice {
                    player: you,
                    count: Some(kir::Amount::fixed(1)),
                    up_to: false,
                    what: kir::SetExpr::source(),
                })),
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
        let program =
            SpellProgram::instructions(SpellTiming::Instant).with_instructions([Instruction::act(
                kir::Verb::Sacrifice {
                    player: kir::PlayerExpr::you(Context::Triggered),
                    count: Some(kir::Amount::fixed(1)),
                    up_to: false,
                    what: kir::SetExpr::source(),
                },
                block,
            )]);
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
                    keywords: vec![KeywordAbility::Haste],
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
                        keywords: vec![KeywordAbility::Haste],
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
            tap_generic: false,
            hybrid_mana: vec![],
            restriction: None,
            cost,
            program,
            modal: None,
            cost_changes: vec![],
        }
    }

    /// CR 113.6m, 400.7: a graveyard or hand ability whose
    /// effect moves this card out of that zone, optionally ("you may"), and
    /// reads nothing of it afterward but the object it became, in lasting
    /// effects and a delayed exile (CR 702.84a's unearth). From a graveyard, its cost may also be
    /// energy, or permanents its owner chooses beside any mana (CR 601.2h).
    /// The card stays in its zone until the ability resolves.
    pub fn moves_own_zone_card(&self) -> bool {
        matches!(
            self.functioning_zone,
            FunctioningZone::Graveyard | FunctioningZone::Hand
        ) && (self.cost.mana_only().is_some()
            || self.functioning_zone == FunctioningZone::Graveyard
                && (self.cost.0.len() == 1 && self.cost.energy().is_some()
                    || self.cost.takes_chosen_permanents()))
            && self.modal.is_none()
            && self.program.targets.is_empty()
            && match self.program.instructions.as_slice() {
                [Instruction::Kernel { node, .. }] => moves_own_card(node),
                [
                    range @ ..,
                    Instruction::Kernel {
                        node: kir::Node::Delayed { take, .. },
                        ..
                    },
                ] => range
                    .first()
                    .is_some_and(|Instruction::Kernel { node, source_block }| {
                        moves_source(node)
                            && matches!(take.as_slice(), [take]
                                if take.kept().map(|(_, of)| of) == node.kept())
                            && node.kept().is_some()
                            && Instruction::captures_battlefield_move(range, *source_block)
                    }),
                _ => false,
            }
    }
}

impl TriggeredAbility {
    /// CR 113.6m, 603.3a, 400.7: a trigger whose effect only moves this card
    /// out of its graveyard, optionally after a mana payment or a discard,
    /// functions from that graveyard unless its event put the card there or
    /// reads it leaving the battlefield. CR 603.10a: another object's death
    /// looks back to a card already in the graveyard. Its condition reads
    /// nothing of the card.
    pub fn moves_own_graveyard_card(&self) -> bool {
        let TriggerCondition::Event {
            pattern,
            intervening_if,
            match_if,
            ..
        } = &self.condition
        else {
            return false;
        };
        self.functioning_zone == FunctioningZone::Graveyard
            && pattern.functioning_zone() == Some(FunctioningZone::Battlefield)
            && (!pattern.looks_back()
                || matches!(pattern, kir::EventPattern::Dies { object }
                    if kir::excludes_source(object)))
            && intervening_if
                .as_ref()
                .is_none_or(kir::source_free_condition)
            && match_if.is_none()
            && self.chapter.is_none()
            && self.modal.is_none()
            && self.program.targets.is_empty()
            && match self.program.instructions.as_slice() {
                [Instruction::Kernel { node, .. }] => {
                    moves_own_card(node)
                        || matches!(node, kir::Node::IfPays {
                            payment: kir::ResolutionCost::Mana { .. }, node, ..
                        } if moves_source(node))
                }
                [
                    Instruction::Kernel { node: discard, .. },
                    Instruction::Kernel { node: moved, .. },
                ] => discard_moves_source(discard, moved),
                _ => false,
            }
    }
}

/// CR 118.12, 608.2c: "you may discard ... If you do, [move this card]".
fn discard_moves_source(discard: &kir::Node, moved: &kir::Node) -> bool {
    let kir::Node::If {
        condition:
            kir::Cond::Past {
                of: kir::Past::Kept { id },
                is: kir::StepDecision::Accepted,
            },
        then,
        otherwise: None,
    } = moved
    else {
        return false;
    };
    discard.kept() == Some(*id)
        && matches!(discard.unnamed(), kir::Node::Optional { chooser, node, up_to: false }
            if chooser.is_you()
                && matches!(node.verb(), Some(kir::Verb::Discard { player, .. }) if player.is_you()))
        && moves_source(then)
}

/// CR 400.7: the move of this ability's own card, optionally ("you may").
fn moves_own_card(node: &kir::Node) -> bool {
    moves_source(node) || matches!(node, kir::Node::Optional { node, .. } if moves_source(node))
}

/// Moves this ability's own card, or offers to cast it (CR 608.2g).
fn moves_source(node: &kir::Node) -> bool {
    matches!(
        node.verb(),
        Some(
            kir::Verb::Move {
                what: kir::SetExpr::One {
                    object: kir::Ref::Source
                },
                ..
            } | kir::Verb::Play {
                what: kir::SetExpr::One {
                    object: kir::Ref::Source
                },
                ..
            }
        )
    )
}

impl TriggeredAbility {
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

impl kir::Change {
    /// CR 702.62a: gaining suspend in exile gives the card the keyword
    /// and both triggers. Only a printed suspend cost allows hand exile.
    pub fn suspend_grant(block: u32) -> Vec<Self> {
        let trigger = |a| Self::GrantAbility {
            ability: kir::GrantedAbility::Triggered(a),
        };
        vec![
            Self::AddKeywords {
                keywords: vec![KeywordAbility::Suspend],
            },
            trigger(TriggeredAbility::suspend_upkeep(block)),
            trigger(TriggeredAbility::suspend_last_counter(block)),
        ]
    }
}
