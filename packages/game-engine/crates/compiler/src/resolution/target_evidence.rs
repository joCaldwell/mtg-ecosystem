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

    pub(crate) fn their_zone(&self, path: &str) -> bool {
        matches!(
            self.0.get(path),
            Some(ast::AbilityNode::ZoneOwner(
                ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Their
            ))
        )
    }

    /// A counted hand or graveyard's possessive names one accounted player.
    fn count_owner(&self, path: &str) -> bool {
        let Some(filter) = path
            .strip_suffix("/zone/owner")
            .filter(|p| p.ends_with("/of"))
        else {
            return false;
        };
        use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
        matches!(self.node(filter), Some(ast::AbilityNode::Filter(filter))
            if matches!(filter.zone.as_deref(), Some(zone)
                if matches!(zone.zone, ast::Zone::Hand | ast::Zone::Graveyard)
                    && matches!(zone.owner.as_deref(), Some(Owner::Their | Owner::ThatPlayer))))
    }

    pub(crate) fn object(&self, path: &str) -> Option<&'a ast::ObjectRef> {
        match self.0.get(path)? {
            ast::AbilityNode::Object(object) => Some(object),
            _ => None,
        }
    }

    /// CR 614.1a: the consequence reads the affected object of this
    /// checked move, either an announced target or the matched permanent.
    pub(crate) fn installed_move_subject(&self, path: &str) -> Option<String> {
        let step = path
            .strip_suffix("/replacement/replace/effects/0/steps/0/what")
            .or_else(|| path.strip_suffix("/replacement/condition/of/what"))?;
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

    /// CR 118.12: a cost's payer, or its payer-owned zone, repeats the player
    /// the "unless [a player] pays" condition or the paying step prints.
    pub(crate) fn condition_payer(&self, path: &str) -> Option<String> {
        let (cost, field) = path.rsplit_once('/')?;
        if !matches!(field, "payer" | "zone-owner") {
            return None;
        }
        if let Some((condition, _)) = cost.split_once("/cost/")
            && matches!(self.condition(condition), Some(ast::Condition::Pays(_)))
        {
            return Some(format!("{condition}/who"));
        }
        let (step, _) = cost.split_once("/costs/")?;
        matches!(self.effect(step)?, ast::Effect::PayCost(_)).then(|| format!("{step}/who"))
    }

    pub(crate) fn effect(&self, path: &str) -> Option<&'a ast::Effect> {
        match self.0.get(path)? {
            ast::AbilityNode::Effect(effect) => Some(effect),
            _ => None,
        }
    }

    /// CR 608.2c, 700.2: the previous direct instruction of this sequence.
    /// A new sentence follows an unconditional one and can read it
    /// unconditionally or under "if you do" (CR 118.12).
    pub(crate) fn prior_quantity_step(
        &self,
        path: &str,
    ) -> Result<Option<(String, &'a ast::Effect)>, &'static str> {
        self.prior_step(path, "amount:quantity:unproved", true)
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

    fn prior_step(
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
                    == Some((None, ast::PlayerFilterPrecedingAction::Performed))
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

    pub(crate) fn filter_class(&self, path: &str) -> Option<ast::ObjectFilterCls> {
        match self.0.get(path)? {
            ast::AbilityNode::Filter(filter) => filter.cls,
            ast::AbilityNode::CastFilter(filter) => filter.cls,
            _ => None,
        }
    }

    pub(crate) fn selection_id(&self, path: &str) -> Option<&'a str> {
        use ast::{AbilityNode, DamageTarget, ObjectRef, PlayerRef};
        match self.0.get(path)? {
            AbilityNode::Object(ObjectRef::Target(target)) => target.selection_id.as_deref(),
            AbilityNode::Object(ObjectRef::AnyTarget(target)) => target.selection_id.as_deref(),
            AbilityNode::Player(PlayerRef::TargetPlayer(target)) => target.selection_id.as_deref(),
            AbilityNode::Player(PlayerRef::TargetOpponent(target)) => {
                target.selection_id.as_deref()
            }
            AbilityNode::DamageTarget(DamageTarget::AnyTarget(target)) => {
                target.selection_id.as_deref()
            }
            _ => None,
        }
    }

    fn indirect_object(&self, path: &str) -> bool {
        matches!(
            self.object(path),
            Some(ast::ObjectRef::It(_) | ast::ObjectRef::That(_) | ast::ObjectRef::Them(_))
        )
    }

    /// CR 608.2c: a granted ability's recipient ("they gain haste") may
    /// name an announced target as a later step's occurrence.
    fn ability_recipient(&self, path: &str) -> bool {
        matches!(
            self.0.get(path),
            Some(ast::AbilityNode::AbilityRecipient(_))
        )
    }

    fn needs_announced_object(&self, path: &str) -> bool {
        if !self.indirect_object(path) {
            return false;
        }
        let Some((parent, "what" | "on")) = path.rsplit_once('/') else {
            return false;
        };
        match self.effect(parent) {
            Some(
                ast::Effect::GainAbilities(_)
                | ast::Effect::GainControl(_)
                | ast::Effect::Pump(_)
                | ast::Effect::PutCounters(_),
            ) => true,
            Some(ast::Effect::Variant104(step)) => {
                step.effect == ast::EffectVariant104Effect::Untap
            }
            _ => false,
        }
    }

    fn target_anaphor(&self, path: &str) -> bool {
        // The account ties a zone owner's "their" to its printed subject.
        matches!(
            self.object(path),
            Some(
                ast::ObjectRef::It(_)
                    | ast::ObjectRef::That(_)
                    | ast::ObjectRef::Them(_)
                    | ast::ObjectRef::ChoiceResult(_)
            )
        ) || matches!(
            self.player(path),
            Some(ast::PlayerRef::ThatPlayer(_) | ast::PlayerRef::They(_))
        ) || self.their_zone(path)
    }

    fn announced<'b>(&self, path: &str, targets: &'b [TargetSpec]) -> Option<&'b TargetSpec> {
        if let Some(selection) = self.selection_id(path) {
            return targets
                .iter()
                .find(|target| target.selection_id == selection);
        }
        if !self.target_anaphor(path) {
            return None;
        }
        match targets {
            [sole] => Some(sole),
            // The first fighter is the preceding instruction's target. The
            // second fighter is a separate occurrence introduced by the fight.
            [first, _]
                if self.indirect_object(path)
                    && path.rsplit_once('/').is_some_and(|(parent, field)| {
                        field == "a" && matches!(self.effect(parent), Some(ast::Effect::Fight(_)))
                    }) =>
            {
                Some(first)
            }
            _ => None,
        }
    }
}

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
    // CR 603.3d: a created trigger's targets are its own. The block numbers
    // every printed occurrence in one sequence, each ability its own from
    // zero.
    let own_slot = |scope: Option<&str>, slot: i64| {
        if created.is_empty() {
            return Some(slot);
        }
        let slots: BTreeSet<i64> = (block.refs.iter())
            .filter_map(|entry| match entry {
                RefEntry::Ref(row) if row.scope.as_deref() == scope => match &*row.r#ref {
                    ResolvedRef::Target(target) => Some(target.slot),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        let at = slots.iter().position(|known| *known == slot)?;
        i64::try_from(at).ok()
    };
    let created_at = |scope: &str| {
        matches!(
            paths.effect(scope),
            Some(ast::Effect::CreateDelayedTrigger(_) | ast::Effect::CreateReflexiveTrigger(_))
        )
        .then_some(())?;
        created.iter().map(Vec::as_slice).find(|targets| {
            paths.nodes().any(|(at, _)| {
                at.starts_with(scope)
                    && (paths.selection_id(at))
                        .is_some_and(|id| targets.iter().any(|t| t.selection_id == id))
            })
        })
    };
    for entry in &block.refs {
        let RefEntry::Ref(reference) = entry else {
            continue;
        };
        let path = reference.path.as_str();
        // CR 113.10a: a quoted ability's rows are checked against its own
        // announcements ([`super::Resolution::quoted_target_slots`]).
        if super::in_quoted(path) {
            continue;
        }
        let ResolvedRef::Target(target) = &*reference.r#ref else {
            if !paths.needs_announced_object(path) {
                continue;
            }
            match &*reference.r#ref {
                // CR 608.2c: the pronoun names one object without an
                // announced slot: the event's subject, the source or its
                // host. Each gets its own typed proof as the step lowers.
                ResolvedRef::EventObject(_)
                | ResolvedRef::EventStackObject(_)
                | ResolvedRef::Source(_)
                | ResolvedRef::AttachedTo(_) => {}
                // CR 122.1, 603.2c: the counter operand reads the
                // accounted group of permanents without announcing targets.
                ResolvedRef::Past(Past::Event { .. }) => {}
                // CR 601.2c: an earlier paragraph of the spell announced
                // it; the step lowers it from that announced slot.
                ResolvedRef::SpellTarget(_) => {}
                // CR 608.2c: each part is proved as the step lowers.
                ResolvedRef::Together(_) => {}
                // CR 608.2c/h: affected and counted groups read no target.
                ResolvedRef::Past(Past::Linked { of, .. })
                    if matches!(**of, Past::Group(_))
                        && matches!(paths.object(path), Some(ast::ObjectRef::That(t)) if t.plural.is_some())
                        && matches!(path.rsplit_once('/'), Some((step,"on")) if matches!(paths.effect(step),Some(ast::Effect::PutCounters(_)))
                        ) => {}
                ResolvedRef::Past(Past::Linked { of, .. })
                    if matches!(**of, Past::Group(_))
                        && path.strip_suffix("/what").is_some_and(|step| {
                            matches!(paths.effect(step), Some(ast::Effect::GainAbilities(_)))
                        }) => {}
                // CR 608.2c: an earlier step's named record supplies the
                // operand, proved as the step lowers.
                ResolvedRef::Past(past) if past.own() => {}
                // A member of a bound set has no last-known facts yet.
                ResolvedRef::BoundVar(_) => {
                    return Err(unsupported(
                        "resolution",
                        format!("object follow-up {path} names a bound member"),
                    ));
                }
                _ => {
                    return Err(unsupported(
                        "resolution",
                        format!("object follow-up {path} needs an announced target"),
                    ));
                }
            }
            continue;
        };
        if let Some(subject) = paths
            .installed_move_subject(path)
            .or_else(|| paths.condition_payer(path))
            && block.refs.iter().any(|entry| {
                matches!(entry, RefEntry::Ref(event)
                if event.path == subject && event.scope == reference.scope
                    && event.r#ref == reference.r#ref)
            })
        {
            // The event's or the printed payer's own row is checked
            // independently against its slot.
            continue;
        }
        let targets = (reference.scope.as_deref())
            .and_then(created_at)
            .unwrap_or(targets);
        let slot = own_slot(reference.scope.as_deref(), target.slot);
        // CR 115.3: a relative target qualifier is bound through the
        // excluding slot's announcement rule.
        if let Some(subject) = path
            .strip_suffix("/filter/other")
            .or_else(|| path.strip_suffix("/other"))
            && slot
                .and_then(|slot| u32::try_from(slot).ok())
                .is_some_and(|prior| {
                    paths
                        .announced(subject, targets)
                        .is_some_and(|slot| slot.distinct_from.contains(&prior))
                })
        {
            continue;
        }
        // CR 608.2c: an anaphor the account resolved to its slot `k` names
        // the occurrence the account announced as `k` in the same scope;
        // that occurrence's selection must be announced at `k`.
        // CR 608.2h: a set's controller and a counted zone's owner
        // both require the same announced player in this scope and mode.
        let named_player = paths.count_owner(path)
            || matches!(paths.player(path), Some(ast::PlayerRef::ChosenPlayer(_)))
            || path.strip_suffix("/to/owner").is_some_and(|step| {
                matches!(paths.effect(step), Some(ast::Effect::MoveZone(movement))
                    if matches!(movement.to.owner.as_deref(), Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::ThatPlayer)))
            })
            || (path.ends_with("/instruction/from/owner")
                && matches!(
                    paths.0.get(path),
                    Some(ast::AbilityNode::ZoneOwner(
                        ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::ThatPlayer
                    ))
                ))
            || path.strip_suffix("/library/owner").is_some_and(|step| {
                matches!(paths.effect(step), Some(ast::Effect::ShuffleIntoLibrary(shuffled))
                    if matches!(shuffled.library.owner.as_deref(), Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::ThatPlayer)))
            })
            || path
                .strip_suffix("/control")
                .and_then(|at| paths.filter(at))
                .is_some_and(|f| f.control == Some(ast::ObjectFilterControl::ThatPlayer));
        let (mode, _) = mode_split(path);
        let modal_anaphor = !mode.is_empty() && paths.target_anaphor(path);
        let player_owner = named_player || (modal_anaphor && paths.their_zone(path));
        // CR 608.2c: an "all other" set or a "for each other" count excludes the occurrence the
        // account resolved its "other" to.
        let set_other = path.ends_with("/forEach/other")
            || path.strip_suffix("/filter/other").is_some_and(|set| {
                matches!(
                    paths.object(set),
                    Some(ast::ObjectRef::All(_) | ast::ObjectRef::Each(_))
                )
            });
        let occurrence = || {
            (paths.indirect_object(path)
                || paths.ability_recipient(path)
                || named_player
                || modal_anaphor
                || set_other
                // CR 608.2c: "their" names the player the sentence targets.
                || paths.their_zone(path)
                || paths.faced_option(path).is_some())
            .then_some(())?;
            block.refs.iter().find_map(|entry| match entry {
                RefEntry::Ref(occurrence)
                    if occurrence.scope == reference.scope
                        && mode_split(&occurrence.path).0 == mode
                        && *occurrence.r#ref == *reference.r#ref =>
                {
                    let selection = paths.selection_id(&occurrence.path)?;
                    targets
                        .iter()
                        .find(|t| t.selection_id == selection && (!player_owner || t.is_player()))
                }
                _ => None,
            })
        };
        let announced = if named_player || set_other {
            occurrence()
        } else if modal_anaphor {
            // A choice made as it resolves is about what was announced before.
            occurrence().or_else(|| paths.announced(path, targets))
        } else {
            paths.announced(path, targets).or_else(occurrence)
        };
        if announced.is_none_or(|slot| {
            Some(i64::from(slot.slot)) != own_slot(reference.scope.as_deref(), target.slot)
        }) {
            return Err(unsupported(
                "resolution",
                format!("target reference {path} disagrees with the announced slots"),
            ));
        }
    }
    Ok(())
}
