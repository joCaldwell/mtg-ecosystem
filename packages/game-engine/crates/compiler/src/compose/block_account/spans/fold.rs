//! Follow-up sentences that complete a single field of the previous effect.
use super::*;

/// The printed sentence of an added mana's retention (CR 106.4, 500.5).
fn retention_sentence(duration: ast::EffectAddManaKeptUntilDuration) -> &'static str {
    match duration {
        ast::EffectAddManaKeptUntilDuration::EndOfTurn => {
            "Until end of turn, you don't lose this mana as steps and phases end."
        }
        ast::EffectAddManaKeptUntilDuration::EndOfCombat => {
            "Until end of combat, you don't lose this mana as steps end."
        }
    }
}

pub(super) fn owner(
    sentence: &str,
    effects: &[ast::Sentence],
    kept: usize,
) -> Proof<Option<String>> {
    // CR 702.34a: the printed cost belongs to the particular keyword grant.
    if matches!(
        sentence,
        "The flashback cost is equal to its mana cost."
            | "The flashback cost is equal to that card's mana cost."
    ) {
        return flashback_cost(effects, kept)
            .map(Some)
            .ok_or_else(|| no("spans:flashback_cost"));
    }
    let Some(i) = kept.checked_sub(1) else {
        return Ok(None);
    };
    let Some(effect) = effects.get(i) else {
        return Ok(None);
    };
    // CR 708.2a: the next sentence completes the same move.
    if (sentence.starts_with("It's ") || sentence.starts_with("They're "))
        && one_step(effect, |step| {
            matches!(step, ast::Effect::MoveZone(m)
            if m.entry.as_ref().and_then(|e| e.face_down.as_ref())
                .is_some_and(|f| f.characteristics.is_some()))
        })
        .is_some()
    {
        return Ok(Some(format!("/effects/{i}")));
    }
    // CR 106.4, 500.5: the retention sentence completes the mana added.
    Ok(one_step(effect, |step| matches!(step, ast::Effect::AddMana(add)
        if add.kept_until.as_ref().is_some_and(|kept| sentence == retention_sentence(kept.duration))))
        .map(|j| format!("/effects/{i}/steps/{j}/keptUntil")))
}

fn flashback_cost(effects: &[ast::Sentence], kept: usize) -> Option<String> {
    let i = kept.checked_sub(1)?;
    let mut grants = effects
        .get(i)?
        .steps
        .iter()
        .enumerate()
        .filter_map(|(j, step)| {
            let ast::Effect::GainAbilities(gain) = step else {
                return None;
            };
            let k = gain.abilities.iter().position(|ability| {
                matches!(ability,
            ast::GainedAbility::Keyword(grant) if grant.keyword.keyword == "flashback"
                && grant.cost_definition.is_some())
            })?;
            Some((j, k))
        });
    let (j, k) = grants.next()?;
    grants
        .next()
        .is_none()
        .then(|| format!("/effects/{i}/steps/{j}/abilities/{k}/costDefinition"))
}
