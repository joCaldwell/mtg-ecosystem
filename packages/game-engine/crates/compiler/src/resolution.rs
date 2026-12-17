//! The account Rust proved from the printed card: a block-relative record of
//! every reference (closed `Ref` vocabulary), every printed step (its event
//! or structural scope) and every printed token (the span certificate). The
//! compositional lowerer reads it instead of rebuilding a reference graph or
//! counting printed punctuation, and each check below rejects with the exact
//! role or field it found.
//!
//! Families checked here: pronoun and event-object referents, step scopes,
//! span coverage, and source exclusion ("other"/"another" in a permanent's
//! own ability, CR 109.1, 201.5), which lowers only when the account names
//! the source or the proven previous-step subject; spell text and any other
//! referent reject at `ref:other:unproved:<kind>`.
//! The spending-rider and private-inspection exceptions use the typed
//! lowering proofs for their complete forms (CR 106.6, 608.2c/d, 701.20e).
//!
//! CR 102.1, 109.5, 113.7a, 201.5, 601.2c, 603.2, 608.2c, 608.2h, 700.2 (pinned 2026-11-06).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
mod source_exclusions;
mod span_fields;
mod step_inventory;
mod target_evidence;
pub(crate) mod vocabulary;
pub(super) use source_exclusions::{attack_count, other_polarity};
pub(super) use span_fields::SpanFields;
pub(super) use step_inventory::entries as step_entries;
pub(super) use target_evidence::{Paths as AbilityPaths, mode_split};
pub(crate) use vocabulary::{
    BlockResolution, CardResolution, ControllerRole, FaceResolution, LitOracleResolution, RefEntry,
    ResolvedRef, SpanSegment, StepEntry,
};
pub(super) use vocabulary::{
    BlockResolutionSpans, LitBullet, LitSelection, PlayerRelation, RefEntryDerived,
    RefEntryDerivedDerived, RefEntryEvaluated, RefEntryRef, ResolvedRefAnnouncedX,
    ResolvedRefAttachedTo, ResolvedRefBoundVar, ResolvedRefController, ResolvedRefEventObject,
    ResolvedRefEventPlayer, ResolvedRefLinkedResult, ResolvedRefSource, ResolvedRefSourceSuccessor,
    ResolvedRefSpellTarget, ResolvedRefStepResult, ResolvedRefTarget, SpanCertificate,
    SpanSegmentFields, SpanSegmentTrivia, StepResultRole,
};

/// The verified resolution of a card, with a selected face's printed blocks.
pub(super) struct Resolution {
    card: CardResolution,
    face: usize,
}

/// The one subtree of `ability` its lowerer reads whole, which the account
/// and the reference check omit: [`closed_rider`] or [`closed_declaration_cost`].
pub(super) fn closed_subtree(ability: &ast::Ability) -> Option<&'static str> {
    closed_rider(ability)
        .or_else(|| closed_declaration_cost(ability))
        .or_else(|| closed_activation_clause(ability))
}

/// CR 605.1a: "if it isn't a mana ability" on an "activates an ability"
/// trigger restates the event, which the trigger lowerer reads as part of
/// it ([`non_mana_activation`]), so the account omits the clause.
fn closed_activation_clause(ability: &ast::Ability) -> Option<&'static str> {
    let ast::Ability::Triggered(ability) = ability else {
        return None;
    };
    non_mana_activation(&ability.trigger, ability.condition.as_deref()?).then_some("/condition")
}

/// The trigger with its non-mana reading printed, when `condition` is
/// exactly [`non_mana_activation`]'s clause.
pub(crate) fn non_mana_trigger(
    trigger: &ast::Trigger,
    condition: &ast::Condition,
) -> Option<ast::Trigger> {
    let ast::Trigger::Activate(activated) = trigger else {
        return None;
    };
    non_mana_activation(trigger, condition).then(|| {
        let mut activated = activated.clone();
        activated.what.mana_ability = Some(false);
        ast::Trigger::Activate(activated)
    })
}

/// Whether `condition` is exactly "if it isn't a mana ability" on an
/// "activates an ability" trigger that prints no mana-ability field.
fn non_mana_activation(trigger: &ast::Trigger, condition: &ast::Condition) -> bool {
    let ast::Trigger::Activate(activated) = trigger else {
        return false;
    };
    let ast::Condition::Not(not) = condition else {
        return false;
    };
    let ast::Condition::IsFilter(is) = not.of.as_ref() else {
        return false;
    };
    activated.what.mana_ability.is_none()
        && matches!(is.what.as_ref(), ast::ObjectRef::It(_))
        && is.time.is_none()
        && is.filter.cls == Some(ast::ObjectFilterCls::Ability)
        && is.filter.mana_ability == Some(true)
        && crate::operands::present_fields(&is.filter).len() == 2
}

/// CR 508.1h, 509.1d: the cost lowerer proves the payer and count together. Keep
/// the affected set and any enclosing condition in the ordinary account.
pub(super) fn closed_declaration_cost(ability: &ast::Ability) -> Option<&'static str> {
    let ast::Ability::Static(block) = ability else {
        return None;
    };
    let (effect, path) = match block.effect.as_ref() {
        ast::StaticEffect::Conditional(guard) if guard.otherwise.is_none() => {
            (guard.effect.as_ref(), "/effect/effect/rule")
        }
        effect => (effect, "/effect/rule"),
    };
    let ast::StaticEffect::CombatRule(effect) = effect else {
        return None;
    };
    let ast::CombatRule::DeclarationCost(rule) = effect.rule.as_ref() else {
        return None;
    };
    crate::rules::declaration_cost(&effect.what, rule)
        .is_ok()
        .then_some(path)
}

