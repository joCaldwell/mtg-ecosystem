//! Read-only node queries and capability collection over KIR nodes.
use super::*;

/// The target occurrences a node names, without judging the node. Program
/// validation uses this to prove every announced target is read (CR 601.2c);
/// [`check`] remains the admission decision.
pub fn target_slots(node: &Node) -> BTreeSet<u32> {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    // A scan reports no scope or audit error; a malformed literal can only
    // end it early, and `check` reports that literal.
    let _ = walk.node(node, false);
    walk.out.target_slots
}

/// The picks and whole groups of targets a node names ([`target_slots`]).
pub fn target_uses(node: &Node) -> BTreeSet<TargetUse> {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    let _ = walk.node(node, false);
    walk.out.target_uses
}

/// CR 607.1, 607.3: whether a body is one of its card's linked abilities:
/// it exiles cards for another to read, or reads such cards, the source's
/// entry choice (CR 607.2d) or a cost paid for it (CR 702.33f).
pub fn uses_links(node: &Node) -> bool {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    // An operand the scan cannot inspect has no proof it reads no link.
    walk.node(node, false).is_err()
        || walk.reads_links
        || node.any_verb(&mut |verb| *verb == Verb::ReturnFromLinkedExile)
        || node.write().is_some()
        || node.any_node(&mut |node| {
            let condition = match node {
                Node::If { condition, .. } => condition,
                Node::Repeat { again, .. } => again,
                _ => return false,
            };
            condition.any_cond(&mut |cond| {
                HistoryQuery::compared(cond)
                    .is_some_and(|(query, _, _)| query.paid_options().is_some())
            })
        })
}

/// Whether a program asks how often its own ability was used this turn.
pub fn counts_its_uses(node: &Node) -> bool {
    node.any_node(&mut |node| {
        let condition = match node {
            Node::If { condition, .. } => condition,
            Node::Repeat { again, .. } => again,
            _ => return false,
        };
        condition.any_cond(&mut |cond| {
            let uses = |ask: Ask<'_>| matches!(ask, Ask::Held(Held::Uses(_)));
            matches!(cond, Cond::Compare { left, right, .. }
                if left.any_ask(uses) || right.any_ask(uses))
        })
    })
}

/// CR 607.2a: whether a body reads the cards its source's linked ability
/// exiled: as a verb's or binding's set, in a condition or in a number.
pub(crate) fn reads_linked_cards(node: &Node) -> bool {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    let _ = walk.node(node, false);
    walk.linked_cards || node.any_verb(&mut |verb| *verb == Verb::ReturnFromLinkedExile)
}

/// CR 608.2b: what losing one announced pick does to this operand.
/// A group can become empty. An independent sibling still resolves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Required(TargetUse),
    LegalMembers(u32),
    Independent,
}

/// Whether the action can be applied once to all the surviving members.
pub fn group_action(program: &SpellProgram, node: &Node) -> bool {
    let node = match node.unnamed() {
        Node::Seq(steps) => match Node::sole_target_reader(steps) {
            Some(step) => step,
            None => return false,
        },
        _ => node,
    };
    (node.batches_targets() || deals_to_group(node))
        && target_slots(node).into_iter().all(|slot| {
            program.targets.get(slot as usize).is_some_and(|spec| {
                shuffler(node) == Some(slot)
                    || spec.route() == Some(TargetRoute::Object)
                    || spec.route() == Some(TargetRoute::Entity)
                        && matches!(node.verb(), Some(Verb::Damage { .. }))
            })
        })
}

/// CR 120.3, 608.2f: one object, another target perhaps, deals its damage to
/// every pick of a group at once. The dealer is still required (CR 608.2b).
fn deals_to_group(node: &Node) -> bool {
    let Some(Verb::Damage { source, hits, .. }) = node.verb() else {
        return false;
    };
    let [DamageHit { to, amount }] = hits.as_slice() else {
        return false;
    };
    let [
        DamageTo::Objects {
            set: SetExpr::Targets { slots },
        },
    ] = to.as_slice()
    else {
        return false;
    };
    let dealer = DamageTo::Ref { who: Ref::Source };
    target_slots(&Node::Do(Verb::damage(*source, dealer, amount.clone())))
        .is_disjoint(&slots.iter().copied().collect())
}

