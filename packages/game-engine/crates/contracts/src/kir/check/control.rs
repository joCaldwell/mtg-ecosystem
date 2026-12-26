//! Control-flow node checking: sequences, repeats, branches, optionals,
//! bindings and loops.
use super::*;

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
                who: Ref::Target { slot, .. },
            } if self.env.targets[..=*slot as usize]
                .iter()
                .all(|target| target.is_player()) =>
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
                    && (player.is_opponents_of_you()
                        || matches!(
                            player,
                            PlayerExpr::EachPlayer | PlayerExpr::Targets { .. }
                        )) =>
            {
                Ok(())
            }
            PlayerExpr::Union { members } if !single => members
                .iter()
                .try_for_each(|player| self.control_player(player, false)),
            // CR 608.2c: the members of an audited group that satisfy a
            // condition `player` has already checked.
            PlayerExpr::Where { players, .. } if !single => self.control_player(players, false),
            // CR 608.2h: an object's owner or controller, if it can be read.
            player if single && player.names_one() => self.names(player),
            _ => unaudited("control player expression"),
        }
    }

    /// Scope and type of every operand of a verb. Total over [`Verb`].
    /// The body of a single-child control node (`If`, `Optional`): it reads the entries its enclosing sequence saved
    /// before it (CR 608.2c).
    pub(super) fn control_body(&mut self, node: &Node, in_control: bool) -> Result<(), KirError> {
        self.node(node, in_control)
    }

    /// A child node that reads no entry saved outside it.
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
        let iterated = self.iterated;
        self.iterated |= iterates;
        // CR 608.2c: what one choice leads to is performed once, after the
        // steps before it.
        let result = if in_control && !iterates {
            self.node(node, true)
        } else {
            self.without_names(|walk| walk.node(node, in_control))
        };
        self.iterated = iterated;
        result
    }

    /// CR 608.2c, 608.2h: a per-player body of a direct sequence member
    /// reads its sequence's earlier steps as the result sets they settled
    /// when each ended, the same for every member; any other read of them is
    /// refused (core `result_seq`).
    fn player_member_body(&mut self, body: &Node, distributed: bool) -> Result<(), KirError> {
        let member = std::mem::replace(&mut self.member_steps, true);
        // A distributed action performs once, with one durable address.
        let iterated = self.iterated;
        self.iterated |= !distributed;
        let result = self.node(body, true);
        self.member_steps = member;
        self.iterated = iterated;
        result
    }

    /// CR 111.1, 611.2: a durable result records the node address that
    /// performed it (core `TokenOrigin`, `EffectOrigin`). That names one
    /// performance only outside a body performed once for each member
    /// (`Node::performed_once_at`). The body of one choice, flip, roll or
    /// vote is performed once: tokens and effects there save what they read of
    /// it as they begin (CR 608.2h, 611.2c-d).
    pub(super) fn nested_durable(&self, verb: &Verb) -> Result<(), KirError> {
        // CR 608.2c: every pass makes a fixed recipe's same tokens
        // (`Node::repeated_recipe_at`), each pass its own creation.
        if (self.iterated || self.repeated) && !verb.fixed_token_recipe() {
            return unaudited("durable result inside an iteration body");
        }
        Ok(())
    }

    /// Whether `verb` may stand here, inside another instruction.
    pub(super) fn may_nest(&self, verb: &Verb) -> Result<(), KirError> {
        let row = verb.row();
        if !row.lasts {
            return Ok(());
        }
        // CR 611.2c: one effect for each chosen object, which it saves, so its
        // origin needs no binding.
        let chosen = matches!(
            row.on(),
            Some(SetExpr::Pool {
                pool: Ref::BoundVar { .. }
            })
        );
        if chosen && (matches!(verb, Verb::Continuous(_)) || !self.iterated) {
            return Ok(());
        }
        self.nested_durable(verb)?;
        match row.on() {
            // CR 115.1d: the direct executor retains announced slot order in
            // the effect capture. The nested executor normalizes a set.
            Some(SetExpr::Targets { slots })
                if matches!(verb, Verb::Continuous(_)) && slots.len() > 1 =>
            {
                unaudited("multiple continuous target slots need a direct instruction")
            }
            _ => Ok(()),
        }
    }

    /// CR 104.4b, 608.2c: an uncapped repeat must end. It continues only
    /// on its body's accepted decision whose action acts on what the
    /// body's first step moved off the top of a library, and no step of
    /// the body puts a card into a library, so every continuing pass
    /// leaves one library a card smaller.
    /// Any other uncapped repeat rejects as `repeat:unbounded`.
    fn repeat_terminates(nodes: &[Node], again: &Cond) -> Result<(), KirError> {
        let library = |to: &Destination| matches!(to, Destination::Library { .. });
        let takes_top = matches!(
            nodes.first().and_then(Node::verb),
            Some(Verb::ExileLibraryTop { until: None, .. } | Verb::Mill { .. })
        );
        let taken = nodes.first().and_then(Node::kept);
        // CR 400.7: the accepted action moves the very cards the first step
        // took, so it was performed only if that step moved one.
        let acts_on_taken = |node: &Node| match node {
            Node::Optional { node, .. } => {
                matches!(node.unnamed(), Node::Do(Verb::Move { what, to })
                if taken.is_some() && what.kept_id() == taken && !library(to))
            }
            _ => false,
        };
        let continues_on_taken = matches!(again, Cond::Past {
            of: Past::Step { id },
            is: StepDecision::Accepted,
        } if signatures::kept_step(nodes, *id).and_then(crate::kir::decided_step)
                .is_some_and(|(decided, _)| acts_on_taken(decided)));
        // Only these steps run in the body, and none of them puts a card
        // into a library.
        let keeps_libraries = |node: &Node| match node {
            Node::Seq(_) | Node::Keep { .. } | Node::If { .. } | Node::Optional { .. } => true,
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
        let linked = set.reads_links();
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
            Node::Seq(nodes) => nodes.first().map(Node::unnamed),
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
                self.reads(&ZoneExpr::Graveyards, filter)?;
            } else if !linked {
                self.audit_verb_count(set)?;
            }
            // CR 120.1, 701.15a: the bound set is what the step would name.
            if matches!(first, Some(Node::Do(Verb::Damage { .. }))) {
                self.audit_damage_part(&DamageTo::Objects { set: set.clone() })?;
            }
            let goads = body.any_node(&mut |node| {
                matches!(node, Node::Do(Verb::Mark {
                    on: MarkHolder::Objects(on),
                    name: MarkName::Goaded,
                    ..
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
            self.card_pools.push(CardPool {
                exiled: false,
                var,
                hand: false,
                command: false,
                taker: None,
                owner: None,
                creature: false,
            });
        }
        let result = self.nested_with(body, true, false);
        if graveyard {
            self.card_pools.pop();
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
        // CR 608.2c: an action done N times stands wherever the action itself
        // is performed once; its saved address counts the passes.
        if (in_control && !node.performed_n_times())
            || self.iterated
            || self.repeated
            || self.random_value
        {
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
                    self.counts(Read::Step, computed)?;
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
        nested: [bool; 2],
    ) -> Result<(), KirError> {
        self.condition(condition)?;
        self.control_body(then, nested[0])?;
        if let Some(otherwise) = otherwise {
            if !self.scan {
                self.otherwise(condition, otherwise)?;
            }
            self.control_body(otherwise, nested[1])?;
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
        // CR 107.1c: "up to N" counts only the chooser's own fixed draw.
        if up_to {
            let own = matches!(child, Node::Do(Verb::Draw { player, amount })
                if player == chooser && amount.as_fixed().is_some_and(|n| *n > Quantity::zero()));
            if !own {
                return unaudited("up to N needs the chooser's fixed draw");
            }
        }
        if self.target_controller_chooser(chooser) {
            // CR 608.2h, 800.4a: the target's last controller; one who has
            // left the game does nothing.
            self.player(chooser)?;
        } else {
            self.control_player(chooser, !up_to)?;
        }
        self.control_body(child, true)
    }

    /// CR 118.12, 609.3: a required action of one player, done as far as it
    /// can be; "if they can't" asks whether all of it could.
    pub(super) fn attempt(&mut self, actor: &PlayerExpr, child: &Node) -> Result<(), KirError> {
        if self.scan {
            self.player(actor)?;
            return self.control_body(child, true);
        }
        self.control_player(actor, true)?;
        if actor.is_group() {
            return unaudited("a required action of a group");
        }
        self.control_body(child, true)
    }

    /// CR 608.2c: "for each creature", "for each of those tokens": each
    /// member is one permanent. [`Self::for_each`] checked any targets.
    fn loops_permanents(&self, set: &SetExpr) -> bool {
        self.earlier_permanents(set)
            || matches!(
                set,
                SetExpr::Targets { .. }
                    | SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    }
            )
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
            Domain::Players { players, from_you } => {
                if *from_you && !node.pays_any() {
                    return unaudited("an action in turn order starting with you");
                }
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
                self.set(set)?;
                match set {
                    // CR 608.2b-c: "for each of those creatures": the legal
                    // targets, or what an earlier step acted on or made.
                    SetExpr::Targets { slots } if !self.scan => {
                        self.battlefield_target_set(slots)?;
                    }
                    set if set.kept_id().is_some() => {}
                    set => self.audit_control_set(set)?,
                }
                RefKind::Object
            }
        };
        self.bind(var, bound)?;
        let mut distributable = true;
        let result = match (over, body) {
            (Domain::Players { players, .. }, body)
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
                            Verb::InstallRule { rule: Rule::Combat { rules, .. }, .. }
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
                let result = if self.direct_sequence_member && matches!(body, Node::Do(_)) {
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
                // the proved actions have a durable address here.
                // CR 701.55d: villainous choices are faced one at a time.
                distributable = over.event_controller()
                    || node.pays_any()
                    || signatures::asks_each_player(var, body)
                    || matches!(
                        body,
                        Node::Choose {
                            domain: ChoiceDomain::Instructions {
                                may_be_impossible: true,
                                ..
                            },
                            ..
                        }
                    );
                self.nested_with(body, true, !node.creates_after_controller_declines())
            }
            // CR 120.3, 608.2f, 608.2h: every member deals its damage,
            // or is copied, in the one simultaneous event; a copied
            // member is one battlefield permanent (CR 707.2).
            (Domain::Objects { set }, body)
                if !in_control && signatures::distributes_object_actions(var, body) =>
            {
                let board = self.loops_permanents(set);
                if board {
                    self.permanent_choices.push((var, set.clone(), true));
                }
                self.linked_pool = set.reads_links().then_some(var);
                let result = self.nested(body, false);
                self.linked_pool = None;
                if board {
                    self.permanent_choices.pop();
                }
                result
            }
            // CR 608.2f: one member at a time, each still that permanent.
            (Domain::Objects { set }, _) => {
                let board = self.loops_permanents(set);
                if board {
                    self.permanent_choices.push((var, set.clone(), true));
                }
                self.linked_pool = set.reads_links().then_some(var);
                let result = self.nested(body, true);
                self.linked_pool = None;
                if board {
                    self.permanent_choices.pop();
                }
                result
            }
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
