//! CR 611.2c, 613.1b, 613.7b, 608.2b-c: resolve fixed recipients and
//! commit one effect for the complete captured set.
//!
//! The shared executor captures legal announced objects, the exact ability
//! source, an event-bound object, an attached host or a matching battlefield
//! set. The checker proves each is a battlefield incarnation, so the capture
//! keeps only those still there: one that left is a new object (CR 400.7)
//! and one that arrives later cannot join the capture (CR 611.2c).
//!
//! Each change of the KIR verb becomes one resolved change in the same
//! order: layer 2 fixes its one live player (or each member's owner),
//! layer 4 adds card types,
//! adds or sets subtypes or gives all creature types, layer 5 sets colors,
//! layer 6 adds keywords or removes all abilities, layer 7b sets either
//! base stat and layer 7c adds a signed delta. Every amount is read once,
//! as the effect begins (CR 107.3, 608.2h, 611.2c-d, 613.1, 613.4).
//! Counters survive expiry (CR 122.2). `until` ends the effect at cleanup,
//! at the beginning of the controller's next turn (including a skipped
//! seat, CR 800.4m), the first time its "as long as" bound is false
//! (CR 611.2b, 702.26f), or never.
//!
//! CR 305.2 and 613.11: the checked additional-land-plays verb adds a
//! fixed allowance for its controller this turn. Normal main-phase
//! timing, actual land-play counts and cleanup continue to govern play.
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::*;
use mtg_contracts::kir::{Amount, Change, CopyException, Stat};

impl RulesTxn {
    /// A change with nothing to read, as it resolves for `members`
    /// captured objects; `None` when it reads an amount or a player.
    #[inline]
    pub(in crate::engine) fn fixed_resolved_change(
        change: &Change,
        members: usize,
    ) -> Result<Option<ResolvedChange>, String> {
        fixed_resolved_change(change, members)
    }

    /// Whether any amount of `change` reads the announced X.
    #[inline]
    pub(in crate::engine) fn reads_announced_x(change: &Change) -> bool {
        reads_announced_x(change)
    }

    /// CR 611.2c, 113.10a: the position of the executing grant step that
    /// `is_step` picks in the stack item's face's
    /// `Definition::grant_steps`. Equal steps grant equal abilities, so
    /// the first equal one names it.
    #[inline]
    pub(in crate::engine) fn grant_step(
        &self,
        stack_id: StackId,
        is_step: impl Fn(&Verb) -> bool,
    ) -> Result<u32, String> {
        grant_step(self, stack_id, is_step)
    }

    /// The face whose `Definition::grant_steps` the stack item's grant
    /// steps are read from: its grantor's, else its program's.
    #[inline]
    pub(in crate::engine) fn grant_face(
        &self,
        stack_id: StackId,
    ) -> Result<crate::engine::copiable_identity::ValuesKey, String> {
        grant_face(self, stack_id)
    }

    /// CR 707.2, 707.2b, 611.2c: the one recipient becomes a copy of
    /// `original`'s copiable values as they are now, with the resolving
    /// `entry`'s `exceptions` (CR 707.9); an original no longer on the
    /// battlefield is not copied.
    #[inline]
    pub(in crate::engine) fn copy_effect(
        &self,
        targets: &[ObjectId],
        original: Option<ObjectId>,
        exceptions: &[CopyException],
        entry: &StackInstance,
    ) -> Result<Option<ResolvedEffectKind>, String> {
        copy_effect(self, targets, original, exceptions, entry)
    }

    #[inline]
    pub(in crate::engine) fn continuous_kind(
        &self,
        frame: &Resolving,
        verb: &Verb,
    ) -> Result<Option<ResolvedEffectKind>, String> {
        continuous_kind(self, frame, verb)
    }

    /// A signed delta: its magnitude, a count or X, is never negative.
    #[inline]
    fn continuous_amount(&self, frame: &Resolving, amount: &Amount) -> Result<Quantity, String> {
        continuous_amount(self, frame, amount)
    }

    #[inline]
    pub(in crate::engine) fn kernel_continuous(
        &mut self,
        frame: Resolving,
        verb: &Verb,
        source_block: u32,
    ) -> Result<(), String> {
        kernel_continuous(self, frame, verb, source_block)
    }
}