/// CR 106.6: the riders of a mana ability's spending restriction that the
/// mana-rider lowerer reads whole, as one of its exact forms. Their "that
/// spell" is fixed by the form, so they carry no reference entries.
pub(super) fn closed_rider(ability: &ast::Ability) -> Option<&'static str> {
    const RIDERS: &str = "/effects/0/steps/0/riders";
    let ast::Ability::Activated(ability) = ability else {
        return None;
    };
    let ast::Effect::AddMana(step) = ability.effects.first()?.steps.first()? else {
        return None;
    };
    let riders = step.riders.as_deref()?;
    matches!(
        crate::rules::lower_spend_rule(step.restriction.as_deref(), Some(riders), Some(0)),
        Ok(Some(_))
    )
    .then_some(RIDERS)
}

impl Resolution {
    /// The account Rust proved from the printed card.
    pub(super) fn proved(card: CardResolution) -> Self {
        Self { card, face: 0 }
    }

    pub(super) fn face_count(&self) -> usize {
        self.card.faces.len()
    }

    pub(super) fn select_face(&mut self, index: usize) -> Result<(), Failure> {
        self.face = index;
        self.blocks().map(|_| ())
    }

    pub(super) fn block_offset(&self) -> usize {
        self.card.faces[..self.face]
            .iter()
            .filter_map(|face| face.blocks.as_ref())
            .map(Vec::len)
            .sum()
    }

    /// The account's reference entries of block `index` of the selected face.
    pub(super) fn block_refs(&self, index: usize) -> Result<&[RefEntry], Failure> {
        self.blocks()?
            .get(index)
            .map(|block| block.refs.as_slice())
            .ok_or_else(|| invalid("resolution", "missing block"))
    }

    fn blocks(&self) -> Result<&[BlockResolution], Failure> {
        self.card
            .faces
            .get(self.face)
            .filter(|face| face.source_face_index as usize == self.face)
            .ok_or_else(|| invalid("resolution", "missing or unordered resolved face"))?
            .blocks
            .as_deref()
            .ok_or_else(|| unsupported("resolution", "face:unparsed"))
    }

    /// CR 607.2d: a player derived from another block's linked result has
    /// no per-object storage to read yet, so a block that names one
    /// rejects. Every other resolved reference is lowered, or rejected at a
    /// located operand code, by the lowerer that reads it from the account
    /// ([`crate::references`]).
    #[cfg(test)]
    pub(super) fn references(&self, abilities: &serde_json::Value) -> Result<(), Failure> {
        let typed: Vec<ast::Ability> = decode(&abilities.to_string(), "abilities")?;
        self.references_with_types(&typed)
    }

    pub(super) fn references_with_types(&self, typed: &[ast::Ability]) -> Result<(), Failure> {
        let blocks = self.blocks()?;
        if typed.len() != blocks.len() {
            return Err(unsupported(
                "resolution",
                "resolution does not cover the AST blocks",
            ));
        }
        for (block, ability) in blocks.iter().zip(typed) {
            for entry in &block.refs {
                if let RefEntry::Derived(d) = entry
                    && matches!(&*d.derived.of, ResolvedRef::LinkedResult(_))
                {
                    return Err(unsupported(
                        "resolution",
                        format!(
                            "ref:derived:{}:linked-result:{}",
                            d.derived.relation.as_str(),
                            BlockKind::of(ability).name()
                        ),
                    ));
                }
            }
        }
        Ok(())
    }

    /// CR 608.2c (the rules of English decide what "other" excludes; CR
    /// 109.1, 201.5 name the source object): the exclusion every resolving
    /// "each/all other" set or "for each other" count of a block names. In
    /// a permanent's own ability Rust proves it is the ability's source
    /// ([`source_exclusions`]); the operand lowerer then excludes
    /// [`kir::Ref::Source`]. Every such site outside the trigger and costs,
    /// including nested bodies (reflexive, class level, granted ability),
    /// must be proven, so a site whose "other" names a target rejects here.
    /// A spell's "other" names an antecedent instead: this rejects every
    /// spell site except a top-level step operand, which the operand
    /// lowerer owns.
    pub(super) fn source_exclusions(&self, abilities: &[ast::Ability]) -> Result<(), Failure> {
        let blocks = self.blocks()?;
        if abilities.len() != blocks.len() {
            return Err(unsupported(
                "resolution",
                "resolution does not cover the AST blocks",
            ));
        }
        for (ability, block) in abilities.iter().zip(blocks) {
            let kind = match ability {
                ast::Ability::Spell(_) => BlockKind::Spell,
                ast::Ability::Activated(_) | ast::Ability::Loyalty(_) => BlockKind::Activated,
                ast::Ability::Triggered(_) | ast::Ability::Chapter(_) => BlockKind::Triggered,
                _ => continue,
            };
            if !source_exclusions::proved(kind, ability, block) {
                return Err(unsupported(
                    "resolution",
                    format!("ref:other:unproved:{}", kind.name()),
                ));
            }
        }
        Ok(())
    }

    /// CR 608.2c: every reference operand the AST prints (`{"ref":..}` or
    /// `{"player":..}`) carries its resolution entry; a deleted entry would
    /// otherwise leave the lowerer reading the operand by shape alone. A
    /// spending rider the mana-rider lowerer reads whole and a declaration-cost
    /// rule the static lowerer reads whole are the exceptions
    /// ([`closed_subtree`]), as are the literal operands of a cast-keyword
    /// grant (`rules::cast_keyword_operands`).
    pub(super) fn referenced(&self, typed: &[ast::Ability]) -> Result<(), Failure> {
        for (index, block) in self.blocks()?.iter().enumerate() {
            let resolved: BTreeSet<&str> = block.refs.iter().map(entry_path).collect();
            let operands = typed.get(index).map(reference_operands).unwrap_or_default();
            let whole_operand = typed.get(index).and_then(closed_subtree);
            let mut closed = typed
                .get(index)
                .map(crate::compose::attached_player::whole_operands)
                .unwrap_or_default();
            closed.extend(
                typed
                    .get(index)
                    .map(crate::rules::cast_keyword_operands)
                    .unwrap_or_default(),
            );
            closed.extend(crate::compose::linked_exile::read_operands(typed, index));
            if let Some(path) = operands.iter().find(|p| {
                !resolved.contains(p.as_str())
                    && !whole_operand.is_some_and(|r| p.starts_with(r))
                    && !closed.iter().any(|r| p.starts_with(r))
            }) {
                return Err(unsupported(
                    "resolution",
                    format!("unresolved reference operand {path}"),
                ));
            }
        }
        Ok(())
    }

