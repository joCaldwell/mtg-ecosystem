//! Control-flow node checking: sequences, repeats, branches, optionals,
//! bindings and loops.
use super::*;

/// Whether `verb` is a continuous effect one of whose changes sets the
/// colors bound to `var`.
fn saves_choice(verb: &Verb, var: u32) -> bool {
    matches!(verb, Verb::Continuous(Lasting { changes, .. }) if changes.iter().any(|change| matches!(
        change,
        Change::Colors { colors: ColorsValue::Chosen { var: read }, .. }
        | Change::ColorProtection { colors: ColorsValue::Chosen { var: read } }
        | Change::Subtypes { subtypes: SubtypesValue::Chosen { var: read }, .. } if *read == var
    )))
}

/// CR 611.2c: whether `verb` is a continuous effect that locks its affected
/// set as it begins (core `nested_continuous_kind`) and whose every change
/// is fixed, so nothing it reads later depends on an enclosing choice.
fn locks_its_reads(verb: &Verb) -> bool {
    let fixed = |amount: &Amount| amount.as_fixed().is_some();
    matches!(verb, Verb::Continuous(Lasting { hold: Fixed { what: SetExpr::Matching { .. } | SetExpr::Targets { .. } | SetExpr::Pool { .. }, .. }, changes })
    if changes.iter().all(|change| match change {
        Change::PowerToughness { power, toughness } => fixed(power) && fixed(toughness),
        Change::SetPowerToughness { power, toughness } => {
            power.iter().chain(toughness).all(fixed)
        }
        Change::Colors { colors, .. } | Change::ColorProtection { colors } => {
            matches!(colors, ColorsValue::Listed { .. })
        }
        Change::AddKeywords { .. }
        | Change::QualityProtection { .. }
        | Change::RemoveKeywords { .. }
        | Change::ForbidKeywords { .. }
        | Change::RemoveAllAbilities
        | Change::AddSupertype { .. } | Change::RemoveSupertype { .. } | Change::AddTypes { .. }
        | Change::Subtypes { subtypes: SubtypesValue::Listed { .. }, .. }
        | Change::SetCardTypes { .. }
        | Change::RemoveCardTypes { .. }
        | Change::AllCreatureTypes
        | Change::SwitchPowerToughness => true,
        _ => false,
    }))
}

impl Walk<'_, '_> {
    pub(super) fn control_player(
        &mut self,
        player: &PlayerExpr,
        single: bool,
    ) -> Result<(), KirError> {
        self.player(player)?;
        if self.scan {
            return Ok(());
        }
        match player {
            PlayerExpr::Is {
                who: Ref::BoundVar { id },
            } if single && self.bound_kind(*id) == Some(RefKind::Players) => {
                unaudited("a chosen set of players names no single player")
            }
            PlayerExpr::Is {
                who: Ref::Controller { .. } | Ref::BoundVar { .. },
            } => Ok(()),
            player if self.supplies_event_player(player) => Ok(()),
            PlayerExpr::Is {
                who: Ref::Target { slot },
            } if self.env.targets[..=*slot as usize].iter().all(|target| {
                matches!(
                    target.domain,
                    TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer
                )
            }) =>
            {
                Ok(())
            }
            // CR 108.3: ownership is recorded on the physical card and
            // survives an incarnation's departure. These references always
            // supply one identity, including a singleton iteration binding.
            PlayerExpr::OwnerOf {
                object: Ref::Source | Ref::BoundVar { .. },
            } => Ok(()),
            player
                if !single
                    && (player.is_opponents_of_you() || *player == PlayerExpr::EachPlayer) =>
            {
                Ok(())
            }
            // CR 608.2c: the members of an audited group that satisfy a
            // condition `player` has already checked.
            PlayerExpr::Where { players, .. } if !single => self.control_player(players, false),
            // Object-derived players can need an absent object's last
            // known information (CR 608.2h). The continuation has no such
            // lookup, and a target may already be illegal at resolution.
            _ => unaudited("control player expression"),
        }
    }

    /// Scope and type of every operand of a verb. Total over [`Verb`].
    /// The body of a single-child control node (`If`, `Optional`, `IfPays`,
    /// `UnlessPays`): it reads the steps and decisions of its enclosing
    /// sequence before its own position (CR 608.2c). A multi-node body is a
    /// `Seq`, which starts its own numbering.
    pub(super) fn control_body(&mut self, node: &Node, in_control: bool) -> Result<(), KirError> {
        self.node(node, in_control)
    }

