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
//! base stat, layer 7c adds a signed delta and layer 7d switches the two
//! stats. Every amount is read once,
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
use mtg_contracts::kir::{Amount, Change, CopyChange, Fixed, Lasting, SubtypesValue};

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

    /// CR 707.2, 707.2b, 611.2c: the one recipient becomes a copy of
    /// `original`'s copiable values as they are now, with the resolving
    /// `entry`'s `exceptions` (CR 707.9); an original no longer on the
    /// battlefield is not copied.
    #[inline]
    pub(in crate::engine) fn copy_effect(
        &self,
        targets: &[ObjectId],
        original: Option<ObjectId>,
        exceptions: &[CopyChange],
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
        Change::PlayerProtection { .. } | Change::KeywordsAmong { .. } => return Ok(None),
        Change::QualityProtection { qualities } if qualities.iter().any(Pred::reads_answer) => {
            return Ok(None);
        }
        Change::QualityProtection { qualities } => ResolvedChange::QualityProtection {
            qualities: qualities.clone(),
        },
        Change::ColorProtection { colors } => match colors.listed() {
            Some(_) => ResolvedChange::AddKeywords {
                keywords: (change.possible_keywords().into_iter())
                    .map(Keyword::from)
                    .collect(),
            },
            None => return Ok(None),
        },
        Change::RemoveKeywords { keywords } => ResolvedChange::RemoveKeywords {
            keywords: keywords.clone(),
        },
        Change::ForbidKeywords { keywords } => ResolvedChange::ForbidKeywords {
            keywords: keywords.clone(),
        },
        Change::RemoveAllAbilities => ResolvedChange::RemoveAllAbilities,
        Change::Colors { op, colors } => match colors.listed() {
            Some(colors) => ResolvedChange::Colors {
                op: *op,
                colors: colors.to_vec(),
            },
            // CR 608.2d: read only by `nested_continuous_kind`.
            None => return Ok(None),
        },
        // CR 608.2d: read only by `nested_continuous_kind`.
        Change::Subtypes {
            subtypes: SubtypesValue::Chosen { .. },
            ..
        } => return Ok(None),
        Change::AddSupertype { .. }
        | Change::RemoveSupertype { .. }
        | Change::AddTypes { .. }
        | Change::Subtypes { .. }
        | Change::AllCreatureTypes
        | Change::SetCardTypes { .. }
        | Change::RemoveCardTypes { .. } => ResolvedChange::Types {
            types: change.clone(),
        },
        Change::SwitchPowerToughness => ResolvedChange::SwitchPowerToughness,
        Change::MultiplyPowerToughness { .. } | Change::Controller { .. } | Change::Copy { .. } => {
            return Ok(None);
        }
        Change::Name { .. } | Change::GrantAbility { .. } | Change::AbilitiesOf { .. } => {
            return Err("resolving continuous change has no audited executor".into());
        }
    }))
}
/// CR 608.2h, 702.1c: each instance of `family` that `objects` have, once.
pub(in crate::engine::kir) fn keywords_among(
    txn: &RulesTxn,
    objects: &[ObjectId],
    family: KeywordAbility,
) -> Result<ResolvedChange, String> {
    let mut keywords: Vec<Keyword> = vec![];
    for object in objects {
        for keyword in txn.current_keyword_values(*object)? {
            if keyword.name.counts_as(family) && !keywords.contains(&keyword) {
                keywords.push(keyword);
            }
        }
    }
    Ok(ResolvedChange::AddKeywords { keywords })
}
fn grant_step(
    txn: &RulesTxn,
    stack_id: StackId,
    is_step: impl Fn(&Verb) -> bool,
) -> Result<u32, String> {
    let step = txn
        .face_definition(txn.entry(stack_id)?.program_key()?)?
        .grant_steps()
        .into_iter()
        .position(|(_, step)| is_step(step))
        .ok_or("resolving grant step is not on its face")?;
    u32::try_from(step).map_err(|_| "grant step limit".into())
}
fn reads_announced_x(change: &Change) -> bool {
    fn reads(amount: &Amount) -> bool {
        amount.is_announced_x() || amount.parts().any(reads)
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
    let Verb::Continuous(Lasting {
        hold: Fixed { what, .. },
        changes,
    }) = verb
    else {
        return Err("unexpected continuous effect".into());
    };
    let entry = txn.entry(frame.stack_id)?;
    let spell = txn.stack_spell_target(frame, what)?;
    let mut targets = match what {
        SetExpr::One {
            object: Ref::Source,
        } => vec![entry.source_id()?],
        SetExpr::One {
            object: Ref::Target { slot, member },
        } => {
            if !frame.legal(TargetUse::of(slot, member)) {
                return Ok(None);
            }
            // CR 109.2b: the spell arm of a checked target is a live stack
            // object.
            if let Some(spell) = spell {
                vec![spell.source.ok_or("missing continuous effect target")?]
            } else {
                vec![
                    (entry.targets.object(TargetUse::of(slot, member)))
                        .ok_or("missing continuous effect target")?,
                ]
            }
        }
        SetExpr::One {
            object: Ref::EventObject { role },
        } => entry
            .kind
            .event_binding()?
            .live_object(txn, *role)?
            .into_iter()
            .collect(),
        SetExpr::One {
            object: Ref::AttachedTo,
        } => txn.source_host(entry)?.into_iter().collect(),
        // CR 603.7c, 611.2c: fix the layer-2 recipient from the delayed
        // invocation's live taken incarnation as the effect begins.
        SetExpr::Past {
            of: Past::Step { id },
            reached: None,
            filter,
        } => match txn.taken_entry(frame, *id)? {
            Some(taken) => {
                let binder = Binder::resolving(txn, frame, None)?;
                match binder.bind(txn, filter)? {
                    Resolved::Present(is) => is.among(txn, taken.live(txn))?,
                    Resolved::Absent(_) => vec![],
                }
            }
            None => return Err("continuous effect over an untaken entry".into()),
        },
        set @ SetExpr::Matching { .. } => txn.kernel_set(frame, set)?,
        // CR 608.2b: only the announced objects still legal, every member
        // of a variable occurrence included.
        SetExpr::Targets { slots } => txn.legal_kernel_object_targets(frame, slots)?,
        SetExpr::Past {
            of: Past::Event { role },
            ..
        } => {
            let StackKind::Triggered {
                witness, binding, ..
            } = &entry.kind
            else {
                return Err("event members outside a triggered ability".into());
            };
            witness.live_event_members(binding, txn, *role)?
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
    if let [Change::Copy { of, exceptions }] = changes.as_slice() {
        let original = txn.copied_original(frame, None, of)?;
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
            Change::PowerToughness { power, toughness } => {
                let binder = Binder::resolving(txn, frame, None)?;
                match pump(&targets, power, toughness, |n, of| {
                    binder.acting_on(of).number(txn, n)
                })? {
                    Some(pump) => pump,
                    None => return Ok(None),
                }
            }
            Change::MultiplyPowerToughness { power, toughness } => {
                multiplied(txn, &targets, *power, *toughness)?
            }
            // CR 611.2d: a shared base stat is read once; setting power or
            // toughness keeps a negative value (CR 107.1b, 613.4b).
            Change::SetPowerToughness { power, toughness } => {
                let binder = Binder::resolving(txn, frame, None)?;
                match set_stats(power, toughness, |n| binder.number(txn, n))? {
                    Some(set) => set,
                    None => return Ok(None),
                }
            }
            Change::KeywordsAmong { keyword, among } => {
                keywords_among(txn, &txn.kernel_set(frame, among)?, *keyword)?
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
/// CR 113.7a, 707.9a: the ability `entry` is, read from the values `key` it
/// was activated or triggered from; none for an ability the copy cannot keep.
fn this_ability(entry: &StackInstance, key: copiable_identity::ValuesKey) -> Option<AbilityKey> {
    let location = match &entry.kind {
        StackKind::Activated { ability, .. } => match *ability {
            ActivatedAbilityIdentity::Printed { index } => {
                GainedAbilityLocation::Activated { index }
            }
            ActivatedAbilityIdentity::Exception { at } => GainedAbilityLocation::Exception { at },
            _ => return None,
        },
        StackKind::Triggered { ability, .. } => match *ability {
            EffectiveTriggerAbility::Intrinsic { index } => {
                GainedAbilityLocation::Triggered { index }
            }
            EffectiveTriggerAbility::Gained { gained } => return Some(gained),
            _ => return None,
        },
        _ => return None,
    };
    Some(AbilityKey { key, location })
}
fn copy_effect(
    txn: &RulesTxn,
    targets: &[ObjectId],
    original: Option<ObjectId>,
    exceptions: &[CopyChange],
    entry: &StackInstance,
) -> Result<Option<ResolvedEffectKind>, String> {
    let Some(original) = original else {
        return Ok(None);
    };
    let mut values = CopiedValues::known(txn, original)?;
    if !exceptions.is_empty() {
        let key = entry.program_key()?;
        let step = if exceptions.iter().any(|change| change.ability().is_some()) {
            txn.grant_step(entry.id, |verb| {
                matches!(verb, Verb::Continuous(Lasting { changes, .. })
                if changes.iter().any(|change| matches!(
                    change,
                    Change::Copy { exceptions: own, .. } if own == exceptions
                )))
            })?
        } else {
            0
        };
        values.except(
            exceptions,
            (key, |change| ClauseAt::Step { step, change }),
            this_ability(entry, key),
        )?;
    }
    Ok(Some(ResolvedEffectKind::Copy {
        targets: targets.to_vec(),
        values,
    }))
}
/// CR 608.2h, 611.2c: a count or X is read once, as the effect begins; the
/// delta keeps that value. `None` when `read` finds nothing to count.
pub(in crate::engine::kir) fn pump(
    members: &[ObjectId],
    power: &Amount,
    toughness: &Amount,
    read: impl Fn(&Amount, &[ObjectId]) -> Result<Resolved<Quantity>, String>,
) -> Result<Option<ResolvedChange>, String> {
    let delta = |of: &[ObjectId]| -> Result<Option<VisiblePtDelta>, String> {
        let (Resolved::Present(by_power), Resolved::Present(by_toughness)) =
            (read(power, of)?, read(toughness, of)?)
        else {
            return Ok(None);
        };
        Ok(Some(VisiblePtDelta {
            power: signed(power, by_power),
            toughness: signed(toughness, by_toughness),
        }))
    };
    // CR 608.2h: each member's own number, all read before any changes.
    let deltas = match power.reads_recipient() || toughness.reads_recipient() {
        true => (members.iter())
            .map(|member| delta(std::slice::from_ref(member)))
            .collect::<Result<Option<_>, _>>()?,
        false => delta(&[])?.map(|delta| vec![delta; members.len()]),
    };
    Ok(deltas.map(|deltas| ResolvedChange::PowerToughness { deltas }))
}

/// A printed change keeps its sign; a count never crosses 0 (CR 107.1b).
fn signed(amount: &Amount, value: Quantity) -> Quantity {
    match amount.as_fixed() {
        Some(_) => value,
        None => amount.as_change(value),
    }
}

/// CR 107.1b, 701.10b-c, 701.11: each member gets more of its own power and
/// toughness, the sign kept, all read before any member changes.
pub(in crate::engine::kir) fn multiplied(
    txn: &RulesTxn,
    members: &[ObjectId],
    power: u8,
    toughness: u8,
) -> Result<ResolvedChange, String> {
    let more = |own: Option<Quantity>, times: u8| {
        let mut more = own.unwrap_or_default();
        more.multiply(&Quantity::from(i64::from(times) - 1));
        more
    };
    let deltas = members.iter().map(|&member| {
        let c = txn.characteristics(member)?;
        Ok(VisiblePtDelta {
            power: more(c.power, power),
            toughness: more(c.toughness, toughness),
        })
    });
    let deltas = deltas.collect::<Result<_, String>>()?;
    Ok(ResolvedChange::PowerToughness { deltas })
}

/// CR 107.1b, 611.2d, 613.4b: a base stat is read once and keeps its sign.
/// `None` when `read` finds no value for one.
pub(in crate::engine::kir) fn set_stats(
    power: &Option<Amount>,
    toughness: &Option<Amount>,
    read: impl Fn(&Amount) -> Result<Resolved<Quantity>, String>,
) -> Result<Option<ResolvedChange>, String> {
    let mut stats = [None, None];
    for (stat, amount) in stats.iter_mut().zip([power, toughness]) {
        let Some(amount) = amount else { continue };
        let Resolved::Present(value) = read(amount)? else {
            return Ok(None);
        };
        *stat = Some(value);
    }
    let [power, toughness] = stats;
    Ok(Some(ResolvedChange::SetPowerToughness { power, toughness }))
}
fn kernel_continuous(
    txn: &mut RulesTxn,
    frame: Resolving,
    verb: &Verb,
    source_block: u32,
) -> Result<(), String> {
    let Verb::Continuous(Lasting {
        hold: Fixed { until, .. },
        ..
    }) = verb
    else {
        return Err("unexpected continuous effect verb".into());
    };
    let Some(kind) = txn.continuous_kind(&frame, verb)? else {
        return txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
    };
    txn.commit_resolved_effect(frame, kind, until, source_block)
}
