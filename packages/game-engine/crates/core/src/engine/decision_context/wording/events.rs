use super::*;

/// CR 616.1. One effect can apply to several hits, or several effects to
/// one hit. Only the damaging source gets a hit number on the battlefield.
pub(super) fn damage(
    txn: &RulesTxn,
    viewer: PlayerId,
    recipient: &PlayerTargetEntity,
    labels: &mut [CandidateLabel],
) -> Option<&'static str> {
    let first = labels.first()?.hit.as_ref()?;
    let mut several_effects = false;
    let mut several_hits = false;
    let mut sources = BTreeMap::<String, Vec<ObjectHandle>>::new();
    let mut names = Vec::new();
    for label in labels.iter() {
        let hit = label.hit.as_ref()?;
        several_effects |= hit.effect != first.effect;
        several_hits |= hit.damage != first.damage;
        let source = &hit.damage_source;
        let name = source.current.as_ref().map_or_else(
            || hit.last_known_name.clone().unwrap_or_else(|| "Card".into()),
            |h| object_candidate_text(txn, viewer, h, false),
        );
        let group = sources.entry(name.clone()).or_default();
        let handle = source.current.as_ref().unwrap_or(&source.announced);
        let index = group.iter().position(|h| h == handle).unwrap_or_else(|| {
            group.push(handle.clone());
            group.len() - 1
        });
        names.push((name, index));
    }
    let prompt = match (several_effects, several_hits) {
        (true, true) => "Choose the effect and hit",
        (true, false) => "Which effect applies first?",
        _ if first.kind == DamageEffectKind::PreventDamage => "Which hit should be prevented?",
        _ => "Which hit should change?",
    };
    let to = match recipient {
        PlayerTargetEntity::Player { player } if *player == viewer => "you".into(),
        PlayerTargetEntity::Player { player } => player_name(*player),
        PlayerTargetEntity::Object { object } => object_candidate_text(txn, viewer, object, false),
    };
    for (label, (mut name, index)) in labels.iter_mut().zip(names) {
        let hit = label.hit.as_mut()?;
        if sources[&name].len() > 1 {
            hit.source_ordinal = Some(index as u32 + 1);
            name.push_str(&format!(" {}", index + 1));
        }
        let effect = if several_effects {
            // CR 122.1c: an effect whose source is the affected object
            // (a shield counter) is named by its kind.
            let source = hit
                .effect_source
                .current
                .as_ref()
                .filter(
                    |h| !matches!(recipient, PlayerTargetEntity::Object { object } if object == *h),
                )
                .map(|h| object_candidate_text(txn, viewer, h, false))
                .or_else(|| hit.label.clone())
                .unwrap_or_else(|| label.text.clone());
            format!("{source} · ")
        } else {
            String::new()
        };
        let mut destination = to.clone();
        if let Some(after) = hit
            .recipient_after
            .as_ref()
            .and_then(|r| r.current.as_ref())
        {
            destination.push_str(&format!(
                " → {}",
                object_candidate_text(txn, viewer, after, false)
            ));
        }
        label.text = format!(
            "{effect}{name} · {} → {} to {destination}",
            hit.amount_before, hit.amount_after
        );
    }
    Some(prompt)
}

/// CR 115.7. A displayed original is not permission to keep it. Only a
/// slot-local offered index or a permitted empty slot can do that.
pub(super) fn originals(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    slots: &[Slot],
    ctx: &mut DecisionContext,
) {
    let Frame::ResolutionChoice { frame, choice } = &txn.state.rules.frame else {
        return;
    };
    let Ok(originals) = spell_copy::original_targets(txn, frame, choice) else {
        return;
    };
    // CR 707.10c: only the copier chooses a copy's new targets.
    if let ResolutionChoice::CopyTargets { .. } = choice {
        let name = match spell_copy::copied_spell(txn, frame, choice) {
            Some(spell_copy::CopiedSpell::Spell {
                face_down: true, ..
            }) => Some(crate::engine::face_down::SPELL_LABEL.to_owned()),
            Some(spell_copy::CopiedSpell::Spell { definition, .. }) => {
                Some(definition.name.clone())
            }
            Some(spell_copy::CopiedSpell::AbilitySource(id)) => {
                txn.handle_for(d.player, id).ok().map(|source| {
                    crate::engine::decision_context::object_candidate_text(
                        txn, d.player, &source, false,
                    )
                })
            }
            None => None,
        };
        ctx.name = name.map_or_else(|| "Your copy".into(), |name| format!("Your copy · {name}"));
    }
    for ((slot, label), (old, mode)) in slots.iter().zip(&mut ctx.slots).zip(originals) {
        label.mode = mode;
        if slot.min == 0 {
            label.empty = Some("Keep target".into());
        }
        let Ok(old) = txn.viewer_candidate(d.player, old) else {
            continue;
        };
        let candidate = slot
            .allowed
            .iter()
            .copied()
            .find(|&i| d.candidates[i as usize] == old);
        let name = match &old {
            Candidate::Player { player } => (*player == d.player).then(|| "you".to_owned()),
            _ => {
                let mut name = txn.candidate_label(d.player, &old, None).text;
                if let Some(i) = candidate
                    && let Some(n) = ctx.candidates[i as usize].ordinal
                {
                    name.push_str(&format!(" · {n}"));
                }
                Some(name)
            }
        };
        let (object, player, stack) = match old {
            Candidate::Object { object } => (Some(object), None, None),
            Candidate::Player { player } => (None, Some(player), None),
            Candidate::Stack { stack } => (None, None, Some(stack)),
            _ => continue,
        };
        label.name.push_str(" · was");
        if let Some(name) = &name {
            label.name.push_str(&format!(" {name}"));
            if slots.len() == 1 {
                ctx.prompt = format!("{} · was {name}", ctx.prompt);
            }
        }
        // An index shared with a different slot can mean a new target there.
        if let Some(i) = candidate
            && slots.iter().filter(|s| s.allowed.contains(&i)).count() == 1
        {
            ctx.candidates[i as usize].verb = Some("Keep target".into());
        }
        label.original = Some(OriginalTarget {
            name,
            candidate,
            object,
            player,
            stack,
        });
    }
}