fn shuffler(node: &Node) -> Option<u32> {
    match node.verb()? {
        Verb::Move { to, .. } => to.shuffles()?.target_slot(),
        _ => None,
    }
}

pub fn requires_target(node: &Node, target: TargetUse) -> bool {
    matches!(target_need(node, target), Some(Need::Required(_)))
}

/// `None` means the action mixes uses for which no partial result is proved.
pub fn target_need(node: &Node, target: TargetUse) -> Option<Need> {
    use Need::*;
    let env = scan_env();
    let mut uses = Walk::scan(&env, None);
    uses.node(node, false).ok()?;
    if !uses.out.target_uses.contains(&target) {
        return Some(Independent);
    }
    if target.member.is_none() && !uses.reads.contains(&target.reference()) {
        return Some(LegalMembers(target.slot));
    }
    let required = Some(Required(target));
    let subset = Some(LegalMembers(target.slot));
    if shuffler(node) == Some(target.slot) {
        return required;
    }
    if node.batches_targets() || node.acts_without_target(target) {
        return subset;
    }
    let needs = |child: &Node| target_need(child, target);
    let reads_player = |player: &PlayerExpr| {
        target_uses(&Node::Do(Verb::shuffle(player.clone()))).contains(&target)
    };
    match node.unnamed() {
        Node::Do(verb) => {
            // CR 608.2b: without its sole actor the action cannot happen,
            // even if a second operand also measures that player.
            let actor = match verb {
                Verb::Sacrifice { player, .. }
                | Verb::GainLife { player, .. }
                | Verb::LoseLife { player, .. }
                | Verb::SetLife { player, .. }
                | Verb::Draw { player, .. }
                | Verb::Discard { player, .. }
                | Verb::CreateTokens {
                    controller: player, ..
                } => Some(player),
                _ => None,
            };
            if matches!(actor, Some(PlayerExpr::Is { who }) if *who == target.reference()) {
                return required;
            }
            let env = scan_env();
            let mut walk = Walk::scan(&env, None);
            walk.required_target = Some(target);
            walk.node(node, false).ok()?;
            walk.out
                .target_uses
                .contains(&target)
                .then_some(Required(target))
        }
        Node::Seq(steps) => {
            let mut all = true;
            for (index, step) in steps.iter().enumerate() {
                // CR 701.65a: permission on the result of a missing move
                // cannot outlive the move that grants it.
                let dependent = matches!(step.verb(), Some(Verb::Permit { permit, .. })
                    if permit.cards.kept_id().and_then(|id| kept_step(&steps[..index], id))
                        .is_some_and(|moved| requires_target(moved, target)));
                all &= dependent || needs(step)? == Required(target);
            }
            if all { required } else { Some(Independent) }
        }
        Node::If {
            condition,
            then,
            otherwise,
        } => {
            let env = scan_env();
            let mut walk = Walk::scan(&env, None);
            walk.condition(condition).ok()?;
            if walk.out.target_uses.contains(&target) {
                return required;
            }
            let a = needs(then)?;
            let b = match otherwise {
                Some(other) => needs(other)?,
                None => Required(target),
            };
            if a == b { Some(a) } else { Some(Independent) }
        }
        Node::Optional { chooser, node, .. }
        | Node::Attempt {
            actor: chooser,
            node,
        } => {
            if reads_player(chooser) {
                required
            } else {
                needs(node)
            }
        }
        Node::Inspect {
            viewer,
            source: InspectSource::Search { of, .. },
            ..
        } if reads_player(viewer) || reads_player(of) => required,
        Node::Choose {
            domain:
                ChoiceDomain::Instructions {
                    options,
                    may_be_impossible: false,
                },
            ..
        } => {
            let uses = options.iter().map(needs).collect::<Option<Vec<_>>>()?;
            if uses.iter().all(|n| *n == Required(target)) {
                required
            } else {
                Some(Independent)
            }
        }
        Node::Choose { body, .. } | Node::ForEach { body, .. } => {
            if target_uses(&node.bare()).contains(&target) {
                if matches!(
                    node.unnamed(),
                    Node::ForEach {
                        over: Domain::Objects {
                            set: SetExpr::Targets { .. }
                        },
                        ..
                    }
                ) {
                    return subset;
                }
                return required;
            }
            needs(body)?;
            Some(Independent)
        }
        // CR 118.12a: an absent payer cannot pay. The unpaid branch
        // still runs, and its own operands are checked when reached. Nor can
        // anyone pay an X that is a measure of an absent object.
        Node::Pay(pay) => {
            let mut other = Pay {
                who: PlayerExpr::you(Context::Spell),
                ..pay.clone()
            };
            (other.price.0.iter_mut()).for_each(|cost| cost.x = None);
            (!target_uses(&Node::Pay(other)).contains(&target)).then_some(Independent)
        }
        _ => None,
    }
}

