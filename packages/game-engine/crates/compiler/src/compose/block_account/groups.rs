//! CR 207.2c, 608.2c/h: ability words do not interrupt a spell. Keep the
//! identity of an earlier selection or counted operand, even when its
//! instruction has a different result (such as the cards drawn).
use super::*;

pub(super) struct SpellMention<'a> {
    filter: &'a ast::ObjectFilter,
    reference: ResolvedRef,
    /// A later instruction may have moved it: its last known information is
    /// all that is left to read (CR 608.2h).
    moved: bool,
}

/// An unconditional top-level instruction, outside any choice or branch.
fn unconditional(spell: &ast::AbilitySpell, step: &str) -> bool {
    let Some(("", (sentence, _))) = step_position(step) else {
        return false;
    };
    let Some(sentence) = spell.effects.get(sentence as usize) else {
        return false;
    };
    sentence.condition.is_none() && sentence.otherwise.is_none() && spell.cleaved.is_none()
}

/// Earlier paragraphs can supply targets or affected groups only within
/// one nonmodal spell and before an intervening move (CR 400.7, 700.2).
pub(super) fn spell_mentions(abilities: &[ast::Ability], block: usize) -> Vec<SpellMention<'_>> {
    let mut mentions = vec![];
    let mut moved = false;
    for (index, ability) in abilities.iter().enumerate() {
        let ast::Ability::Spell(spell) = ability else {
            return vec![];
        };
        let mut modal = false;
        ability.visit_steps(|_, step| {
            modal |= matches!(step, ast::Effect::Modal(_));
            moved |= index < block
                && (object_evidence::blocks_prior_object(step)
                    || matches!(step, ast::Effect::Destroy(_) | ast::Effect::MoveZone(_)));
        });
        if modal {
            return vec![];
        }
        if index >= block {
            continue;
        }
        ability.visit_operands(|path, node| {
            let ast::AbilityNode::Object(object) = node else {
                return;
            };
            let direct_group =
                || acts_on(path) && step_of(path).is_some_and(|step| unconditional(spell, step));
            let (filter, reference) = match object {
                ast::ObjectRef::Target(target) => {
                    let Some(selection) = &target.selection_id else {
                        return;
                    };
                    let plural = match target.count.as_ref() {
                        ast::Amount::Fixed(n) if n.value == 1 && target.up_to != Some(true) => {
                            false
                        }
                        ast::Amount::Fixed(n) if n.value > 1 && direct_group() => true,
                        ast::Amount::X(_) if direct_group() => true,
                        _ => return,
                    };
                    (
                        &*target.filter,
                        ResolvedRef::SpellTarget(Box::new(ResolvedRefSpellTarget {
                            selection: selection.clone(),
                            plural,
                        })),
                    )
                }
                ast::ObjectRef::Each(each) if direct_group() => {
                    let filter = &*each.filter;
                    (
                        filter,
                        ResolvedRef::Past(Past::Linked {
                            block: index,
                            of: Box::new(Past::Group(path.into())),
                        }),
                    )
                }
                _ => return,
            };
            if !mentions
                .iter()
                .any(|m: &SpellMention| m.reference == reference)
            {
                mentions.push(SpellMention {
                    filter,
                    reference,
                    moved: false,
                });
            }
        });
    }
    if moved {
        mentions
            .retain(|m| matches!(&m.reference, ResolvedRef::SpellTarget(target) if !target.plural));
        mentions.iter_mut().for_each(|m| m.moved = true);
    }
    mentions
}

/// A repeated noun may identify the earlier set, never refine it.
fn agrees(noun: &ast::ObjectFilter, source: &ast::ObjectFilter) -> bool {
    use ast::ObjectFilterCls as Class;
    let fields = crate::operands::present_fields(noun);
    match noun.cls {
        None | Some(Class::Permanent) => {
            matches!(source.cls, None | Some(Class::Permanent))
                && source.zone.is_none()
                && fields.iter().all(|field| matches!(*field, "types" | "cls"))
                && noun.types.as_ref().is_some_and(|types| !types.is_empty())
                && noun.types == source.types
        }
        Some(Class::Card) => {
            source.cls == noun.cls
                && noun.zone == source.zone
                && noun
                    .zone
                    .as_ref()
                    .is_some_and(|z| z.zone == ast::Zone::Graveyard)
                && fields.iter().all(|field| matches!(*field, "cls" | "zone"))
        }
        _ => false,
    }
}

