//! Quoted granted abilities, reflexive triggers and delayed triggers (CR 113.10, 603.7, 603.12).
use super::*;

/// The instructions at `path` that a static ability performs in place of a
/// draw, when they are more than one sentence.
pub(super) fn draw_body<'a>(paths: &AbilityPaths<'a>, path: &str) -> Option<&'a [ast::Sentence]> {
    if path != "/effect/replacement/replace" {
        return None;
    }
    let ast::Ability::Static(block) = paths.ability("")? else {
        return None;
    };
    let ast::StaticEffect::Replacement(replacement) = &*block.effect else {
        return None;
    };
    match (
        &*replacement.replacement.event,
        &*replacement.replacement.replace,
    ) {
        (ast::ReplacementEvent::Draw(_), ast::ReplacementInstructionReplace::Effects(body))
            if body.effects.len() > 1 =>
        {
            Some(&body.effects)
        }
        _ => None,
    }
}

impl Walker<'_> {
    /// CR 608.2c, 614.11: a draw names no object, so what replaces it reads
    /// only its own instructions, in order, as a resolving ability does.
    pub(super) fn replaced_draw(&mut self, path: &str, body: &[ast::Sentence]) -> Proof<()> {
        let typed = ast::Ability::Spell(Box::new(ast::AbilitySpell {
            ability_word: None,
            effects: body.to_vec(),
            variable_constraints: None,
            cleaved: None,
        }));
        let starts = self.starts_within(path);
        let rows = refs(
            &AbilityPaths::new(&typed),
            &Tree::new(&typed, None),
            (&starts, self.text, self.printed_names),
            self.permanent,
            self.line,
            XCosts::default(),
            false,
            &[],
            &[],
            None,
        )?;
        for mut entry in rows {
            match &mut entry {
                RefEntry::Ref(row) => {
                    reroot(&mut row.r#ref, path);
                    match &mut *row.r#ref {
                        ResolvedRef::Controller(you) => you.role = ControllerRole::StaticController,
                        // CR 601.2c: a replacement effect announces nothing.
                        ResolvedRef::Target(_) => return Err(no("scope:nested-ability")),
                        _ => {}
                    }
                }
                RefEntry::Derived(row) => reroot(&mut row.derived.of, path),
                RefEntry::Evaluated(_) => {}
            }
            let (at, scope) = path_and_scope(&mut entry);
            at.insert_str(0, path);
            if let Some(scope) = scope {
                scope.insert_str(0, path);
            }
            self.out.push(entry);
        }
        Ok(())
    }

    /// The printed starts of the nodes under `path`, at their paths from it.
    fn starts_within(&self, path: &str) -> BTreeMap<String, Option<usize>> {
        self.starts
            .iter()
            .filter_map(|(at, start)| {
                let rest = at.strip_prefix(path)?;
                (rest.is_empty() || rest.starts_with('/')).then(|| (rest.to_owned(), *start))
            })
            .collect()
    }

    /// The references of a quoted ability at `path`, granted by the static
    /// at its parent: its controller, targets, relations, bound values and
    /// selections are scoped to the ability; "this" is the object the grant
    /// gives it to, scoped to the grant; the card's name is the granting
    /// static's own source, unscoped (CR 201.5a); evaluated selections, event
    /// objects and instruction results need no scope.
    pub(super) fn quoted(&mut self, path: &str) -> Proof<()> {
        let grant = path.strip_suffix("/ability").unwrap_or(path);
        let typed = self
            .paths
            .ability(path)
            .ok_or_else(|| no("scope:granted-ability"))?;
        let tree = Tree::new(typed, None);
        // Its printed starts, at its own paths.
        let starts = self.starts_within(path);
        let inner = AbilityPaths::new(typed);
        let rows = refs(
            &inner,
            &tree,
            (&starts, self.text, self.printed_names),
            true,
            None,
            XCosts::default(),
            false,
            &[],
            &[],
            None,
        )?;
        // CR 201.5a: inside the quotation the card's name is the object that
        // grants the ability, and "this <noun>" the object that has it
        // (CR 113.7). A pronoun for the source is bound to those mentions,
        // which must all be one of the two.
        let mentioned = |at: &str| match inner.node(at) {
            Some(ast::AbilityNode::Object(ast::ObjectRef::SelfObject(_))) => Some(true),
            Some(ast::AbilityNode::Object(ast::ObjectRef::This(_))) => Some(false),
            _ => None,
        };
        // CR 107.5, 107.6, 113.7: {T}, {Q} and a source exclusion
        // identify the holder even when the quote names the grantor.
        let holder = |at: &str| {
            if at.ends_with("/filter/other") {
                return Some(false);
            }
            at.strip_suffix("/source")
                .and_then(|cost| cost.strip_prefix("/costs/"))
                .is_some_and(|index| index.bytes().all(|b| b.is_ascii_digit()))
                .then_some(false)
        };
        let source_rows = || {
            rows.iter().filter_map(|entry| match entry {
                RefEntry::Ref(row) if matches!(&*row.r#ref, ResolvedRef::Source(_)) => {
                    Some(row.path.as_str())
                }
                _ => None,
            })
        };
        let mut mentions = source_rows().filter_map(mentioned);
        // `Some(true)`: every mention names the grantor. With no mention, an
        // implied source is the object that has the ability (CR 113.7).
        let pronoun = match mentions.next() {
            None => Some(false),
            Some(first) => mentions.all(|kind| kind == first).then_some(first),
        };
        // CR 608.2c: where the quotation mentions both, a pronoun is what its
        // own step mentions ("this creature deals damage equal to its
        // power"). Anything less plain leaves it unbound.
        let step = |at: &str| {
            let mut parts = at.split('/').skip(1);
            let mut prefix = String::new();
            for name in ["effects", "steps"] {
                if parts.next()? != name {
                    return None;
                }
                prefix.push_str(&format!("/{name}/{}", parts.next()?));
            }
            Some(prefix + "/")
        };
        let spoken: Vec<(String, bool)> = source_rows()
            .filter_map(|at| Some((at.to_owned(), mentioned(at)?)))
            .collect();
        let pronoun = |at: &str| {
            pronoun.or_else(|| {
                let step = step(at)?;
                let mut kinds = (spoken.iter())
                    .filter(|(at, _)| at.starts_with(&step))
                    .map(|(_, kind)| *kind);
                let first = kinds.next()?;
                kinds.all(|kind| kind == first).then_some(first)
            })
        };
        for mut entry in rows {
            // Its references and scopes are paths in the granting block.
            let implicit_scope = match &mut entry {
                RefEntry::Ref(row) => {
                    reroot(&mut row.r#ref, path);
                    match &*row.r#ref {
                        ResolvedRef::Source(_) => match mentioned(&row.path)
                            .or_else(|| holder(&row.path))
                            .or_else(|| pronoun(&row.path))
                        {
                            Some(true) => None,
                            Some(false) => Some(grant),
                            None => return Err(no("scope:quoted-antecedent")),
                        },
                        ResolvedRef::Controller(_)
                        | ResolvedRef::Target(_)
                        | ResolvedRef::BoundVar(_)
                        | ResolvedRef::Past(Past::Picked(_) | Past::Rest(_)) => Some(path),
                        // CR 702.21a: ward's payer is of the ward trigger's event.
                        ResolvedRef::EventPlayer(event) if event.role == "becomes-target" => {
                            Some(path)
                        }
                        _ => None,
                    }
                }
                RefEntry::Derived(row) => {
                    // A relation of the grantor has no scope to evaluate in.
                    if matches!(&*row.derived.of, ResolvedRef::Source(_))
                        && pronoun(&row.path) != Some(false)
                    {
                        return Err(no("scope:quoted-antecedent"));
                    }
                    reroot(&mut row.derived.of, path);
                    Some(path)
                }
                RefEntry::Evaluated(_) => None,
            };
            let (inner, scope) = path_and_scope(&mut entry);
            inner.insert_str(0, path);
            if let Some(at) = scope {
                at.insert_str(0, path);
            } else {
                *scope = implicit_scope.map(str::to_owned);
            }
            self.granted.push(entry);
        }
        Ok(())
    }

    /// CR 603.12, 608.2c: a reflexive body's pronoun at `pronoun` names
    /// target `slot` only when its proved antecedent is that target's
    /// announcement in an earlier step of the body (`inner`), and a noun it
    /// prints is one the target's own description states. Any other case
    /// is unproved.
    fn names_body_target(&self, pronoun: &str, slot: i64, inner: &str) -> bool {
        let Some((_, at)) = self
            .target_pronouns
            .iter()
            .rev()
            .find(|(p, _)| p == pronoun)
        else {
            return false;
        };
        let local = |p: &str| p.strip_prefix(inner).map(|rest| format!("/effects/{rest}"));
        let (Some(at_local), Some(pronoun_local)) = (local(at), local(pronoun)) else {
            return false;
        };
        let (Some(announced), Some(read)) = (step_of(&at_local), step_of(&pronoun_local)) else {
            return false;
        };
        let Some(ast::ObjectRef::Target(target)) = self.paths.object(at) else {
            return false;
        };
        if announced == read
            || !after(announced, &pronoun_local)
            || !self.announces(at, slot, inner)
        {
            return false;
        }
        match self.paths.object(pronoun) {
            Some(ast::ObjectRef::It(_) | ast::ObjectRef::Them(_)) => true,
            Some(ast::ObjectRef::That(that)) => {
                let (noun, stated) = (&*that.filter, &target.filter);
                let stated_types = stated.types.as_deref().unwrap_or_default();
                crate::operands::present_fields(noun)
                    .iter()
                    .all(|field| matches!(*field, "cls" | "types"))
                    && noun.cls.is_none_or(|cls| stated.cls == Some(cls))
                    && noun
                        .types
                        .as_deref()
                        .unwrap_or_default()
                        .iter()
                        .all(|t| stated_types.contains(t))
            }
            _ => false,
        }
    }

    /// Target `slot` is announced at `at`, a selection inside `inner`.
    fn announces(&self, at: &str, slot: i64, inner: &str) -> bool {
        at.starts_with(inner)
            && self.paths.selection_id(at).is_some()
            && self
                .mentions
                .contains(&(Named::Target(slot), at.to_owned()))
    }

    /// CR 603.12: a reflexive body chooses targets on its own stack
    /// entry. Keep its slots and antecedents local to that ability. It
    /// is a whole sentence after the one it reads; the compiler links
    /// the two (`compose::control::peel`). What an earlier step left keeps
    /// its name there (CR 603.7c), a target of the creating ability does not.
    pub(super) fn walk_reflexive(&mut self, index: usize, path: &str, you: You) -> Proof<()> {
        let sentence = path
            .strip_prefix("/effects/")
            .and_then(|rest| rest.strip_suffix("/steps/0"))
            .and_then(|index| index.parse::<usize>().ok());
        if !matches!(
            self.kind,
            "triggered" | "chapter" | "activated" | "loyalty" | "spell"
        ) || sentence.is_none_or(|index| index == 0)
        {
            return Err(no("scope:nested-ability"));
        }
        // CR 608.2c: the action "you do" names its object last ("you may
        // sacrifice this enchantment. When you do, it deals ...").
        let performed = sentence.map(|index| format!("/effects/{}/", index - 1));
        let mut body = self.clone();
        body.printed_block = false;
        body.player_anaphors.clear();
        body.copies.clear();
        // CR 603.12: the action may name a permanent without moving it,
        // e.g. the host of a token created attached. Its target belongs
        // to the creator, distinct from the trigger's own targets.
        let retained = |at: &str| performed.as_ref().is_some_and(|p| at.starts_with(p));
        body.mentions.retain(|(named, at)| {
            matches!(
                named,
                Named::TriggerRole { .. } | Named::Produced { .. } | Named::Selection
            ) || (matches!(named, Named::Player(_)) && at.starts_with("/trigger"))
                || (matches!(named, Named::Source) && (at == "/trigger/what" || retained(at)))
                || (matches!(named, Named::Target(_)) && retained(at))
        });
        // CR 603.12, 608.2h: after "you may sacrifice [an object]",
        // the payment is the body's event, and its sacrificed
        // permanent is that event's object.
        if let Some(index) = sentence {
            let paid = format!("/effects/{}", index - 1);
            if let (Some(payment), Some(reader)) = (
                self.paths.sentence(&paid),
                self.paths.sentence(&format!("/effects/{index}")),
            ) && super::super::control::reflexive_sacrifice(payment, reader)
            {
                body.mentions
                    .retain(|(_, at)| !at.starts_with(&format!("{paid}/")));
                body.mentions.push((
                    Named::TriggerRole {
                        role: EventObjectRole::Sacrificed,
                        alias: false,
                    },
                    format!("{paid}/steps/0/what"),
                ));
            }
        }
        let before = body.out.len();
        body.object(index, you)?;
        body.resolve_players()?;
        let inner = format!("{path}/effects/");
        let entries: Vec<RefEntry> = body.out.drain(before..).collect();
        self.slots = std::mem::take(&mut body.slots);
        // CR 603.7c, 603.12, 608.2c: what the body itself announced or
        // made, or an earlier step left.
        let own = |r: &ResolvedRef| match r {
            ResolvedRef::Target(target) => {
                (body.mentions.iter()).any(|(_, at)| body.announces(at, target.slot, &inner))
            }
            ResolvedRef::Past(past) => past.own(),
            ResolvedRef::BoundVar(var) => var.id.starts_with(&inner),
            _ => false,
        };
        for mut entry in entries {
            if entry_path(&entry).starts_with(&inner) {
                match &mut entry {
                    RefEntry::Ref(row) => match row.r#ref.as_ref() {
                        // CR 603.7e: the reflexive ability's source is
                        // the creating ability's. Where the trigger's
                        // event object is that source (CR 603.2), it
                        // names it.
                        ResolvedRef::EventObject(event) if self.is_event_source(event) => {
                            *row.r#ref = source()
                        }
                        ResolvedRef::Controller(_)
                        | ResolvedRef::EventObject(_)
                        | ResolvedRef::AttachedTo(_)
                        | ResolvedRef::Source(_) => {}
                        // Still the player of the creator's event (CR
                        // 508.5: "defending player").
                        ResolvedRef::EventPlayer(_) => {}
                        // CR 107.3f: the X its payment chose.
                        ResolvedRef::BoundVar(var) if Some(&var.id) == self.priced_x.as_ref() => {
                            *row.r#ref = announced_x()
                        }
                        ResolvedRef::Past(Past::Number(payment))
                            if Some(payment) == self.priced_x.as_ref() =>
                        {
                            *row.r#ref = announced_x()
                        }
                        ResolvedRef::Target(_) if self.paths.selection_id(&row.path).is_some() => {}
                        ResolvedRef::Target(target)
                            if self.mentions.iter().any(|(named, at)| {
                                matches!(named, Named::Target(slot) if *slot == target.slot)
                                    && retained(at)
                            }) =>
                        {
                            self.out.push(entry);
                            continue;
                        }
                        r if own(r) => {}
                        _ => return Err(no("scope:nested-ability")),
                    },
                    // CR 603.7d, 603.12: its controller is the creating
                    // ability's, so a relation of that player holds.
                    RefEntry::Derived(row)
                        if matches!(row.derived.of.as_ref(), ResolvedRef::Controller(_)) => {}
                    // A relation of the body's own target or result.
                    RefEntry::Derived(row) if own(&row.derived.of) => {}
                    // CR 608.2c: a set the body itself evaluates as it
                    // resolves.
                    RefEntry::Evaluated(_) => {}
                    _ => return Err(no("scope:nested-ability")),
                }
                *path_and_scope(&mut entry).1 = Some(path.to_owned());
            }
            self.out.push(entry);
        }
        Ok(())
    }

    /// CR 603.7: a created trigger with an event of its own is accounted as
    /// the ability it is. One that waits for a step, or whose text names what
    /// its creator did, reads the enclosing ability's mentions as well.
    pub(super) fn walk_delayed(
        &mut self,
        index: usize,
        path: &str,
        delayed: &ast::EffectCreateDelayedTrigger,
        you: You,
    ) -> Proof<()> {
        let own = (!super::super::resolution_triggers::waits_for_step(&delayed.trigger))
            .then(|| self.own_ability(path, delayed));
        if let Some(Ok(rows)) = own {
            // CR 603.7c: an object the event names again is the creator's.
            let watched = super::super::resolution_triggers::watched_paths(&delayed.trigger);
            for at in &watched {
                let header = format!("{path}/trigger{at}");
                let child = self
                    .tree
                    .at
                    .get(&header)
                    .ok_or_else(|| no("ref:unplaced"))?;
                self.walk(*child, you)?;
            }
            let header = |entry: &RefEntry| {
                watched
                    .iter()
                    .any(|at| discourse::within(&format!("{path}/trigger{at}"), entry_path(entry)))
            };
            self.out.extend(rows.into_iter().filter(|row| !header(row)));
            return Ok(());
        }
        let walked = self.walk_with_creator(index, path, you);
        match (own, walked) {
            (Some(Err(own)), Err(_)) => Err(own),
            (_, walked) => walked,
        }
    }

    /// The account of a created trigger as a triggered ability of its own,
    /// at this block's paths. Its targets follow the creator's in the
    /// block's numbering (CR 603.3d).
    fn own_ability(
        &mut self,
        path: &str,
        delayed: &ast::EffectCreateDelayedTrigger,
    ) -> Proof<Vec<RefEntry>> {
        let typed = ast::Ability::Triggered(Box::new(ast::AbilityTriggered {
            ability_word: None,
            trigger: Box::new(
                super::super::resolution_triggers::unwatched(&delayed.trigger, None)
                    .unwrap_or_else(|| (*delayed.trigger).clone()),
            ),
            condition: delayed.condition.clone(),
            effects: delayed.effects.clone(),
            limit: None,
            variable_constraints: None,
            action_limit: None,
        }));
        let inner = AbilityPaths::new(&typed);
        let mut rows = refs(
            &inner,
            &Tree::new(&typed, None),
            (&self.starts_within(path), self.text, self.printed_names),
            self.permanent,
            self.line,
            XCosts::default(),
            false,
            &[],
            &[],
            None,
        )?;
        let base = self.slots.len();
        let mut slots = BTreeMap::new();
        for entry in &mut rows {
            let own = inner.selection_id(entry_path(entry)).map(str::to_owned);
            let mut target = false;
            let of = match entry {
                RefEntry::Ref(row) => Some(&mut *row.r#ref),
                RefEntry::Derived(row) => Some(&mut *row.derived.of),
                RefEntry::Evaluated(_) => None,
            };
            if let Some(of) = of {
                reroot(of, path);
                if let ResolvedRef::Target(named) = of {
                    if let Some(id) = own {
                        slots.insert(named.slot, id);
                    }
                    named.slot += base as i64;
                    target = true;
                }
            }
            let (at, scope) = path_and_scope(entry);
            at.insert_str(0, path);
            if scope.is_some() {
                return Err(no("scope:nested-ability"));
            }
            *scope = target.then(|| path.to_owned());
        }
        if !slots.keys().copied().eq(0..slots.len() as i64) {
            return Err(no("target:slot"));
        }
        self.slots.extend(slots.into_values());
        Ok(rows)
    }

    /// CR 603.7: a delayed ability may name objects from the enclosing
    /// ability. Its own targets are chosen as it goes on the stack (CR
    /// 603.3d), apart from any its creator announced.
    fn walk_with_creator(&mut self, index: usize, path: &str, you: You) -> Proof<()> {
        let (before, slots) = (self.out.len(), self.slots.len());
        self.delayed.push(format!("{path}/"));
        self.object(index, you)?;
        let inner = format!("{path}/effects/");
        let within = format!("{path}/");
        let new = |slot: i64| usize::try_from(slot).is_ok_and(|slot| slot >= slots);
        let mut own = vec![];
        for (at, entry) in self.out.iter().enumerate().skip(before) {
            let row_path = entry_path(entry);
            if !row_path.starts_with(&within) {
                continue;
            }
            let proved = match entry {
                RefEntry::Derived(row) => match row.derived.of.as_ref() {
                    ResolvedRef::Controller(_) => true,
                    ResolvedRef::Target(target) if new(target.slot) => {
                        let step = row_path.rsplit_once('/').map(|(step, _)| step);
                        own.push(at);
                        step.is_some_and(|step| {
                            self.announces(&format!("{step}/what"), target.slot, &inner)
                        })
                    }
                    _ => self.moved_owner(&inner, row, before),
                },
                RefEntry::Ref(row) => match row.r#ref.as_ref() {
                    ResolvedRef::BoundVar(var) => var.id.starts_with(&inner),
                    // A target of the event's own is the creator's.
                    ResolvedRef::Target(target)
                        if new(target.slot) && row_path.starts_with(&inner) =>
                    {
                        own.push(at);
                        self.paths.selection_id(row_path).is_some()
                            || self.names_body_target(row_path, target.slot, &inner)
                    }
                    _ => true,
                },
                RefEntry::Evaluated(_) => true,
            };
            if !proved {
                return Err(no("scope:nested-ability"));
            }
        }
        for at in own {
            *path_and_scope(&mut self.out[at]).1 = Some(path.to_owned());
        }
        Ok(())
    }

    /// CR 603.4, 603.7c: the delayed event is in scope for its own
    /// intervening condition and body. The registration header is
    /// evaluated in the enclosing ability.
    pub(super) fn delayed_body<'p>(
        &self,
        path: &'p str,
    ) -> Option<(&'p str, &ast::EffectCreateDelayedTrigger)> {
        path.rmatch_indices('/').find_map(|(end, _)| {
            let rest = &path[end..];
            if !rest.starts_with("/effects/") && !rest.starts_with("/condition/") {
                return None;
            }
            let at = &path[..end];
            match self.paths.effect(at) {
                Some(ast::Effect::CreateDelayedTrigger(delayed)) => Some((at, delayed.as_ref())),
                _ => None,
            }
        })
    }

    /// CR 110.2a, 400.3, 603.7c: a return may read the owner of the very
    /// object it moves. Other derived reads stay unproved.
    fn moved_owner(&self, inner: &str, owner: &RefEntryDerived, before: usize) -> bool {
        let Some((step, field)) = owner.path.rsplit_once('/') else {
            return false;
        };
        let returns = match self.paths.effect(step) {
            Some(ast::Effect::MoveZone(movement)) => {
                movement.to.zone == ast::Zone::Battlefield && field == "controller"
            }
            Some(ast::Effect::ReturnToHand(_)) => field == "to",
            _ => false,
        };
        let what = format!("{step}/what");
        returns
            && step.starts_with(inner)
            && self.out[before..].iter().any(|object| {
                entry_path(object) == what
                    && (owner.owns_objects_result(object)
                        || owner.scope.is_none()
                            && owner.derived.relation == PlayerRelation::Owner
                            && matches!(object, RefEntry::Ref(row)
                                if row.scope.is_none() && row.r#ref == owner.derived.of))
            })
    }
}
