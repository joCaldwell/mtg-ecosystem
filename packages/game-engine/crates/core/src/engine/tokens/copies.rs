//! Token copy views, origin recipes, copy exceptions, and departed original facts.

use mtg_contracts::{
    CardFace, Definition, SpellProgram,
    kir::{CopyChange, TokenPart, TokenSpec},
};

use super::{TokenIdentity, TokenOrigin, TokenTemplate};
use crate::engine::{
    CardId, CopiableView, CopiedValues, FaceDown, ObjectId, RulesTxn, copiable_identity,
};

impl RulesTxn {
    /// CR 707.2, 608.2b, 608.2h, 400.7: what a token copy's original is
    /// read as, and whether it was face down. A present object, a card in a
    /// graveyard or exile included, is read as it is now. A departed resolving source is read
    /// from the facts its stack entry keeps, and any other departed original
    /// as it last existed on the battlefield: a departure, phasing out or a
    /// new incarnation leaves those facts, never a later object.
    #[inline]
    pub(in crate::engine) fn token_copy_view(
        &self,
        original: ObjectId,
    ) -> Result<TokenCopyView, String> {
        token_copy_view(self, original)
    }
}

/// CR 111.1: the parts a token's origin addresses in `program`: the
/// instruction at its cursor, performed at its path.
pub(in crate::engine) fn origin_parts<'p>(
    program: &'p SpellProgram,
    origin: &TokenOrigin,
) -> Option<&'p [TokenPart]> {
    program
        .instructions
        .get(origin.instruction as usize)?
        .token_parts_at(&origin.path)
}

/// CR 111.1, 608.2h: whether a recipe at `origin` made a token whose
/// saved spec is `created` ([`TokenSpec::made`]).
pub(in crate::engine) fn matches_origin_recipe(
    program: &SpellProgram,
    origin: &TokenOrigin,
    created: &TokenSpec,
) -> bool {
    origin_parts(program, origin)
        .is_some_and(|parts| parts.iter().any(|part| part.token.made(created)))
}

/// CR 707.9, 111.1: the exceptions a token copy's own recipe made it with,
/// re-derived from the `Copy` recipe at its origin (none is saved): the
/// one that turns `base`, the copied values, into the token's definition,
/// else the first, which restore then refuses as a different definition.
/// A token with no origin recipe has none.
pub(in crate::engine) fn own_copy_exceptions(
    txn: &RulesTxn,
    id: CardId,
    token: &TokenIdentity,
    base: &Definition,
) -> Result<Vec<CopyChange>, String> {
    let mut candidates = origin_copy_exceptions(txn, token)?;
    let at = candidates
        .iter()
        .position(|exceptions| {
            let mut definition = base.clone();
            copiable_identity::change_definition(&mut definition, exceptions);
            Some(token_copy_definition(&definition, id)) == token.definition
        })
        .unwrap_or(0);
    Ok(if candidates.is_empty() {
        vec![]
    } else {
        candidates.swap_remove(at)
    })
}

/// CR 707.2: resolve a copy only at its recorded instruction and node.
pub(super) fn origin_copy<'p>(
    program: &'p SpellProgram,
    origin: Option<&TokenOrigin>,
) -> Option<&'p TokenSpec> {
    TokenPart::sole_copy(origin_parts(program, origin?)?)
}

/// The distinct exception lists of the `Copy` recipes a token's origin
/// addresses in its creator's programs.
fn origin_copy_exceptions(
    txn: &RulesTxn,
    token: &TokenIdentity,
) -> Result<Vec<Vec<CopyChange>>, String> {
    let mut candidates = Vec::new();
    if let Some(origin) = token.origin.as_ref() {
        creator_program_holds(txn, Some(origin), &mut |program| {
            if let Some(TokenSpec::Copy { exceptions, .. }) = origin_copy(program, Some(origin))
                && !candidates.contains(exceptions)
            {
                candidates.push(exceptions.clone());
            }
            false
        })?;
    }
    Ok(candidates)
}

/// CR 707.9, 707.3: every exception in the values `card` has as `copy`, or
/// its own without one, in order: those of what it copied, however many
/// copies back, then the copy's own. Face-down values have none (CR 708.2).
pub(in crate::engine) fn shown_copy_exceptions(
    txn: &RulesTxn,
    card: CardId,
    face_down: Option<FaceDown>,
    copy: Option<&CopiedValues>,
) -> Result<Vec<CopyChange>, String> {
    if face_down.is_some() {
        return Ok(vec![]);
    }
    let Some(copy) = copy else {
        return (txn.state.rules.tokens.get(&card))
            .map_or_else(|| Ok(vec![]), |token| token_exceptions(txn, card, token));
    };
    let mut exceptions = match copy {
        CopiedValues::Card { key, .. } => shown_copy_exceptions(txn, key.card(), None, None)?,
        CopiedValues::FaceDown { .. } => vec![],
        // CR 731.2a: the top component's values are the ones shown.
        CopiedValues::Merged {
            over: true,
            component,
            ..
        } => shown_copy_exceptions(txn, component.card(), None, None)?,
        CopiedValues::Merged { host, covered, .. } => {
            shown_copy_exceptions(txn, card, *covered, host.as_deref())?
        }
    };
    exceptions.extend_from_slice(copy.changes());
    Ok(exceptions)
}