/// [`Amount::reads_recipient`].
pub(crate) fn reads_recipient(amount: &Amount) -> bool {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    walk.amount(amount).is_ok() && walk.reads.contains(&Ref::Recipient)
}

impl Walk<'_, '_> {
    /// Whether all the scan met is its controller, its event and the game.
    pub(super) fn source_free(&self) -> bool {
        !self.reads_links
            && self.out.target_uses.is_empty()
            && self.reads.iter().all(|reference| {
                matches!(
                    reference,
                    Ref::Controller { .. }
                        | Ref::ActivePlayer
                        | Ref::EventObject { .. }
                        | Ref::EventPlayer { .. }
                        | Ref::EventStackObject
                        | Ref::EventAmount
                        | Ref::BoundVar { .. }
                )
            })
    }
}

/// CR 113.6m, 603.4: whether a trigger's condition reads nothing of its
/// source: only its controller, its event and the game. An operand the scan
/// cannot inspect has no such proof.
pub(crate) fn source_free_condition(condition: &Cond) -> bool {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    walk.condition(condition).is_ok() && walk.source_free()
}

/// What a node reads of what happened before it (CR 608.2c, 118.12):
/// objects, players, numbers and decisions, nested reads included, but not
/// the entries it saves itself. `None` when the scan could not inspect an
/// operand, so a guard has no proof of what the node reads.
pub fn past_reads(node: &Node) -> Option<BTreeSet<Past>> {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    walk.node(node, false).ok()?;
    let own = walk.names.given;
    walk.past_reads
        .retain(|of| of.kept_id().is_none_or(|id| !own.contains(&id)));
    Some(walk.past_reads)
}

/// CR 608.2c: whether an instruction reads an entry an earlier one saved.
pub fn reads_past(node: &Node) -> bool {
    past_reads(node).is_some_and(|reads| reads.iter().any(|of| of.kept_id().is_some()))
}

/// CR 608.2c: whether an amount reads an entry an earlier step saved. One
/// the scan could not inspect counts as reading.
pub fn amount_reads_past(amount: &Amount) -> bool {
    amount_past(amount).is_none_or(|reads| reads.iter().any(|of| of.kept_id().is_some()))
}

/// The past records an amount reads; `None` for one the scan could not
/// inspect.
pub fn amount_past(amount: &Amount) -> Option<BTreeSet<Past>> {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    Walk::amount(&mut walk, amount).ok()?;
    Some(walk.past_reads)
}

