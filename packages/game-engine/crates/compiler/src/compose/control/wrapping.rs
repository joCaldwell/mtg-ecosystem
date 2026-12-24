//! Render printed control around its complete lowered instruction range.
//! CR 608.2c-d, 614.15. https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::payments::any_player;
use super::*;

impl Site<'_> {
    pub(super) fn node(
        &self,
        kind: &Kind,
        body: Node,
        siblings: &Siblings<'_>,
        (moved_before, source_moved): (bool, bool),
        targets: &[TargetSpec],
    ) -> Result<Node, Failure> {
        if let Kind::Instead {
            path,
            condition,
            choice,
        } = kind
        {
            let Node::Seq(nodes) = body else {
                return reject("self_replacement_instructions");
            };
            let Ok([original, replacement]) = <[Node; 2]>::try_from(nodes) else {
                return reject("self_replacement_instructions");
            };
            let action = |node: &Node| matches!(node.unnamed(), Node::Do(_));
            let actions = |node: &Node| match node {
                Node::Seq(nodes) => nodes.iter().all(action),
                node => action(node),
            };
            if !actions(&original) || !actions(&replacement) {
                return reject("self_replacement_instructions");
            }
            // CR 608.2c, 614.15: the alternative acts on what the original
            // would have; the account answers what each of its references
            // names.
            let base = path
                .strip_suffix("/condition")
                .ok_or_else(|| invalid("compose.control", "self-replacement path"))?;
            // Unknown reads are not proof of none.
            let reads_no_step =
                |half: &Node| kir::past_reads(half).is_some_and(|reads| reads.is_empty());
            let refs = self.resolution.block_refs(self.index)?;
            let first = format!("{base}/original/");
            if !names_only_the_originals(refs, base, reads_no_step(&replacement))
                || names_result_of(refs, &first, |at| at.starts_with(&first))
                    && !reads_no_step(&original)
            {
                return reject("self_replacement_binding");
            }
            // Only one half happens, so nothing after it can name either's
            // result.
            let whole = format!("{base}/");
            if names_result_of(refs, &whole, |at| !at.starts_with(&whole)) {
                return reject("self_replacement_read");
            }
            let own = OwnRead {
                moved_before,
                read: std::cell::Cell::new(None),
            };
            let condition = self.condition(
                path,
                condition,
                None,
                Some(&own),
                (true, !moved_before, false),
            )?;
            if let Some(slot) = own.read.get() {
                // CR 608.2b: an illegal target "fails to determine any such
                // information", which the read reports as false. Under a
                // negation that false would choose a branch, so no negation
                // may hold the read; and whichever branch then runs acts
                // only on that illegal target, so it does nothing.
                // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
                if negates_target(&condition, slot, false) {
                    return reject("condition:negated_target_read");
                }
                let only = |node: &Node| match node {
                    Node::Seq(nodes) => nodes.iter().all(|node| acts_only_on(node, slot)),
                    node => acts_only_on(node, slot),
                };
                if !only(&original) || !only(&replacement) {
                    return reject("condition:target_branch_scope");
                }
            }
            if !*choice {
                return Ok(Node::If {
                    condition,
                    then: Box::new(replacement),
                    otherwise: Some(Box::new(original)),
                });
            }
            // CR 608.2c-d: "X. If C, you may Y instead" offers Y in place of
            // X when C holds: the controller chooses Y, or else X. Reading the later text into the
            // earlier (608.2c), Y is not gated on first accepting X: 614.1a
            // makes "instead" a replacement, but a self-replacement (614.15)
            // is the resolving instruction's own text, and an impossible X
            // can't be chosen (608.2d) while Y still can (Court of Bounty).
            // "Doesn't" (CR 118.12) is Declined or Unable, so an impossible
            // Y falls back to X. X is the same lowered node in both branches
            // and binds the same announced targets; only one branch runs,
            // and `self_replacement_read` keeps any later step from reading
            // either.
            // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
            if gives_name(&original) {
                return reject("self_replacement_binding");
            }
            return Ok(Node::If {
                condition,
                then: Box::new(optional_or(
                    self.vars.names.next(),
                    PlayerExpr::you(self.context),
                    replacement,
                    original.clone(),
                )?),
                otherwise: Some(Box::new(original)),
            });
        }
        if let Kind::Branch = kind {
            return Ok(body);
        }
        let node = Box::new(body);
        Ok(match kind {
            Kind::Instead { .. } | Kind::Branch => unreachable!("handled before wrapping"),
            Kind::Optional { who } => {
                if let Some(path) = who
                    && let Some(group) = group_may::chooser(self, path)
                {
                    return group_may::lower(self.vars, group, *node);
                }
                let chooser = match who {
                    Some(path) => self.player(path)?,
                    None => PlayerExpr::you(self.context),
                };
                return optional(chooser, node);
            }
            // CR 118.12: the action's own subject takes it, or else "you".
            Kind::Attempt { path } => {
                if kir::records_decision(&node) {
                    return Ok(*node);
                }
                let who = format!("{path}/who");
                let printed = crate::resolution::AbilityPaths::operands(self.typed)
                    .player(&who)
                    .is_some();
                Node::Attempt {
                    actor: match printed {
                        true => self.player(&who)?,
                        false => PlayerExpr::you(self.context),
                    },
                    node,
                }
            }
            // CR 118.12a: the named player's refusal applies the body.
            Kind::Asks {
                path,
                condition,
                unless,
                otherwise,
            } => {
                if *otherwise {
                    return reject("payment_otherwise");
                }
                let paid = !unless;
                let x = (path.strip_suffix("/condition")).and_then(crate::references::unless_x);
                // CR 107.3a: else {X} is the one announced for the spell or
                // ability.
                let x = x.or_else(|| {
                    (reads_x(&condition.cost)
                        && matches!(self.context, Context::Spell | Context::Activated))
                    .then(kir::Amount::announced_x)
                });
                let id = self.vars.names.next();
                // CR 118.12a: any one of them is enough.
                if let Some(group) = any_player(&condition.who, self.context) {
                    let price = self.condition_payment(condition, x)?;
                    let pay = kir::Pay {
                        first: true,
                        ..kir::Pay::may(group, price)
                    };
                    return Ok(Node::Seq(Node::paying(id, pay, paid, *node).into()));
                }
                // CR 101.4, 118.12a: "each opponent loses 3 life unless that
                // player pays": each decides for themselves.
                if let Some(group) = self.group_asked(path)? {
                    let price = self.condition_payment(condition, x)?;
                    let member = self.vars.bind();
                    let payer = PlayerExpr::Is {
                        who: Ref::BoundVar { id: member.id() },
                    };
                    let mut node = *node;
                    let Node::Do(verb) = &mut node else {
                        return reject("group_payment_shape");
                    };
                    if !group_may::act(verb, &group, &payer) {
                        return reject("group_payment_member_read");
                    }
                    let pay = kir::Pay::may(payer, price);
                    return Ok(Node::ForEach {
                        var: member.id(),
                        over: kir::Domain::players(group),
                        body: Box::new(Node::Seq(Node::paying(id, pay, paid, node).into())),
                    });
                }
                let payer = self.payer(path, &condition.who, &node, targets)?;
                if *unless && let Some(action) = self.condition_action(condition, &payer) {
                    let mut steps = vec![optional(payer, Box::new(action))?];
                    let asked = Siblings::new(&steps, self.vars);
                    let done = Cond::Past {
                        of: asked.past(0),
                        is: kir::StepDecision::Accepted,
                    };
                    let named = asked.named();
                    give(&mut steps, named);
                    steps.push(Node::If {
                        condition: Cond::Not {
                            condition: Box::new(done),
                        },
                        then: node,
                        otherwise: None,
                    });
                    return Ok(Node::Seq(steps));
                }
                let payment = self.condition_payment(condition, x)?;
                with_decider(self.vars, payer, |payer| {
                    let pay = kir::Pay::may(payer, payment);
                    Node::Seq(Node::paying(id, pay, paid, *node).into())
                })
            }
            Kind::Accepts {
                path,
                condition,
                unless,
            } => return self.accepts(path, condition, *unless, node),
            Kind::Condition {
                path,
                condition,
                unless,
                otherwise,
            } => {
                // CR 608.2b-c: "if it's ... attach ... to it" reads
                // the same announced permanent the action would affect.
                let action = match &*node {
                    Node::Optional { node, .. } => &**node,
                    action => action,
                };
                let own = action.attachment_operands().map(|_| OwnRead {
                    moved_before: moved_before || source_moved,
                    read: std::cell::Cell::new(None),
                });
                let condition = self.condition(
                    path,
                    condition,
                    Some(siblings),
                    own.as_ref(),
                    (source_moved, !moved_before, *unless),
                )?;
                if let Some(slot) = own.and_then(|own| own.read.get())
                    && (*unless
                        || negates_target(&condition, slot, false)
                        || !matches!(action.attachment_operands(), Some((_, Ref::Target { slot: host, .. })) if host == slot))
                {
                    return reject("condition:target_branch_scope");
                }
                let (then, otherwise) = if let Some(on) = otherwise {
                    let (first, fallback) = self.branches(path, *on, *node)?;
                    (Box::new(first), Some(Box::new(fallback)))
                } else {
                    (node, None)
                };
                Node::If {
                    condition: if *unless {
                        Cond::Not {
                            condition: Box::new(condition),
                        }
                    } else {
                        condition
                    },
                    then,
                    otherwise,
                }
            }
        })
    }

    /// CR 608.2b-c: keep the two printed ranges distinct. The condition
    /// precedes both, and neither supplies a result to the other or to a
    /// later sentence. An illegal target supplies no information, so its
    /// absence must never select the fallback.
    fn branches(
        &self,
        path: &str,
        on: ast::SentenceOtherwiseOn,
        body: Node,
    ) -> Result<(Node, Node), Failure> {
        let base = path.strip_suffix("/condition").expect("sentence condition");
        let refs = self.resolution.block_refs(self.index)?;
        let test = format!("{path}/");
        if refs.iter().any(|entry| {
            resolution::entry_path(entry).starts_with(&test)
                && matches!(
                    referent(entry),
                    Some(ResolvedRef::Target(_) | ResolvedRef::SpellTarget(_))
                )
        }) {
            return reject("condition:target_branch_scope");
        }
        for branch in ["steps", "otherwise/steps"] {
            let prefix = format!("{base}/{branch}/");
            if names_result_of(refs, &prefix, |at| !at.starts_with(&prefix))
                || refs.iter().any(|entry| {
                    !resolution::entry_path(entry).starts_with(&prefix)
                        && matches!(referent(entry), Some(ResolvedRef::BoundVar(var)) if var.id.starts_with(&prefix))
                })
            {
                return reject("otherwise:branch_read");
            }
        }
        let Node::Seq(nodes) = body else {
            return reject("otherwise:instructions");
        };
        let Ok([mut first, fallback]) = <[Node; 2]>::try_from(nodes) else {
            return reject("otherwise:instructions");
        };
        if on == ast::SentenceOtherwiseOn::ActionNotPerformed {
            // C false never offers the action. C true reads its decision
            // locally.
            if !matches!(first, Node::Optional { .. })
                || !kir::records_decision(&first)
                || [&first, &fallback]
                    .iter()
                    .any(|n| kir::past_reads(n).is_none_or(|reads| !reads.is_empty()))
                || gives_name(&fallback)
            {
                return reject("otherwise:action_decision");
            }
            first = on_decline(self.vars.names.next(), first, fallback.clone());
        }
        Ok((first, fallback))
    }
}

/// Whether `node` holds a name, which only one copy of it could give.
fn gives_name(node: &Node) -> bool {
    node.any_node(&mut |node| node.kept().is_some())
}