impl Walker<'_> {
    /// An unconditional count supplies a separate mention from the
    /// instruction's own result. An adjustment is visible in its table.
    pub(super) fn counted_groups(&self, path: &str) -> Vec<String> {
        let Some(ast::Ability::Spell(spell)) = self.paths.ability("") else {
            return vec![];
        };
        let Some(ast::ObjectRef::That(noun)) = self.paths.object(path) else {
            return vec![];
        };
        if noun.plural.is_none() {
            return vec![];
        }
        self.paths
            .nodes()
            .filter_map(|(at, node)| {
                let ast::AbilityNode::Filter(filter) = node else {
                    return None;
                };
                let step = step_of(at)?;
                let visible = match (self.paths.effect(step), &at[step.len()..]) {
                    (Some(ast::Effect::Draw(_)), "/forEach") => {
                        after(step, path) && step_of(path) != Some(step)
                    }
                    (Some(ast::Effect::RollDice(roll)), "/adjustments/0/amount/of")
                        if roll.adjustments.as_ref().is_some_and(|a| a.len() == 1) =>
                    {
                        path.strip_prefix(step)
                            .is_some_and(|p| p.starts_with("/table/rows/"))
                    }
                    _ => false,
                };
                (visible && unconditional(spell, step) && agrees(&noun.filter, filter))
                    .then(|| at.to_owned())
            })
            .collect()
    }

    /// When nothing in the ordinary discourse agrees, require a unique
    /// preceding group or single announced target.
    pub(super) fn group_or_earlier_target(&self, a: &Anaphor<'_>) -> Proof<Option<ResolvedRef>> {
        let mut found = vec![];
        if a.one {
            let permanent = |cls| match cls {
                None | Some(ast::ObjectFilterCls::Permanent) => None,
                cls => cls,
            };
            // "The creature you control", of two creatures targeted.
            let control = match self.paths.object(a.path) {
                Some(ast::ObjectRef::That(that)) => that.filter.control.as_ref(),
                _ => None,
            };
            for mention in self.earlier {
                if matches!(&mention.reference, ResolvedRef::SpellTarget(t) if !t.plural)
                    && !(mention.moved && acts_on(a.path))
                    && (control.is_none() || control == mention.filter.control.as_ref())
                    && permanent(a.cls) == permanent(mention.filter.cls)
                    && a.types.iter().all(|t| {
                        mention
                            .filter
                            .types
                            .as_deref()
                            .unwrap_or_default()
                            .contains(t)
                    })
                {
                    found.push(mention.reference.clone());
                }
            }
        } else if let Some(ast::ObjectRef::That(that)) = self.paths.object(a.path)
            && that.plural.is_some()
        {
            let noun = &*that.filter;
            for mention in self.earlier {
                if !matches!(&mention.reference, ResolvedRef::SpellTarget(t) if !t.plural)
                    && agrees(noun, mention.filter)
                {
                    found.push(mention.reference.clone());
                }
            }
            if acts_on(a.path)
                && let Some(ast::Trigger::PlayerAttacks(attack)) = self.trigger
                && attack.per == ast::TriggerPlayerAttacksPer::Declaration
                && attack.whom.is_none()
                && attack.whom_permanents.is_none()
                && attack.whom_grouping.is_none()
                && let Some(with) = attack.with.as_deref()
                && crate::operands::present_fields(with) == ["types"]
                && with
                    .types
                    .as_deref()
                    .is_some_and(|types| types == ["creature"])
                && agrees(noun, with)
            {
                found.push(event_members(EventObjectRole::Attacked));
            }
        } else if matches!(
            self.paths.node(a.path),
            Some(ast::AbilityNode::AbilityRecipient(_))
        ) && let Some(prior) = step_of(a.path).and_then(previous_step)
        {
            for entry in &self.out {
                if let RefEntry::Ref(row) = entry
                    && step_of(&row.path) == Some(&prior)
                    && acts_on(&row.path)
                    && matches!(self.paths.object(&row.path), Some(ast::ObjectRef::That(t)) if t.plural.is_some())
                    && matches!(&*row.r#ref, ResolvedRef::Past(Past::Linked { of, .. }) if matches!(**of, Past::Group(_)))
                {
                    found.push((*row.r#ref).clone());
                }
            }
        }
        if found.len() > 1 {
            return Err(no("ref:ambiguous"));
        }
        Ok(found.pop())
    }
}