    /// CR 601.2c, 608.2b: each printed target of block `index` is the slot
    /// the resolution assigns it, and a pronoun resolved to a target names
    /// the block's sole announced target, the only one the lowerer binds a
    /// pronoun to. `targets` are the block's lowered announcements.
    pub(super) fn target_slots(
        &self,
        index: usize,
        ability: &ast::Ability,
        targets: &[TargetSpec],
    ) -> Result<(), Failure> {
        self.target_slots_with_reflexive(index, ability, targets, None)
    }

    pub(super) fn target_slots_with_reflexive(
        &self,
        index: usize,
        ability: &ast::Ability,
        targets: &[TargetSpec],
        reflexive: Option<&[TargetSpec]>,
    ) -> Result<(), Failure> {
        let block = self
            .blocks()?
            .get(index)
            .ok_or_else(|| invalid("resolution", "missing block"))?;
        target_evidence::verify(block, ability, targets, reflexive)
    }

    /// CR 113.10a, 601.2c: the target rows of the quoted ability at
    /// `quoted` in block `index` name that ability's own announced targets,
    /// not the granting block's. Its rows are read at its own paths.
    pub(super) fn quoted_target_slots(
        &self,
        index: usize,
        quoted: &str,
        ability: &ast::Ability,
        targets: &[TargetSpec],
    ) -> Result<(), Failure> {
        let block = self
            .blocks()?
            .get(index)
            .ok_or_else(|| invalid("resolution", "missing block"))?;
        let strip = |at: &mut String| match at.strip_prefix(quoted) {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => {
                *at = rest.to_owned();
                true
            }
            _ => false,
        };
        let refs = block
            .refs
            .iter()
            .filter_map(|entry| {
                let mut entry = entry.clone();
                let (path, scope, reference) = match &mut entry {
                    RefEntry::Ref(row) => (&mut row.path, &mut row.scope, Some(&mut *row.r#ref)),
                    RefEntry::Derived(row) => {
                        (&mut row.path, &mut row.scope, Some(&mut *row.derived.of))
                    }
                    RefEntry::Evaluated(row) => (&mut row.path, &mut row.scope, None),
                };
                strip(path).then_some(())?;
                if let Some(at) = scope.as_mut()
                    && strip(at)
                {
                    *scope = Some(at.clone()).filter(|at| !at.is_empty());
                }
                match reference {
                    Some(ResolvedRef::StepResult(result)) => _ = strip(&mut result.step),
                    Some(ResolvedRef::LinkedResult(result)) => _ = strip(&mut result.step),
                    Some(ResolvedRef::BoundVar(binding)) => _ = strip(&mut binding.id),
                    _ => {}
                }
                Some(entry)
            })
            .collect();
        let inner = BlockResolution {
            refs,
            ..block.clone()
        };
        target_evidence::verify(&inner, ability, targets, None)
    }

    /// The resolution and the AST describe the same clauses: every
    /// reference addresses an AST operand (or an implicit operand of an
    /// existing object), and the printed steps are exactly the step entries,
    /// each under its own AST discriminant. A clause removed, added or
    /// changed after resolution leaves a dangling or missing entry. Returns
    /// every step the resolution does not account for as (block, path,
    /// effect); composition rejects at the first and the gap report names
    /// them all.
    pub(super) fn unaccounted_steps(
        &self,
        typed: &[ast::Ability],
    ) -> Result<Vec<(usize, String, String)>, Failure> {
        let mut unaccounted = Vec::new();
        let blocks = self.blocks()?;
        if typed.len() != blocks.len() {
            return Err(unsupported(
                "resolution",
                "resolution does not cover the AST blocks",
            ));
        }
        for (index, (typed, block)) in typed.iter().zip(blocks).enumerate() {
            let mismatch = |what: &str, path: &str| {
                unsupported(
                    "resolution",
                    format!("{what} {path} does not cover the AST"),
                )
            };
            let members = Members::new(typed);
            let mut seen = BTreeSet::new();
            for entry in &block.refs {
                let path = entry_path(entry);
                if !seen.insert(path) || !members.addresses(path) {
                    return Err(mismatch("reference", path));
                }
            }
            let mut steps = Vec::with_capacity(block.steps.len());
            typed.visit_steps(|path, effect| steps.push((path.to_owned(), effect)));
            if steps.len() != block.steps.len() {
                return Err(mismatch("step map", ""));
            }
            for ((expected_path, expected_effect), entry) in steps.into_iter().zip(&block.steps) {
                let expected_scope = step_inventory::scope(expected_effect);
                let (path, effect, scope, accounted) = match entry {
                    StepEntry::Event(e) => (
                        &e.path,
                        e.ast_effect.as_str(),
                        None,
                        e.event.as_str() == e.ast_effect.as_str(),
                    ),
                    StepEntry::Scope(s) => (&s.path, s.ast_effect.as_str(), Some(s.scope), true),
                };
                if expected_path != *path
                    || expected_effect.tag() != effect
                    || scope != expected_scope
                {
                    return Err(mismatch("step", path));
                }
                if !accounted {
                    unaccounted.push((index, path.clone(), effect.to_string()));
                }
            }
        }
        Ok(unaccounted)
    }

    /// CR 201.5: a printed `{"ref":"self"}` the account resolved, unscoped,
    /// to this exact source becomes the lowerer's typed `this` with the
    /// face's noun, a damage source's included. A `self` inside a quoted
    /// ability names the grantor, not the holder its `this` names, so it
    /// stays `self` for the quoted lowerer (CR 201.5a); a carrier with no
    /// `this` form declines at its path.
    pub(super) fn canonical_blocks(
        &self,
        typed: &[ast::Ability],
        noun: &str,
    ) -> Result<Vec<ast::Ability>, Failure> {
        let blocks = self.blocks()?;
        let mut canonical = typed.to_vec();
        for (index, ability) in canonical.iter_mut().enumerate() {
            let block = blocks.get(index).ok_or_else(|| {
                unsupported("resolution", "resolution does not cover the AST blocks")
            })?;
            // CR 603.7d-e, 603.12: a reflexive ability has its creator's
            // source, so a source row scoped to one names this source.
            let mut reflexives = Vec::new();
            ability.visit_steps(|path, effect| {
                if matches!(effect, ast::Effect::CreateReflexiveTrigger(_)) {
                    reflexives.push(path.to_owned());
                }
            });
            let reflexive = |scope: &str| reflexives.iter().any(|path| path == scope);
            ability.rewrite_self_references(|path, carrier| {
                let source = block.refs.iter().any(|entry| {
                    matches!(entry, RefEntry::Ref(r) if r.path == path
                        && r.scope.as_deref().is_none_or(reflexive)
                        && matches!(&*r.r#ref, ResolvedRef::Source(_)))
                });
                if !source {
                    return Err(unsupported(path, "ref:self:unbound_source"));
                }
                if in_quoted(path) {
                    return Ok(());
                }
                let noun = noun.to_owned();
                match carrier {
                    ast::SelfReference::ObjectRef(object) => {
                        *object = ast::ObjectRef::This(Box::new(ast::ObjectRefThis { noun }));
                    }
                    ast::SelfReference::StaticEffectCastRestrictionWhat(what) => {
                        *what = ast::StaticEffectCastRestrictionWhat::This(Box::new(
                            ast::StaticEffectCastRestrictionWhatThis { noun },
                        ));
                    }
                    ast::SelfReference::UnanimousChoiceDamageSource(_)
                    | ast::SelfReference::StaticEffectCommanderPregameChoiceWhat(_) => {
                        return Err(unsupported(path, "ref:self:no_this_form"));
                    }
                }
                Ok(())
            })?;
        }
        Ok(canonical)
    }

    /// The certified segments of block `index`: the AST fields each printed
    /// byte range produced, in printed order. Trivia (a modal bullet) names
    /// no field. [`Resolution::spans`] has checked the tiling.
    pub(super) fn segments(
        &self,
        index: usize,
    ) -> Result<Vec<(Vec<String>, usize, usize)>, Failure> {
        let block = self
            .blocks()?
            .get(index)
            .ok_or_else(|| invalid("resolution", "missing block"))?;
        let offset = |n: i64| usize::try_from(n).map_err(|_| invalid("resolution.spans", "offset"));
        block
            .spans
            .certificate
            .segments
            .iter()
            .filter_map(|segment| match segment {
                SpanSegment::Fields(f) => Some((f.fields.clone(), f.start, f.end)),
                SpanSegment::Trivia(_) => None,
            })
            .map(|(fields, start, end)| Ok((fields, offset(start)?, offset(end)?)))
            .collect()
    }

    /// Whether block `index` records any reference entry at `path`.
    pub(super) fn binds(&self, index: usize, path: &str) -> Result<bool, Failure> {
        let block = self
            .blocks()?
            .get(index)
            .ok_or_else(|| invalid("resolution", "missing block"))?;
        Ok(block.refs.iter().any(|entry| entry_path(entry) == path))
    }

    /// An unscoped reference to the target announced by this block.
    pub(super) fn target_slot_at(&self, index: usize, path: &str) -> Result<Option<u32>, Failure> {
        let block = self
            .blocks()?
            .get(index)
            .ok_or_else(|| invalid("resolution", "missing block"))?;
        Ok(block.refs.iter().find_map(|entry| match entry {
            RefEntry::Ref(r) if r.path == path && r.scope.is_none() => match &*r.r#ref {
                ResolvedRef::Target(t) => u32::try_from(t.slot).ok(),
                _ => None,
            },
            _ => None,
        }))
    }

    /// An unscoped reference to the objects an instruction of this block
    /// produced: the account path of the producing step.
    pub(super) fn step_objects_at(
        &self,
        index: usize,
        path: &str,
    ) -> Result<Option<&str>, Failure> {
        let block = self
            .blocks()?
            .get(index)
            .ok_or_else(|| invalid("resolution", "missing block"))?;
        Ok(block.refs.iter().find_map(|entry| match entry {
            RefEntry::Ref(r) if r.path == path && r.scope.is_none() => match &*r.r#ref {
                ResolvedRef::StepResult(p) if p.role == vocabulary::StepResultRole::Objects => {
                    Some(p.step.as_str())
                }
                _ => None,
            },
            _ => None,
        }))
    }

    /// The rows at `copy` are exactly the one unscoped reference at
    /// `from`: the same resolved player, repeated.
    pub(super) fn repeats_ref(
        &self,
        index: usize,
        from: &str,
        copy: &str,
    ) -> Result<bool, Failure> {
        let block = self
            .blocks()?
            .get(index)
            .ok_or_else(|| invalid("resolution", "missing block"))?;
        let only = |path: &str| {
            let mut rows = block.refs.iter().filter(|entry| entry_path(entry) == path);
            match (rows.next(), rows.next()) {
                (Some(RefEntry::Ref(r)), None) if r.scope.is_none() => Some(&r.r#ref),
                _ => None,
            }
        };
        Ok(only(from).is_some_and(|from| only(copy) == Some(from)))
    }

    pub(super) fn binds_target_player_selection(
        &self,
        index: usize,
        who: &str,
        implicit: &str,
        slot: i64,
    ) -> Result<bool, Failure> {
        let block = self
            .blocks()?
            .get(index)
            .ok_or_else(|| invalid("resolution", "missing block"))?;
        let of = format!("{who}/of");
        let selection = block.refs.iter().any(
            |entry| matches!(entry, RefEntry::Evaluated(e) if e.path == who && e.scope.is_none()),
        );
        let target = block.refs.iter().any(|entry| {
            matches!(entry, RefEntry::Ref(r) if r.path == of && r.scope.is_none()
                && matches!(&*r.r#ref, ResolvedRef::Target(t) if t.slot == slot))
        });
        let payer = block
            .refs
            .iter()
            .find(|entry| entry_path(entry) == implicit);
        Ok(selection
            && target
            && payer.is_some_and(|entry| {
                matches!(entry, RefEntry::Ref(r) if r.scope.is_none()
                && matches!(&*r.r#ref, ResolvedRef::StepResult(p)
                    if p.step == who && p.role == vocabulary::StepResultRole::Selection))
            }))
    }

    /// CR 109.5, 603.2, 608.2d: the kernel player a printed player operand
    /// of block `index` at `path` resolves to: the block's own controller
    /// ("you") or a kernel event player of its own trigger. Any other
    /// resolution, or none, is no control chooser or payer.
    pub(super) fn control_player(
        &self,
        index: usize,
        ability: &ast::Ability,
        path: &str,
        context: kir::Context,
    ) -> Result<Option<kir::PlayerExpr>, Failure> {
        let block = self
            .blocks()?
            .get(index)
            .ok_or_else(|| invalid("resolution", "missing block"))?;
        // CR 113.10a: inside a quoted ability the account scopes its
        // references to that ability, and its "you" is that ability's
        // controller; the innermost enclosing quoted ability answers.
        // Operand paths stay absolute in the block's tree.
        let nodes = target_evidence::Paths::operands(ability);
        let abilities = target_evidence::Paths::new(ability);
        let (scope, ability) =
            std::iter::successors(path.rsplit_once('/').map(|(head, _)| head), |at| {
                at.rsplit_once('/').map(|(head, _)| head)
            })
            .take_while(|at| !at.is_empty())
            .find_map(|at| abilities.ability(at).map(|inner| (Some(at), inner)))
            .unwrap_or((None, ability));
        let in_scope = |at: &Option<String>| at.as_deref() == scope;
        let kind = BlockKind::of(ability);
        let of = format!("{path}/of");
        Ok(block.refs.iter().find_map(|entry| match entry {
            // CR 608.2h: "its controller" the account evaluates, whose
            // object is one of the block's announced targets.
            RefEntry::Evaluated(e)
                if e.path == path
                    && in_scope(&e.scope)
                    && matches!(nodes.player(path), Some(ast::PlayerRef::Controller(_))) =>
            {
                block.refs.iter().find_map(|entry| match entry {
                    RefEntry::Ref(r) if r.path == of && in_scope(&r.scope) => {
                        match &*r.r#ref {
                            ResolvedRef::Target(t) => u32::try_from(t.slot).ok().map(|slot| {
                                kir::PlayerExpr::ControllerOf {
                                    object: kir::Ref::Target { slot },
                                }
                            }),
                            _ => None,
                        }
                    }
                    _ => None,
                })
            }
            RefEntry::Ref(r) if r.path == path && in_scope(&r.scope) => match &*r.r#ref {
                ResolvedRef::Controller(c) if Some(c.role) == kind.controller() => {
                    Some(kir::PlayerExpr::you(context))
                }
                // CR 115.1, 608.2c: a target player, or a later "that
                // player" the account resolved to one.
                ResolvedRef::Target(t)
                    if matches!(
                        nodes.player(path),
                        Some(
                            ast::PlayerRef::TargetPlayer(_)
                                | ast::PlayerRef::TargetOpponent(_)
                                | ast::PlayerRef::ThatPlayer(_)
                                | ast::PlayerRef::ThePlayer(_)
                                | ast::PlayerRef::They(_)
                        )
                    ) =>
                {
                    u32::try_from(t.slot).ok().map(kir::PlayerExpr::target)
                }
                ResolvedRef::EventPlayer(e) if kind == BlockKind::Triggered => {
                    player_role(&e.role).map(kir::PlayerExpr::event)
                }
                _ => None,
            },
            // CR 608.2h: "its controller", the current or last-known
            // controller of one of the block's announced targets.
            RefEntry::Derived(d) if d.path == path && in_scope(&d.scope) => {
                match (&d.derived.relation, &*d.derived.of) {
                    (vocabulary::PlayerRelation::Controller, ResolvedRef::Target(t)) => {
                        u32::try_from(t.slot)
                            .ok()
                            .map(|slot| kir::PlayerExpr::ControllerOf {
                                object: kir::Ref::Target { slot },
                            })
                    }
                    _ => None,
                }
            }
            _ => None,
        }))
    }

    /// The span certificate tiles the normalized block text: segments are
    /// sorted, disjoint UTF-8 ranges on character boundaries, separated only
    /// by whitespace; every field they name exists in the block AST; every
    /// top-level sentence has a segment of its own; a bullet mark is the only
    /// trivia; an ability word is printed as `Word —`.
    pub(super) fn spans(
        &self,
        index: usize,
        text: &str,
        ability: &ast::Ability,
    ) -> Result<(), Failure> {
        let block = self
            .blocks()?
            .get(index)
            .ok_or_else(|| unsupported("resolution", "resolution does not cover the AST blocks"))?;
        let fields = SpanFields::new(ability);
        let certificate = &block.spans.certificate;
        let wrong = |why: &str| unsupported("resolution.spans", why.to_owned());
        if usize::try_from(certificate.bytes).ok() != Some(text.len()) {
            return Err(wrong("certificate length differs from the block text"));
        }
        let mut cursor = 0usize;
        let mut sentences = BTreeSet::new();
        // The top-level block fields some span names ("" names them all).
        let mut printed_fields = BTreeSet::new();
        for segment in &certificate.segments {
            let (start, end) = match segment {
                SpanSegment::Trivia(t) => (t.start, t.end),
                SpanSegment::Fields(f) => (f.start, f.end),
            };
            let (Ok(start), Ok(end)) = (usize::try_from(start), usize::try_from(end)) else {
                return Err(wrong("negative span offset"));
            };
            if start < cursor || end <= start || end > text.len() {
                return Err(wrong(
                    "spans are unsorted, empty, overlapping or out of range",
                ));
            }
            let (Some(gap), Some(printed)) = (text.get(cursor..start), text.get(start..end)) else {
                return Err(wrong("span offset splits a character"));
            };
            if !gap.chars().all(char::is_whitespace) {
                return Err(wrong("printed text outside every span"));
            }
            match segment {
                SpanSegment::Trivia(_) => {
                    if !matches!(printed, "•" | "+") {
                        return Err(wrong("trivia that is not a modal bullet"));
                    }
                }
                SpanSegment::Fields(f) => {
                    if f.fields.is_empty() {
                        return Err(wrong("span names no AST field"));
                    }
                    for field in &f.fields {
                        if !fields.contains(field) {
                            return Err(wrong("span names a missing AST field"));
                        }
                        printed_fields.insert(field.split('/').nth(1).unwrap_or("").to_owned());
                    }
                    if let [field] = f.fields.as_slice() {
                        if let Some(i) = field
                            .strip_prefix("/effects/")
                            .filter(|i| i.bytes().all(|b| b.is_ascii_digit()))
                        {
                            sentences.insert(i.parse::<usize>().map_err(|_| wrong("index"))?);
                        }
                        if field == "/abilityWord"
                            && fields
                                .block
                                .ability_word
                                .is_none_or(|word| printed != format!("{word} —"))
                        {
                            return Err(wrong("ability word span differs from the AST"));
                        }
                    }
                }
            }
            cursor = end;
        }
        if !text[cursor..].chars().all(char::is_whitespace) {
            return Err(wrong("printed text outside every span"));
        }
        // A block field no printed token produced (an added restriction, a
        // condition) is not the printed block.
        if !printed_fields.contains("")
            && fields
                .block
                .fields
                .iter()
                .any(|key| !printed_fields.contains(*key))
        {
            return Err(wrong("an AST field has no printed text"));
        }
        let effects = fields.block.effects.map_or(0, <[_]>::len);
        if sentences != (0..effects).collect() {
            return Err(wrong(
                "a printed sentence and an AST sentence do not correspond",
            ));
        }
        Ok(())
    }
}

/// The account encodes a proved role as a label. Its inverse decodes the
/// exact role; it does not select one based on the surrounding trigger.
pub(crate) fn player_role_label(role: kir::EventPlayerRole) -> &'static str {
    use kir::EventPlayerRole as Role;
    match role {
        Role::Caster => "caster",
        Role::ActivatingPlayer => "activating-player",
        Role::DamagedPlayer => "deals-damage",
        Role::DrawingPlayer => "draws",
        Role::DefendingPlayer => "defending-player",
        Role::AttackingPlayer => "attacking-player",
        Role::AttackingOpponent => "attacking-opponent",
        Role::ControllerOfEventObject => "controller-of-event-object",
        Role::ActivePlayer => "active-player",
        Role::TargetingPlayer => "targeting-player",
    }
}

pub(crate) fn player_role(label: &str) -> Option<kir::EventPlayerRole> {
    kir::EventPlayerRole::ALL
        .into_iter()
        .find(|&role| player_role_label(role) == label)
}

/// The printed block kind a reference sits in (CR 113.3).
#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Spell,
    Activated,
    Triggered,
    Static,
    Other,
}

impl BlockKind {
    fn of(ability: &ast::Ability) -> Self {
        match ability {
            ast::Ability::Spell(_) => Self::Spell,
            ast::Ability::Activated(_) | ast::Ability::Loyalty(_) => Self::Activated,
            ast::Ability::Triggered(_) | ast::Ability::Chapter(_) => Self::Triggered,
            ast::Ability::Static(_) => Self::Static,
            _ => Self::Other,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Spell => "spell",
            Self::Activated => "activated",
            Self::Triggered => "triggered",
            Self::Static => "static",
            Self::Other => "keywords",
        }
    }

