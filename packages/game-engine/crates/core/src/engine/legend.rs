//! CR 704.3, 704.5j / 101.4: controller choices precede one simultaneous SBA
//! wave, in APNAP order. A legend put into a graveyard is not destroyed.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

impl RulesTxn {
    #[inline]
    pub(super) fn legend_groups(&self) -> Result<Vec<Vec<ObjectId>>, String> {
        legend_groups(self)
    }

    #[inline]
    pub(super) fn legend_groups_on(
        &self,
        battlefield: &[&Object],
    ) -> Result<Vec<Vec<ObjectId>>, String> {
        legend_groups_on(self, battlefield)
    }

    #[inline]
    pub(super) fn legend_request(&self) -> Result<Option<Decision<Rules>>, String> {
        legend_request(self)
    }

    #[inline]
    pub(super) fn legend_step(&mut self, frame: Frame) -> Result<(), String> {
        legend_step(self, frame)
    }

    #[inline]
    pub(super) fn validate_legend_state(&self) -> Result<(), String> {
        validate_legend_state(self)
    }
}

/// CR 704.5j, 201.2a: a player's legendary permanents that have a name in
/// common. A permanent with two names (CR 709.4a) can share each with a
/// different permanent, so groups that share a permanent merge: the player
/// keeps one of each merged group and every permanent is in one choice.
fn legend_groups(txn: &RulesTxn) -> Result<Vec<Vec<ObjectId>>, String> {
    let battlefield: Vec<&Object> = txn
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.present_on_battlefield())
        .collect();
    legend_groups_on(txn, &battlefield)
}
fn legend_groups_on(txn: &RulesTxn, battlefield: &[&Object]) -> Result<Vec<Vec<ObjectId>>, String> {
    let no_copies = txn.state.rules.copy_effects().is_empty();
    let min_token_id = txn.state.rules.min_token_id();
    let mut seen: Vec<(PlayerId, &str, ObjectId)> = Vec::new();
    let mut has_duplicate = false;
    for &object in battlefield {
        // CR 707.9b: a copy exception can remove the supertype.
        let legendary = if no_copies
            && object.face_down.is_none()
            && object.id.card.0 < min_token_id
            && object.id.face == CardFace::Front
        {
            txn.card_definition(object.id.card)?
                .characteristics
                .legendary
        } else {
            txn.copiable_values(CopiableView::Live(object.id))?
                .characteristics()?
                .legendary
        };
        if legendary {
            for name in txn.object_names(object)? {
                if !has_duplicate
                    && seen
                        .iter()
                        .any(|&(c, n, _)| c == object.controller && n == name)
                {
                    has_duplicate = true;
                }
                seen.push((object.controller, name, object.id));
            }
        }
    }
    if !has_duplicate {
        return Ok(vec![]);
    }
    let mut by_name: BTreeMap<(PlayerId, &str), Vec<ObjectId>> = BTreeMap::new();
    for (controller, name, id) in seen {
        by_name.entry((controller, name)).or_default().push(id);
    }
    let mut groups: Vec<((PlayerId, &str), BTreeSet<ObjectId>)> = vec![];
    for (mut key, ids) in by_name.into_iter().filter(|(_, ids)| ids.len() > 1) {
        let mut members: BTreeSet<ObjectId> = ids.into_iter().collect();
        let (overlapping, disjoint) = std::mem::take(&mut groups)
            .into_iter()
            .partition::<Vec<_>, _>(|(_, other)| !other.is_disjoint(&members));
        groups = disjoint;
        for (other_key, other) in overlapping {
            key = key.min(other_key);
            members.extend(other);
        }
        groups.push((key, members));
    }
    groups.sort_by_key(|((p, name), _)| ((p.0 + 4 - txn.state.rules.turn_owner.0) % 4, *name));
    Ok(groups
        .into_iter()
        .map(|(_, ids)| ids.into_iter().collect())
        .collect())
}
fn legend_request(txn: &RulesTxn) -> Result<Option<Decision<Rules>>, String> {
    let Frame::LegendRule { groups, kept, .. } = &txn.state.rules.frame else {
        return Ok(None);
    };
    let Some(objects) = groups.get(kept.len()) else {
        return Ok(None);
    };
    Ok(Some(txn.pick_objects(
        txn.current(objects[0])?.controller,
        Reason::LegendRule {
            previous: kept.clone(),
        },
        objects.clone(),
        1,
    )))
}
fn legend_step(txn: &mut RulesTxn, frame: Frame) -> Result<(), String> {
    let Frame::LegendRule {
        resume,
        groups,
        mut kept,
    } = frame
    else {
        return Err("legend frame".into());
    };
    if kept.len() < groups.len() {
        let input = txn
            .rules_mut()
            .pending
            .take()
            .ok_or("missing legend choice")?;

        let keep = input.object()?;
        kept.push(keep);
        txn.rules_mut().frame = Frame::LegendRule {
            resume,
            groups,
            kept,
        };
        return Ok(());
    }
    let Frame::Stabilize {
        resume,
        cleanup,
        changed,
    } = *txn.saved_frame(resume)?
    else {
        return Err("legend resume".into());
    };
    txn.stabilization_wave_with_legends(
        txn.saved_frame(resume)?.clone(),
        cleanup,
        changed,
        Some(kept),
    )
}
fn validate_legend_state(txn: &RulesTxn) -> Result<(), String> {
    if let Frame::LegendRule {
        resume,
        groups,
        kept,
    } = &txn.state.rules.frame
        && (!matches!(txn.saved_frame(*resume)?, Frame::Stabilize { .. })
            || *groups != txn.legend_groups()?
            || groups.is_empty()
            || kept.len() > groups.len()
            || kept
                .iter()
                .zip(groups)
                .any(|(keep, group)| !group.contains(keep)))
    {
        return Err("snapshot legend-rule choice invariant".into());
    }
    Ok(())
}