/// CR 601.2c, 603.3d: whether a set or a query reads only what is known as
/// targets are announced: the game, its source and its controller. An operand
/// the scan cannot inspect has no such proof.
pub(crate) fn announced(ask: Ask<'_>) -> bool {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    let scanned = match ask {
        Ask::Things { set, .. } => walk.tested_set(set),
        Ask::Past { query } => {
            walk.history_reads(query);
            walk.history_query(query, false)
        }
        Ask::Thing { .. } | Ask::Player { .. } | Ask::Held(_) => return false,
    };
    scanned.is_ok()
        && !walk.reads_links
        && walk.out.target_uses.is_empty()
        && walk.reads.iter().all(|reference| {
            matches!(
                reference,
                Ref::Source | Ref::Controller { .. } | Ref::ActivePlayer
            )
        })
}

/// The bound variables a node reads, nested ones included, whether or not
/// the node binds them. `None` when the scan could not inspect an operand.
pub fn bound_reads(node: &Node) -> Option<BTreeSet<u32>> {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    walk.node(node, false).ok()?;
    Some(walk.bound_reads)
}

/// CR 608.2c, 608.2h: whether `amount`, read once for each member of the
/// player loop bound as `var`, reads only that member. The loop's variable
/// is its one reference: no other bound variable, no step result (a count
/// taken after an earlier member acted), and no fixed player beside the
/// member ("you", the source or its controller), a history count's actor
/// included. It counts no hidden zone by characteristics (CR 400.2, 402.3:
/// of a hand only its size is public), so no seat learns more than it can
/// see.
pub fn member_amount(var: u32, amount: &Amount) -> bool {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    // CR 608.2c: an earlier step's settled result set reads the same for
    // every member.
    let settled = |reference: &&Ref| {
        matches!(
            reference,
            Ref::Past {
                of: Past::Step { .. },
                role: StepRole::Objects,
                ..
            }
        )
    };
    Walk::amount(&mut walk, amount).is_ok()
        && walk
            .reads
            .iter()
            .filter(|reference| !settled(reference))
            .eq([&Ref::BoundVar { id: var }])
        && !amount.any_ask(|ask| ask.shows_hidden())
}

/// CR 113.6m: whether a step reads anything of the ability's own source. One
/// the scan could not inspect counts as reading.
pub(crate) fn reads_source(node: &Node) -> bool {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    walk.node(node, false).is_err() || walk.reads_links || walk.reads.contains(&Ref::Source)
}

/// Whether a zone-changing verb explicitly names this reference (CR 400.7).
/// Delayed and reflexive bodies also count for compiler antecedent admission.
pub fn references_moved_object(instructions: &[Instruction], named: Ref) -> bool {
    (instructions.iter()).any(|Instruction::Kernel { node, .. }| moves_object(node, named))
}

/// Whether `node` moves the object `named` (CR 400.7).
pub fn moves_object(node: &Node, named: Ref) -> bool {
    let mut found = false;
    visit_verbs_in(node, true, &mut |verb| {
        found = found || movement::names(verb, named)
    });
    found
}

pub(super) fn scan_env() -> Env<'static> {
    Env {
        in_combat: false,
        // A reads scan admits nothing; definition admission decides it.
        cast_options: &[],
        given: None,
        links: Links::any(),
        aura: true,
        spell_grantor: false,
        granted: false,
        context: Context::Spell,
        source_zone: FunctioningZone::Stack,
        targets: &[],
        event: None,
        announced_x: false,
        divided: false,
        paid: PaidObjects::None,
        exiles_source: false,
        chosen_counter_removal: false,
    }
}