    /// A child node with its own step numbering.
    ///
    /// Every such body is a `ForEach`, `Choose` or `Inspect` body. One
    /// walked as direct (`in_control` false) is the top-level
    /// player-distributing `ForEach`, performed once across its members
    /// (CR 608.2e), or a per-player control change whose one step core
    /// checks member by member; any other performs its nodes per member or
    /// choice.
    pub(super) fn nested(&mut self, node: &Node, in_control: bool) -> Result<(), KirError> {
        self.nested_with(node, in_control, in_control)
    }

    /// [`Self::nested`]; `iterates` when the body may be performed more than
    /// once per performance of its parent.
    pub(super) fn nested_with(
        &mut self,
        node: &Node,
        in_control: bool,
        iterates: bool,
    ) -> Result<(), KirError> {
        let steps = std::mem::take(&mut self.steps);
        let decisions = std::mem::take(&mut self.decisions);
        let member = std::mem::take(&mut self.member_steps);
        let iterated = self.iterated;
        self.iterated |= iterates;
        let result = self.node(node, in_control);
        self.steps = steps;
        self.decisions = decisions;
        self.member_steps = member;
        self.iterated = iterated;
        result
    }

    /// CR 608.2c, 608.2h: a per-player body of a direct sequence member
    /// reads its sequence's earlier steps as the result sets they settled
    /// when each ended, the same for every member; any other read of them is
    /// refused (core `result_seq`).
    fn player_member_body(&mut self, body: &Node, distributed: bool) -> Result<(), KirError> {
        let decisions = std::mem::take(&mut self.decisions);
        let member = std::mem::replace(&mut self.member_steps, true);
        // A distributed action performs once, with one durable address.
        let iterated = self.iterated;
        self.iterated |= !distributed;
        let result = self.node(body, true);
        self.decisions = decisions;
        self.member_steps = member;
        self.iterated = iterated;
        result
    }

    /// CR 111.1, 611.2: a durable result records the node address that
    /// performed it (core `TokenOrigin`, `EffectOrigin`). That names one
    /// performance only outside iteration and choice bodies
    /// (`Node::performed_once_at`); inside one, its member or choice would
    /// be part of the provenance. A flip's or roll's body is performed once
    /// and a token recipe reads no binding, so its tokens are admitted there
    /// (`reads_random` false); an effect may read the number.
    pub(super) fn nested_durable(&self, verb: &Verb, reads_random: bool) -> Result<(), KirError> {
        // CR 608.2c: every pass of a repeat makes a fixed recipe's same
        // tokens (`Node::repeated_recipe_at`), each pass its own creation.
        if self.iterated
            || (reads_random && self.random_value)
            || (self.repeated && !verb.fixed_token_recipe())
        {
            return unaudited("durable result inside an iteration or choice body");
        }
        // CR 608.2d, 608.2h, 611.2c: a decided value's body is performed
        // once; a durable result there is admitted only when everything it
        // reads of the choice is saved as it begins (the chosen colors or type, or
        // the affected set it locks), so its origin needs no binding.
        if self
            .value_choice
            .is_some_and(|(var, _)| !saves_choice(verb, var) && !locks_its_reads(verb))
        {
            return unaudited("durable result inside a value choice that does not read it");
        }
        Ok(())
    }