fn token_exceptions(
    txn: &RulesTxn,
    id: CardId,
    token: &TokenIdentity,
) -> Result<Vec<CopyChange>, String> {
    let (original, face_down, copy) = match &token.spec {
        TokenTemplate::TokenCopy {
            original,
            original_face_down,
            original_copy,
            ..
        } => (*original, *original_face_down, original_copy.as_ref()),
        TokenTemplate::SpellCopy {
            original,
            original_face_down,
            changes,
            ..
        } => {
            let down = FaceDown::cast(txn, original.card, *original_face_down)?;
            let mut exceptions = shown_copy_exceptions(txn, original.card, down, None)?;
            exceptions.extend_from_slice(changes);
            return Ok(exceptions);
        }
        _ => return Ok(vec![]),
    };
    let mut exceptions = shown_copy_exceptions(txn, original.card, face_down, copy)?;
    if origin_copy_exceptions(txn, token)?
        .iter()
        .any(|candidate| !candidate.is_empty())
    {
        let base = txn
            .copied_definition(original, face_down, copy)?
            .changed_definition();
        exceptions.extend(own_copy_exceptions(txn, id, token, &base)?);
    }
    Ok(exceptions)
}

// CR 707.2: the immutable definition excludes counters, marked damage,
// temporary characteristics, controller and status.
pub(in crate::engine) fn token_copy_definition(original: &Definition, id: CardId) -> Definition {
    let mut definition = original.clone();
    definition.oracle_id = format!("token:{}", id.0);
    definition
}

/// See [`RulesTxn::token_copy_view`].
fn token_copy_view(txn: &RulesTxn, original: ObjectId) -> Result<TokenCopyView, String> {
    let facts = match txn.current(original) {
        Ok(live) => CopiedOriginal {
            object: original,
            transforms: live.transforms,
            face_down: live.face_down,
            copy: txn.effective_copy(live).cloned(),
        },
        Err(_) => departed_original(txn, original)?,
    };
    let values = facts.view();
    let kept = (facts.copy.as_ref())
        .map(|copy| txn.frozen_copy(values, copy))
        .transpose()?;
    let values = txn.copiable_values(values)?;
    Ok(TokenCopyView {
        copied_oracle_id: txn.copied_oracle_id(&values)?,
        definition: values.changed_definition(),
        face: values.face,
        face_down: facts.face_down,
        copy: kept,
    })
}

/// A copy's original, as it is or as it last was.
pub(in crate::engine) struct CopiedOriginal {
    object: ObjectId,
    transforms: u32,
    pub(in crate::engine) face_down: Option<FaceDown>,
    pub(in crate::engine) copy: Option<CopiedValues>,
}

impl CopiedOriginal {
    pub(in crate::engine) fn view(&self) -> CopiableView<'_> {
        CopiableView::Fact {
            source: self.object,
            transforms: self.transforms,
            face_down: self.face_down,
            copy: self.copy.as_ref(),
            // CR 709.5b: a copy of a Room has both doors.
            lock: None,
        }
    }
}

/// CR 608.2h, 603.10a: the original's last appearance on the battlefield, or
/// for a resolving source that has none, its kept facts; never the object it
/// became (CR 400.7).
pub(in crate::engine) fn departed_original(
    txn: &RulesTxn,
    original: ObjectId,
) -> Result<CopiedOriginal, String> {
    let last = txn.state.rules.history.departed_object(original);
    let (transforms, face_down, copy) = if let Some(last) = last {
        (last.transforms, last.face_down, last.copy.clone())
    } else {
        let entry = txn.entry(txn.kernel_root()?.stack_id)?;
        let role = mtg_contracts::kir::EventObjectRole::ZoneChangeSuccessor;
        let landed = (entry.kind.event_binding().ok())
            .and_then(|binding| binding.last_facts(role, original))
            .cloned();
        let facts = landed.map_or_else(|| txn.source_facts(entry), Ok)?;
        if facts.object != original {
            return Err("copied original has no last known facts".into());
        }
        (facts.transforms, facts.face_down, facts.copy)
    };
    Ok(CopiedOriginal {
        object: original,
        transforms,
        face_down,
        copy,
    })
}

/// What a token copy of an original takes (CR 707.2, 707.8a, 707.9): the
/// copied definition with its exceptions applied, the face that was up,
/// whether the original was face down, its copy effect, and the printed
/// card the values came from.
pub(in crate::engine) struct TokenCopyView {
    pub(in crate::engine) definition: Definition,
    pub(in crate::engine) face: CardFace,
    pub(in crate::engine) face_down: Option<FaceDown>,
    pub(in crate::engine) copy: Option<CopiedValues>,
    pub(in crate::engine) copied_oracle_id: Option<String>,
}

/// CR 111.1, 113.7a: whether a program of the values that created a token
/// (its origin's key) satisfies `holds`, those of the delayed and reflexive
/// triggers its text creates included (CR 603.7e, 603.12). A copied ability runs the copied
/// card's program, so the creator's own card, face, zone and face-down
/// status never change the answer (CR 707.2, 708.2a, 712.15).
pub(in crate::engine) fn creator_program_holds(
    txn: &RulesTxn,
    origin: Option<&TokenOrigin>,
    holds: &mut dyn FnMut(&SpellProgram) -> bool,
) -> Result<bool, String> {
    let Some(origin) = origin else {
        return Ok(false);
    };
    let face = match origin.key {
        crate::engine::emblems::ProgramKey::Face(key) => txn.face_definition(key)?,
        crate::engine::emblems::ProgramKey::Emblem { grant, index } => {
            return Ok(holds(&txn.emblem_trigger(grant, index)?.program));
        }
    };
    if face.face_programs().into_iter().any(&mut *holds)
        || (face.replacement_bodies().into_iter())
            .any(|body| holds(&SpellProgram::body(body.clone(), 0)))
    {
        return Ok(true);
    }
    let mut created = vec![];
    face.each_text_node(&mut |node| {
        created.extend(node.created_programs());
    });
    Ok(created.into_iter().any(holds))
}
