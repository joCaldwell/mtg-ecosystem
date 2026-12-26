//! CR 601.2c, 608.2b–c, 700.2c: a target slot is an announced occurrence,
//! including targets scoped to a modal choice or the reflexive ability.
use super::*;

/// CR 700.2: the mode a path lies in, and the path within it. The steps an
/// option of a villainous choice lists (CR 701.55a) are no mode.
pub(crate) fn mode_split(path: &str) -> (&str, &str) {
    let (mut end, mut from) = (0, 0);
    let step_list = |rest: &str| {
        (rest.strip_prefix('/')).is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
    };
    while let Some(at) = path[from..].find("/options/") {
        let start = from + at + "/options/".len();
        match split_index(&path[start..]) {
            Some((_, rest)) if !step_list(rest) => {
                end = path.len() - rest.len();
                from = end;
            }
            _ => from = start,
        }
    }
    path.split_at(end)
}

/// The list index that starts `path`, and the rest of the path.
fn split_index(path: &str) -> Option<(usize, &str)> {
    let end = path
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(path.len());
    Some((path[..end].parse().ok()?, &path[end..]))
}

/// Paths in the original ability, before source-reference canonicalization.
pub(crate) struct Paths<'a>(BTreeMap<String, ast::AbilityNode<'a>>);

impl<'a> Paths<'a> {
    pub(crate) fn new(ability: &'a ast::Ability) -> Self {
        let mut nodes = BTreeMap::new();
        ability.visit_nodes(|path, node| {
            if !matches!(node, ast::AbilityNode::Step(_)) {
                nodes.insert(path.to_owned(), node);
            }
        });
        Self(nodes)
    }

    /// Every typed node of the original ability, operands included: the
    /// innermost node printed at each path.
    pub(crate) fn operands(ability: &'a ast::Ability) -> Self {
        let mut nodes = BTreeMap::new();
        ability.visit_operands(|path, node| {
            if !matches!(node, ast::AbilityNode::Step(_)) {
                nodes.insert(path.to_owned(), node);
            }
        });
        Self(nodes)
    }

    pub(crate) fn omit_subtree(&mut self, path: &str) {
        self.0.retain(|at, _| {
            at != path
                && !at
                    .strip_prefix(path)
                    .is_some_and(|tail| tail.starts_with('/'))
        });
    }

    pub(crate) fn nodes(&self) -> impl Iterator<Item = (&str, ast::AbilityNode<'a>)> + '_ {
        self.0.iter().map(|(path, node)| (path.as_str(), *node))
    }

    pub(crate) fn node(&self, path: &str) -> Option<ast::AbilityNode<'a>> {
        self.0.get(path).copied()
    }