    /// A `Seq`'s members, each reading the steps and decisions completed
    /// before it; `again`, a repeat's condition, reads them all.
    pub(super) fn sequence(
        &mut self,
        nodes: &[Node],
        in_control: bool,
        again: Option<&Cond>,
    ) -> Result<(), KirError> {
        let steps = std::mem::take(&mut self.steps);
        let decisions = std::mem::take(&mut self.decisions);
        let member = std::mem::take(&mut self.member_steps);
        let direct = self.direct_sequence_member;
        let mut own_until: Option<&Until> = None;
        let result = nodes.iter().enumerate().try_for_each(|(index, node)| {
            let final_followup = !in_control
                && index + 1 == nodes.len()
                && (matches!(
                    node,
                    Node::Reflexive {
                        when: ReflexiveWhen::Performed { .. },
                        ..
                    }
                ) || matches!(node, Node::IfPays { .. }) && node.reflexive_payment().is_some());
            // CR 608.2c, 611.2c: a direct sequence's first member
            // may be a continuous instruction over a battlefield
            // query; later members read the set it captured.
            let own_effect = !in_control
                && index == 0
                && matches!(
                    node,
                    Node::Do(Verb::Continuous(Lasting {
                        hold: Fixed {
                            what: SetExpr::Matching {
                                zone: ZoneExpr::Battlefield,
                                ..
                            },
                            ..
                        },
                        ..
                    }))
                );
            if own_effect
                && let Node::Do(Verb::Continuous(Lasting {
                    hold: Fixed { until, .. },
                    ..
                })) = node
            {
                own_until = Some(until);
            }
            // CR 608.2c, 611.2c: a later member may be a continuous
            // instruction over the set that first member captured
            // ("... Untap them. They gain haste ..."), lasting as
            // long. Core proves it at restore by that sibling effect.
            let reads_own_effect = !in_control
                && index > 0
                && matches!(
                    node,
                    Node::Do(Verb::Continuous(Lasting { hold: Fixed { what: SetExpr::Pool {
                            pool: Ref::StepResult {
                                step: 0,
                                role: StepRole::Objects,
                            },
                        }, until }, .. })) if own_until == Some(until)
                );
            // CR 110.2a, 608.2f: the owner return still moves its whole set
            // in one event, and that set may be an earlier step's result.
            let owners = !in_control && node.returned_to_owners().is_some();
            // CR 608.2c: a member reads earlier steps directly or
            // through single-child control bodies (`control_body`);
            // an object choice reads them in its domain only (its
            // body is walked `nested`, without them).
            self.direct_sequence_member = final_followup
                || matches!(
                    node,
                    Node::Do(_)
                        | Node::If { .. }
                        | Node::Optional { .. }
                        | Node::IfPays { .. }
                        | Node::UnlessPays { .. }
                        | Node::Choose {
                            domain: ChoiceDomain::Objects { .. },
                            ..
                        }
                        | Node::ForEach {
                            over: Domain::Players { .. },
                            ..
                        }
                )
                || owners;
            // CR 608.2c: a repeat can also be the producer in a top-level sequence.
            let repeat = !in_control && node.repeated_flipper().is_some();
            // A single token distribution still performs once and may
            // read earlier results when it follows a direct action.
            let tokens = !in_control && node.distributes_tokens();
            // CR 106.4, 608.2c: mana joins the actions of its sequence.
            let mana = !in_control && matches!(node, Node::Do(Verb::AddMana { .. }));
            self.node(
                node,
                !(final_followup
                    || own_effect
                    || reads_own_effect
                    || repeat
                    || tokens
                    || owners
                    || mana),
            )?;
            self.steps.push(StepProducer::of(node, &nodes[..index]));
            self.decisions
                .push(crate::kir::decided_step(node).map(|(_, path)| !path.is_empty()));
            Ok(())
        });
        // CR 608.2c: a repeat's `again` is read after the body's
        // last step, over this pass's steps and decisions.
        let result = result.and_then(|()| match again {
            Some(again) => {
                self.direct_sequence_member = true;
                self.condition(again)
            }
            None => Ok(()),
        });
        self.steps = steps;
        self.decisions = decisions;
        self.member_steps = member;
        self.direct_sequence_member = direct;
        result
    }

