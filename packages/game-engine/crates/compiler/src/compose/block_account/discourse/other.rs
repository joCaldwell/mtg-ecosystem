//! CR 115.3, 201.5, 608.2c: resolving what a printed "other" or "another" excludes.

use super::position::mode_step;
use super::{Anaphor, Named};
use crate::ast;
use crate::compose::block_account::{
    EventObjectRole, Proof, RefEntry, ResolvedRef, ResolvedRefAttachedTo, Walker, after,
    alternative, event_mention, event_object, in_scope, no, object_choice, source, steps,
    target_ref,
};
use crate::resolution::{self, printed_events};

/// Whether the two describe things of different card types, as "target
/// Equipment" and "other target creature": "other" can't mean that one.
fn kinds_apart(prior: &ast::ObjectFilter, later: &ast::ObjectFilter) -> bool {
    let kinds = |filter: &ast::ObjectFilter| {
        let subtypes = filter.subtypes.iter().flatten();
        let implied = subtypes.filter_map(|subtype| mtg_contracts::kir::subtype_card_type(subtype));
        let printed = filter.types.iter().flatten();
        (printed.map(|word| format!("{word:?}")))
            .chain(implied.map(|kind| format!("{kind:?}")))
            .collect::<Vec<_>>()
    };
    let (prior, later) = (kinds(prior), kinds(later));
    !prior.is_empty() && !later.is_empty() && !prior.iter().any(|kind| later.contains(kind))
}

