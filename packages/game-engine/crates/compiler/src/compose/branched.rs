//! CR 601.2c, 702.33g: a spell whose paid optional cost gives it targets of
//! its own has two whole programs, one for each way to cast it.
use super::*;
use std::collections::HashSet;

/// Which of the two programs a block is lowering.
#[derive(Clone, Copy)]
pub(super) struct Branch {
    pub(super) option: CastOptionKey,
    pub(super) paid: bool,
}

impl Branch {
    /// Whether `condition` holds in this program, if the option decides it.
    pub(super) fn decides(self, condition: &ast::Condition) -> Option<bool> {
        match condition {
            ast::Condition::Not(not) => self.decides(&not.of).map(|holds| !holds),
            _ => (own_option(condition)? == self.option).then_some(self.paid),
        }
    }
}

/// The one optional cost of this spell that `condition` asks about.
fn own_option(condition: &ast::Condition) -> Option<CastOptionKey> {
    let keys = match condition {
        ast::Condition::Kicked(_) | ast::Condition::KeywordChoice(_) => {
            let (what, query) = turn_facts::paid_cost_read(condition)?;
            if !what.is_none_or(
                |what| matches!(what, ast::ObjectRef::This(source) if source.noun == "spell"),
            ) {
                return None;
            }
            match query.paid_options()? {
                PaidOptions::Own(keys) => keys.clone(),
                PaidOptions::Keyword(_) => return None,
            }
        }
        _ if costs::this_spell_cost_paid(condition) => cast_options::own_sentence(),
        _ => return None,
    };
    match keys.as_slice() {
        [key] if cast_options::optional(*key) => Some(*key),
        _ => None,
    }
}

fn asked(condition: &ast::Condition) -> Option<CastOptionKey> {
    match condition {
        ast::Condition::Not(not) => asked(&not.of),
        _ => own_option(condition),
    }
}

/// The option that gives this face a program of its own: a gift always, whose
/// effect comes first, or the one whose paid or unpaid text alone announces a
/// target. Everything else a cost adds stays a condition in one program.
pub(super) fn option(blocks: &[ast::Ability]) -> Result<Option<CastOptionKey>, Failure> {
    let mut found: Vec<CastOptionKey> = cast_options::own(CastKeyword::Gift);
    for block in blocks {
        let ast::Ability::Spell(spell) = block else {
            continue;
        };
        let mut gated: Vec<(String, CastOptionKey)> = vec![];
        for (i, sentence) in spell.effects.iter().enumerate() {
            if let Some(key) = sentence.condition.as_deref().and_then(asked) {
                gated.push((format!("/effects/{i}/"), key));
            }
            for (j, step) in sentence.steps.iter().enumerate() {
                if let ast::Effect::SelfReplacement(instead) = step
                    && control::by_cost(instead)
                    && let Some(key) = asked(&instead.condition)
                {
                    gated.push((format!("/effects/{i}/steps/{j}/"), key));
                }
            }
        }
        if gated.is_empty() {
            continue;
        }
        let (mut always, mut sometimes) = (HashSet::new(), vec![]);
        block.visit_operands(|path, node| {
            if let Some(id) = crate::references::selection(&node) {
                match gated.iter().find(|(gate, _)| path.starts_with(gate)) {
                    Some((_, key)) => sometimes.push((id.to_owned(), *key)),
                    None => {
                        always.insert(id.to_owned());
                    }
                }
            }
        });
        found.extend(
            sometimes
                .into_iter()
                .filter(|(id, _)| !always.contains(id))
                .map(|(_, key)| key),
        );
    }
    found.sort_unstable();
    found.dedup();
    match found.as_slice() {
        [] => Ok(None),
        [key] => Ok(Some(*key)),
        _ => Err(unsupported("compose.control", "two_cost_programs")),
    }
}

/// CR 601.2c: the targets the block announces in either program, in the order
/// the block prints them, each at the slot its account gives it.
pub(super) fn announced(unpaid: Vec<TargetSpec>, paid: Vec<TargetSpec>) -> Vec<TargetSpec> {
    // A counted target is several slots under one printed selection.
    let printed = |target: &TargetSpec| -> String {
        let id = target.selection_id.as_str();
        id.split_once('/').map_or(id, |(first, _)| first).to_owned()
    };
    let mut groups: Vec<(String, Option<i64>, Vec<TargetSpec>)> = vec![];
    for program in [&unpaid, &paid] {
        let known = groups.len();
        for target in program {
            let id = printed(target);
            match groups.iter().position(|(printed, ..)| *printed == id) {
                Some(at) if at < known => {}
                Some(at) => groups[at].2.push(target.clone()),
                None => {
                    let slot = crate::references::slot_of_selection(&id);
                    groups.push((id, slot, vec![target.clone()]));
                }
            }
        }
    }
    groups.sort_by_key(|(_, slot, _)| *slot);
    let mut all: Vec<TargetSpec> = groups.into_iter().flat_map(|(.., group)| group).collect();
    let ids: Vec<String> = all.iter().map(|t| t.selection_id.clone()).collect();
    for (slot, target) in (0u32..).zip(&mut all) {
        let own = if unpaid.contains(target) {
            &unpaid
        } else {
            &paid
        };
        target.announcement.distinct_from = (target.announcement.distinct_from.iter())
            .filter_map(|prior| own.iter().find(|t| t.slot == *prior))
            .filter_map(|prior| ids.iter().position(|id| *id == prior.selection_id))
            .filter_map(|at| u32::try_from(at).ok())
            .collect();
        target.slot = slot;
    }
    all
}
