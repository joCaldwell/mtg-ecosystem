//! Token creation, card copies, and token-group validation.

use mtg_contracts::{
    CardFace, CardKind,
    kir::{self, Amount, Evaluated, Node, Resolved, SetExpr, Verb},
};

use super::super::super::Task;
use super::super::{ResultObject, StepResult, movement::origins::one_present};
use crate::engine::{
    BatchCause, CounterAmount, EventGroup, InstructionOutcome, ObjectId, ProposedEvent, Quantity,
    RulesTxn, TokenCreationSpec, Zone, resolution_triggers, tokens,
};

/// CR 111.1, 608.2h: positive proposals and their player-action ordinals,
/// evaluated together before any entry changes the battlefield.
pub(in crate::engine::kir::control::evaluated) struct TokenCreations {
    pub(in crate::engine::kir::control::evaluated) events: Vec<ProposedEvent>,
    members: Vec<u32>,
}

pub(in crate::engine::kir::control::evaluated) fn token_creations(
    txn: &RulesTxn,
    task: &Task,
    operands: Evaluated<'_>,
) -> Result<Option<TokenCreations>, String> {
    let Evaluated::Tokens {
        controller,
        parts,
        tapped,
        attacking,
        counters,
        attached,
    } = operands
    else {
        return Err("expected token creation operands".into());
    };
    let source = txn.entry(txn.kernel_root()?.stack_id)?.source;
    let members = txn.player_action_members(task)?;
    let mut wave = TokenCreations {
        events: vec![],
        members: vec![],
    };
    let mut read = |reader: &Task, distributed: bool| -> Result<bool, String> {
        let Resolved::Present(creators) = txn.evaluated_players(reader, controller)? else {
            return Ok(false);
        };
        let attack = txn.evaluated_entry_attack(reader, attacking)?;
        // CR 303.4i: attached to nothing, an Aura token isn't created.
        let host = match attached {
            Some(host) => match one_present(txn, reader, host)? {
                Some(host) => Some(host),
                None => return Ok(true),
            },
            None => None,
        };
        let mut given = Vec::new();
        for entry in counters {
            // CR 107.1b, 107.2: a number below zero, or none, is zero.
            if let Resolved::Present(amount) = txn.number(reader, &entry.amount)?
                && amount > Quantity::zero()
            {
                given.push(CounterAmount {
                    counter: entry.counter.clone(),
                    amount,
                });
            }
        }
        let mut recipes = Vec::new();
        for part in parts {
            let Resolved::Present(count) = txn.number(reader, &part.count)? else {
                continue;
            };
            if count <= Quantity::zero() {
                continue;
            }
            let Some(spec) = token_spec(txn, reader, &part.token)? else {
                return Ok(false);
            };
            recipes.push((count.to_u32().unwrap_or(u32::MAX), spec));
        }
        for controller in creators {
            for (count, spec) in &recipes {
                if distributed && matches!(spec, TokenCreationSpec::Copy { .. }) {
                    wave.members
                        .push(*reader.iterations.last().ok_or("missing creation member")?);
                }
                wave.events.push(ProposedEvent::CreateTokens {
                    controller,
                    source,
                    count: *count,
                    spec: spec.clone(),
                    tapped,
                    attacking: attack,
                    counters: given.clone(),
                    attached: host,
                });
            }
        }
        Ok(true)
    };
    if let Some(members) = members {
        for (_, member) in &members {
            read(member, true)?;
        }
    } else if let Some(members) = txn.object_action_members(task)? {
        // CR 608.2f, 707.2: each object member's copy joins the one event;
        // a member that has left is copied by nobody.
        for (_, member) in &members {
            read(member, false)?;
        }
    } else if !read(task, false)? {
        return Ok(None);
    }
    Ok(Some(wave))
}

impl RulesTxn {
    /// CR 608.2c: bind the entire ordered creation to the performing node.
    #[inline]
    pub(in crate::engine) fn validate_token_group(
        &self,
        task: &Task,
        cause: &BatchCause,
        group: &EventGroup,
    ) -> Result<(), String> {
        validate_token_group(self, task, cause, group)
    }
}