impl Walker<'_> {
    /// CR 603.2: an object mentioned before `path`. A trigger alternative's
    /// subject is context for an "other" inside that alternative and for
    /// everything after the trigger, but not for a sibling alternative.
    fn context_mentioned(&self, path: &str) -> bool {
        self.mentioned
            || self.alternative_mentions.iter().any(|at| {
                alternative(path).is_none()
                    || path
                        .strip_prefix(at.as_str())
                        .is_some_and(|rest| rest.starts_with('/'))
            })
    }

    /// CR 115.3: "another target" can exclude an earlier target occurrence.
    /// CR 201.5: in a permanent's ability "another" can exclude the source.
    pub(in super::super) fn other(&mut self, parent: &str, path: &str) -> Proof<()> {
        match self.proved_other(parent, path) {
            Err(unproved) => {
                let excluded = self.excluded(parent, path).map_err(|_| unproved)?;
                self.refer(path.to_owned(), excluded);
                Ok(())
            }
            proved => proved,
        }
    }

    fn proved_other(&mut self, parent: &str, path: &str) -> Proof<()> {
        if let Some(object) = parent.strip_suffix("/filter")
            && self.host_opponent(object).is_some()
        {
            let host = ResolvedRef::AttachedTo(Box::new(ResolvedRefAttachedTo {}));
            self.refer(path.to_owned(), host);
            return Ok(());
        }
        if parent.ends_with("/forEach")
            && matches!(
                self.paths.trigger("/trigger"),
                Some(ast::Trigger::Attacks(_))
            )
        {
            if resolution::attack_count(self.paths, &self.out, parent) {
                self.refer(path.to_owned(), event_object(EventObjectRole::Subject));
                return Ok(());
            }
            if self
                .paths
                .filter(parent)
                .is_some_and(|f| f.compared.is_some())
                || self.context_mentioned(path)
            {
                return Err(no("other:context"));
            }
        }
        // CR 301.5, 303.4, 603.2: in "whenever enchanted (or equipped)
        // creature attacks, each other creature ...", "other" excludes the
        // creature that attacked, which the event names, not whatever the
        // source is attached to as the ability resolves.
        if self.kind == "triggered"
            && path.starts_with("/effects/")
            && matches!(self.paths.trigger("/trigger"), Some(ast::Trigger::Attacks(attack))
                if attack.grouping.is_none() && matches!(*attack.what, ast::ObjectRef::Variant28(_)))
            && parent
                .strip_suffix("/filter")
                .and_then(|object| self.paths.object(object))
                .and_then(crate::operands::group_filter)
                .is_some()
        {
            self.refer(path.to_owned(), event_object(EventObjectRole::Subject));
            return Ok(());
        }
        // CR 113.6, 701.9a, 702.29d: each alternative describes the
        // discarded card relative to the observing permanent. The other
        // alternative is not a second object in the same event.
        if self.permanent
            && self.kind == "triggered"
            && event_mention(parent)
            && let Some(at) = parent.strip_suffix("/what/filter")
            && matches!(
                self.paths.trigger(at),
                Some(ast::Trigger::Cycle(_) | ast::Trigger::Discards(_))
            )
        {
            self.refer(path.to_owned(), source());
            return Ok(());
        }
        if let Some(object) = parent.strip_suffix("/filter")
            && let Some(ast::ObjectRef::Target(target)) = self.paths.object(object)
            && let Some(own) = self.paths.selection_id(object)
            && self.other_target(object, target, own, path)?
        {
            return Ok(());
        }
        let set = parent.strip_suffix("/filter").and_then(|object| {
            Some((
                object,
                crate::operands::group_filter(self.paths.object(object)?)?,
            ))
        });
        // CR 608.2c: "each player chooses six lands. Destroy all other
        // permanents": other than the chosen ones, whatever the source is.
        if set.is_some()
            && self.kind != "spell"
            && let Some(chosen) = object_choice::left_out(self.paths, path)
        {
            self.refer(path.to_owned(), chosen);
            return Ok(());
        }
        if let Some((object, filter)) = set
            && self.source_is_only_set_antecedent(object, filter)
        {
            self.refer(path.to_owned(), source());
            return Ok(());
        }
        // CR 608.2c: "choose a kind of counter on a creature you control. Put
        // a counter of that kind on each other creature": other than it.
        if let Some(step) = parent.strip_suffix("/on/filter")
            && let Some(ast::Effect::PutCountersOf(put)) = self.paths.effect(step)
            && let ast::EffectPutCountersOfCounters::Select(existing) = put.counters.as_ref()
            && matches!(*existing.of, ast::ObjectRef::Filter(_))
        {
            self.refer(
                path.to_owned(),
                ResolvedRef::Past(resolution::Past::Picked(step.into())),
            );
            return Ok(());
        }
        if self.kind == "spell"
            || !self.permanent
            || self.context_mentioned(path)
            || self.unordered > 0
            || ((self.moved || self.left) && !path.starts_with("/trigger"))
        {
            // CR 608.2c: in a spell, which has no permanent source for
            // "other" to exclude (CR 109.1, 201.5), "destroy all other
            // creatures" after an instruction that acted on objects
            // excludes what the existing reference proof finds that
            // instruction named. An elided repeat of the instruction's own
            // set ("other creatures gain trample and get +1/+1") names no
            // antecedent.
            if self.kind == "spell"
                && let Some((object, filter)) = set
                // "Other" follows one object or several.
                && let Some(named) = [false, true].into_iter().find_map(|one| {
                    self.antecedent(&Anaphor {
                        path,
                        it: false,
                        one,
                        cls: filter.cls,
                        types: filter.types.as_deref().unwrap_or_default(),
                        described: false,
                    })
                    .ok()
                })
                && match &named {
                    ResolvedRef::Target(_) | ResolvedRef::SpellTarget(_) => true,
                    ResolvedRef::Past(past) if past.own() => {
                        let what = format!("{}/what", past.path().unwrap_or_default());
                        self.paths.object(&what) != self.paths.object(object)
                    }
                    _ => false,
                }
            {
                self.refer(path.to_owned(), named);
                return Ok(());
            }
            return Err(no("other:context"));
        }
        if let Some((sentence, rest)) = path
            .strip_prefix("/effects/")
            .and_then(|rest| rest.split_once('/'))
            && (sentence != "0"
                || rest
                    .strip_prefix("steps/")
                    .and_then(|rest| rest.split_once('/'))
                    .is_some_and(|(step, _)| step != "0"))
        {
            return Err(no("other:later-instruction"));
        }
        if let Some((_, relative)) = path
            .strip_prefix("/costs/")
            .and_then(|rest| rest.split_once('/'))
            && relative != "what/filter/other"
        {
            return Err(no("other:cost"));
        }
        // CR 601.2c: "two other targets" are other than the instruction's
        // first target, not the source.
        if matches!(
            self.paths.object(parent),
            Some(ast::ObjectRef::AnyTarget(_))
        ) {
            return Err(no("other:target"));
        }
        self.refer(path.to_owned(), source());
        Ok(())
    }

    /// Resolve "another target" against an earlier permanent target or the source.
    fn other_target(
        &mut self,
        object: &str,
        target: &ast::ObjectRefTarget,
        own: &str,
        path: &str,
    ) -> Proof<bool> {
        let later = target;
        let mut prior: Vec<_> = self
            .out
            .iter()
            .filter_map(|entry| {
                let RefEntry::Ref(row) = entry else {
                    return None;
                };
                let at = &row.path;
                match row.r#ref.as_ref() {
                    ResolvedRef::Target(target)
                        if self.permanent_targets.contains(&target.slot)
                            && matches!(self.paths.object(at), Some(ast::ObjectRef::Target(earlier))
                                if !kinds_apart(&earlier.filter, &later.filter))
                            && self.paths.selection_id(at).is_some_and(|id| id != own)
                            && in_scope(at, path)
                            && mode_step(at).is_some_and(|step| {
                                after(step, path)
                                    && (mode_step(path) != Some(step) || self.unordered == 0)
                            }) =>
                    {
                        Some(target.slot)
                    }
                    _ => None,
                }
            })
            .collect();
        prior.sort_unstable();
        prior.dedup();
        match prior.as_slice() {
            [slot] => {
                self.refer(path.to_owned(), target_ref(*slot));
                return Ok(true);
            }
            [] => {}
            _ => return Err(no("other:ambiguous-target")),
        }
        // CR 603.10a, 400.7e: the dying source is the antecedent,
        // but its graveyard card is the event's new object.
        if self.source_event_role().is_some()
            && self.trigger.is_some_and(printed_events::dies)
            && target.filter.cls == Some(ast::ObjectFilterCls::Card)
            && target
                .filter
                .zone
                .as_deref()
                .is_some_and(|z| z.zone == ast::Zone::Graveyard)
            && self.source_is_only_target_antecedent(object, own)
        {
            self.refer(
                path.to_owned(),
                event_object(EventObjectRole::ZoneChangeSuccessor),
            );
            return Ok(true);
        }
        if !self.left
            && target.filter.zone.is_none()
            && matches!(
                target.filter.cls,
                None | Some(ast::ObjectFilterCls::Permanent | ast::ObjectFilterCls::Token)
            )
            && self.source_is_only_target_antecedent(object, own)
        {
            self.refer(path.to_owned(), source());
            return Ok(true);
        }
        Ok(false)
    }

    /// CR 113.7, 608.2c: repeated "other" sets can share the ability's
    /// source without sharing their filters. An earlier set controlled by
    /// the opposing side cannot supply a member of this set either.
    fn source_is_only_set_antecedent(&self, object: &str, filter: &ast::ObjectFilter) -> bool {
        use ast::ObjectFilterControl::{NotYou, Opponent, You};
        let Some(step) = mode_step(object) else {
            return false;
        };
        if !self.permanent
            || !matches!(self.kind, "activated" | "triggered")
            || self.left
            || self.moved
            || !self.introduced.is_empty()
            || !self.moves.is_empty()
            || self
                .mentions
                .iter()
                .any(|(named, _)| matches!(named, Named::Produced { .. }))
            || object.strip_prefix(step) != Some("/what")
            || filter.zone.is_some()
        {
            return false;
        }
        self.source_uncontested(object, |at| {
            if at == object {
                return true;
            }
            // CR 603.4: a condition can name the triggered source by its
            // event role ("when this enters, if you cast it ...").
            if self.out.iter().any(|entry| {
                matches!(entry, RefEntry::Ref(row)
                if row.path == at && matches!(&*row.r#ref, ResolvedRef::EventObject(event)
                    if self.is_event_source(event)))
            }) {
                return true;
            }
            let Some(prior) = mode_step(at) else {
                return false;
            };
            if prior == step || at.strip_prefix(prior) != Some("/what") {
                return false;
            }
            let Some(earlier) = self
                .paths
                .object(at)
                .and_then(crate::operands::group_filter)
            else {
                return false;
            };
            let exclusion = format!("{at}/filter/other");
            self.out.iter().any(|entry| {
                matches!(entry, RefEntry::Ref(row)
                if row.path == exclusion && matches!(*row.r#ref, ResolvedRef::Source(_)))
            }) || matches!(
                (&earlier.control, &filter.control),
                (Some(Opponent | NotYou), Some(You)) | (Some(You), Some(Opponent | NotYou))
            )
        })
    }

    /// CR 109.1, 113.7a, 201.5: the permanent's ability identifies its
    /// source. After excluding any competing antecedent, that is the object
    /// "another target" excludes at announcement (CR 601.2c, 602.2b).
    fn source_is_only_target_antecedent(&self, object: &str, own: &str) -> bool {
        let Some(step) = mode_step(object) else {
            return false;
        };
        if !self.permanent
            || !matches!(self.kind, "activated" | "triggered")
            || self.instruction_moved
            || !self.introduced.is_empty()
            || !object
                .rsplit_once('/')
                .is_some_and(|(at, _)| at == step && self.paths.effect(at).is_some())
        {
            return false;
        }
        // CR 608.2c: a later action can reuse an earlier announcement.
        // For a fresh selection, an object introduced or moved by an
        // earlier action can compete with the source even if that action
        // named no target.
        if step != "/effects/0/steps/0"
            && !self.out.iter().any(|entry| {
                matches!(entry, RefEntry::Ref(row)
                if matches!(row.r#ref.as_ref(), ResolvedRef::Target(_))
                    && self.paths.selection_id(&row.path) == Some(own)
                    && mode_step(&row.path).is_some_and(|prior| {
                        prior != step && after(prior, object) && in_scope(&row.path, object)
                    }))
            })
            && (self.unordered > 0
                || !self.moves.is_empty()
                || self.mentions.iter().any(|(named, at)| {
                    matches!(named, Named::Produced { .. } | Named::Selection)
                        && at != step
                        && in_scope(at, object)
                        && after(at, object)
                }))
        {
            return false;
        }
        self.source_uncontested(object, |at| {
            matches!(self.paths.object(at), Some(ast::ObjectRef::Target(_)))
                && self.paths.selection_id(at) == Some(own)
        })
    }

    fn source_uncontested(&self, object: &str, recipient: impl Fn(&str) -> bool) -> bool {
        // A non-target antecedent may still own the exclusion. For example,
        // Farrel's Mantle names the enchanted attacker, whose damage goes to
        // another creature. Excluding the Aura would admit that attacker.
        // Check the whole current instruction, including deferred operands.
        self.paths.nodes().all(|(at, _)| {
            if mode_step(at).is_some_and(|other| !after(other, object)) {
                return true;
            }
            match steps::reference(self.paths, at) {
                None | Some(steps::Reference::Source) => true,
                Some(steps::Reference::Object(_)) if recipient(at) => true,
                _ => self.out.iter().any(|entry| {
                    matches!(entry, RefEntry::Ref(row) if row.path == at
                        && matches!(*row.r#ref, ResolvedRef::Source(_)))
                }),
            }
        })
    }
}