#[inline]
fn grant_face(
    txn: &RulesTxn,
    stack_id: StackId,
) -> Result<crate::engine::copiable_identity::ValuesKey, String> {
    let entry = txn.entry(stack_id)?;
    match entry.kind.grantor_key() {
        Some(key) => Ok(key),
        None => entry.program_key(),
    }
}

fn fixed_resolved_change(
    change: &Change,
    members: usize,
) -> Result<Option<ResolvedChange>, String> {
    let fixed = |amount: &Amount| amount.as_fixed().cloned();
    Ok(Some(match change {
        Change::PowerToughness { power, toughness } => {
            let (Some(power), Some(toughness)) = (fixed(power), fixed(toughness)) else {
                return Ok(None);
            };
            ResolvedChange::PowerToughness {
                deltas: vec![VisiblePtDelta { power, toughness }; members],
            }
        }
        Change::SetPowerToughness { power, toughness } => {
            let stat = |amount: &Option<Amount>| match amount {
                None => Ok(None),
                Some(amount) => fixed(amount).map(Some).ok_or(()),
            };
            let (Ok(power), Ok(toughness)) = (stat(power), stat(toughness)) else {
                return Ok(None);
            };
            ResolvedChange::SetPowerToughness { power, toughness }
        }
        Change::AddKeywords { keywords } => ResolvedChange::AddKeywords {
            keywords: keywords.clone(),
        },
        // CR 702.16a: listed colours are fixed; a chosen one is read only
        // by `nested_continuous_kind` (CR 608.2d).
        Change::ColorProtection { colors } => match colors.listed() {
            Some(_) => ResolvedChange::AddKeywords {
                keywords: change.possible_keywords(),
            },
            None => return Ok(None),
        },
        Change::RemoveAllAbilities { except_own_grants } => ResolvedChange::RemoveAllAbilities {
            except_own_grants: *except_own_grants,
        },
        Change::Colors { op, colors } => match colors.listed() {
            Some(colors) => ResolvedChange::Colors {
                op: *op,
                colors: colors.to_vec(),
            },
            // CR 608.2d: read only by `nested_continuous_kind`.
            None => return Ok(None),
        },
        Change::AddTypes { kinds } => ResolvedChange::AddTypes {
            kinds: kinds.clone(),
        },
        Change::Subtypes {
            op,
            family,
            subtypes,
        } => ResolvedChange::Subtypes {
            op: *op,
            family: *family,
            subtypes: subtypes.clone(),
        },
        Change::AllCreatureTypes => ResolvedChange::AllCreatureTypes,
        Change::Controller { .. } | Change::Copy { .. } => return Ok(None),
        Change::RemoveKeywords { .. }
        | Change::ForbidKeywords { .. }
        | Change::GrantAbility { .. }
        | Change::AddSupertype { .. }
        | Change::SetCardTypes { .. }
        | Change::RemoveCardTypes { .. } => {
            return Err("resolving continuous change has no audited executor".into());
        }
    }))
}
fn grant_step(
    txn: &RulesTxn,
    stack_id: StackId,
    is_step: impl Fn(&Verb) -> bool,
) -> Result<u32, String> {
    let step = txn
        .face_definition(txn.grant_face(stack_id)?)?
        .grant_steps()
        .into_iter()
        .position(|(_, step)| is_step(step))
        .ok_or("resolving grant step is not on its face")?;
    u32::try_from(step).map_err(|_| "grant step limit".into())
}
fn reads_announced_x(change: &Change) -> bool {
    fn reads(amount: &Amount) -> bool {
        match amount {
            Amount::Var {
                of: Ref::AnnouncedX,
            } => true,
            Amount::Times { of, .. } => reads(of),
            _ => false,
        }
    }
    match change {
        Change::PowerToughness { power, toughness } => reads(power) || reads(toughness),
        Change::SetPowerToughness { power, toughness } => power.iter().chain(toughness).any(reads),
        _ => false,
    }
}
fn continuous_kind(
    txn: &RulesTxn,
    frame: &Resolving,
    verb: &Verb,
) -> Result<Option<ResolvedEffectKind>, String> {
    let Verb::Continuous { what, changes, .. } = verb else {
        return Err("unexpected continuous effect".into());
    };
    let entry = txn.entry(frame.stack_id)?;
    let spell = txn.stack_spell_target(frame, what)?;
    let mut targets = match what {
        SetExpr::One {
            object: Ref::Source,
        } => vec![entry.source_id()?],
        SetExpr::One {
            object: Ref::Target { slot },
        } => {
            if frame.legal_targets.get(*slot as usize) != Some(&true) {
                return Ok(None);
            }
            // CR 109.2b: the spell arm of a checked target is a live stack
            // object.
            if let Some(spell) = spell {
                vec![spell.source.ok_or("missing continuous effect target")?]
            } else {
                vec![
                    *txn.bound_object_target(entry, *slot as usize)
                        .ok_or("missing continuous effect target")?,
                ]
            }
        }
        SetExpr::One {
            object: Ref::EventObject { role },
        } => entry
            .kind
            .event_binding()?
            .live_object(txn, *role)
            .into_iter()
            .collect(),
        SetExpr::One {
            object: Ref::AttachedTo,
        } => txn.source_host(entry)?.into_iter().collect(),
        // CR 603.7c, 611.2c: fix the layer-2 recipient from the delayed
        // invocation's live captured incarnation as the effect begins.
        SetExpr::Captured {} => txn.resolution_capture_members(frame)?,
        SetExpr::Matching { zone, filter } => txn.kernel_set(frame, zone, filter)?.0,
        // CR 608.2b: only the announced objects still legal, every member
        // of a variable occurrence included.
        SetExpr::Targets { slots } => txn.legal_kernel_object_targets(frame, slots)?,
        SetExpr::EventMembers { role } => {
            let StackKind::Triggered { witness, .. } = &entry.kind else {
                return Err("event members outside a triggered ability".into());
            };
            witness.live_event_members(txn, *role)?
        }
        _ => return Err("unexpected continuous effect operand".into()),
    };
    // CR 208.3a, 611.2c: capture the permanent even when it has no P/T.
    // Whether a P/T change applies is determined in layer 7. Every set
    // the checker admits names battlefield incarnations or a spell, so
    // this drops only one that has left since it was named: a new object
    // (CR 400.7) that the effect never affects (CR 611.2c).
    targets.retain(|&object| {
        txn.current(object)
            .is_ok_and(|o| o.present_on_battlefield())
            || spell.is_some_and(|spell| spell.source == Some(object))
    });
    if targets.is_empty() {
        return Ok(None);
    }
    // CR 608.2b, 400.7: an announced original still legal, or the source,
    // still on the battlefield, is copied.
    if let [Change::Copy { of, exceptions }] = changes.as_slice() {
        let original = match of {
            Ref::Target { slot } => {
                let slot = *slot as usize;
                if frame.legal_targets.get(slot) != Some(&true) {
                    return Ok(None);
                }
                Some(
                    *txn.bound_object_target(entry, slot)
                        .ok_or("missing copy original")?,
                )
            }
            Ref::Source => Some(entry.source_id()?),
            _ => return Err("unaudited copy original".into()),
        };
        return txn.copy_effect(&targets, original, exceptions, entry);
    }
    let announced_x = if changes.iter().any(RulesTxn::reads_announced_x) {
        let x = txn.announced_x(entry)?.ok_or("missing announced X")?;
        if x.is_negative() {
            return Err("negative announced X".into());
        }
        Some(x)
    } else {
        None
    };
    let mut resolved = Vec::with_capacity(changes.len());
    for change in changes {
        resolved.push(match change {
            // CR 108.3: each member's owner, whom the layer reads.
            Change::Controller {
                player:
                    PlayerExpr::OwnerOf {
                        object: Ref::Recipient,
                    },
            } => ResolvedChange::Owners,
            Change::Controller { player } => {
                let players = txn.kernel_players(frame, player)?;
                let [player] = players.as_slice() else {
                    return Ok(None);
                };
                if !txn.is_live(*player) {
                    return Ok(None);
                }
                ResolvedChange::Controller { player: *player }
            }
            // CR 608.2h, 611.2c: a count or X is read once, as the
            // effect begins; the delta keeps that value. CR 107.1b,
            // 701.10b: a member's own stat is read for each member, sign
            // kept, before any member changes.
            Change::PowerToughness { power, toughness } => {
                let shared = |delta: &Amount, axis| -> Result<Option<Quantity>, String> {
                    if delta.is_recipient_signed_stat(axis) {
                        return Ok(None);
                    }
                    txn.continuous_amount(frame, delta).map(Some)
                };
                let same_count = power == toughness
                    && !power.is_recipient_signed_stat(Stat::Power)
                    && !toughness.is_recipient_signed_stat(Stat::Toughness);
                let power = shared(power, Stat::Power)?;
                let toughness = if same_count {
                    power.clone()
                } else {
                    shared(toughness, Stat::Toughness)?
                };
                let deltas = targets
                    .iter()
                    .map(|&member| {
                        let c = txn.characteristics(member)?;
                        let own = |shared: &Option<Quantity>, stat: Option<&Quantity>| {
                            shared
                                .clone()
                                .unwrap_or_else(|| stat.cloned().unwrap_or_default())
                        };
                        Ok(VisiblePtDelta {
                            power: own(&power, c.power.as_ref()),
                            toughness: own(&toughness, c.toughness.as_ref()),
                        })
                    })
                    .collect::<Result<_, String>>()?;
                ResolvedChange::PowerToughness { deltas }
            }
            // CR 611.2d: a shared base stat is read once; it can't be
            // negative (CR 107.1b).
            Change::SetPowerToughness { power, toughness } => {
                let stat = |amount: &Option<Amount>| -> Result<Option<Quantity>, String> {
                    let Some(amount) = amount else {
                        return Ok(None);
                    };
                    let value = txn.kernel_amount(frame, amount)?;
                    if amount.as_fixed().is_none() && value.is_negative() {
                        return Err("negative shared base stat".into());
                    }
                    Ok(Some(value))
                };
                ResolvedChange::SetPowerToughness {
                    power: stat(power)?,
                    toughness: stat(toughness)?,
                }
            }
            // CR 113.10a, 611.2c: the grant names its step; the ability
            // stays in the face's KIR.
            Change::GrantAbility { .. } => ResolvedChange::GrantAbility {
                step: txn.grant_step(frame.stack_id, |step| step == verb)?,
            },
            change => RulesTxn::fixed_resolved_change(change, targets.len())?
                .ok_or("unexpected continuous change operand")?,
        });
    }
    Ok(Some(ResolvedEffectKind::Continuous {
        targets,
        changes: resolved,
        announced_x,
    }))
}
fn copy_effect(
    txn: &RulesTxn,
    targets: &[ObjectId],
    original: Option<ObjectId>,
    exceptions: &[CopyException],
    entry: &StackInstance,
) -> Result<Option<ResolvedEffectKind>, String> {
    let [target] = targets else {
        return Err("copy effect names one recipient".into());
    };
    let Some(original) = original.filter(|&o| txn.is_battlefield_object(o)) else {
        return Ok(None);
    };
    let mut values = CopiedValues::of(txn, original)?;
    for exception in exceptions {
        match exception {
            // CR 707.9a, 113.7a: the printed activated ability resolving,
            // read from the values it was activated from.
            CopyException::ThisAbility {} => {
                let StackKind::Activated {
                    ability: ActivatedAbilityIdentity::Printed { index },
                    ..
                } = entry.kind
                else {
                    return Err("this ability names no printed activated ability".into());
                };
                let ability = AbilityKey {
                    key: entry.program_key()?,
                    index,
                };
                // CR 708.2: face-down values have no abilities to add to.
                if let CopiedValues::Card { gained, .. } = &mut values {
                    gained.push(ability);
                }
            }
            CopyException::Types { .. }
            | CopyException::Keywords { .. }
            | CopyException::Subtypes { .. }
            | CopyException::BasePowerToughness { .. } => {
                return Err("a resolved copy changes no characteristics".into());
            }
        }
    }
    Ok(Some(ResolvedEffectKind::Copy {
        target: *target,
        values,
    }))
}
fn continuous_amount(
    txn: &RulesTxn,
    frame: &Resolving,
    amount: &Amount,
) -> Result<Quantity, String> {
    if let Some(value) = amount.as_fixed() {
        return Ok(value.clone());
    }
    let (negated, magnitude) = amount.sign_split();
    let mut value = txn.kernel_amount(frame, magnitude)?;
    if value.is_negative() {
        return Err("negative pump count".into());
    }
    if negated {
        value = {
            let mut result = Quantity::zero();
            result.subtract(&value);
            result
        };
    }
    Ok(value)
}
fn kernel_continuous(
    txn: &mut RulesTxn,
    frame: Resolving,
    verb: &Verb,
    source_block: u32,
) -> Result<(), String> {
    let Verb::Continuous { until, .. } = verb else {
        return Err("unexpected continuous effect verb".into());
    };
    let Some(kind) = txn.continuous_kind(&frame, verb)? else {
        return txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
    };
    txn.commit_resolved_effect(frame, kind, until, source_block)
}