    /// CR 109.5: whose "you" a controller reference in this block means.
    fn controller(self) -> Option<ControllerRole> {
        match self {
            Self::Spell => Some(ControllerRole::SpellController),
            Self::Activated | Self::Triggered => Some(ControllerRole::AbilityController),
            Self::Static => Some(ControllerRole::StaticController),
            Self::Other => None,
        }
    }
}

/// Exact encoding of an object role proved by a printed trigger mention.
pub(crate) fn object_role_label(role: kir::EventObjectRole) -> &'static str {
    use kir::EventObjectRole as Role;
    match role {
        Role::Entered => "enters",
        Role::Died => "dies",
        Role::DealtDamage => "deals-damage",
        Role::Damaged => "is-dealt-damage",
        Role::CastSpell => "cast",
        Role::ManaProducer => "taps-for-mana",
        Role::AbilitySource => "ability-source",
        Role::Attacked => "attacks",
        Role::CombatCounterpart => "combat-counterpart",
        Role::Chosen => "chosen",
        Role::Sacrificed => "sacrifices",
        Role::LeftBattlefield => "leaves-battlefield",
        Role::ZoneChangeSuccessor => "zone-change-successor",
    }
}

/// The entry of the node at `path` that names the spell of its event.
pub(crate) fn event_spell(path: &str) -> RefEntry {
    RefEntry::Ref(Box::new(RefEntryRef {
        path: path.to_owned(),
        scope: None,
        r#ref: Box::new(ResolvedRef::EventObject(Box::new(ResolvedRefEventObject {
            role: object_role_label(kir::EventObjectRole::CastSpell).to_owned(),
        }))),
    }))
}