/// A verb names the reviewed runtime surface it uses; each verb's module
/// names its own. The program adds any requirements that also depend on its
/// targets (`Definition::requirements`).
/// The capabilities a node derives, independent of where it resolves.
pub fn node_capabilities(node: &Node) -> BTreeSet<Capability> {
    let mut out = BTreeSet::new();
    visit_verbs(node, &mut |verb| {
        verb_desc(verb).capabilities(verb, &mut out)
    });
    if let Some(trigger) = node.resolution_followup() {
        out.insert(Capability::ResolutionTriggerV1);
        if matches!(trigger, Node::Reflexive { modal: Some(_), .. }) {
            out.insert(Capability::ModalChoiceV1);
        }
    }
    // CR 608.2d: a choice among public objects a player makes as the
    // instruction resolves; CR 705.1, 706.1, 608.2d: a coin flip, a die roll
    // or a random pick the match's seeded sampler settles.
    node.any_node(&mut |node| {
        if let Node::Choose {
            chooser, domain, ..
        } = node
        {
            match (chooser, domain) {
                (ChoiceBy::Decision { .. }, ChoiceDomain::Objects { .. })
                    if node.card_pick().is_some() =>
                {
                    out.insert(Capability::ResolutionCardChoiceV1);
                }
                (ChoiceBy::Decision { .. }, ChoiceDomain::Objects { set, .. })
                    if set.shown_cards().is_none() =>
                {
                    out.insert(Capability::ResolutionObjectChoiceV1);
                }
                (ChoiceBy::Each { vote: true, .. }, _) => {
                    out.insert(Capability::VoteV1);
                }
                // CR 608.2d: a yes or no for each player is no object choice.
                (ChoiceBy::Each { .. }, ChoiceDomain::Players { .. }) => {}
                (ChoiceBy::Each { .. }, _)
                | (ChoiceBy::Decision { .. }, ChoiceDomain::Division { .. }) => {
                    out.insert(Capability::ResolutionObjectChoiceV1);
                }
                (
                    ChoiceBy::Random { .. },
                    ChoiceDomain::Value {
                        kind: ValueDomain::Coin { .. },
                    },
                ) => {
                    out.insert(Capability::CoinFlipV1);
                }
                (
                    ChoiceBy::Random { .. },
                    ChoiceDomain::Value {
                        kind: ValueDomain::Die { .. },
                    },
                ) => {
                    out.insert(Capability::DiceRollV1);
                }
                (
                    ChoiceBy::Random { .. },
                    ChoiceDomain::Objects { .. } | ChoiceDomain::Players { .. },
                ) => {
                    out.insert(Capability::RandomChoiceV1);
                }
                _ => {}
            }
        }
        false
    });
    if node.uses_continuation() {
        out.insert(Capability::KernelControlV1);
    }
    out
}

/// Calls `visit` for every verb of a node, in written order.
pub fn visit_verbs<'a>(node: &'a Node, visit: &mut impl FnMut(&'a Verb)) {
    visit_verbs_in(node, false, visit);
}

fn visit_verbs_in<'a>(node: &'a Node, enter_triggers: bool, visit: &mut impl FnMut(&'a Verb)) {
    match node {
        Node::Do(verb) => visit(verb),
        Node::Pay(_) | Node::Read { .. } => {}
        Node::Seq(nodes) => nodes
            .iter()
            .for_each(|node| visit_verbs_in(node, enter_triggers, visit)),
        Node::If {
            then, otherwise, ..
        } => {
            visit_verbs_in(then, enter_triggers, visit);
            if let Some(otherwise) = otherwise {
                visit_verbs_in(otherwise, enter_triggers, visit);
            }
        }
        Node::Keep { node, .. } | Node::Optional { node, .. } | Node::Attempt { node, .. } => {
            visit_verbs_in(node, enter_triggers, visit)
        }
        Node::Choose {
            domain: ChoiceDomain::Instructions { options, .. },
            body,
            ..
        } => {
            for option in options {
                visit_verbs_in(option, enter_triggers, visit);
            }
            visit_verbs_in(body, enter_triggers, visit)
        }
        Node::BindObjects { body, .. }
        | Node::ForEach { body, .. }
        | Node::Choose { body, .. }
        | Node::Perform { body, .. }
        | Node::Inspect { body, .. }
        | Node::Repeat { body, .. } => visit_verbs_in(body, enter_triggers, visit),
        Node::Delayed { .. } | Node::Reflexive { .. } if enter_triggers => {
            for Instruction::Kernel { node, .. } in
                (node.created_programs()).flat_map(|program| &program.instructions)
            {
                visit_verbs_in(node, enter_triggers, visit);
            }
        }
        Node::Delayed { .. } | Node::Reflexive { .. } => {}
    }
}