    /// CR 104.4b, 608.2c: an uncapped repeat must end. It continues only
    /// on its body's accepted decision whose action acts on what the
    /// body's first step moved off the top of a library, and no step of
    /// the body puts a card into a library, so every continuing pass
    /// leaves one library a card smaller.
    /// Any other uncapped repeat rejects as `repeat:unbounded`.
    fn repeat_terminates(nodes: &[Node], again: &Cond) -> Result<(), KirError> {
        let library = |to: &Destination| {
            matches!(
                to,
                Destination::OwnerLibraryTop
                    | Destination::OwnerLibraryBottom
                    | Destination::OwnerLibraryNth { .. }
                    | Destination::OwnerLibraryBottomRandom
                    | Destination::OwnerLibraryShuffled
            )
        };
        let takes_top = matches!(
            nodes.first(),
            Some(Node::Do(
                Verb::ExileLibraryTop { until: None, .. } | Verb::Mill { .. }
            ))
        );
        // CR 400.7: the accepted action moves the very cards the first step
        // took, so it was performed only if that step moved one.
        let acts_on_taken = |node: &Node| match node {
            Node::Optional { node, .. } => matches!(node.as_ref(), Node::Do(Verb::Move {
                what: SetExpr::LiveResult { step: 0, .. },
                to,
            }) if !library(to)),
            _ => false,
        };
        let continues_on_taken = matches!(again, Cond::Decision { step, is: StepDecision::Accepted }
            if nodes.get(*step as usize).and_then(crate::kir::decided_step)
                .is_some_and(|(decided, _)| acts_on_taken(decided)));
        // Only these steps run in the body, and none of them puts a card
        // into a library.
        let keeps_libraries = |node: &Node| match node {
            Node::Seq(_) | Node::If { .. } | Node::Optional { .. } => true,
            Node::Do(Verb::Move { to, .. }) => !library(to),
            Node::Do(
                Verb::ExileLibraryTop { .. }
                | Verb::Mill { .. }
                | Verb::Draw { .. }
                | Verb::GainLife { .. }
                | Verb::LoseLife { .. },
            ) => true,
            _ => false,
        };
        let fills = nodes
            .iter()
            .any(|node| node.any_node(&mut |node| !keeps_libraries(node)));
        if takes_top && continues_on_taken && !fills {
            Ok(())
        } else {
            unaudited("repeat:unbounded")
        }
    }