pub(crate) fn object_role(label: &str) -> Option<kir::EventObjectRole> {
    kir::EventObjectRole::ALL
        .into_iter()
        .find(|&role| object_role_label(role) == label)
}

/// CR 608.2c: "the sacrificed creature", "the revealed card": one object
/// a contextual event acted on, with no player or period of its own.
pub(crate) fn contextual_result(
    related: &ast::ObjectRefRelated,
) -> Option<ast::ObjectRelationEventResultEvent> {
    match related.relation.as_ref() {
        ast::ObjectRelation::EventResult(event)
            if related.number == ast::ObjectRefCopyResultNumber::Singular
                && event.scope == ast::ObjectRelationEventResultScope::Contextual
                && event.period.is_none()
                && event.who.is_none() =>
        {
            Some(event.event)
        }
        _ => None,
    }
}

/// CR 406.2, 608.2c: "the cards exiled this way" or "the exiled card",
/// with no player or period of its own.
pub(crate) fn exile_event_result(related: &ast::ObjectRefRelated) -> bool {
    matches!(related.relation.as_ref(), ast::ObjectRelation::EventResult(event)
        if event.event == ast::ObjectRelationEventResultEvent::Exile
            && event.period.is_none() && event.who.is_none())
}

pub(crate) fn entry_path(entry: &RefEntry) -> &str {
    match entry {
        RefEntry::Ref(r) => &r.path,
        RefEntry::Derived(d) => &d.path,
        RefEntry::Evaluated(e) => &e.path,
    }
}