fn validate_token_group(
    txn: &RulesTxn,
    task: &Task,
    cause: &BatchCause,
    group: &EventGroup,
) -> Result<(), String> {
    let (Node::Do(verb), block) = txn.node_at(task)? else {
        return Err("missing creation verb".into());
    };
    let (_, operands) = verb.row().evaluated.ok_or("missing creation operands")?;
    let frame = txn.kernel_root()?;
    let payer = txn.entry(frame.stack_id)?.controller;
    let wave = token_creations(txn, task, operands)?.ok_or("absent creation operands")?;
    // CR 119.4, 614.12a: only a copy's entry payment can precede the group.
    let group = if let EventGroup::Ordered { children } = group {
        let (last, payments) = children.split_last().ok_or("empty copy payment")?;
        let copy = matches!(verb, Verb::CreateTokens { parts, .. } if kir::TokenPart::sole_copy(parts).is_some());
        let paid = |g: &EventGroup| {
            matches!(g, EventGroup::Occurrence {
            proposed: ProposedEvent::LoseLife { player, .. }
        } if *player == payer)
        };
        if !copy || payments.is_empty() || !payments.iter().all(paid) {
            return Err("invalid token entry payment".into());
        }
        last
    } else {
        group
    };
    if *cause != txn.instruction_cause(frame, block)?
        || !matches!(group, EventGroup::Simultaneous { occurrences } if *occurrences == wave.events)
    {
        return Err("token creation differs from its step".into());
    }
    Ok(())
}

fn token_spec(
    txn: &RulesTxn,
    task: &Task,
    token: &kir::TokenSpec,
) -> Result<Option<TokenCreationSpec>, String> {
    // CR 111.1, 707.2: a copy reads its original as the step is performed
    // (`RulesTxn::copied_original`). The checker admits a copy for its one
    // controller only.
    let spec = match token {
        kir::TokenSpec::Copy {
            original,
            exceptions,
        } => {
            let original = txn.copied_original(txn.kernel_root()?, Some(task), original)?;
            let Some(original) = original else {
                return Ok(None);
            };
            // CR 111.5: no token is a copy of an instant or sorcery card.
            let view = txn.token_copy_view(original)?;
            let face = (view.definition.face(view.face)).ok_or("card has no selected face")?;
            let kinds = [CardKind::Instant, CardKind::Sorcery];
            if (kinds.iter()).any(|kind| face.characteristics.has_type(*kind)) {
                return Ok(None);
            }
            TokenCreationSpec::Copy {
                original,
                exceptions: exceptions.clone(),
            }
        }
        // CR 608.2h: a computed power or toughness is determined once, as
        // the tokens are created; CR 107.2: a number that can't be
        // determined is 0.
        kir::TokenSpec::Recipe(recipe) if !recipe.evaluated() => {
            let stat = |amount: &Option<Amount>| -> Result<Quantity, String> {
                Ok(match amount {
                    Some(amount) => match txn.number(task, amount)? {
                        Resolved::Present(value) => value,
                        Resolved::Absent(_) => Quantity::zero(),
                    },
                    None => Quantity::zero(),
                })
            };
            let (power, toughness) = (stat(&recipe.power)?, stat(&recipe.toughness)?);
            TokenCreationSpec::Recipe {
                token: Box::new(recipe.with_stats(power, toughness)),
            }
        }
        kir::TokenSpec::Recipe(recipe) => TokenCreationSpec::Recipe {
            token: Box::new(recipe.clone()),
        },
    };
    Ok(Some(spec))
}

pub(in crate::engine::kir::control::evaluated) fn perform_tokens(
    txn: &mut RulesTxn,
    task: &Task,
    operands: Evaluated<'_>,
    block: u32,
) -> Result<(), String> {
    let empty = InstructionOutcome::Effect { actual: None };
    let Some(TokenCreations { events, members }) = token_creations(txn, task, operands)? else {
        return txn.complete_evaluated(task, None, [empty]);
    };
    let performed = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    if events.is_empty() {
        return txn.complete_evaluated(task, Some(performed), [empty]);
    }
    let distributed = !members.is_empty();
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    let actuals = txn.create_evaluated_tokens(events, (cause, task))?;
    // CR 111.1, 614.1: the step's objects are the tokens it
    // created, however many a replacement made, and its events are their
    // creations (CR 603.12: "When you do" reads the first).
    let mut result = performed;
    for (occurrence, actual) in &actuals {
        let Some(creation) = resolution_triggers::created_by(actual) else {
            continue;
        };
        // CR 614.16: the final path component indexes the simultaneous
        // proposals, even when an ordered payment precedes the group.
        if !result.events.contains(occurrence) {
            result.events.push(occurrence.clone());
        }
        result
            .amount
            .as_mut()
            .expect("token count")
            .add(&Quantity::from(creation.objects.len() as i64));
        result
            .objects
            .extend(creation.objects.iter().copied().map(|object| ResultObject {
                components: Vec::new(),
                prior: object,
                successor: None,
                controller_before: creation.controller,
                destination: None,
                public_card: None,
                last_known: None,
            }));
        if distributed {
            let index = *occurrence
                .path
                .last()
                .ok_or("missing creation occurrence")? as usize;
            let ordinal = *members.get(index).ok_or("missing creation member")?;
            let mut member = task.clone();
            member.iterations.push(ordinal);
            txn.record_result(&member, result)?;
            result = StepResult {
                amount: Some(Quantity::zero()),
                ..StepResult::default()
            };
        }
    }
    if actuals.is_empty() {
        return txn.complete_evaluated(task, Some(result), [empty]);
    }
    txn.complete_evaluated(
        task,
        (!distributed).then_some(result),
        actuals
            .into_iter()
            .map(|(_, actual)| InstructionOutcome::Effect {
                actual: Some(actual),
            }),
    )
}

