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
use mtg_contracts::kir::{Amount, Change, CopyException, SubtypesValue};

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
        exceptions: &[CopyException],
        entry: &StackInstance,
    ) -> Result<Option<ResolvedEffectKind>, String> {
        copy_effect(self, targets, original, exceptions, entry)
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
        Change::Protection { from, .. } => match from {
            mtg_contracts::kir::ProtectionFrom::Qualities(qualities)
                if !qualities.iter().any(Pred::reads_answer) =>
            {
                ResolvedChange::Protection {
                    qualities: qualities.clone(),
                }
            }
            mtg_contracts::kir::ProtectionFrom::Everything => ResolvedChange::AddKeywords {
                keywords: vec![Keyword::from(
                    mtg_contracts::KeywordAbility::ProtectionFromEverything,
                )],
            },
            _ => return Ok(None),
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
            // CR 608.2d: read only by `capture_effect`.
            None => return Ok(None),
        },
        // CR 608.2d: read only by `capture_effect`.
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
        Change::GrantAbility { .. } | Change::AbilitiesOf { .. } => {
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
fn copy_effect(
    txn: &RulesTxn,
    targets: &[ObjectId],
    original: Option<ObjectId>,
    exceptions: &[CopyException],
    entry: &StackInstance,
) -> Result<Option<ResolvedEffectKind>, String> {
    let Some(original) = original else {
        return Ok(None);
    };
    let mut values = CopiedValues::known(txn, original)?;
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
                    location: GainedAbilityLocation::Printed { index },
                };
                // CR 708.2: face-down values have no abilities to add to.
                if !matches!(values, CopiedValues::FaceDown { .. }) {
                    values.gain(ability);
                }
            }
            CopyException::Ability { .. } => return Err("quoted ability outside entry copy".into()),
            // CR 707.9b, 708.2: after the original's own changes, so a
            // copy of this copy keeps them; face-down values take them too.
            change => values.change(std::slice::from_ref(change)),
        }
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
            power: power.as_change(by_power),
            toughness: toughness.as_change(by_toughness),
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