    pub(crate) fn ability(&self, path: &str) -> Option<&'a ast::Ability> {
        match self.0.get(path)? {
            ast::AbilityNode::Ability(ability) => Some(ability),
            _ => None,
        }
    }

    pub(crate) fn sentence(&self, path: &str) -> Option<&'a ast::Sentence> {
        match self.0.get(path)? {
            ast::AbilityNode::Sentence(sentence) => Some(sentence),
            _ => None,
        }
    }

    pub(crate) fn condition(&self, path: &str) -> Option<&'a ast::Condition> {
        match self.0.get(path)? {
            ast::AbilityNode::Condition(condition) => Some(condition),
            _ => None,
        }
    }

    pub(crate) fn player(&self, path: &str) -> Option<&'a ast::PlayerRef> {
        match self.0.get(path)? {
            ast::AbilityNode::Player(player) => Some(player),
            _ => None,
        }
    }

    pub(crate) fn object(&self, path: &str) -> Option<&'a ast::ObjectRef> {
        match self.0.get(path)? {
            ast::AbilityNode::Object(object) => Some(object),
            ast::AbilityNode::HappenedObject(ast::HappenedThingObjectWhat::ObjectRef(object)) => {
                Some(object)
            }
            _ => None,
        }
    }

    /// CR 614.1a: the consequence reads the affected object of this
    /// checked move, either an announced target or the matched permanent.
    pub(crate) fn installed_move_subject(&self, path: &str) -> Option<String> {
        let step = path
            .strip_suffix("/replacement/replace/effects/0/steps/0/what")
            .or_else(|| path.strip_suffix("/replacement/condition/of/of/what/what"))?;
        let ast::Effect::CreateReplacement(replacement) = self.effect(step)? else {
            return None;
        };
        matches!(
            crate::rules::move_exile(replacement),
            Ok(crate::rules::MoveExile::Named(_)
                | crate::rules::MoveExile::Matching(_)
                | crate::rules::MoveExile::Entering(_)
                | crate::rules::MoveExile::DealtThisWay(_))
        )
        .then(|| format!("{step}/replacement/event/what"))
    }

    pub(crate) fn effect(&self, path: &str) -> Option<&'a ast::Effect> {
        match self.0.get(path)? {
            ast::AbilityNode::Effect(effect) => Some(effect),
            _ => None,
        }
    }

    /// A reported player group reads the immediately preceding mandatory
    /// action in the same mode (CR 608.2c, 700.2).
    pub(crate) fn prior_player_step(
        &self,
        path: &str,
    ) -> Result<Option<(String, &'a ast::Effect)>, &'static str> {
        self.prior_step(path, "player_result:unproved", false)
    }

    /// CR 603.12: the reflexive trigger whose own text holds `path`.
    pub(crate) fn reflexive_body<'p>(&self, path: &'p str) -> Option<&'p str> {
        path.rmatch_indices("/effects/").find_map(|(end, _)| {
            let at = &path[..end];
            matches!(
                self.effect(at),
                Some(ast::Effect::CreateReflexiveTrigger(_))
            )
            .then_some(at)
        })
    }

    /// CR 701.55a: the villainous choice one of whose options holds `path`,
    /// with that option's list and the place in it.
    pub(crate) fn faced_option<'p>(&self, path: &'p str) -> Option<(&'p str, usize)> {
        let (choice, rest) = path.rsplit_once("/options/")?;
        self.effect(choice)
            .filter(|effect| matches!(effect, ast::Effect::VillainousChoice(_)))?;
        let (option, rest) = rest.split_once('/')?;
        let at = rest.split('/').next()?.parse().ok()?;
        Some((&path[..choice.len() + "/options/".len() + option.len()], at))
    }

    pub(crate) fn prior_step(
        &self,
        path: &str,
        unproved: &'static str,
        quantity: bool,
    ) -> Result<Option<(String, &'a ast::Effect)>, &'static str> {
        if let Some((option, at @ 1..)) = self.faced_option(path) {
            let previous = format!("{option}/{}", at - 1);
            let effect = self.effect(&previous).ok_or(unproved)?;
            return Ok(Some((previous, effect)));
        }
        // CR 603.12: a reflexive trigger's text is a sequence of its own.
        let (mode, rest) = match self.reflexive_body(path).filter(|_| quantity) {
            Some(body) => path.split_at(body.len()),
            None => mode_split(path),
        };
        let (sentence, rest) = rest
            .strip_prefix("/effects/")
            .and_then(split_index)
            .ok_or(unproved)?;
        let (step, rest) = rest
            .strip_prefix("/steps/")
            .and_then(split_index)
            .ok_or(unproved)?;
        if rest.starts_with("/steps/")
            || rest.starts_with("/effects/")
            || (!quantity && (rest.contains("/steps/") || rest.contains("/effects/")))
        {
            return Err(unproved);
        }
        let own = format!("{mode}/effects/{sentence}");
        if !quantity {
            let own = self.sentence(&own).ok_or(unproved)?;
            if own.condition.is_some() || own.otherwise.is_some() || own.after_conditional.is_some()
            {
                return Err(unproved);
            }
        }
        let previous = if step > 0 {
            format!("{own}/steps/{}", step - 1)
        } else if sentence == 0 {
            return Ok(None);
        } else {
            let own = self.sentence(&own).ok_or(unproved)?;
            if !own.condition.as_deref().is_none_or(|condition| {
                crate::compose::control::decision_read(condition)
                    == Some((None, ast::ConditionPrecedingActionOutcome::Performed))
            }) {
                return Err(unproved);
            }
            let prior = format!("{mode}/effects/{}", sentence - 1);
            let before = self.sentence(&prior).ok_or(unproved)?;
            if before.condition.is_some() || before.otherwise.is_some() {
                return Err(unproved);
            }
            format!(
                "{prior}/steps/{}",
                before.steps.len().checked_sub(1).ok_or(unproved)?
            )
        };
        let effect = self.effect(&previous).ok_or(unproved)?;
        Ok(Some((previous, effect)))
    }

    pub(crate) fn cost(&self, path: &str) -> Option<&'a ast::Cost> {
        match self.0.get(path)? {
            ast::AbilityNode::Cost(cost) => Some(cost),
            _ => None,
        }
    }

    pub(crate) fn trigger(&self, path: &str) -> Option<&'a ast::Trigger> {
        match self.0.get(path)? {
            ast::AbilityNode::Trigger(trigger) => Some(trigger),
            _ => None,
        }
    }

    pub(crate) fn filter(&self, path: &str) -> Option<&'a ast::ObjectFilter> {
        match self.0.get(path)? {
            ast::AbilityNode::Filter(filter) => Some(filter),
            _ => None,
        }
    }

    /// The description of the thing at `path`, where the text names none.
    pub(crate) fn described(&self, path: &str) -> Option<&'a ast::ObjectFilter> {
        match self.object(path) {
            Some(ast::ObjectRef::Filter(one)) => Some(&one.filter),
            Some(_) => None,
            None => self.filter(path),
        }
    }

    pub(crate) fn selection_id(&self, path: &str) -> Option<&'a str> {
        crate::references::selection(self.0.get(path)?)
    }
}