/// CR 608.2c: every reference operand block `ability` prints, in archive
/// order (pre-order, members by key): an object spelling a `ref` or
/// `player`, a CR 607.2d chosen-value mana choice, and a scalar player
/// relation the account always resolves (a controlled or owned zone or
/// object and an owner's destination) at the relation's own path.
fn reference_operands(ability: &ast::Ability) -> Vec<String> {
    let mut operands = BTreeSet::new();
    ability.visit_scalars(|path, value, _| {
        let (object, key) = path.rsplit_once('/').unwrap_or(("", path));
        match (key, value) {
            ("ref" | "player", _) => {
                operands.insert(object.to_owned());
            }
            ("choice", "chosen-value")
                if object.ends_with("/mana/choice") || object.ends_with("/mana/amount/colors") =>
            {
                operands.insert(object.to_owned());
            }
            ("control", "you" | "opponent") | ("owner" | "whose", "your") | ("to", "owner") => {
                operands.insert(path.to_owned());
            }
            _ => {}
        }
    });
    let mut operands: Vec<String> = operands.into_iter().collect();
    operands.sort_by(|a, b| archive_order(a, b));
    operands
}

/// Archive path order: a member before its descendants, list items by index
/// and object members by key.
fn archive_order(a: &str, b: &str) -> std::cmp::Ordering {
    let segment = |s: &str| (s.parse::<usize>().ok(), s.to_owned());
    a.split('/').map(segment).cmp(b.split('/').map(segment))
}

