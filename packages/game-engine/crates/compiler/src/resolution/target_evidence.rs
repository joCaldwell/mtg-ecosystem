//! CR 601.2c, 608.2b–c, 700.2c: a target slot is an announced occurrence,
//! including targets scoped to a modal choice or the reflexive ability.
use super::vocabulary::{ResolvedRefStepResult, StepResultRole};
use super::*;
use crate::rules::card_result::{land_mention, movement_mention, recorded_mention};

/// CR 700.2: the mode a path lies in, and the path within it.
pub(crate) fn mode_split(path: &str) -> (&str, &str) {
    let (mut end, mut from) = (0, 0);
    while let Some(at) = path[from..].find("/options/") {
        let start = from + at + "/options/".len();
        match split_index(&path[start..]) {
            Some((_, rest)) => {
                end = path.len() - rest.len();
                from = end;
            }
            None => from = start,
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
        let step = path.strip_suffix("/replacement/replace/effects/0/steps/0/what")?;
        let ast::Effect::CreateReplacement(replacement) = self.effect(step)? else {
            return None;
        };
        matches!(
            crate::rules::move_exile(replacement),
            Ok(crate::rules::MoveExile::BattlefieldTarget(_)
                | crate::rules::MoveExile::Matching(_)
                | crate::rules::MoveExile::DealtThisWay(_))
        )
        .then(|| format!("{step}/replacement/event/what"))
    }

    /// CR 118.12a: a cost's payer, or its payer-owned zone, in an "unless
    /// [a player] pays" condition repeats the condition's printed payer.
    pub(crate) fn condition_payer(&self, path: &str) -> Option<String> {
        let (cost, field) = path.rsplit_once('/')?;
        let (condition, index) = cost.rsplit_once("/cost/")?;
        (matches!(field, "payer" | "zone-owner")
            && index.parse::<usize>().is_ok()
            && matches!(self.condition(condition)?, ast::Condition::Pays(_)))
        .then(|| format!("{condition}/who"))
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

    fn prior_step(
        &self,
        path: &str,
        unproved: &'static str,
        quantity: bool,
    ) -> Result<Option<(String, &'a ast::Effect)>, &'static str> {
        let (mode, rest) = mode_split(path);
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
            Some(ast::Effect::Variant105(step)) => {
                step.effect == ast::EffectVariant105Effect::Untap
            }
            _ => false,
        }
    }

    fn target_anaphor(&self, path: &str) -> bool {
        // The account ties a zone owner's "their" to its printed subject.
        matches!(
            self.object(path),
            Some(ast::ObjectRef::It(_) | ast::ObjectRef::That(_) | ast::ObjectRef::ChoiceResult(_))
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
        let object = self.object(path);
        match targets {
            [sole] => Some(sole),
            // A declared group supplies one printed occurrence, even when
            // lowering expands it into several target slots.
            [first, rest @ ..]
                if path == "/effects/2/steps/0/what"
                    && matches!(object, Some(ast::ObjectRef::ChoiceResult(_)))
                    && matches!(
                        self.effect("/effects/0/steps/0"),
                        Some(ast::Effect::DeclareTarget(_))
                    )
                    && self.selection_id("/effects/0/steps/0/what")
                        == Some(first.selection_id.as_str())
                    && rest.iter().enumerate().all(|(i, t)| {
                        t.selection_id == format!("{}/{}", first.selection_id, i + 1)
                    }) =>
            {
                Some(first)
            }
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

    /// A local object result has a producer in the same direct instruction
    /// sequence: a move's successors, or the tokens a step created (CR
    /// 111.1). KIR separately proves the noun, cardinality and incarnation.
    pub(super) fn step_result(&self, path: &str, result: &ResolvedRefStepResult) -> bool {
        let Some((consumer, field)) = path.rsplit_once('/') else {
            return false;
        };
        // CR 611.2a: a play permission's card, or the card its "as long as
        // it remains exiled" duration follows.
        let (consumer, field) = match consumer.rsplit_once('/') {
            Some((effect, "permission")) if field == "what" => (effect, "permission"),
            // CR 608.2g: the cards a resolution cast chooses from among.
            Some((effect, "instruction")) if field == "fromAmong" => (effect, "instruction"),
            Some((effect, "condition")) if field == "what" => match effect.rsplit_once('/') {
                Some((effect, "duration")) => (effect, "permission"),
                _ => (consumer, field),
            },
            _ => (consumer, field),
        };
        // CR 608.2c, 611.2c: a tap status change of the set an earlier
        // pump or control change selected ("Creatures you control get
        // +1/+1 until end of turn. Untap them."; "Gain control of all
        // artifacts your opponents control until end of turn. Untap
        // them."): the set the effect captured.
        if result.role == StepResultRole::Group {
            return field == "what"
                && matches!(self.object(path), Some(ast::ObjectRef::That(t)) if t.plural.is_some())
                && ((matches!(self.effect(consumer), Some(ast::Effect::GainAbilities(_)))
                    && result.step.strip_suffix("/forEach").is_some_and(|step| {
                        matches!(self.effect(step), Some(ast::Effect::Draw(_)))
                            && ordered(step, consumer)
                    }))
                    || (matches!(self.effect(consumer), Some(ast::Effect::MoveZone(_)))
                        && result
                            .step
                            .strip_suffix("/adjustments/0/amount/of")
                            .is_some_and(|step| {
                                matches!(self.effect(step), Some(ast::Effect::RollDice(_)))
                                    && consumer
                                        .strip_prefix(step)
                                        .is_some_and(|rest| rest.starts_with("/table/rows/"))
                            })));
        }
        if result.role == StepResultRole::Selection {
            // The selection is the producer's own operand, under its step.
            let Some((producer, operand)) = result.step.rsplit_once('/') else {
                return false;
            };
            let captured = matches!(
                (self.effect(consumer), field, self.effect(producer)),
                (
                    Some(ast::Effect::Variant105(_)),
                    "what",
                    Some(ast::Effect::Pump(_) | ast::Effect::GainControl(_))
                )
            );
            // CR 608.2c: the set a step acted on without moving it, read
            // from one snapshot (`rules::verbs::card_result::acted_selection`).
            let acted = matches!(
                (self.effect(producer), operand),
                (Some(ast::Effect::PutCounters(_)), "on")
                    | (Some(ast::Effect::Variant105(_)), "what")
            ) && matches!(
                (self.effect(consumer), field),
                (
                    Some(
                        ast::Effect::Variant105(_)
                            | ast::Effect::GainAbilities(_)
                            | ast::Effect::Pump(_)
                    ),
                    "what"
                ) | (Some(ast::Effect::PutCounters(_)), "on")
            );
            return (captured || acted)
                && self.object(path).and_then(recorded_mention) == Some(true)
                && ordered(producer, consumer);
        }
        if result.role != StepResultRole::Objects
            || !matches!(
                (self.effect(consumer), field),
                (Some(ast::Effect::MoveZone(_)), "what")
                    | (Some(ast::Effect::PutCounters(_)), "on")
                    | (
                        Some(
                            ast::Effect::GainAbilities(_)
                                | ast::Effect::Variant105(_)
                                | ast::Effect::ModifyCharacteristics(_)
                        ),
                        "what"
                    )
                    | (Some(ast::Effect::GrantPlayPermission(_)), "permission")
                    | (Some(ast::Effect::PlayCard(_)), "instruction")
            )
        {
            return false;
        }
        let mention: fn(&ast::ObjectRef) -> Option<bool> = match self.effect(&result.step) {
            Some(ast::Effect::Exile(_)) => {
                |object| movement_mention(object, kir::ResultZone::Exile)
            }
            Some(ast::Effect::MoveZone(producer)) if producer.to.zone == ast::Zone::Battlefield => {
                |object| {
                    movement_mention(object, kir::ResultZone::Battlefield)
                        .or_else(|| land_mention(object))
                }
            }
            Some(ast::Effect::CreateToken(_)) => recorded_mention,
            _ => return false,
        };
        ordered(&result.step, consumer) && self.object(path).and_then(mention).is_some()
    }
}

/// The producer comes before the consumer in the same effect list.
fn ordered(producer: &str, consumer: &str) -> bool {
    let (Some((producer_scope, sentence, step)), Some((consumer_scope, next_sentence, next_step))) =
        (position(producer), position(consumer))
    else {
        return false;
    };
    producer_scope == consumer_scope && (sentence, step) < (next_sentence, next_step)
}

fn position(path: &str) -> Option<(&str, usize, usize)> {
    let (sentence_path, step) = path.rsplit_once("/steps/")?;
    let (effects_path, sentence) = sentence_path.rsplit_once('/')?;
    Some((effects_path, sentence.parse().ok()?, step.parse().ok()?))
}

pub(super) fn verify(
    block: &BlockResolution,
    ability: &ast::Ability,
    targets: &[TargetSpec],
    reflexive: Option<&[TargetSpec]>,
) -> Result<(), Failure> {
    if block.refs.is_empty() {
        return Ok(());
    }
    let paths = Paths::new(ability);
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
                | ResolvedRef::Source(_)
                | ResolvedRef::AttachedTo(_) => {}
                // CR 122.1, 603.2c: the counter operand reads the
                // accounted group of permanents without announcing targets.
                ResolvedRef::EventMembers(_) => {}
                // CR 601.2c: an earlier paragraph of the spell announced
                // it; the step lowers it from that announced slot.
                ResolvedRef::SpellTarget(_) => {}
                // CR 608.2c/h: affected and counted groups read no target.
                ResolvedRef::LinkedResult(link)
                    if link.role == StepResultRole::Group
                        && matches!(paths.object(path), Some(ast::ObjectRef::That(t)) if t.plural.is_some())
                        && matches!(path.rsplit_once('/'), Some((step,"on")) if matches!(paths.effect(step),Some(ast::Effect::PutCounters(_)))
                        ) => {}
                ResolvedRef::LinkedResult(link)
                    if link.role == StepResultRole::Group
                        && path.strip_suffix("/what").is_some_and(|step| {
                            matches!(paths.effect(step), Some(ast::Effect::GainAbilities(_)))
                        }) => {}
                // A proved local object result supplies the operand.
                ResolvedRef::StepResult(result) if paths.step_result(path, result) => {}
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
        let targets = match (reflexive, reference.scope.as_deref()) {
            (Some(nested), Some("/effects/1/steps/0"))
                if path.starts_with("/effects/1/steps/0/effects/") =>
            {
                nested
            }
            _ => targets,
        };
        // CR 115.3: a relative target qualifier is bound through the
        // excluding slot's announcement rule.
        if let Some(subject) = path.strip_suffix("/filter/other")
            && u32::try_from(target.slot).is_ok_and(|prior| {
                paths
                    .announced(subject, targets)
                    .is_some_and(|slot| slot.announcement.distinct_from.contains(&prior))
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
            || path.strip_suffix("/to/owner").is_some_and(|step| {
                matches!(paths.effect(step), Some(ast::Effect::MoveZone(movement))
                    if movement.to.zone == ast::Zone::Library
                        && matches!(movement.to.owner.as_deref(), Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::ThatPlayer)))
            })
            || path
                .strip_suffix("/control")
                .and_then(|at| paths.filter(at))
                .is_some_and(|f| f.control == Some(ast::ObjectFilterControl::ThatPlayer));
        let (mode, _) = mode_split(path);
        let modal_anaphor = !mode.is_empty() && paths.target_anaphor(path);
        let player_owner = named_player || (modal_anaphor && paths.their_zone(path));
        // CR 608.2c: an "all other" set excludes the occurrence the
        // account resolved its "other" to.
        let set_other = path.strip_suffix("/filter/other").is_some_and(|set| {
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
                || set_other)
                .then_some(())?;
            block.refs.iter().find_map(|entry| match entry {
                RefEntry::Ref(occurrence)
                    if occurrence.scope == reference.scope
                        && mode_split(&occurrence.path).0 == mode
                        && *occurrence.r#ref == *reference.r#ref =>
                {
                    let selection = paths.selection_id(&occurrence.path)?;
                    targets.iter().find(|t| {
                        t.selection_id == selection && (!player_owner || t.domain.is_player())
                    })
                }
                _ => None,
            })
        };
        let announced = if named_player || modal_anaphor || set_other {
            occurrence()
        } else {
            paths.announced(path, targets).or_else(occurrence)
        };
        if announced.is_none_or(|slot| i64::from(slot.slot) != target.slot) {
            return Err(unsupported(
                "resolution",
                format!("target reference {path} disagrees with the announced slots"),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn ability(id: &str, kind: &str) -> ast::Ability {
        let p = format!(
            "{}/../../tests/fixtures/cards/{id}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let row: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        let a = row["faces"][0]["result"]["abilities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["kind"] == kind)
            .unwrap();
        ast::decode_ability_value(a.clone()).unwrap()
    }

    fn blk(path: &str, scope: Option<&str>) -> BlockResolution {
        let mut e = json!({"path":path,"ref":{"ref":"target","slot":0}});
        if let Some(s) = scope {
            e["scope"] = json!(s);
        }
        serde_json::from_value(
            json!({"refs":[e],"steps":[],"spans":{"certificate":{"bytes":0,"segments":[]}}}),
        )
        .unwrap()
    }

    fn slot(sel: &str, domain: TargetDomain) -> TargetSpec {
        TargetSpec {
            slot: 0,
            selection_id: sel.into(),
            chooser: Chooser::Controller,
            stage: EvaluationStage::Announcement,
            domain,
            announcement: Default::default(),
            filter: None,
        }
    }

    #[test]
    fn child_target_scopes_and_zone_owner_follow() {
        let outer = ability("4457ed35-7c10-48c8-9776-456485fdf070", "spell");
        let child = ability("1817acd5-5ed0-47b8-8e56-4715a488867e", "triggered");
        let ot = [slot("line:0:6", TargetDomain::AnyDamageTarget)];
        let ct = [slot("line:1:21", TargetDomain::AnyDamageTarget)];
        assert!(verify(&blk("/effects/0/steps/0/to", None), &outer, &ot, None).is_ok());
        let (sc, p) = (
            "/effects/1/steps/0",
            "/effects/1/steps/0/effects/0/steps/0/to",
        );
        assert!(verify(&blk(p, Some(sc)), &child, &ot, Some(&ct)).is_ok());
        assert!(verify(&blk(p, None), &child, &ot, Some(&ct)).is_err());
        assert!(verify(&blk(p, Some(sc)), &child, &ot, Some(&ot)).is_err());

        let spell = ability("281ea9b6-055a-4274-90b3-c74311a6f863", "spell");
        let sp = [slot("line:0:0", TargetDomain::AnyPlayer)];
        let owner = "/effects/0/bindings/0/value/of/zone/owner";
        let with_who = |path| {
            let mut b = blk(path, None);
            b.refs.extend(blk("/effects/0/steps/0/who", None).refs);
            b
        };
        assert!(verify(&with_who(owner), &spell, &sp, None).is_ok());
        let z = "/effects/0/bindings/0/value/of/zone";
        assert!(verify(&with_who(z), &spell, &sp, None).is_err());
        assert!(verify(&blk(owner, None), &spell, &sp, None).is_err());
    }
}
