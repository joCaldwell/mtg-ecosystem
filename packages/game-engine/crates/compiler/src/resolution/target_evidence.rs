//! CR 601.2c, 608.2b–c, 700.2c: a target slot is an announced occurrence,
//! including targets scoped to a modal choice or the reflexive ability.
use super::vocabulary::{ResolvedRefStepResult, StepResultRole};
use super::*;
use crate::rules::card_result::{movement_mention, recorded_mention};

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
    /// checked move, using the same announced reference as its event.
    pub(crate) fn installed_move_subject(&self, path: &str) -> Option<String> {
        let step = path.strip_suffix("/replacement/replace/effects/0/steps/0/what")?;
        let ast::Effect::CreateReplacement(replacement) = self.effect(step)? else {
            return None;
        };
        matches!(
            crate::rules::move_exile(replacement),
            Ok(crate::rules::MoveExile::BattlefieldTarget(_))
        )
        .then(|| format!("{step}/replacement/event/what"))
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
        if result.role == StepResultRole::Selection {
            // The selection is the producer's own operand, under its step.
            let Some((producer, _)) = result.step.rsplit_once('/') else {
                return false;
            };
            return matches!(
                (self.effect(consumer), field, self.effect(producer)),
                (
                    Some(ast::Effect::Variant105(_)),
                    "what",
                    Some(ast::Effect::Pump(_) | ast::Effect::GainControl(_))
                )
            ) && self.object(path).and_then(recorded_mention) == Some(true)
                && ordered(producer, consumer);
        }
        if result.role != StepResultRole::Objects
            || !matches!(
                (self.effect(consumer), field),
                (Some(ast::Effect::MoveZone(_)), "what")
                    | (Some(ast::Effect::PutCounters(_)), "on")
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
                |object| movement_mention(object, kir::ResultZone::Battlefield)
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
        if let Some(subject) = paths.installed_move_subject(path)
            && block.refs.iter().any(|entry| {
                matches!(entry, RefEntry::Ref(event)
                if event.path == subject && event.scope == reference.scope
                    && event.r#ref == reference.r#ref)
            })
        {
            // The event's own row is checked independently against its slot.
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
        let count_owner = paths.count_owner(path);
        let (mode, _) = mode_split(path);
        let modal_anaphor = !mode.is_empty() && paths.target_anaphor(path);
        let player_owner = count_owner || (modal_anaphor && paths.their_zone(path));
        let occurrence = || {
            (paths.indirect_object(path) || count_owner || modal_anaphor).then_some(())?;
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
        let announced = if count_owner || modal_anaphor {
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

    fn ability(raw: &str, kind: &str) -> ast::Ability {
        let row: Value = serde_json::from_str(raw).unwrap();
        let printed = row["faces"][0]["result"]["abilities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|ability| ability["kind"] == kind)
            .unwrap();
        ast::Ability::deserialize(printed).unwrap()
    }

    fn block(path: &str, scope: Option<&str>) -> BlockResolution {
        let mut entry = json!({"path":path,"ref":{"ref":"target","slot":0}});
        if let Some(scope) = scope {
            entry["scope"] = json!(scope);
        }
        serde_json::from_value(json!({
            "refs":[entry],"steps":[],"spans":{"certificate":{"bytes":0,"segments":[]}}
        }))
        .unwrap()
    }

    #[test]
    fn a_child_target_cannot_borrow_the_enclosing_slot() {
        let outer = ability(
            include_str!(
                "../../../../tests/fixtures/cards/4457ed35-7c10-48c8-9776-456485fdf070.json"
            ),
            "spell",
        );
        let child = ability(
            include_str!(
                "../../../../tests/fixtures/cards/1817acd5-5ed0-47b8-8e56-4715a488867e.json"
            ),
            "triggered",
        );
        let slot = |selection: &str| TargetSpec {
            slot: 0,
            selection_id: selection.to_owned(),
            chooser: Chooser::Controller,
            stage: EvaluationStage::Announcement,
            domain: TargetDomain::AnyDamageTarget,
            announcement: Default::default(),
            filter: None,
        };
        let outer_target = [slot("line:0:6")];
        let child_target = [slot("line:1:21")];
        assert!(
            verify(
                &block("/effects/0/steps/0/to", None),
                &outer,
                &outer_target,
                None
            )
            .is_ok()
        );
        let scope = "/effects/1/steps/0";
        let path = "/effects/1/steps/0/effects/0/steps/0/to";
        assert!(
            verify(
                &block(path, Some(scope)),
                &child,
                &outer_target,
                Some(&child_target)
            )
            .is_ok()
        );
        assert!(
            verify(
                &block(path, None),
                &child,
                &outer_target,
                Some(&child_target)
            )
            .is_err()
        );
        assert!(
            verify(
                &block(path, Some(scope)),
                &child,
                &outer_target,
                Some(&outer_target)
            )
            .is_err()
        );
    }

    #[test]
    fn a_zone_owner_can_follow_the_announced_player() {
        let spell = ability(
            include_str!(
                "../../../../tests/fixtures/cards/281ea9b6-055a-4274-90b3-c74311a6f863.json"
            ),
            "spell",
        );
        let slot = TargetSpec {
            slot: 0,
            selection_id: "line:0:0".to_owned(),
            chooser: Chooser::Controller,
            stage: EvaluationStage::Announcement,
            domain: TargetDomain::AnyPlayer,
            announcement: Default::default(),
            filter: None,
        };
        let owner = "/effects/0/bindings/0/value/of/zone/owner";
        let non_operand = "/effects/0/bindings/0/value/of/zone";
        let along_with_target = |path| {
            let mut account = block(path, None);
            account
                .refs
                .extend(block("/effects/0/steps/0/who", None).refs);
            account
        };
        assert!(
            verify(
                &along_with_target(owner),
                &spell,
                std::slice::from_ref(&slot),
                None
            )
            .is_ok()
        );
        assert!(
            verify(
                &along_with_target(non_operand),
                &spell,
                std::slice::from_ref(&slot),
                None
            )
            .is_err()
        );
        assert!(
            verify(
                &block(owner, None),
                &spell,
                std::slice::from_ref(&slot),
                None
            )
            .is_err()
        );
    }

    #[test]
    fn a_modal_zone_owner_needs_the_printed_player_of_its_own_mode() {
        let spell = ability(
            include_str!(
                "../../../../tests/fixtures/cards/350f5c0a-563f-41c5-8f7b-10f409bb4d3b.json"
            ),
            "spell",
        );
        let slots = [
            TargetSpec::new(0, "line:1:1", mtg_contracts::TargetDomain::AnyPlayer),
            TargetSpec::new(
                1,
                "line:2:2",
                mtg_contracts::TargetDomain::BattlefieldPermanent,
            ),
            TargetSpec::new(2, "line:3:1", mtg_contracts::TargetDomain::AnyPlayer),
        ];
        let life = "/effects/0/steps/0/options/0/effects/0/steps/0/who";
        let shuffler = "/effects/0/steps/0/options/2/effects/0/steps/0/who";
        let owner = "/effects/0/steps/0/options/2/effects/0/steps/0/library/owner";
        let account = |owner_slot, include_shuffler| {
            let mut refs = vec![
                json!({"path": life, "ref": {"ref":"target", "slot": 0}}),
                json!({"path": owner, "ref": {"ref":"target", "slot": owner_slot}}),
            ];
            if include_shuffler {
                refs.push(json!({"path": shuffler, "ref": {"ref":"target", "slot": 2}}));
            }
            serde_json::from_value(json!({
                "refs":refs,"steps":[],"spans":{"certificate":{"bytes":0,"segments":[]}}
            }))
            .unwrap()
        };
        assert!(verify(&account(2, true), &spell, &slots, None).is_ok());
        assert!(verify(&account(0, true), &spell, &slots, None).is_err());
        assert!(verify(&account(2, false), &spell, &slots, None).is_err());
        assert!(verify(&account(0, false), &spell, &slots[..1], None).is_err());
    }

    #[test]
    fn a_movement_result_requires_an_earlier_step_in_the_same_sequence() {
        let mut spell = ability(
            include_str!(
                "../../../../tests/fixtures/cards/19ea326f-45ff-4bc0-a957-7d3f22dd8c6f.json"
            ),
            "spell",
        );
        let mut result = ResolvedRefStepResult {
            step: "/effects/0/steps/0".to_owned(),
            role: StepResultRole::Objects,
        };
        assert!(Paths::new(&spell).step_result("/effects/0/steps/1/what", &result));
        let ast::Ability::Spell(block) = &mut spell else {
            panic!("frozen spell")
        };
        block.effects[0].steps.swap(0, 1);
        result.step = "/effects/0/steps/1".to_owned();
        assert!(!Paths::new(&spell).step_result("/effects/0/steps/0/what", &result));
    }
}
