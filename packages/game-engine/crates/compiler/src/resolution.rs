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
//! CR 102.1, 109.5, 113.7a, 201.5, 601.2c, 603.2, 608.2c, 608.2h, 700.2 (pinned 2026-09-25).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
mod source_exclusions;
mod span_fields;
mod step_inventory;
mod step_producers;
mod target_evidence;
mod vocabulary;
pub(super) use source_exclusions::other_polarity;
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
    ResolvedRefEventPlayer, ResolvedRefLinkedResult, ResolvedRefSource, ResolvedRefStepResult,
    ResolvedRefTarget, SpanCertificate, SpanSegmentFields, SpanSegmentTrivia, StepResultRole,
};

/// The verified resolution of a card, with a selected face's printed blocks.
pub(super) struct Resolution {
    card: CardResolution,
    face: usize,
}

/// The one subtree of `ability` its lowerer reads whole, which the account
/// and the reference check omit: [`closed_rider`] or [`closed_attack_cost`].
pub(super) fn closed_subtree(ability: &ast::Ability) -> Option<&'static str> {
    closed_rider(ability).or_else(|| closed_attack_cost(ability))
}

/// CR 508.1h: an attack-cost static in the exact form its lowerer reads
/// whole ("unless their controller pays ... for each creature they control
/// that's attacking you"); its payer and count name the affected creatures'
/// controller, so the account omits the rule subtree.
pub(super) fn closed_attack_cost(ability: &ast::Ability) -> Option<&'static str> {
    let ast::Ability::Static(block) = ability else {
        return None;
    };
    let ast::StaticEffect::CombatRule(effect) = block.effect.as_ref() else {
        return None;
    };
    let ast::CombatRule::DeclarationCost(rule) = effect.rule.as_ref() else {
        return None;
    };
    crate::rules::attack_cost(&effect.what, rule)
        .is_ok()
        .then_some("/effect/rule")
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

/// CR 608.2d, 205.3m: the local creature type choice used by the next
/// instruction. The evaluator independently proves the type and scope.
fn local_creature_type_choice(site: &Site<'_>, result: &vocabulary::ResolvedRefStepResult) -> bool {
    let chosen = site.path.strip_suffix("/chosenType").is_some_and(|filter| {
        let chosen = match site.nodes.node(filter) {
            Some(ast::AbilityNode::Filter(filter)) => filter.chosen_type.as_deref(),
            Some(ast::AbilityNode::CastFilter(filter)) => filter.chosen_type.as_deref(),
            _ => None,
        };
        chosen.is_some_and(|chosen| chosen.kind.is_none())
    });
    if result.role != vocabulary::StepResultRole::Choice
        || !chosen
        || !matches!(site.nodes.effect(&result.step), Some(ast::Effect::CreatureType(choice))
            if matches!(*choice.who, ast::PlayerRef::You(_)))
    {
        return false;
    }
    let Some((producer_sentence, index)) = result.step.rsplit_once("/steps/") else {
        return false;
    };
    let Some(index) = index.parse::<usize>().ok() else {
        return false;
    };
    if site
        .path
        .starts_with(&format!("{producer_sentence}/steps/{}/", index + 1))
    {
        return true;
    }
    let Some((effects, sentence)) = producer_sentence.rsplit_once('/') else {
        return false;
    };
    let Some(sentence) = sentence.parse::<usize>().ok() else {
        return false;
    };
    // The producer ends its step list: no member follows it.
    site.nodes
        .node(&format!("{producer_sentence}/steps/{}", index + 1))
        .is_none()
        && site
            .path
            .starts_with(&format!("{effects}/{}/steps/0/", sentence + 1))
}

/// CR 608.2c/d, 701.20e: the shared step lowering proves the whole private
/// inspection block, so its effect references need no table row.
fn certified_inspection(ability: &ast::Ability) -> bool {
    root_sentences(ability).is_some_and(crate::rules::look::certifies_inspection)
}