/// CR 115.3, 601.2c, 603.3d, 700.2: verify occurrences, not spellings.
/// A selection declares exactly one slot within its own program. Every
/// later use must have that declaration in scope, including derived players.
pub(super) fn verify(
    block: &BlockResolution,
    ability: &ast::Ability,
    targets: &[TargetSpec],
    created: &[Vec<TargetSpec>],
) -> Result<(), Failure> {
    if block.refs.is_empty() {
        return Ok(());
    }
    let paths = Paths::new(ability);
    let mut declarations = BTreeMap::new();
    let mut uses = Vec::new();
    let reject = |at: &str| unsupported("resolution", format!("target occurrence {at}"));
    for entry in &block.refs {
        let (path, scope, reference) = match entry {
            RefEntry::Ref(row) => (row.path.as_str(), row.scope.as_deref(), &*row.r#ref),
            RefEntry::Derived(row) => (row.path.as_str(), row.scope.as_deref(), &*row.derived.of),
            _ => continue,
        };
        if super::in_quoted(path) {
            continue;
        }
        let ResolvedRef::Target(target) = reference else {
            continue;
        };
        let owner = scope.filter(|at| {
            matches!(
                paths.effect(at),
                Some(ast::Effect::CreateDelayedTrigger(_) | ast::Effect::CreateReflexiveTrigger(_))
            )
        });
        let key = (owner, target.slot);
        // CR 700.2, 608.2d: several branches of a resolving choice may
        // repeat the same printed target. Only an announced mode owns it.
        let mode = path
            .rmatch_indices("/options/")
            .find_map(|(at, _)| {
                matches!(paths.effect(&path[..at]), Some(ast::Effect::Modal(_))).then(|| {
                    let start = at + "/options/".len();
                    let end = path[start..].find('/').map_or(path.len(), |n| start + n);
                    &path[..end]
                })
            })
            .unwrap_or_default();
        if let Some(id) = paths.selection_id(path) {
            let player = paths.player(path).is_some();
            if id.is_empty()
                || declarations
                    .insert(key, (id, mode, player))
                    .is_some_and(|prior| prior != (id, mode, player))
            {
                return Err(reject(path));
            }
        }
        uses.push((key, path, mode));
    }
    // A created program is identified by its complete set of selections.
    // Never attach one creator's local slot zero to another trigger.
    let mut programs = BTreeMap::from([(None, targets)]);
    for &(owner, _) in declarations.keys() {
        if programs.contains_key(&owner) {
            continue;
        }
        let ids: Vec<_> = declarations
            .iter()
            .filter(|((scope, _), _)| *scope == owner)
            .map(|(_, (id, ..))| *id)
            .collect();
        let mut matches = created.iter().filter(|program| {
            program
                .iter()
                .map(|target| target.selection_id.as_str())
                .eq(ids.iter().copied())
        });
        let Some(program) = matches.next().filter(|_| matches.next().is_none()) else {
            return Err(reject(owner.unwrap_or_default()));
        };
        programs.insert(owner, program);
    }
    let mut positions = BTreeMap::new();
    for (&(owner, _), &(id, _, player)) in &declarations {
        let position = positions.entry(owner).or_insert(0usize);
        let Some(spec) = programs[&owner].get(*position) else {
            return Err(reject(id));
        };
        if spec.slot as usize != *position || spec.selection_id != id || player != spec.is_player()
        {
            return Err(reject(id));
        }
        *position += 1;
    }
    for (owner, count) in positions {
        if programs[&owner].len() != count {
            return Err(reject("unaccounted selection"));
        }
    }
    for (key, path, mode) in uses {
        let &(id, declared_mode, player) = declarations.get(&key).ok_or_else(|| reject(path))?;
        if !declared_mode.is_empty() && declared_mode != mode {
            return Err(reject(path));
        }
        let program = programs[&key.0];
        let spec = program
            .iter()
            .find(|spec| spec.selection_id == id)
            .ok_or_else(|| reject(path))?;
        if let Some(parent) = path
            .strip_suffix("/filter/other")
            .or_else(|| path.strip_suffix("/other"))
            && let Some(excluding) = paths.selection_id(parent)
            && !program.iter().any(|target| {
                target.selection_id == excluding && target.distinct_from.contains(&spec.slot)
            })
        {
            return Err(reject(path));
        }
        if matches!(
            paths.node(path),
            Some(
                ast::AbilityNode::ZoneOwner(_)
                    | ast::AbilityNode::Player(
                        ast::PlayerRef::ThatPlayer(_)
                            | ast::PlayerRef::They(_)
                            | ast::PlayerRef::ChosenPlayer(_)
                            | ast::PlayerRef::ThePlayer(_)
                    )
            )
        ) && !player
            && !block
                .refs
                .iter()
                .any(|entry| matches!(entry, RefEntry::Derived(row) if row.path == path))
        {
            return Err(reject(path));
        }
    }
    Ok(())
}