/// The typed archive members of one block a reference path can address.
struct Members<'a> {
    nodes: target_evidence::Paths<'a>,
    /// Every archived string member ([`ast::Ability::visit_scalars`]).
    scalars: BTreeSet<String>,
    /// Every archive object holding a string member; a list holding
    /// strings is not an object.
    holders: BTreeSet<String>,
}

impl<'a> Members<'a> {
    fn new(ability: &'a ast::Ability) -> Self {
        let mut scalars = BTreeSet::new();
        let mut holders = BTreeSet::new();
        ability.visit_scalars(|path, _, place| {
            scalars.insert(path.to_owned());
            if place == ast::ScalarPlace::Member {
                holders.insert(
                    path.rsplit_once('/')
                        .map_or("", |(object, _)| object)
                        .to_owned(),
                );
            }
        });
        Self {
            nodes: target_evidence::Paths::operands(ability),
            scalars,
            holders,
        }
    }

    /// A reference addresses a typed operand node, an archived string
    /// member or an object holding one, an implicit member of such an
    /// object (an unprinted payer or recipient), or a filter's printed
    /// `other` source exclusion.
    fn addresses(&self, path: &str) -> bool {
        let (parent, key) = path.rsplit_once('/').unwrap_or(("", path));
        self.nodes.node(path).is_some()
            || self.scalars.contains(path)
            || self.holders.contains(path)
            || self.holders.contains(parent)
            || (key == "other"
                && match self.nodes.node(parent) {
                    Some(ast::AbilityNode::Filter(filter)) => filter.other.is_some(),
                    Some(ast::AbilityNode::CastFilter(filter)) => filter.other.is_some(),
                    Some(ast::AbilityNode::PlayerFilter(filter)) => filter.other.is_some(),
                    _ => false,
                })
    }
}