/// CR 707.12: the controller creates `count` copies of each card `what`
/// still finds, each in that card's zone (exile), with that card's printed
/// values. No object moves and no token is created; the step's objects are
/// the copies, which a later play of this instruction may cast. An uncast
/// copy ceases to exist at the next check (CR 704.5e).
pub(in crate::engine::kir::control::evaluated) fn perform_card_copies(
    txn: &mut RulesTxn,
    task: &Task,
    what: &SetExpr,
    count: &Amount,
    block: u32,
) -> Result<(), String> {
    let empty = InstructionOutcome::Effect { actual: None };
    let mut result = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    let (Resolved::Present(originals), Resolved::Present(count)) =
        (txn.evaluated_objects(task, what)?, txn.number(task, count)?)
    else {
        return txn.complete_evaluated(task, Some(result), [empty]);
    };
    let originals: Vec<_> = originals
        .into_iter()
        .filter(|&id| {
            !txn.state.rules.tokens.contains_key(&id.card)
                && txn.current(id).is_ok_and(|o| o.zone == Zone::Exile)
        })
        .collect();
    let each = count.to_u32().unwrap_or(u32::MAX);
    let total = each.saturating_mul(originals.len() as u32);
    if total == 0 {
        return txn.complete_evaluated(task, Some(result), [empty]);
    }
    txn.check_token_capacity(total)?;
    let BatchCause::Instruction {
        source: Some(source),
        stack_id,
        cursor,
        player: controller,
        ..
    } = txn.instruction_cause(txn.kernel_root()?, block)?
    else {
        return Err("card copy outside an instruction".into());
    };
    let program_key = txn.printed_key(txn.entry(stack_id)?)?;
    for original in originals {
        let card_oracle_id = txn
            .state
            .rules
            .cards
            .get(&original.card)
            .ok_or("card copy original has no card")?
            .oracle_id
            .clone();
        let printed = txn.physical_definition(original.card)?.clone();
        for _ in 0..each {
            let card = txn.next_token_card()?;
            txn.insert_token_definition(
                card,
                controller,
                tokens::TokenIdentity {
                    source: Some(source),
                    origin: Some(tokens::TokenOrigin {
                        stack_id,
                        key: crate::engine::emblems::ProgramKey::Face(program_key),
                        instruction: cursor,
                        path: task.path.clone(),
                    }),
                    replaced_by: None,
                    spec: tokens::TokenTemplate::CardCopy {
                        original,
                        card_oracle_id: card_oracle_id.clone(),
                    },
                    definition: Some(tokens::token_copy_definition(&printed, card)),
                },
            );
            let id = ObjectId {
                card,
                face: CardFace::Front,
                incarnation: 0,
            };
            let object =
                txn.new_zone_object(id, controller, Zone::Exile, None, None, &Default::default());
            txn.rules_mut().objects.insert(card, object);
            result.objects.push(ResultObject {
                components: Vec::new(),
                prior: id,
                successor: None,
                controller_before: controller,
                destination: None,
                public_card: None,
                last_known: None,
            });
        }
    }
    result
        .amount
        .as_mut()
        .expect("copy count")
        .add(&Quantity::from(i64::from(total)));
    txn.complete_evaluated(task, Some(result), [empty])
}
