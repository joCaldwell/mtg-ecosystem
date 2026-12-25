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
    ) -> Result<Node, Failure> {
        // What shows cards has its readers here, or alone is read after.
        let mut body = body;
        crate::compose::inspection::fold_node(&mut body)?;
        if let Kind::Instead {
            path,
            condition,
            choice,
            offered,
        } = kind
        {
            let Node::Seq(nodes) = body else {
                return reject("self_replacement_instructions");
            };
            let Ok([original, replacement]) = <[Node; 2]>::try_from(nodes) else {
                return reject("self_replacement_instructions");
            };
            let action = |node: &Node| {
                matches!(node.unnamed(), Node::Do(_))
                    || node.searches()
                    || *offered && node.card_pick().is_some()
            };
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
            let moved = (source_moved, moved_before);
            let condition = self.condition(path, condition, Some(siblings), moved)?;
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
            let you = PlayerExpr::you(self.context);
            if *offered {
                return Ok(Node::If {
                    condition,
                    then: Box::new(optional(you.clone(), Box::new(replacement))?),
                    otherwise: Some(Box::new(optional(you, Box::new(original))?)),
                });
            }
            return Ok(Node::If {
                condition,
                then: Box::new(optional_or(
                    self.vars.names.next(),
                    you,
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
                    return offer(self.vars, group, *node);
                }
                let chooser = match who {
                    Some(path) => self.player(path)?,
                    None => PlayerExpr::you(self.context),
                };
                return offer(self.vars, chooser, *node);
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
                x,
            } => {
                if *otherwise {
                    return reject("payment_otherwise");
                }
                let paid = !unless;
                let x = x.map(|x| self.asked_x(path, x)).transpose()?;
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
                    let price = self.asked_price(path, condition, x)?;
                    let pay = kir::Pay {
                        first: true,
                        ..kir::Pay::may(group, price)
                    };
                    return Ok(Node::Seq(Node::paying(id, pay, paid, *node).into()));
                }
                // CR 101.4, 118.12a, 608.2f: "each opponent loses 3 life
                // unless that player pays": each decides, all who pay do, then
                // it happens to the others at once.
                if let Some(group) = self.group_asked(path)? {
                    let price = self.asked_price(path, condition, x)?;
                    let member = self.vars.bind().id();
                    let pay = kir::Pay::may(group.clone(), price);
                    let mut node = *node;
                    if !group_may::act(&mut node, &group, &pay.payers(id, member, paid)) {
                        return reject("group_payment_member_read");
                    }
                    return Ok(Node::Seq(
                        Node::paying_each(id, member, pay, paid, node).into(),
                    ));
                }
                let payer = self.payer(path)?;
                if *unless && let Some(action) = self.condition_action(path, condition, &payer)? {
                    let mut steps = vec![optional(payer, Box::new(action))?];
                    let asked = Siblings::new(&steps, &[], self.vars);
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
                let payment = self.asked_price(path, condition, x)?;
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
                let moved = (source_moved, moved_before);
                let condition = self.condition(path, condition, Some(siblings), moved)?;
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
    /// later sentence. An illegal target supplies no information, and
    /// then neither runs.
    fn branches(
        &self,
        path: &str,
        on: ast::SentenceOtherwiseOn,
        body: Node,
    ) -> Result<(Node, Node), Failure> {
        let base = path.strip_suffix("/condition").expect("sentence condition");
        let refs = self.resolution.block_refs(self.index)?;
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