    pub(super) fn bind_objects(
        &mut self,
        var: u32,
        set: &SetExpr,
        body: &Node,
    ) -> Result<(), KirError> {
        let graveyard = matches!(set, SetExpr::Matching { zone: ZoneExpr::Graveyard { of }, .. } if of.is_you());
        // CR 607.2a, 608.2f: the linked exiled cards are bound only for
        // their owners to create tokens.
        let linked = matches!(set, SetExpr::LinkedExile { .. });
        if linked && !matches!(body, Node::Do(verb) if verb.creates_for_owners_of(var)) {
            return unaudited("linked exile bound for another step than its owners' creation");
        }
        if self.counted_pool.is_some()
            || !(graveyard
                || linked
                || matches!(
                    set,
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    }
                ))
            || body.any_node(&mut |n| matches!(n, Node::Delayed { .. } | Node::Reflexive { .. }))
        {
            return unaudited("public counted set scope");
        }
        let first = match body {
            Node::Seq(nodes) => nodes.first(),
            node => Some(node),
        };
        let pool = SetExpr::Pool {
            pool: Ref::BoundVar { id: var },
        };
        let count = match first {
            // CR 608.2c: the step acts on exactly the snapshot that
            // later steps of the resolution call "those".
            Some(Node::Do(verb)) if !graveyard && verb.acted_set() == Some(&pool) => None,
            _ if linked => None,
            Some(Node::Do(Verb::Draw { amount, .. })) => Some(amount),
            Some(Node::Choose {
                domain:
                    ChoiceDomain::Value {
                        kind:
                            ValueDomain::Die {
                                modifier: Some(amount),
                                ..
                            },
                    },
                ..
            }) => Some(amount),
            _ => return unaudited("counted set producer"),
        };
        if count.is_some_and(|count| !matches!(count, Amount::Count { set } if *set == pool)) {
            return unaudited("producer must count its binding");
        }
        self.set(set)?;
        if !self.scan {
            if let SetExpr::Matching {
                zone: ZoneExpr::Graveyard { .. },
                filter,
            } = set
            {
                Self::graveyard_card_filter(filter)?;
            } else if !linked {
                self.audit_verb_count(set)?;
            }
            // CR 120.1, 701.15a: the bound set is what the step would name.
            if matches!(first, Some(Node::Do(Verb::Damage { .. }))) {
                self.audit_damage_part(&DamageTo::Objects { set: set.clone() })?;
            }
            let goads = body.any_node(&mut |node| {
                matches!(node, Node::Do(Verb::DesignateObjects {
                    on,
                    designation: ObjectDesignation::Goaded,
                }) if *on == pool)
            });
            if goads && !matches!(set, SetExpr::Matching { filter, .. } if filter.only_creatures())
            {
                return unaudited("goaded set of noncreatures");
            }
        }
        self.bind(var, RefKind::Pool)?;
        if linked {
            self.linked_pool = Some(var);
        } else {
            self.counted_pool = Some(var);
        }
        if graveyard {
            self.graveyard_pools.push(var);
        }
        let result = self.nested_with(body, true, false);
        if graveyard {
            self.graveyard_pools.pop();
        }
        self.counted_pool = None;
        self.linked_pool = None;
        self.bound.pop();
        result
    }

    // CR 608.2c: each pass is an iteration of `body`. A repeat cannot
    // nest or create delayed or reflexive abilities (CR 603.7, 603.12).
    pub(super) fn repeat(
        &mut self,
        node: &Node,
        body: &Node,
        again: &Cond,
        more: Option<&Amount>,
        in_control: bool,
    ) -> Result<(), KirError> {
        if in_control || self.iterated || self.repeated || self.random_value {
            return unaudited("repeat inside another body");
        }
        let Node::Seq(nodes) = body else {
            return unaudited("repeat body is not a sequence");
        };
        if body.any_node(&mut |node| {
            matches!(
                node,
                Node::Delayed { .. } | Node::Reflexive { .. } | Node::Repeat { .. }
            )
        }) {
            return unaudited("repeat body creates a trigger or repeats");
        }
        match more {
            // CR 608.2c, 107.1b: "repeat this process N times" caps
            // the passes at a printed count of at least one.
            Some(more) if more.as_fixed().is_some_and(|n| *n >= Quantity::from(1)) => {}
            // CR 608.2c, 608.2h: an action performed a computed N
            // times is one unconditional pass plus N - 1 repeats, N
            // read once on entry; N <= 0 performs none (CR 107.1b).
            Some(computed @ Amount::Difference { subtrahend, .. })
                if subtrahend.as_fixed() == Some(&Quantity::from(1))
                    && matches!(again, Cond::All { conditions } if conditions.is_empty()) =>
            {
                // Core reads the difference as an evaluated quantity.
                self.amount(computed)?;
                if !self.scan {
                    self.audit_quantity(computed)?;
                }
            }
            Some(_) => {
                return unaudited("repeat count is not a fixed or once-read computed count");
            }
            // CR 705.2: an independent called flip has a reachable loss on every pass.
            None if !self.scan && node.repeated_flipper().is_none() => {
                Self::repeat_terminates(nodes, again)?
            }
            None => {}
        }
        // CR 608.2c: an unconditional repeat reads nothing between
        // passes.
        let again = Some(again)
            .filter(|again| !matches!(again, Cond::All { conditions } if conditions.is_empty()));
        let repeated = std::mem::replace(&mut self.repeated, true);
        let result = self.sequence(nodes, true, again);
        self.repeated = repeated;
        result
    }

    pub(super) fn if_node(
        &mut self,
        condition: &Cond,
        then: &Node,
        otherwise: Option<&Node>,
    ) -> Result<(), KirError> {
        self.condition(condition)?;
        if then.reads_outer_capture() {
            // Every action reads the dominating Continuous result.
            let Node::Seq(actions) = then else {
                unreachable!()
            };
            if !self.direct_sequence_member
                || self.steps.len() != 1
                || !self.steps[0]
                    .as_ref()
                    .and_then(|p| p.signature)
                    .is_some_and(|s| s.verb == EvaluatedVerb::Continuous)
            {
                return scope("conditional capture needs the first continuous result");
            }
            for action in actions {
                self.node(action, true)?;
            }
        } else {
            self.control_body(then, true)?;
        }
        if let Some(otherwise) = otherwise {
            self.control_body(otherwise, true)?;
        }
        Ok(())
    }

    pub(super) fn optional(
        &mut self,
        chooser: &PlayerExpr,
        up_to: bool,
        child: &Node,
    ) -> Result<(), KirError> {
        if self.scan {
            self.player(chooser)?;
            return self.control_body(child, true);
        }
        // CR 608.2d, 800.4a/g: a player may choose to draw. If
        // that player has left, the draw cannot be performed.
        let own_draw = matches!(child.verb(), Some(Verb::Draw { player, .. })
            if player == chooser);
        // CR 107.1c: "up to N" counts only the chooser's own fixed draw.
        if up_to
            && !matches!(child, Node::Do(Verb::Draw { player, amount })
                if player == chooser && amount.as_fixed().is_some_and(|n| *n > Quantity::zero()))
        {
            return unaudited("up to N needs the chooser's fixed draw");
        }
        let own_copy = matches!(child.verb(), Some(Verb::CopyStackObject { copier, .. })
            if copier == chooser);
        if self.target_controller_chooser(chooser) {
            // CR 608.2h, 800.4a, 800.4g: the last-known controller
            // of a filtered target may only search or shuffle their
            // own library. Once they leave, that library left with
            // them, so skipping the choice deprives no live player.
            self.player(chooser)?;
            if !own_draw && !own_copy && !Self::own_library(child, chooser) {
                return unaudited("target controller choice outside their library");
            }
        } else {
            self.control_player(chooser, !own_draw)?;
            if !own_draw && !own_copy {
                self.decider(chooser, false)?;
            }
        }
        // CR 118.3, 608.2d: the continuation decides before asking
        // whether the action can be started.
        if !crate::kir::optional_feasible(child) {
            return unaudited("optional action feasibility");
        }
        self.control_body(child, true)
    }

    pub(super) fn for_each(
        &mut self,
        node: &Node,
        var: u32,
        over: &Domain,
        body: &Node,
        in_control: bool,
    ) -> Result<(), KirError> {
        let bound = match over {
            Domain::Players { players } => {
                // Distributed actions re-evaluate their domain instead
                // of keeping the controller in a saved member task.
                if over.event_controller() && !signatures::distributes_player_actions(var, body) {
                    // reference() proves the role on every trigger alternative.
                    self.player(players)?;
                } else {
                    self.control_player(players, false)?;
                }
                RefKind::Player
            }
            Domain::Objects { set } => {
                self.control_set(set)?;
                RefKind::Object
            }
        };
        self.bind(var, bound)?;
        let mut distributable = true;
        let result = match (over, body) {
            (Domain::Players { players }, body)
                if !in_control && signatures::distributes_player_actions(var, body) =>
            {
                if matches!(body, Node::Seq(_))
                    && !matches!(players, PlayerExpr::EachPlayer)
                    && !players.is_opponents_of_you()
                {
                    return unaudited("a player sequence needs a stable domain");
                }
                // CR 508.1d: a directed attack can name only an opponent.
                if !players.is_opponents_of_you()
                    && body.any_verb(&mut |verb| {
                        matches!(
                            verb,
                            Verb::SetCombatRules { rules, .. }
                                if rules.iter().flat_map(CombatRule::players).any(|player| {
                                    matches!(player, PlayerExpr::Is {
                                        who: Ref::BoundVar { id }
                                    } if *id == var)
                                })
                        )
                    })
                {
                    return unaudited("required defender needs an opponent domain");
                }
                let previous = self.player_group.replace(var);
                let result = if self.direct_sequence_member && node.distributes_tokens() {
                    self.player_member_body(body, true)
                } else {
                    self.nested(body, false)
                };
                self.player_group = previous;
                result
            }
            // CR 608.2c, 608.2h: one action per member, after the
            // sequence's earlier steps settled; performed member by
            // member, it reads what it would read distributed.
            (Domain::Players { .. }, Node::Do(_))
                if self.direct_sequence_member
                    && signatures::distributes_player_actions(var, body) =>
            {
                self.player_member_body(body, false)
            }
            (Domain::Players { .. }, _) => {
                // CR 608.2d: one member needs no distribution. Only
                // the proved recipes have a durable address here.
                distributable = self.at_most_one_member(over);
                let creates = self
                    .chosen_opponent
                    .is_some_and(|(_, member)| member == var)
                    && body.creates_chosen_recipes();
                self.nested_with(
                    body,
                    true,
                    !(creates || node.creates_after_controller_declines()),
                )
            }
            // CR 120.3, 608.2f, 608.2h: every member deals its damage,
            // or is copied, in the one simultaneous event; a copied
            // member is one battlefield permanent (CR 707.2).
            (Domain::Objects { set }, body)
                if !in_control && signatures::distributes_object_actions(var, body) =>
            {
                let board = matches!(
                    set,
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    }
                );
                if board {
                    self.permanent_choices.push((var, set.clone(), true));
                }
                let result = self.nested(body, false);
                if board {
                    self.permanent_choices.pop();
                }
                result
            }
            (Domain::Objects { .. }, _) => self.nested(body, true),
        };
        self.bound.pop();
        if result.is_ok()
            && !self.scan
            && bound == RefKind::Player
            && !self.bound_reads.remove(&var)
        {
            return unaudited("unused player member binder");
        }
        result?;
        if !self.scan && !distributable {
            return unaudited("player body needs distributable actions");
        }
        Ok(())
    }
}