fn root_sentences(ability: &ast::Ability) -> Option<&[ast::Sentence]> {
    let effects = match ability {
        ast::Ability::Activated(block) => &block.effects,
        ast::Ability::Loyalty(block) => &block.effects,
        ast::Ability::Triggered(block) => &block.effects,
        ast::Ability::Spell(block) => &block.effects,
        ast::Ability::Chapter(block) => &block.effects,
        ast::Ability::Visit(block) => &block.effects,
        _ => return None,
    };
    Some(effects)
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

    /// Every resolved reference of every block, looked up in the reference
    /// table ([`reference_row`]): its role, read where it is printed, either
    /// has a lowering or is rejected under `ref:<role>:<block kind>`.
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
            let kind = BlockKind::of(ability);
            let nodes = target_evidence::Paths::operands(ability);
            let inspection = certified_inspection(ability);
            let movement = block
                .refs
                .iter()
                .any(|entry| {
                    matches!(entry, RefEntry::Ref(r) if matches!(&*r.r#ref,
                        ResolvedRef::StepResult(s) if s.role == vocabulary::StepResultRole::Objects
                            || (s.role == vocabulary::StepResultRole::Quantity && s.step != "/trigger")))
                })
                .then(|| target_evidence::Paths::new(ability));
            for entry in &block.refs {
                let (path, scope, role) = match entry {
                    RefEntry::Ref(r) => (&r.path, r.scope.as_deref(), Role::Resolved(&r.r#ref)),
                    // CR 607.2d: a player derived from another block's
                    // linked result has no per-object storage to read yet.
                    RefEntry::Derived(d)
                        if matches!(&*d.derived.of, ResolvedRef::LinkedResult(_)) =>
                    {
                        return Err(unsupported(
                            "resolution",
                            format!("ref:{}:linked-result:{}", describe(entry), kind.name()),
                        ));
                    }
                    RefEntry::Derived(d) => (&d.path, d.scope.as_deref(), Role::Unbound),
                    RefEntry::Evaluated(e) => (&e.path, e.scope.as_deref(), Role::Unbound),
                };
                let site = Site {
                    kind,
                    ability,
                    nodes: &nodes,
                    movement: movement.as_ref(),
                    block,
                    path,
                    scope,
                };
                if inspection && path.starts_with("/effects/") {
                    continue;
                }
                if let Role::Resolved(ResolvedRef::LinkedResult(link)) = role
                    && linked_entry_choice(typed, &site, link)
                {
                    continue;
                }
                if path == "/effect/effect/what"
                    && scope.is_none()
                    && matches!(role, Role::Resolved(ResolvedRef::Source(_)))
                    && matches!(ability, ast::Ability::Static(block)
                        if crate::rules::kicked_entry_counters(&block.effect).is_some())
                {
                    continue;
                }
                let evaluated = evaluated_site(ability, path);
                let admitted = match (evaluated, role) {
                    (Some(kind), Role::Resolved(reference)) => {
                        evaluated_reference(reference, kind, &site)
                    }
                    _ => reference_row(role, &site),
                };
                if !admitted
                    && !matches!(role, Role::Resolved(ResolvedRef::StepResult(r)) if local_creature_type_choice(&site, r))
                {
                    return Err(unsupported(
                        "resolution",
                        format!("ref:{}:{}", describe(entry), kind.name()),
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
    /// spending rider the mana-rider lowerer reads whole and an attack-cost
    /// rule the static lowerer reads whole are the exceptions
    /// ([`closed_subtree`]).
    pub(super) fn referenced(&self, typed: &[ast::Ability]) -> Result<(), Failure> {
        for (index, block) in self.blocks()?.iter().enumerate() {
            let resolved: BTreeSet<&str> = block.refs.iter().map(entry_path).collect();
            let operands = typed.get(index).map(reference_operands).unwrap_or_default();
            let whole_operand = typed.get(index).and_then(closed_subtree);
            let mut closed = typed
                .get(index)
                .map(crate::compose::attached_player::whole_operands)
                .unwrap_or_default();
            if crate::compose::linked_exile::pair(typed).is_some_and(|(_, leave)| leave == index) {
                closed.extend(crate::compose::linked_exile::RETURN_OPERANDS.map(str::to_owned));
            }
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
    /// face's noun. A damage source's `self` keeps its encoding; its
    /// operator lowers it to this incarnation. A carrier with no `this`
    /// form elsewhere declines at its path.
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
            ability.rewrite_self_references(|path, carrier| {
                if path.ends_with("/source") {
                    return Ok(());
                }
                let source = block.refs.iter().any(|entry| {
                    matches!(entry, RefEntry::Ref(r) if r.path == path && r.scope.is_none()
                        && matches!(&*r.r#ref, ResolvedRef::Source(_)))
                });
                if !source {
                    return Err(unsupported(path, "ref:self:unbound_source"));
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

    pub(super) fn binds_target_player_selection(
        &self,
        index: usize,
        who: &str,
        implicit: &str,
        slot: u32,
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
                && matches!(&*r.r#ref, ResolvedRef::Target(t) if t.slot == i64::from(slot)))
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
        let kind = BlockKind::of(ability);
        let nodes = target_evidence::Paths::operands(ability);
        let of = format!("{path}/of");
        Ok(block.refs.iter().find_map(|entry| match entry {
            // CR 608.2h: "its controller" the account evaluates, whose
            // object is one of the block's announced targets.
            RefEntry::Evaluated(e)
                if e.path == path
                    && e.scope.is_none()
                    && matches!(nodes.player(path), Some(ast::PlayerRef::Controller(_))) =>
            {
                block.refs.iter().find_map(|entry| match entry {
                    RefEntry::Ref(r) if r.path == of && r.scope.is_none() => {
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
            RefEntry::Ref(r) if r.path == path && r.scope.is_none() => match &*r.r#ref {
                ResolvedRef::Controller(c) if Some(c.role) == kind.controller() => {
                    Some(kir::PlayerExpr::you(context))
                }
                ResolvedRef::EventPlayer(e) if kind == BlockKind::Triggered => {
                    kernel_event_player(&e.role)
                        .filter(|(_, trigger)| trigger_tag(ability) == Some(*trigger))
                        .map(|(role, _)| kir::PlayerExpr::event(role))
                }
                _ => None,
            },
            // CR 608.2h: "its controller", the current or last-known
            // controller of one of the block's announced targets.
            RefEntry::Derived(d) if d.path == path && d.scope.is_none() => {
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

/// CR 102.1, 601.2, 602.2, 603.2: the kernel's event-player roles, each with
/// the one trigger discriminant whose event supplies it. The parser spells a
/// role in this vocabulary only for that trigger; any other event player
/// keeps its trigger's discriminant and is no kernel role.
pub(super) fn kernel_event_player(role: &str) -> Option<(kir::EventPlayerRole, &'static str)> {
    match role {
        "active-player" => Some((kir::EventPlayerRole::ActivePlayer, "phase")),
        "draws" => Some((kir::EventPlayerRole::DrawingPlayer, "draws")),
        "caster" => Some((kir::EventPlayerRole::Caster, "cast")),
        "activating-player" => Some((kir::EventPlayerRole::ActivatingPlayer, "activate")),
        _ => None,
    }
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

/// CR 607.2d: the consuming term reads the unique printed choice on this
/// face. Verify the account's producer against the actual source AST.
fn linked_entry_choice(
    abilities: &[ast::Ability],
    site: &Site<'_>,
    link: &vocabulary::ResolvedRefLinkedResult,
) -> bool {
    #[derive(PartialEq)]
    enum Category {
        CreatureType,
        Color,
    }
    if site.scope.is_some() || link.role != vocabulary::StepResultRole::Choice {
        return false;
    }
    let mana = first_step(site.ability, 0).and_then(|step| match step {
        ast::Effect::AddMana(mana) => Some(mana),
        _ => None,
    });
    let category = match (site.kind, site.path) {
        (
            BlockKind::Activated,
            "/effects/0/steps/0/restriction/uses/0/filter/chosenType"
            | "/effects/0/steps/0/restriction/uses/1/source/chosenType"
            | "/effects/0/steps/0/riders/0/spentOn/0/filter/chosenType",
        ) if mana.is_some() => Category::CreatureType,
        (BlockKind::Static, "/effect/what/filter/chosenType") => Category::CreatureType,
        (BlockKind::Activated, "/effects/0/steps/0/mana/choice")
            if mana
                .is_some_and(|mana| matches!(*mana.mana, ast::ManaProduction::ChosenColor(_))) =>
        {
            Category::Color
        }
        (BlockKind::Static, "/effect/what/filter/chosenColor") => Category::Color,
        // CR 106.1a: "Add {G} or one mana of the chosen color".
        (BlockKind::Activated, path)
            if path
                .strip_prefix("/effects/0/steps/0/mana/options/")
                .and_then(|rest| rest.strip_suffix("/choice"))
                .and_then(|index| index.parse::<usize>().ok())
                .is_some_and(|index| {
                    mana.is_some_and(|mana| {
                        matches!(&*mana.mana,
                        ast::ManaProduction::Choice(choice)
                            if matches!(choice.options.get(index),
                                Some(ast::ManaProduction::ChosenColor(_))))
                    })
                }) =>
        {
            Category::Color
        }
        _ => return false,
    };
    let Some(ast::Ability::Static(producer)) = usize::try_from(link.block)
        .ok()
        .and_then(|index| abilities.get(index))
    else {
        return false;
    };
    // CR 614.12: the entry ability alone, or one member of a static group.
    let (entry, prefix) = match &*producer.effect {
        ast::StaticEffect::AsEnters(entry) => (entry, "/effect".to_owned()),
        ast::StaticEffect::Group(group) => {
            let mut members =
                group
                    .effects
                    .iter()
                    .enumerate()
                    .filter_map(|(i, member)| match member {
                        ast::StaticEffect::AsEnters(entry) => Some((entry, i)),
                        _ => None,
                    });
            let (Some((entry, i)), None) = (members.next(), members.next()) else {
                return false;
            };
            (entry, format!("/effect/effects/{i}"))
        }
        _ => return false,
    };
    let step = entry
        .effects
        .first()
        .and_then(|sentence| sentence.steps.first());
    link.step == format!("{prefix}/effects/0/steps/0")
        && match category {
            Category::CreatureType => matches!(step, Some(ast::Effect::CreatureType(_))),
            Category::Color => matches!(step, Some(ast::Effect::Color(_))),
        }
}

/// The first instruction of root sentence `sentence`.
fn first_step(ability: &ast::Ability, sentence: usize) -> Option<&ast::Effect> {
    root_sentences(ability)?.get(sentence)?.steps.first()
}

/// The discriminant of a triggered block's event (CR 603.1).
fn trigger_tag(ability: &ast::Ability) -> Option<&'static str> {
    match ability {
        ast::Ability::Triggered(block) => Some(event_tag(&block.trigger)),
        _ => None,
    }
}

/// CR 603.2, 700.7: "Whenever this creature or another creature you control
/// enters" is one kind of event whose object either alternative describes,
/// the source among them: its object is that event's object.
pub(crate) fn union_subject(trigger: &ast::Trigger) -> Option<&'static str> {
    let ast::Trigger::AnyOf(any) = trigger else {
        return None;
    };
    let [first, second] = any.events.as_slice() else {
        return None;
    };
    let tag = first.tag();
    let this = |event: &ast::Trigger| match event {
        ast::Trigger::Enters(event) => matches!(event.what.as_ref(), ast::ObjectRef::This(_)),
        ast::Trigger::Dies(event) => matches!(event.what.as_ref(), ast::ObjectRef::This(_)),
        _ => false,
    };
    (any.grouping.is_none()
        && second.tag() == tag
        && matches!(tag, "enters" | "dies")
        && this(first)
        && !this(second))
    .then_some(tag)
}

/// The tag a trigger's event object is read under: a same-kind union's
/// shared event ([`union_subject`]), else the trigger's own.
pub(crate) fn event_tag(trigger: &ast::Trigger) -> &'static str {
    union_subject(trigger).unwrap_or_else(|| trigger.tag())
}

/// A reference entry's role: resolved in the closed vocabulary, or a
/// derived/evaluated entry with no antecedent object of its own.
#[derive(Clone, Copy)]
enum Role<'a> {
    Resolved(&'a ResolvedRef),
    Unbound,
}

/// Where one reference is printed.
struct Site<'a> {
    kind: BlockKind,
    ability: &'a ast::Ability,
    /// Every typed node of the block ([`target_evidence::Paths::operands`]).
    nodes: &'a target_evidence::Paths<'a>,
    movement: Option<&'a target_evidence::Paths<'a>>,
    block: &'a BlockResolution,
    path: &'a str,
    scope: Option<&'a str>,
}

impl Site<'_> {
    /// CR 614.12: the incoming controller binds the printed entry condition
    /// and the count its entry counters are multiplied by.
    fn controller(&self) -> Option<ControllerRole> {
        use ast::StaticEffect as Static;
        let effect = match self.ability {
            ast::Ability::Static(block) => Some(&*block.effect),
            _ => None,
        };
        let entering = match effect {
            Some(Static::PlayPermission(permission)) if matches!(&*permission.permission.what, ast::ObjectRef::This(source) if source.noun == "card") =>
            {
                return Some(ControllerRole::CardOwner);
            }
            Some(Static::EntersTapped(_)) => self.path.starts_with("/effect/condition/"),
            Some(Static::EntryChoice(_)) => matches!(
                self.path,
                "/effect/who" | "/effect/costs/0/payer" | "/effect/costs/0/what/filter/zone/owner"
            ),
            Some(Static::EntersWithCounters(_)) => self.path.starts_with("/effect/multiplier/"),
            _ => false,
        } || self
            .path
            .strip_suffix("/effects/0/steps/0/who")
            .is_some_and(|parent| {
                matches!(self.nodes.static_effect(parent), Some(Static::AsEnters(_)))
            });
        if self.kind == BlockKind::Static && entering {
            Some(ControllerRole::EnteringController)
        } else if self.quoted_ability() {
            // CR 109.5, 113.10a: "you" in a granted activated ability is
            // the player who activates it, on the object that has it.
            Some(ControllerRole::AbilityController)
        } else {
            self.kind.controller()
        }
    }

    /// The reference is printed inside a static's quoted ability, and the
    /// account scoped it to that ability.
    fn quoted_ability(&self) -> bool {
        self.kind == BlockKind::Static
            && self.scope.is_some_and(|scope| {
                self.path.starts_with(&format!("{scope}/"))
                    && scope
                        .strip_suffix("/ability")
                        .and_then(|grant| self.nodes.gained(grant))
                        .is_some_and(|grant| matches!(grant, ast::GainedAbility::Quoted(_)))
            })
    }

    /// A resolving-effect operand, not the owner object of a relation.
    fn effects_operand(&self) -> bool {
        self.path.starts_with("/effects/") && !self.path.ends_with("/of")
    }
    /// The reference word the AST prints here.
    fn word(&self) -> Option<Word> {
        self.nodes.node(self.path).and_then(Word::of)
    }
    /// A printed target carries its selection identity (CR 601.2c).
    fn selection(&self) -> bool {
        self.nodes.selection_id(self.path).is_some()
            || self.path.strip_suffix("/between").is_some_and(|step| {
                matches!(self.nodes.effect(step), Some(ast::Effect::ExchangeLifeTotals(exchange))
                    if matches!(&*exchange.between, ast::EffectExchangeLifeTotalsBetween::Players(players)
                        if players.selection_id.is_some()))
            })
    }
    /// The bare printed player "you".
    fn you(&self) -> bool {
        matches!(self.nodes.player(self.path), Some(ast::PlayerRef::You(_)))
    }
    /// The block's own trigger discriminant.
    fn trigger(&self) -> Option<&'static str> {
        trigger_tag(self.ability)
    }
}

/// The reference word an operand prints (its `ref`), classified as the
/// reference table reads it: the source, a printed target, a set, a pronoun
/// naming an antecedent (CR 608.2c), an attached host, or any other noun.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Word {
    This,
    Target,
    SelfObject,
    /// "filter", "each" and "all": a set read operand by operand.
    Set,
    It,
    That,
    Them,
    Rest,
    /// "equipped" or "enchanted" (CR 301.5, 303.4).
    Attached,
    Commander,
    Other,
}

impl Word {
    fn of(node: ast::AbilityNode<'_>) -> Option<Self> {
        use ast::{AbilityNode as Node, ObjectRef as Object};
        Some(match node {
            Node::Object(object) => match object {
                Object::This(_) => Self::This,
                Object::Target(_) => Self::Target,
                Object::SelfObject(_) => Self::SelfObject,
                Object::Filter(_) | Object::Each(_) | Object::All(_) => Self::Set,
                Object::It(_) => Self::It,
                Object::That(_) => Self::That,
                Object::Them(_) => Self::Them,
                Object::Rest(_) => Self::Rest,
                Object::Variant29(_) => Self::Attached,
                Object::Commander(_) => Self::Commander,
                Object::PreventionEventObject(_)
                | Object::ReplacementEventObject(_)
                | Object::CopyResult(_)
                | Object::ChoiceResult(_)
                | Object::TriggerEventObject(_)
                | Object::LibraryCards(_)
                | Object::GraveyardCards(_)
                | Object::Variant(_)
                | Object::FromPool(_)
                | Object::CardExtractionGroup(_)
                | Object::AnyTarget(_)
                | Object::TargetedBy(_)
                | Object::Related(_)
                | Object::SoulbondPair(_)
                | Object::ZoneCards(_)
                | Object::AmassedArmy(_)
                | Object::VoteLeaders(_)
                | Object::HauntedCreature(_)
                | Object::Fortified(_) => Self::Other,
            },
            Node::CastRestrictionObject(ast::StaticEffectCastRestrictionWhat::This(_))
            | Node::PaymentRestrictionObject(_) => Self::This,
            Node::CastRestrictionObject(ast::StaticEffectCastRestrictionWhat::SelfObject(_))
            | Node::PregameChoiceObject(_)
            | Node::UnanimousChoiceSource(_) => Self::SelfObject,
            Node::EntryObject(_) => Self::It,
            // An object variant of these wrappers is the innermost node.
            Node::OtherThan(_)
            | Node::TargetedBySource(_)
            | Node::TargetCountOf(_)
            | Node::TimesCastWhat(_)
            | Node::CountersRef(_)
            | Node::CascadeExiledCards(_)
            | Node::TriggerSpell(_) => Self::Other,
            Node::Ability(_)
            | Node::Sentence(_)
            | Node::Condition(_)
            | Node::Cost(_)
            | Node::Trigger(_)
            | Node::Step(_)
            | Node::Effect(_)
            | Node::Filter(_)
            | Node::CastFilter(_)
            | Node::AbilityRecipient(_)
            | Node::CastKeywordRecipient(_)
            | Node::Player(_)
            | Node::PlayerFilter(_)
            | Node::VotePlayers(_)
            | Node::DamageTarget(_)
            | Node::ZoneOwner(_)
            | Node::Amount(_)
            | Node::KeywordAmount(_)
            | Node::LoyaltyCostAmount(_)
            | Node::GainedAbility(_)
            | Node::TextReplacement(_)
            | Node::StaticEffect(_)
            | Node::Keyword(_)
            | Node::Duration(_)
            | Node::PermissionDuration(_)
            | Node::PlayCost(_)
            | Node::CostScope(_)
            | Node::ComparedPlayer(_)
            | Node::RiderEntry(_)
            | Node::SolvedAbility(_)
            | Node::AnchorAbility(_)
            | Node::StaticAbility(_)
            | Node::TriggeredAbility(_) => return None,
        })
    }

    /// A word naming an antecedent rather than a set, the source or a
    /// printed target.
    fn pronoun(self) -> bool {
        matches!(self, Self::It | Self::That | Self::Them | Self::Rest)
    }
}

#[derive(Clone, Copy)]
enum SiteKind<'a> {
    Player(&'a ast::PlayerRef),
    Object(&'a ast::ObjectRef),
    Amount(&'a ast::Amount),
}

fn evaluated_site<'a>(block: &'a ast::Ability, path: &str) -> Option<SiteKind<'a>> {
    let effects = match block {
        ast::Ability::Activated(block) => &block.effects,
        ast::Ability::Triggered(block) => &block.effects,
        ast::Ability::Spell(block) => &block.effects,
        _ => return None,
    };
    let mut parts = path.strip_prefix("/effects/")?.split('/');
    let sentence = effects.get(parts.next()?.parse::<usize>().ok()?)?;
    match parts.next()? {
        "steps" => {}
        "bindings" => {
            let binding = sentence
                .bindings
                .as_ref()?
                .get(parts.next()?.parse::<usize>().ok()?)?;
            if parts.next()? != "value" {
                return None;
            };
            return operand_site(SiteKind::Amount(&binding.value), &mut parts);
        }
        _ => return None,
    }
    let action = sentence.steps.get(parts.next()?.parse::<usize>().ok()?)?;
    let field = parts.next()?;
    let site = match (action, field) {
        (ast::Effect::Discard(discard), "who") => SiteKind::Player(&discard.who),
        (ast::Effect::Discard(discard), "what") => match discard.what.as_ref() {
            ast::CostDiscardWhat::ObjectRef(object) => SiteKind::Object(object),
            ast::CostDiscardWhat::Hand => return None,
        },
        (ast::Effect::Mill(mill), "who") => SiteKind::Player(&mill.who),
        (ast::Effect::Mill(mill), "amount") => SiteKind::Amount(&mill.amount),
        (ast::Effect::Draw(draw), "who") => SiteKind::Player(&draw.who),
        (ast::Effect::Variant99(life), "who") => SiteKind::Player(&life.who),
        (ast::Effect::Sacrifice(sacrifice), "who" | "chosenBy") => {
            SiteKind::Player(if field == "who" {
                &sacrifice.who
            } else {
                sacrifice.chosen_by.as_deref()?
            })
        }
        (ast::Effect::Sacrifice(sacrifice), "what") => SiteKind::Object(&sacrifice.what),
        (ast::Effect::Draw(draw), "amount") => SiteKind::Amount(&draw.amount),
        (ast::Effect::Variant99(life), "amount") => SiteKind::Amount(&life.amount),
        (ast::Effect::PutCounters(counters), "on") => SiteKind::Object(&counters.on),
        (ast::Effect::PutCounters(counters), "count") => SiteKind::Amount(&counters.count),
        (ast::Effect::Damage(damage), "source") => SiteKind::Object(&damage.source),
        (ast::Effect::Damage(damage), "amount") => SiteKind::Amount(&damage.amount),
        (ast::Effect::Damage(damage), "to") => match (&*damage.to, parts.next()) {
            (ast::DamageTarget::Player(to), Some("ref")) => SiteKind::Player(&to.r#ref),
            (ast::DamageTarget::Object(to), Some("ref")) => SiteKind::Object(&to.r#ref),
            (ast::DamageTarget::Attacked(to), Some("by")) => SiteKind::Object(&to.by),
            (ast::DamageTarget::Each(to), Some("refs")) => {
                match to.refs.get(parts.next()?.parse::<usize>().ok()?)? {
                    ast::AmountCounterCountOn::PlayerRef(player) => SiteKind::Player(player),
                    ast::AmountCounterCountOn::ObjectRef(object) => SiteKind::Object(object),
                }
            }
            _ => return None,
        },
        _ => return None,
    };
    operand_site(site, &mut parts)
}

fn operand_site<'a>(
    site: SiteKind<'a>,
    parts: &mut std::str::Split<'_, char>,
) -> Option<SiteKind<'a>> {
    let Some(field) = parts.next() else {
        return Some(site);
    };
    let child = match (site, field) {
        (SiteKind::Player(ast::PlayerRef::Owner(who)), "of") => SiteKind::Object(&who.of),
        (SiteKind::Player(ast::PlayerRef::Controller(who)), "of") => SiteKind::Object(&who.of),
        (SiteKind::Object(ast::ObjectRef::Filter(selection)), "count") => {
            SiteKind::Amount(&selection.count)
        }
        (SiteKind::Amount(ast::Amount::Attribute(amount)), "of") => SiteKind::Object(&amount.of),
        (SiteKind::Amount(ast::Amount::LifeTotal(amount)), "of") => SiteKind::Player(&amount.of),
        (SiteKind::Amount(ast::Amount::Plus(amount)), "a") => SiteKind::Amount(&amount.a),
        (SiteKind::Amount(ast::Amount::Plus(amount)), "b") => SiteKind::Amount(&amount.b),
        (SiteKind::Amount(ast::Amount::Minus(amount)), "a") => SiteKind::Amount(&amount.a),
        (SiteKind::Amount(ast::Amount::Minus(amount)), "b") => SiteKind::Amount(&amount.b),
        (SiteKind::Amount(ast::Amount::Twice(amount)), "of") => SiteKind::Amount(&amount.of),
        (SiteKind::Amount(ast::Amount::Product(amount)), "factors") => {
            SiteKind::Amount(amount.factors.get(parts.next()?.parse::<usize>().ok()?)?)
        }
        _ => return None,
    };
    operand_site(child, parts)
}

pub(crate) fn contextual_sacrifice(related: &ast::ObjectRefRelated) -> bool {
    related.number == ast::ObjectRefCopyResultNumber::Singular
        && matches!(related.relation.as_ref(), ast::ObjectRelation::EventResult(event)
            if event.event == ast::ObjectRelationEventResultEvent::Sacrifice
                && event.scope == ast::ObjectRelationEventResultScope::Contextual
                && event.period.is_none() && event.who.is_none())
}

pub(crate) fn sacrifice_cost_object(related: &ast::ObjectRefRelated) -> bool {
    contextual_sacrifice(related)
        && present_fields(&related.filter) == ["types"]
        && related
            .filter
            .types
            .as_deref()
            .is_some_and(|types| types == ["creature"])
}

fn class_of(reference: &ResolvedRef, site: SiteKind<'_>) -> Option<kir::OperandClass> {
    use kir::OperandClass as Class;
    match (reference, site) {
        (ResolvedRef::Controller(_), SiteKind::Player(ast::PlayerRef::You(_))) => {
            Some(Class::Controller)
        }
        (
            ResolvedRef::EventPlayer(_),
            SiteKind::Player(
                ast::PlayerRef::ThatPlayer(_)
                | ast::PlayerRef::They(_)
                | ast::PlayerRef::DefendingPlayer(_)
                | ast::PlayerRef::ActivePlayer(_),
            ),
        ) => Some(Class::EventPlayer),
        (
            ResolvedRef::Target(_),
            SiteKind::Player(ast::PlayerRef::TargetPlayer(_) | ast::PlayerRef::TargetOpponent(_)),
        ) => Some(Class::Target),
        (
            ResolvedRef::Source(_),
            SiteKind::Object(
                ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_) | ast::ObjectRef::It(_),
            ),
        ) => Some(Class::Source),
        (
            ResolvedRef::Target(_),
            SiteKind::Object(
                ast::ObjectRef::Target(_) | ast::ObjectRef::It(_) | ast::ObjectRef::That(_),
            ),
        ) => Some(Class::Target),
        (
            ResolvedRef::EventObject(_),
            SiteKind::Object(ast::ObjectRef::It(_) | ast::ObjectRef::That(_)),
        ) => Some(Class::EventObject),
        (ResolvedRef::AnnouncedX(_), SiteKind::Amount(ast::Amount::X(_))) => {
            Some(Class::AnnouncedX)
        }
        (ResolvedRef::BoundVar(_), SiteKind::Amount(ast::Amount::X(_))) => Some(Class::Bound),
        (ResolvedRef::StepResult(step), SiteKind::Amount(ast::Amount::ThatMuch(_)))
            if step.step == "/trigger" && step.role.as_str() == "quantity" =>
        {
            Some(Class::EventAmount)
        }
        (ResolvedRef::StepResult(step), SiteKind::Amount(ast::Amount::ThatMuch(_)))
            if step.role == StepResultRole::Quantity =>
        {
            Some(Class::StepResult)
        }
        (ResolvedRef::StepResult(step), SiteKind::Object(ast::ObjectRef::Related(related)))
            if step.role.as_str() == "selection" && sacrifice_cost_object(related) =>
        {
            Some(Class::CostResult)
        }
        _ => None,
    }
}

fn evaluated_reference(reference: &ResolvedRef, kind: SiteKind<'_>, at: &Site<'_>) -> bool {
    use kir::OperandClass as Class;
    if at.scope.is_some() {
        return false;
    }
    let trigger = at.trigger();
    match (class_of(reference, kind), reference) {
        (Some(Class::Controller), _) => controller_row(Some(reference), at),
        (Some(Class::EventPlayer), ResolvedRef::EventPlayer(event)) => {
            at.kind == BlockKind::Triggered
                && (kernel_event_player(&event.role)
                    .is_some_and(|(_, event)| trigger == Some(event))
                    || trigger == Some(event.role.as_str())
                    || (event.role == "defending-player"
                        && matches!(
                            trigger,
                            Some("attacks" | "attacks-unblocked" | "becomes-blocked")
                        )))
        }
        (Some(Class::EventObject), ResolvedRef::EventObject(event)) => {
            at.kind == BlockKind::Triggered && trigger == Some(event.role.as_str())
        }
        (Some(Class::CostResult), ResolvedRef::StepResult(step)) => {
            at.kind == BlockKind::Activated
                && step
                    .step
                    .strip_prefix("/costs/")
                    .and_then(|cost| cost.strip_suffix("/what"))
                    .and_then(|index| index.parse::<usize>().ok())
                    .is_some_and(|index| {
                        let ast::Ability::Activated(block) = at.ability else {
                            return false;
                        };
                        let sacrifice = |cost: &ast::Cost| matches!(cost, ast::Cost::Sacrifice(_));
                        block.costs.get(index).is_some_and(sacrifice)
                            && block.costs.iter().filter(|cost| sacrifice(cost)).count() == 1
                    })
        }
        (Some(Class::EventAmount), _) => {
            at.kind == BlockKind::Triggered
                && matches!(
                    trigger,
                    Some("deals-damage" | "is-dealt-damage" | "gains-life")
                )
        }
        // CR 608.2c: "then draw that many cards" counts the objects of the
        // instruction just before it.
        (Some(Class::StepResult), ResolvedRef::StepResult(step)) => at
            .movement
            .and_then(|paths| paths.counted_producer(at.path))
            .is_some_and(|producer| producer == step.step),
        (Some(Class::Source | Class::Target | Class::AnnouncedX), _) => true,
        (Some(Class::Bound), ResolvedRef::BoundVar(var)) => var.id.starts_with("/effects/"),
        _ if matches!(kind, SiteKind::Amount(ast::Amount::ThatMuch(_))) => false,
        _ => reference_row(Role::Resolved(reference), at),
    }
}

/// The reference table: `(role, site) → lowering or rejection`. A row
/// returning true means the shared operand lowerers read the reference at
/// this site: "you" is the block's controller (CR 109.5), "this" the source
/// (CR 201.5), a target one of the block's announced targets (CR 601.2c),
/// another pronoun an announced target or a result of the block's own steps
/// (CR 608.2c, 608.2h); sets, filters and the resolving object itself are
/// consumed operand by operand and a damage source's pronoun is proven by
/// its operator. A role a wave opens changes its own row only.
/// CR 614.1a: the affected object of the source's proposed move is the
/// source itself. The static lowerer proves the complete replacement.
pub(crate) fn affected_source(ability: &ast::Ability, path: &str) -> bool {
    if path != "/effect/replacement/replace/effects/0/steps/0/what" {
        return false;
    }
    let ast::Ability::Static(block) = ability else {
        return false;
    };
    let ast::StaticEffect::Replacement(replacement) = block.effect.as_ref() else {
        return false;
    };
    let ast::ReplacementEvent::MoveZone(event) = replacement.replacement.event.as_ref() else {
        return false;
    };
    let ast::ReplacementInstructionReplace::Effects(effect) =
        replacement.replacement.replace.as_ref()
    else {
        return false;
    };
    matches!(
        event.what.as_ref(),
        ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_)
    ) && effect
        .effects
        .first()
        .and_then(|sentence| sentence.steps.first())
        .is_some_and(|step| {
            matches!(step, ast::Effect::Exile(exile) if matches!(exile.what.as_ref(),
                ast::ObjectRef::ReplacementEventObject(object)
                    if object.role == ast::ObjectRefReplacementEventObjectRole::Affected))
        })
}

/// CR 608.2g, 614.1a: in the "exile it instead" sentence that folds into a
/// resolution cast, "that spell" and the affected "it" are the spell the
/// cast made; the account proves the sentences are adjacent.
fn cast_spell_row(at: &Site<'_>, s: &ResolvedRefStepResult) -> bool {
    s.role == StepResultRole::Objects
        && at.scope.is_none()
        && matches!(at.nodes.effect(&s.step), Some(ast::Effect::PlayCard(_)))
        && [
            "/replacement/event/what",
            "/replacement/replace/effects/0/steps/0/what",
        ]
        .iter()
        .any(|suffix| {
            at.path.strip_suffix(suffix).is_some_and(|step| {
                matches!(at.nodes.effect(step), Some(ast::Effect::CreateReplacement(r))
                    if crate::rules::spell_graveyard_exile(r))
            })
        })
}

fn reference_row(role: Role<'_>, at: &Site<'_>) -> bool {
    if at.scope.is_none() && affected_source(at.ability, at.path) {
        return matches!(role, Role::Resolved(ResolvedRef::Source(_)));
    }
    let resolved = match role {
        Role::Resolved(r) => Some(r),
        Role::Unbound => None,
    };
    // CR 608.2c, 700.5: both operands read the same preceding color choice.
    if at.kind == BlockKind::Activated
        && at.scope.is_none()
        && matches!(
            at.path,
            "/effects/1/steps/0/mana/choice" | "/effects/1/steps/0/mana/amount/colors"
        )
        && matches!(first_step(at.ability, 0), Some(ast::Effect::Color(_)))
        && matches!(first_step(at.ability, 1), Some(ast::Effect::AddMana(mana))
            if matches!(*mana.mana, ast::ManaProduction::ChosenColor(_)))
    {
        return matches!(resolved, Some(ResolvedRef::StepResult(result))
            if result.step == "/effects/0/steps/0" && result.role == vocabulary::StepResultRole::Choice);
    }
    // Rows every operand word shares: a printed selection is an announced
    // target, a bare "you" the block's controller, and a pronoun an
    // announced target or an earlier step's result (CR 601.2c, 608.2c).
    let word = at.word();
    if word == Some(Word::Attached) && !matches!(resolved, Some(ResolvedRef::AttachedTo(_))) {
        return false;
    }
    if at.selection() && !matches!(resolved, Some(ResolvedRef::Target(_))) {
        return false;
    }
    if at.you() {
        return matches!(resolved, Some(ResolvedRef::Controller(c)) if Some(c.role) == at.controller())
            && controller_row(resolved, at);
    }
    if at.kind == BlockKind::Triggered
        && at.path == "/condition/what"
        && at.scope.is_none()
        && word == Some(Word::Commander)
        && matches!(at.ability, ast::Ability::Triggered(block)
            if matches!(block.condition.as_deref(), Some(ast::Condition::Control(_))))
    {
        return resolved.is_none();
    }
    // CR 604.2, 903.3d: a static ability's condition that you control your
    // commander checks the game state; it names no object to resolve.
    if at.kind == BlockKind::Static
        && at.path == "/effect/condition/what"
        && at.scope.is_none()
        && word == Some(Word::Commander)
        && matches!(at.ability, ast::Ability::Static(block)
            if matches!(&*block.effect, ast::StaticEffect::Conditional(clause)
                if matches!(&*clause.condition, ast::Condition::Control(_))))
    {
        return resolved.is_none();
    }
    let reflexive = matches!(
        first_step(at.ability, 1),
        Some(ast::Effect::CreateReflexiveTrigger(_))
    );
    if let Some(ResolvedRef::EventObject(event)) = resolved {
        // The unmigrated pump reads the exact invocation source.
        let own_event = at.trigger() == Some(event.role.as_str());
        if at.kind == BlockKind::Triggered
            && at.scope.is_none()
            && word == Some(Word::It)
            && matches!(event.role.as_str(), "enters" | "attacks")
            && own_event
            && at.path == "/effects/0/steps/0/what"
            && matches!(first_step(at.ability, 0), Some(ast::Effect::Pump(_)))
        {
            return true;
        }
        let self_event = at
            .nodes
            .node("/trigger/what")
            .and_then(Word::of)
            .is_some_and(|word| matches!(word, Word::This | Word::SelfObject));
        let reflexive_source = reflexive
            && at.path == "/effects/1/steps/0/effects/0/steps/0/source"
            && own_event
            && matches!(event.role.as_str(), "enters" | "dies" | "attacks")
            && self_event;
        if word == Some(Word::It) && reflexive_source {
            return true;
        }
        // CR 400.7j, 603.6c, 603.12: the source's death trigger may
        // perform this optional move on its own graveyard successor.
        if word == Some(Word::It)
            && reflexive
            && own_event
            && self_event
            && event.role == "dies"
            && at.scope.is_none()
            && at.path == "/effects/0/steps/0/what"
            && matches!(first_step(at.ability, 0), Some(ast::Effect::Exile(step))
                if step.optional.is_some())
        {
            return true;
        }
    }
    if word.is_some_and(Word::pronoun)
        && !matches!(
            resolved,
            Some(ResolvedRef::Target(_) | ResolvedRef::StepResult(_))
        )
    {
        return false;
    }
    match resolved {
        None => word_row(word, at, |at| at.effects_operand()),
        Some(ResolvedRef::Source(_)) => match word {
            None => true,
            Some(Word::This) => at.scope.is_none(),
            Some(Word::Target) => false,
            _ => shared_word(word, at),
        },
        Some(ResolvedRef::Target(_)) => match word {
            None => true,
            Some(Word::This) => false,
            Some(Word::Target) => {
                at.scope.is_none()
                    || (reflexive
                        && at.scope == Some("/effects/1/steps/0")
                        && at.path.starts_with("/effects/1/steps/0/effects/"))
            }
            _ if shared_word(word, at) => true,
            _ => at.scope.is_none_or(|s| s.starts_with("/effects/")),
        },
        // CR 608.2c: "the rest" names exactly a remainder.
        Some(ResolvedRef::StepResult(s)) => {
            cast_spell_row(at, s)
                || word.is_none_or(|w| {
                    (w == Word::Rest) == (s.role == vocabulary::StepResultRole::Remainder)
                }) && word_row(word, at, |at| {
                    at.effects_operand()
                        && (at
                            .movement
                            .is_some_and(|paths| paths.movement_result(at.path, s))
                            || step_producers::proves_link(at.block, at.ability, at.path, s)
                            || (matches!(
                                s.role,
                                vocabulary::StepResultRole::Selection
                                    | vocabulary::StepResultRole::Remainder
                            ) && root_sentences(at.ability).is_some_and(|effects| {
                                crate::rules::reveal::names_found(
                                    effects,
                                    at.path,
                                    &s.step,
                                    s.role == vocabulary::StepResultRole::Remainder,
                                )
                            })))
                })
        }
        Some(ResolvedRef::BoundVar(v)) => word_row(word, at, |at| {
            at.effects_operand() && v.id.starts_with("/effects/")
        }),
        // Only the typed entry-choice producers above bind across blocks.
        Some(ResolvedRef::LinkedResult(_)) => false,
        Some(ResolvedRef::Controller(_)) => {
            controller_row(resolved, at) && word_row(word, at, |_| false)
        }
        Some(ResolvedRef::EventPlayer(e)) => {
            // CR 603.2: a kernel event player belongs to the block's own
            // trigger, the one trigger that supplies it.
            kernel_event_player(&e.role).is_none_or(|(_, trigger)| {
                at.scope.is_none()
                    && at.kind == BlockKind::Triggered
                    && at.trigger() == Some(trigger)
            }) && word_row(word, at, |_| false)
        }
        // CR 301.5 and 303.4: only host scopes and host event subjects bind here.
        Some(ResolvedRef::AttachedTo(_)) => {
            (at.kind == BlockKind::Static
                || (at.kind == BlockKind::Triggered && at.path == "/trigger/what"))
                && at.scope.is_none()
                && word == Some(Word::Attached)
        }
        Some(ResolvedRef::EventObject(_) | ResolvedRef::AnnouncedX(_)) => {
            word_row(word, at, |_| false)
        }
    }
}

/// CR 109.5: a controller resolved with no scope in a block with a
/// controller is that block's controller.
fn controller_row(resolved: Option<&ResolvedRef>, at: &Site<'_>) -> bool {
    match resolved {
        Some(ResolvedRef::Controller(c)) if at.scope.is_none() => {
            at.controller().is_none_or(|own| c.role == own)
        }
        _ => true,
    }
}

/// Words every role reads the same way: a set, filter or self operand, and
/// the source operand of a damage step.
fn shared_word(word: Option<Word>, at: &Site<'_>) -> bool {
    matches!(word, Some(Word::SelfObject | Word::Set)) || at.path.ends_with("/source")
}

/// A role read through its operand word: no word, or a shared word, is
/// read operand by operand; "this" and "target" name their own roles;
/// any other word follows the role's own `rest` rule.
fn word_row(word: Option<Word>, at: &Site<'_>, rest: impl Fn(&Site<'_>) -> bool) -> bool {
    match word {
        None => true,
        Some(Word::This | Word::Target) => false,
        _ if shared_word(word, at) => true,
        _ => rest(at),
    }
}

pub(super) fn entry_path(entry: &RefEntry) -> &str {
    match entry {
        RefEntry::Ref(r) => &r.path,
        RefEntry::Derived(d) => &d.path,
        RefEntry::Evaluated(e) => &e.path,
    }
}

/// The resolved role, for a rejection that names it.
fn describe(entry: &RefEntry) -> String {
    match entry {
        RefEntry::Ref(r) => match &*r.r#ref {
            ResolvedRef::Source(_) => "source".into(),
            ResolvedRef::Controller(c) => format!("controller:{}", c.role.as_str()),
            ResolvedRef::Target(_) => "target".into(),
            ResolvedRef::AttachedTo(_) => "attached-to".into(),
            ResolvedRef::EventObject(e) => format!("event-object:{}", e.role),
            ResolvedRef::EventPlayer(e) => format!("event-player:{}", e.role),
            ResolvedRef::StepResult(s) => format!("step-result:{}", s.role.as_str()),
            ResolvedRef::BoundVar(_) => "bound-var".into(),
            ResolvedRef::LinkedResult(_) => "linked-result".into(),
            ResolvedRef::AnnouncedX(_) => "announced-x".into(),
        },
        RefEntry::Derived(d) => format!("derived:{}", d.derived.relation.as_str()),
        RefEntry::Evaluated(_) => "evaluated".into(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn modal_step_map_requires_paths_in_order_and_their_expected_scope() {
        let row: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/phase1-r5/387ae7be-1cb5-4ae8-bb63-edf4941945a9.json"
        ))
        .unwrap();
        let printed = &row["faces"][0]["result"]["abilities"];
        let typed: Vec<ast::Ability> = serde_json::from_value(printed.clone()).unwrap();
        let entries = step_entries(&typed[0]).unwrap();
        assert_eq!(
            serde_json::to_value(&entries).unwrap(),
            json!([
                {"path":"/effects/0/steps/0","astEffect":"modal","scope":"member-steps"},
                {"path":"/effects/0/steps/0/options/0/effects/0/steps/0","astEffect":"return-to-hand","event":"return-to-hand"},
                {"path":"/effects/0/steps/0/options/1/effects/0/steps/0","astEffect":"pump","event":"pump"},
                {"path":"/effects/0/steps/0/options/2/effects/0/steps/0","astEffect":"pump","event":"pump"}
            ])
        );

        let verify = |steps| {
            let card = json!({"artifactKind":"oracle-resolution","schemaVersion":1,"faces":[{
                "sourceFaceIndex":0,"blocks":[{"refs":[],"steps":steps,"spans":{"certificate":{"bytes":0,"segments":[]}}}]
            }]});
            Resolution::proved(serde_json::from_value(card).unwrap()).unaccounted_steps(&typed)
        };
        assert!(verify(entries.clone()).unwrap().is_empty());

        // The last two steps have the same verb, so only the paths prove
        // their position. Scope must also agree with the typed modal step.
        let mut reordered = entries.clone();
        reordered.swap(2, 3);
        assert!(verify(reordered).is_err());
        let mut wrong_scope = entries;
        let StepEntry::Scope(modal) = &mut wrong_scope[0] else {
            panic!("modal scope")
        };
        modal.scope = vocabulary::StructuralScope::Iteration;
        assert!(verify(wrong_scope).is_err());
    }

    #[test]
    fn only_a_proved_rider_on_the_first_activated_step_is_closed() {
        for fixture in [
            include_str!(
                "../../../tests/fixtures/phase1-r5/36937483-30cb-449a-8028-75017a124922.json"
            ),
            include_str!(
                "../../../tests/fixtures/phase1-r5/f9d3b046-0b95-4103-a630-4b3fb88bb60b.json"
            ),
        ] {
            let row: Value = serde_json::from_str(fixture).unwrap();
            let ability = row.pointer("/faces/0/result/abilities/1").unwrap().clone();
            let closed = |ability| closed_rider(&serde_json::from_value(ability).unwrap());
            let path = "/effects/0/steps/0/riders";
            assert_eq!(closed(ability.clone()), Some(path));
            let typed: ast::Ability = serde_json::from_value(ability.clone()).unwrap();
            let mut sites = Vec::new();
            typed.visit_steps(|path, step| sites.push((path.to_owned(), step.tag())));
            assert_eq!(
                sites,
                [
                    ("/effects/0/steps/0".to_owned(), "add-mana"),
                    (format!("{path}/0/effects/0/steps/0"), "cant"),
                ]
            );

            let mut bad_purchase = ability.clone();
            bad_purchase.pointer_mut(path).unwrap()[0]["spentOn"] = json!([]);
            assert_eq!(closed(bad_purchase), None);

            let mut moved = ability.clone();
            let first = moved["effects"][0]["steps"].as_array_mut().unwrap();
            let mut plain_mana = first[0].clone();
            plain_mana.as_object_mut().unwrap().remove("riders");
            first.insert(0, plain_mana);
            assert_eq!(closed(moved), None);

            let spell = json!({"kind":"spell","effects":ability["effects"]});
            assert_eq!(closed(spell), None);
        }
    }

    /// One block whose single reference resolves to `entry`.
    fn block(entry: Value) -> Resolution {
        let card = json!({"artifactKind":"oracle-resolution","schemaVersion":1,"faces":[{"sourceFaceIndex":0,
            "blocks":[{"refs":[entry],"steps":[],"spans":{"certificate":{"bytes":0,"segments":[]}}}]}]});
        Resolution::proved(serde_json::from_value(card).unwrap())
    }

    #[test]
    fn other_set_can_share_only_the_immediately_preceding_subject() {
        let set = json!({"ref":"all","filter":{"types":["creature"],"other":true}});
        let tap = |what| json!({"effect":"tap","what":what});
        let ability = |first, second, separate| {
            let effects = if separate {
                json!([{"steps":[tap(first)]},{"steps":[tap(second)]}])
            } else {
                json!([{"steps":[tap(first),tap(second)]}])
            };
            ast::Ability::deserialize(json!({"kind":"activated","costs":[],"effects":effects}))
                .unwrap()
        };
        let account =
            |referent| block(json!({"path":"/effects/0/steps/0/what/filter/other","ref":referent}));
        let source = account(json!({"ref":"source"}));
        let identical = ability(set.clone(), set.clone(), false);
        source
            .source_exclusions(std::slice::from_ref(&identical))
            .unwrap();
        let target = account(json!({"ref":"target","slot":0}));
        let mut different = set.clone();
        different["filter"]["types"] = json!(["artifact"]);
        let mut negative = set.clone();
        negative["filter"]["other"] = json!(false);
        for result in [
            target.source_exclusions(&[identical]),
            source.source_exclusions(&[ability(set.clone(), different, false)]),
            source.source_exclusions(&[ability(negative.clone(), negative, false)]),
            source.source_exclusions(&[ability(set.clone(), set, true)]),
        ] {
            assert_eq!(result.unwrap_err().reason, "ref:other:unproved:activated");
        }
    }

    #[test]
    fn spells_delegate_only_direct_other_counts_to_the_operand_lowerer() {
        let draw = json!({"effect":"draw", "who":{"player":"you"},
            "forEach":{"types":["creature"],"other":true},
            "amount":{"amount":"fixed","value":1}});
        let spell = |step| {
            ast::Ability::deserialize(json!({"kind":"spell","effects":[{"steps":[step]}]})).unwrap()
        };
        let account = block(json!({"path":"/effects/0/steps/0/forEach/other",
            "ref":{"ref":"source"}}));
        account.source_exclusions(&[spell(draw.clone())]).unwrap();
        let nested = spell(json!({"effect":"optional-group","who":{"player":"you"},
            "steps":[draw]}));
        assert_eq!(
            account.source_exclusions(&[nested]).unwrap_err().reason,
            "ref:other:unproved:spell"
        );
    }

    /// CR 607.2d, 601.2h: another block's linked result decodes and is
    /// rejected by name, directly and as the operand of a derived player.
    #[test]
    fn linked_results_are_rejected_by_name() {
        let static_block = json!([{"kind":"static","effect":{"static":"modify","what":{"ref":"each",
            "filter":{"types":["creature"],"chosenColor":{"choice":"chosen-value","category":"color","which":"chosen"}}},
            "modifiers":[]}}]);
        let linked = json!({"ref":"linked-result","block":0,"step":"/effect/effects/0/steps/0","role":"choice"});
        let reason = |r: Result<(), Failure>| r.err().map(|f| f.reason);
        assert_eq!(
            reason(
                block(json!({"path":"/effect/what/filter/chosenColor","ref":linked.clone()}))
                    .references(&static_block)
            ),
            Some("ref:linked-result:static".into())
        );
        let derived = json!({"path":"/effect/what/filter/control","derived":{"relation":"controller","of":linked}});
        assert_eq!(
            reason(block(derived).references(&static_block)),
            Some("ref:derived:controller:linked-result:static".into())
        );
    }
}