/// CR 113.10: whether `path` lies inside an ability a static or an effect
/// grants in quotes.
pub(crate) fn in_quoted(path: &str) -> bool {
    path.match_indices("/abilities/").any(|(at, list)| {
        let rest = &path[at + list.len()..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        digits > 0
            && rest[digits..]
                .strip_prefix("/ability")
                .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn block(refs: Value, steps: Value) -> Resolution {
        Resolution::proved(serde_json::from_value(json!({"artifactKind":"oracle-resolution","schemaVersion":1,"faces":[{"sourceFaceIndex":0,"blocks":[{"refs":refs,"steps":steps,"spans":{"certificate":{"bytes":0,"segments":[]}}}]}]})).unwrap())
    }

    #[test]
    fn modal_steps_closed_riders_exclusions_and_linked_results() {
        let row: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/cards/387ae7be-1cb5-4ae8-bb63-edf4941945a9.json"
        ))
        .unwrap();
        let typed: Vec<ast::Ability> =
            serde_json::from_value(row["faces"][0]["result"]["abilities"].clone()).unwrap();
        let entries = step_entries(&typed[0]).unwrap();
        assert_eq!(
            serde_json::to_string(&entries).unwrap(),
            r#"[{"path":"/effects/0/steps/0","astEffect":"modal","scope":"member-steps"},{"path":"/effects/0/steps/0/options/0/effects/0/steps/0","astEffect":"return-to-hand","event":"return-to-hand"},{"path":"/effects/0/steps/0/options/1/effects/0/steps/0","astEffect":"pump","event":"pump"},{"path":"/effects/0/steps/0/options/2/effects/0/steps/0","astEffect":"pump","event":"pump"}]"#
        );
        let verify = |s: &[StepEntry]| {
            block(json!([]), serde_json::to_value(s).unwrap()).unaccounted_steps(&typed)
        };
        assert!(verify(&entries).unwrap().is_empty());
        let mut reordered = entries.clone();
        reordered.swap(2, 3);
        let mut wrong = entries;
        if let StepEntry::Scope(m) = &mut wrong[0] {
            m.scope = vocabulary::StructuralScope::Iteration;
        }
        assert!(verify(&reordered).is_err() && verify(&wrong).is_err());

        let row: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/cards/36937483-30cb-449a-8028-75017a124922.json"
        ))
        .unwrap();
        let ab = row.pointer("/faces/0/result/abilities/1").unwrap().clone();
        let closed = |v| closed_rider(&serde_json::from_value(v).unwrap());
        let path = "/effects/0/steps/0/riders";
        assert_eq!(closed(ab.clone()), Some(path));
        let mut sites = Vec::new();
        serde_json::from_value::<ast::Ability>(ab.clone())
            .unwrap()
            .visit_steps(|p, s| sites.push((p.to_owned(), s.tag())));
        assert_eq!(
            sites,
            [
                ("/effects/0/steps/0".into(), "add-mana"),
                (format!("{path}/0/effects/0/steps/0"), "cant")
            ]
        );
        let (mut bad, mut moved) = (ab.clone(), ab.clone());
        bad.pointer_mut(path).unwrap()[0]["spentOn"] = json!([]);
        let steps = moved["effects"][0]["steps"].as_array_mut().unwrap();
        let mut plain = steps[0].clone();
        plain.as_object_mut().unwrap().remove("riders");
        steps.insert(0, plain);
        assert!(
            [bad, moved, json!({"kind":"spell","effects":ab["effects"]})]
                .into_iter()
                .all(|v| closed(v).is_none())
        );

        let set = json!({"ref":"all","filter":{"types":["creature"],"other":true}});
        let ab = |a, b, sep| {
            let (ta, tb) = (
                json!({"effect":"tap","what":a}),
                json!({"effect":"tap","what":b}),
            );
            let eff = if sep {
                json!([{"steps":[ta]},{"steps":[tb]}])
            } else {
                json!([{"steps":[ta,tb]}])
            };
            ast::decode_ability_value(json!({"kind":"activated","costs":[],"effects":eff})).unwrap()
        };
        let acc = |r| {
            block(
                json!([{"path":"/effects/0/steps/0/what/filter/other","ref":r}]),
                json!([]),
            )
        };
        let src = acc(json!({"ref":"source"}));
        let id = ab(set.clone(), set.clone(), false);
        src.source_exclusions(std::slice::from_ref(&id)).unwrap();
        let (mut diff, mut neg) = (set.clone(), set.clone());
        diff["filter"]["types"] = json!(["artifact"]);
        neg["filter"]["other"] = json!(false);
        for r in [
            acc(json!({"ref":"target","slot":0})).source_exclusions(&[id]),
            src.source_exclusions(&[ab(set.clone(), diff, false)]),
            src.source_exclusions(&[ab(neg.clone(), neg, false)]),
            src.source_exclusions(&[ab(set.clone(), set, true)]),
        ] {
            assert!(r.unwrap_err().reason == "ref:other:unproved:activated");
        }

        let draw = json!({"effect":"draw","who":{"player":"you"},"forEach":{"types":["creature"],"other":true},"amount":{"amount":"fixed","value":1}});
        let sp = |s| {
            ast::decode_ability_value(json!({"kind":"spell","effects":[{"steps":[s]}]})).unwrap()
        };
        let sp_acc = block(
            json!([{"path":"/effects/0/steps/0/forEach/other","ref":{"ref":"source"}}]),
            json!([]),
        );
        sp_acc.source_exclusions(&[sp(draw.clone())]).unwrap();
        assert!(
            sp_acc
                .source_exclusions(&[sp(
                    json!({"effect":"optional-group","who":{"player":"you"},"steps":[draw]})
                )])
                .unwrap_err()
                .reason
                == "ref:other:unproved:spell"
        );

        let sb = json!([{"kind":"static","effect":{"static":"modify","what":{"ref":"each","filter":{"types":["creature"],"chosenColor":{"choice":"chosen-value","category":"color","which":"chosen"}}},"modifiers":[]}}]);
        let der = json!([{"path":"/effect/what/filter/control","derived":{"relation":"controller","of":{"ref":"linked-result","block":0,"step":"/effect/effects/0/steps/0","role":"choice"}}}]);
        assert!(
            block(der, json!([])).references(&sb).unwrap_err().reason
                == "ref:derived:controller:linked-result:static"
        );
    }
}
