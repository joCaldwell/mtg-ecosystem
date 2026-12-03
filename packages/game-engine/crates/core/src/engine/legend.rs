//! CR 704.3, 704.5j / 101.4: controller choices precede one simultaneous SBA
//! wave, in APNAP order. A legend put into a graveyard is not destroyed.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

impl RulesTxn {
    #[inline]
    pub(super) fn legend_groups(&self) -> Result<Vec<Vec<ObjectId>>, String> {
        legend_groups(self)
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

fn legend_groups(txn: &RulesTxn) -> Result<Vec<Vec<ObjectId>>, String> {
    let mut by_name: BTreeMap<(PlayerId, String), Vec<ObjectId>> = BTreeMap::new();
    for object in txn
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.present_on_battlefield())
    {
        let definition = txn.copiable_definition(object.id)?;
        if definition.characteristics.legendary {
            by_name
                .entry((object.controller, definition.name.clone()))
                .or_default()
                .push(object.id);
        }
    }
    let mut groups = by_name
        .into_iter()
        .filter(|(_, ids)| ids.len() > 1)
        .collect::<Vec<_>>();
    groups
        .sort_by_key(|((p, name), _)| ((p.0 + 4 - txn.state.rules.turn_owner.0) % 4, name.clone()));
    Ok(groups.into_iter().map(|(_, ids)| ids).collect())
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
