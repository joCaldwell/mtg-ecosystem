//! CR 608.2c: stages 1–3 of object anaphor resolution (scope, agreement, and referent mapping).

use super::position::{acts_on, instruction, mode_step, next_sentence, order, sentence_of};
use super::{
    Anaphor, Named, Referent, Tier, library_cards, picks_again, pool, recipient_as_source,
    until_count, within,
};
use crate::ast;
use crate::compose::block_account::steps;
use crate::compose::block_account::{
    EventObjectRole, Past, Proof, RefEntry, ResolvedRef, ResolvedRefAttachedTo,
    ResolvedRefTogether, Walker, after, bound_var, direct, entry_path, event_members, event_object,
    in_scope, instruction_scope, mode_split, no, operand, previous_step, printed_number, source,
    target_ref,
};
use crate::operands::{Printed, Thing};
use crate::resolution::printed_events;

impl Walker<'_> {
    /// CR 700.2, 706.3a: whether `at` stands in a mode or a die result that
    /// `path` is not in. The alternatives of a choice made on resolution are
    /// one sentence (CR 608.2d), so what one of them only `names` is named
    /// for the others and for what follows ("tap or untap target creature").
    pub(in super::super) fn untaken(&self, at: &str, path: &str, names: bool) -> bool {
        let (mut option, _) = instruction_scope(at);
        while names
            && let Some((step, _)) = option.rsplit_once("/options/")
            && matches!(self.paths.effect(step), Some(ast::Effect::Choice(_)))
        {
            option = instruction_scope(step).0;
        }
        !option.is_empty() && !within(option, instruction_scope(path).0)
    }

    /// Stage 1: whether `at`'s mention is visible from the anaphor.
    pub(super) fn visible(&self, anaphor: &Anaphor<'_>, named: &Named, at: &str) -> Proof<bool> {
        let path = anaphor.path;
        // An object's own description ("from among them") cannot name
        // the object it describes.
        if path
            .strip_prefix(at)
            .is_some_and(|rest| rest.starts_with('/'))
        {
            return Ok(false);
        }
        // CR 700.2, 706.3a: only the chosen mode or row supplies objects.
        if self.untaken(
            at,
            path,
            !matches!(named, Named::Selection | Named::Produced { .. }),
        ) {
            return Ok(false);
        }
        // CR 614.15: nor does the half that is not performed make anything
        // ("instead create two tokens that are copies of it").
        if matches!(named, Named::Produced { .. })
            && self.other_half(at, path)
            && !(self.paths.effect(at)).is_some_and(|effect| steps::effect(effect).finds)
        {
            return Ok(false);
        }
        // CR 608.2c: a leading condition is read before the instructions of
        // its sentence print the source ("If it has three or more counters on
        // it, sacrifice this Aura").
        if matches!(named, Named::Source)
            && within(&format!("{}/condition", sentence_of(path)), path)
            && mode_step(at).is_some_and(|step| sentence_of(step) == sentence_of(path))
            && self
                .paths
                .sentence(&sentence_of(path))
                .is_some_and(|sentence| {
                    sentence.condition_position.is_none()
                        && sentence.condition_kind != Some(ast::SentenceConditionKind::Unless)
                })
        {
            return Ok(false);
        }
        if matches!(named, Named::Selection) {
            // CR 608.2c: an instruction printed after the anaphor ("if that
            // creature was green, its controller discards a card") has not
            // selected anything yet.
            if mode_step(at) != mode_step(path) && order(path) < order(at) {
                return Ok(false);
            }
            // CR 603.4, 608.2c: a condition's objects are what it checks,
            // not objects its instructions act on.
            if at.contains("/condition/") || at.starts_with("/trigger/condition") {
                return Ok(false);
            }
            // CR 701.21a: the player an instruction names chooses what it
            // selects, so does not refer to it.
            if let Some(step) = instruction(path)
                && instruction(at) == Some(step)
                && ["who", "chosenBy"]
                    .iter()
                    .any(|f| path.starts_with(&format!("{step}/{f}/")))
            {
                return Ok(false);
            }
        }
        // CR 509.1a, 701.3a: the two sides of "attach ... to it" and of
        // "[a creature] blocks it" cannot name each other. Resolve the
        // host or the attacker from the preceding discourse.
        let one_side = |step: &str| match self.paths.effect(step) {
            Some(ast::Effect::Attach(_)) => path.strip_prefix(step) == Some("/to"),
            _ => {
                ["/rule/attackers", "/entry/attachedTo"]
                    .contains(&&path[step.len().min(path.len())..])
                    && path.starts_with(step)
            }
        };
        if anaphor.it && at.strip_suffix("/what").is_some_and(one_side) {
            return Ok(false);
        }
        if matches!(named, Named::Target(_) | Named::Selection) && recipient_as_source(anaphor, at)
        {
            return Ok(false);
        }
        // CR 400.2, 608.2h: an object a move hid is not an object a later
        // instruction can act on, and its last known information is not a
        // card's (CR 109.2).
        let (_, path_local) = mode_split(path);
        if let Named::Target(slot) = named
            && (direct(path_local) || self.tests_as(path, ast::ObjectFilterCls::Card))
            && self
                .hidden
                .iter()
                .any(|(hidden, by)| *hidden == target_ref(*slot) && after(by, path))
        {
            return Ok(false);
        }
        // CR 608.2c: under "if you don't put the card [there]", the card is
        // still the one the earlier instruction named, not one it moved.
        if matches!(named, Named::Produced { .. }) && self.undone(at, path) {
            return Ok(false);
        }
        // CR 112.1: a card just drawn is no spell.
        if matches!(self.paths.effect(at), Some(ast::Effect::Draw(_)))
            && self.tests_as(path, ast::ObjectFilterCls::Spell)
        {
            return Ok(false);
        }
        // CR 608.2c: an instruction's objects exist only for the
        // instructions after it, not its own sentence's definitions.
        if matches!(named, Named::Produced { .. }) && !after(at, path) {
            return Ok(false);
        }
        if matches!(named, Named::Produced { .. } | Named::Selection)
            && self.gone_from_play(at.strip_suffix("/what").unwrap_or(at), path)
        {
            return Ok(false);
        }
        // CR 608.2c: objects an instruction inside a step introduces exist
        // only for the instructions after it, not for its own instruction.
        if self.introduced.iter().any(|introduced| introduced == at) {
            let later = instruction(at)
                .zip(instruction(path))
                .is_some_and(|(made, reads)| {
                    !within(made, reads) && !within(reads, made) && after(made, reads)
                });
            if !later {
                return Ok(false);
            }
        }
        // CR 608.2c, 608.2d: after "you choose a card from it", the chosen
        // cards are what a later anaphor names; the cards chosen among
        // stay where they were and are no antecedent.
        if matches!(named, Named::Produced { .. })
            && self
                .chosen
                .iter()
                .any(|(pool, choice)| pool == at && after(choice, path))
        {
            return Ok(false);
        }
        // CR 608.2c: once one object is selected from among an
        // instruction's objects, "it" names the selected object; any other
        // pronoun could mean either.
        if matches!(named, Named::Produced { .. } | Named::Selection)
            && self.refined.iter().any(|r| r == at)
        {
            return self.visible_refined(anaphor, at);
        }
        if picks_again(anaphor)
            && matches!(named, Named::Produced { .. } | Named::Selection)
            && self
                .refined
                .iter()
                .filter(|pool| self.library_pool(pool))
                .any(|pool| self.picks(pool).iter().any(|pick| within(at, pick)))
        {
            return Ok(false);
        }
        Ok(true)
    }

    /// Visibility of a refined pool or selection after a pick from among it.
    fn visible_refined(&self, anaphor: &Anaphor<'_>, at: &str) -> Proof<bool> {
        let path = anaphor.path;
        // CR 701.20a: "reveal cards until you reveal a creature card.
        // Put that card ...": one card named after a reveal "until" is
        // the card found, and "those cards" after "until you reveal a
        // card" are all the cards revealed. "All other cards" excludes
        // the found one, not them.
        let until = until_count(self.paths.effect(at));
        if anaphor.it || (anaphor.one && until.is_some()) {
            return Ok(false);
        }
        if until.is_some() && !path.ends_with("/other") {
            return Ok(until == Some(true) || self.all_revealed(anaphor));
        }
        // CR 608.2c: "that card" after one card of several was picked
        // is the pick; it cannot be the several.
        if anaphor.one
            && anaphor.described
            && self.produced_number(at) == Some(false)
            && matches!(self.picks(at).as_slice(), [pick]
                if self.one_object(pick) && after(pick, path))
        {
            return Ok(false);
        }
        // CR 608.2c, 701.20a: "reveal up to two creature cards from
        // among them and put them into your hand": those just revealed.
        if !pool(anaphor)
            && let Some(before) = path.strip_suffix("/what").and_then(previous_step)
            && matches!(self.paths.effect(&before), Some(ast::Effect::Reveal(_)))
            && (self.picks(at).iter()).any(|pick| pick.strip_suffix("/what") == Some(&before))
        {
            return Ok(false);
        }
        // CR 608.2c-d: a later pick is drawn from the same cards.
        if picks_again(anaphor) && self.library_pool(at) {
            return Ok(true);
        }
        // One thing is the pick, never the many it came from. Several are
        // those last picked, if they were several, or else all of them.
        let picked = (self.picks(at).into_iter())
            .filter(|pick| after(pick, path) && in_scope(pick, path))
            .any(|pick| !self.one_object(pick));
        Ok(!anaphor.one && !picked)
    }

    /// CR 701.20a: after a reveal "until you reveal four land cards", "those
    /// cards" are every card revealed; "those land cards", and "those cards"
    /// beside "the rest", are the four.
    fn all_revealed(&self, anaphor: &Anaphor<'_>) -> bool {
        let sentence = sentence_of(anaphor.path);
        anaphor.types.is_empty()
            && !(self.paths.nodes()).any(|(at, node)| {
                matches!(node, ast::AbilityNode::Object(ast::ObjectRef::Rest(_)))
                    && within(&sentence, at)
            })
    }

    /// Whether the object at `path` is the spell of "mana spent to cast it",
    /// or of "its mana value" compared with that.
    pub(super) fn mana_spent_on(&self, path: &str) -> bool {
        use ast::AbilityNode::{Amount, Condition};
        let spent = |at: &str| {
            self.tree.nodes(at).any(|node| {
                matches!(
                    node,
                    Condition(ast::Condition::ManaSpentToCast(_))
                        | Amount(ast::Amount::ManaSpent(_))
                )
            })
        };
        path.strip_suffix("/what").is_some_and(spent)
            || (path.strip_suffix("/comparison/value/of"))
                .is_some_and(|compared| spent(&format!("{compared}/value")))
            || (path.strip_suffix("/a/of")).is_some_and(|less| spent(&format!("{less}/b")))
    }

    /// Stage 2: whether the mention agrees with the anaphor's noun.
    pub(super) fn agrees(
        &self,
        anaphor: &Anaphor<'_>,
        named: &Named,
        at: &str,
        trigger: Option<&ast::Trigger>,
    ) -> bool {
        if anaphor.it && self.personal(anaphor.path) && !self.is_the_card(named, at) {
            return false;
        }
        // A cast's bare spell filter is available to a noun restating
        // its class. It has no standalone object pronoun in the trigger.
        let spell = matches!(named, Named::TriggerRole { role, .. }
            if self.paths.happened_to(at, *role, printed_events::of_spell));
        if spell && self.paths.object(at).is_none() {
            // CR 601.2h: only a spell has mana spent to cast it.
            let cast_with_mana = anaphor.it && self.mana_spent_on(anaphor.path);
            return cast_with_mana
                || anaphor.cls.is_some() && anaphor.cls == self.paths.filter_class(at);
        }
        // CR 201.5: nor is an event's object that the trigger prints as
        // "this <type>" or by the source's name.
        if matches!(
            named,
            Named::TriggerRole { .. } | Named::UnprovedTriggerObject
        ) && !anaphor.it
            && anaphor.described
            && self.prints_source(at)
        {
            return false;
        }
        // CR 509.3, 608.2c: in "it deals ... to that creature", the
        // demonstrative names the other combatant. The subject cannot
        // also be that combatant ("itself" would say so).
        if anaphor.it
            && matches!(
                named,
                Named::TriggerRole {
                    role: EventObjectRole::Other,
                    ..
                }
            )
            && self.paths.event_of(at).is_some_and(printed_events::meets)
            && let Some(step) = anaphor.path.strip_suffix("/source")
            && matches!(self.paths.effect(step), Some(ast::Effect::Damage(_)))
            && self.restates(&format!("{step}/to/ref"), at) == Some(true)
        {
            return false;
        }
        // CR 115.4: "any target" may be a player, so only a noun names it.
        if matches!(named, Named::Target(_))
            && matches!(self.paths.object(at), Some(ast::ObjectRef::AnyTarget(_)))
                | self.paths.object(at).is_none()
            && (anaphor.it
                || !anaphor.one && self.one_object(at)
                || anaphor.cls == Some(ast::ObjectFilterCls::Card))
        {
            return false;
        }
        // CR 115.4: "that permanent or player" is nothing an instruction acted
        // on, which was one or the other.
        if matches!(named, Named::Produced { .. } | Named::Selection)
            && matches!(self.paths.object(anaphor.path), Some(ast::ObjectRef::That(that))
                if that.filter.or_player.is_some())
        {
            return false;
        }
        let types = anaphor.types;
        if anaphor.cls == Some(ast::ObjectFilterCls::Card) && !self.agrees_card(named, at, trigger)
        {
            return false;
        }
        // CR 112.1: "that spell" is an object on the stack: not a card an
        // instruction moved or looked at, a permanent, or an object whose
        // description names another class.
        if anaphor.cls == Some(ast::ObjectFilterCls::Spell) {
            let stack = match named {
                Named::Source => self.kind == "spell",
                Named::TriggerRole { .. } => spell,
                Named::Target(slot) if self.permanent_targets.contains(slot) => false,
                Named::Target(_) | Named::Selection | Named::UnprovedTriggerObject => self
                    .paths
                    .filter(&format!("{at}/filter"))
                    .is_none_or(|filter| match filter.cls {
                        Some(cls) => cls == ast::ObjectFilterCls::Spell,
                        // CR 109.2: "a creature you control" is a permanent.
                        None => matches!(named, Named::Target(_)),
                    }),
                Named::Produced { .. } | Named::Attached | Named::Player(_) | Named::Paid(_) => {
                    false
                }
            };
            if !stack {
                return false;
            }
        }
        // CR 112.1, 304.1: an instant or sorcery spell is one object of its
        // own types, not "them" or "that creature".
        if matches!(named, Named::Source)
            && (self.kind == "spell" || !self.permanent)
            && (!anaphor.one
                || (!types.is_empty()
                    && !types
                        .iter()
                        .any(|t| matches!(t.as_str(), "instant" | "sorcery"))))
        {
            return false;
        }
        // CR 608.2c: "that creature" does not name cards an instruction
        // described as lacking its types ("all noncreature cards revealed
        // this way"), nor cards it milled, drew or looked at, whose types
        // the text does not fix.
        if !types.is_empty() && matches!(named, Named::Produced { .. }) {
            // CR 111.10, 303.7: a Role is an Aura enchantment. Its
            // creature host is a separate mention in the same action.
            if matches!(self.paths.effect(at), Some(ast::Effect::CreateRole(_)))
                && types.iter().any(|kind| kind != "enchantment")
            {
                return false;
            }
            match self.paths.filter(&format!("{at}/what/filter")) {
                Some(described) => {
                    let lacks = described
                        .non_types
                        .as_deref()
                        .is_some_and(|non| types.iter().any(|t| non.contains(t)));
                    let other = described
                        .types
                        .as_deref()
                        .is_some_and(|d| !types.iter().all(|t| d.contains(t)));
                    if lacks || other {
                        return false;
                    }
                }
                None if matches!(
                    self.paths.effect(at),
                    Some(
                        ast::Effect::Mill(_)
                            | ast::Effect::Draw(_)
                            | ast::Effect::LookAt(_)
                            | ast::Effect::Reveal(_)
                            | ast::Effect::ScanLibrary(_)
                    )
                ) =>
                {
                    return false;
                }
                None => {}
            }
        }
        // CR 608.2c: "it" is not the cards an instruction drew or milled,
        // nor "those cards" the one object it moved.
        if matches!(named, Named::Produced { .. })
            && self
                .produced_number(at)
                .is_some_and(|one| one != anaphor.one)
        {
            return false;
        }
        // CR 509.3e: "it" is not the several creatures on the other side of
        // a block.
        if matches!(named, Named::UnprovedTriggerObject)
            && anaphor.one
            && match trigger {
                Some(ast::Trigger::Blocks(block)) => {
                    block.blocking_grouping.is_some() && at.ends_with("/blocking")
                }
                Some(ast::Trigger::BecomesBlocked(block)) => {
                    block.by_grouping.is_some() && at.ends_with("/by")
                }
                _ => false,
            }
        {
            return false;
        }
        // CR 603.2: an object the trigger condition names besides its
        // subject ("attacks you or a planeswalker you control") is not
        // "that creature" when its description lacks the noun's types.
        if matches!(named, Named::UnprovedTriggerObject)
            && !types.is_empty()
            && self
                .paths
                .filter(&format!("{at}/filter"))
                .and_then(|filter| filter.types.as_deref())
                .is_some_and(|described| !types.iter().all(|t| described.contains(t)))
        {
            return false;
        }
        // CR 201.5: an object's text calls it "this <type>" or by name, so
        // "that <noun>" names another object, even beside a mention of the
        // source ("That creature deals damage equal to its power to this
        // creature").
        if matches!(named, Named::Source) && !anaphor.it && anaphor.described {
            return false;
        }
        true
    }

    /// CR 109.2, 400.7: "that card" names a card, not a targeted
    /// permanent, which is a new object once it leaves the battlefield;
    /// nor the permanent a battlefield event's object is.
    fn agrees_card(&self, named: &Named, at: &str, trigger: Option<&ast::Trigger>) -> bool {
        if matches!(named, Named::Target(slot) if self.permanent_targets.contains(slot)) {
            return false;
        }
        // CR 109.2, 301.5, 303.4: nor is what an Aura or Equipment is
        // attached to, or a permanent an instruction left in place.
        if !within("/trigger", at)
            && matches!(self.paths.object(at), Some(ast::ObjectRef::Variant28(_)))
            || matches!(named, Named::Selection) && self.permanent_in_place(at)
        {
            return false;
        }
        // CR 111.1: a token is not a card.
        if matches!(named, Named::Produced { .. })
            && matches!(
                self.paths.effect(at),
                Some(ast::Effect::CreateToken(_) | ast::Effect::CreateRole(_))
            )
        {
            return false;
        }
        if matches!(named, Named::TriggerRole { .. })
            && matches!(
                trigger,
                Some(
                    ast::Trigger::Enters(_)
                        | ast::Trigger::Attacks(_)
                        | ast::Trigger::PlayerAttacks(_)
                        | ast::Trigger::Blocks(_)
                        | ast::Trigger::BecomesBlocked(_)
                )
            )
        {
            return false;
        }
        true
    }

    /// CR 603.2c: whether plural words name every object of the grouped event
    /// mentioned at `at`; a type they print must be one the event proves.
    fn proves_event_members(&self, anaphor: &Anaphor<'_>, at: &str) -> bool {
        if anaphor.one || anaphor.types.is_empty() {
            return !anaphor.one;
        }
        let combat = at
            .strip_suffix("/what")
            .and_then(|path| self.paths.trigger(path))
            .is_some_and(|trigger| {
                matches!(trigger, ast::Trigger::DealsDamage(event) if event.combat == Some(true))
                    || matches!(
                        trigger,
                        ast::Trigger::Attacks(_) | ast::Trigger::AttacksAndIsntBlocked(_)
                    )
            })
            || at == "/trigger/with";
        anaphor.types == ["creature"]
            && (combat
                || self
                    .paths
                    .filter(&format!("{at}/filter"))
                    .and_then(|filter| Printed::event().describe(filter, Thing::Permanent).ok())
                    .is_some_and(|pred| pred.only_creatures()))
    }

    /// Whether "that creature", printed in the instruction that acts on the
    /// group at `at`, restates the one an earlier instruction targeted or
    /// chose.
    fn after_target(&self, anaphor: &Anaphor<'_>, at: &str) -> bool {
        let path = anaphor.path;
        !at.ends_with("/each")
            && anaphor.one
            && !anaphor.it
            && instruction(at).is_some()
            && instruction(at) == instruction(path)
            && self.mentions.iter().any(|(named, at)| {
                let named = match named {
                    Named::Produced { moved, .. } => moved.first().map(|(named, _)| named),
                    named => Some(named),
                };
                // What a choice left stands at the choice itself.
                let chosen = matches!(self.paths.effect(at), Some(ast::Effect::ChooseObject(_)))
                    .then(|| format!("{at}/what"));
                (matches!(named, Some(Named::Target(_))) || chosen.is_some())
                    && instruction(at) != instruction(path)
                    && mode_split(at).0 == mode_split(path).0
                    && self.before(at, path) == Some(true)
                    && self.one_object(chosen.as_deref().unwrap_or(at))
                    && self.restates(path, chosen.as_deref().unwrap_or(at)) != Some(false)
            })
    }

    /// Stage 3: the mention's referent and tier. `None` is a mention that
    /// names no object (a player).
    pub(super) fn referent(
        &self,
        anaphor: &Anaphor<'_>,
        named: &Named,
        at: &str,
        grouped: bool,
    ) -> Proof<Option<Referent>> {
        let path = anaphor.path;
        let (at_scope, at_local) = instruction_scope(at);
        let (path_scope, path_local) = instruction_scope(path);
        // "Where X is ..." defines an amount of its own sentence's
        // instructions, which have not acted yet.
        let binding = path_local.split('/').nth(3) == Some("bindings");
        // An instruction has not acted for the instructions it performs
        // ("for each Spirit sacrificed this way, that creature ...").
        let (at_step, path_step) = (instruction(at_local), instruction(path_local));
        let contains = at_step.zip(path_step).is_some_and(|(at, path)| {
            path.strip_prefix(at)
                .is_some_and(|rest| rest.starts_with('/') && !rest.starts_with("/instead/"))
        });
        let looped = (at.strip_suffix("/each")).is_some_and(|step| within(step, path));
        let same_step = looped
            || at_scope == path_scope
                && (at_step == path_step
                    || contains
                    || (binding && sentence_of(at) == sentence_of(path)));
        let cost = at.starts_with("/costs/");
        // CR 608.2c: "The owner of target permanent shuffles it": the
        // target the instruction's player is read from is the one object
        // its own operand can name.
        let possessor = matches!(named, Named::Target(_))
            && mode_step(path).is_some_and(|step| {
                at.strip_prefix(step) == Some("/who/of") && path[step.len()..].starts_with("/what/")
            });
        let acted = possessor || (acts_on(at_local) && !same_step);
        let referent = |named: Result<ResolvedRef, &'static str>, tier| Referent {
            named,
            tier,
            at: at.to_owned(),
            produced_from: None,
            near: sentence_of(at) == sentence_of(path),
        };
        Ok(Some(match named {
            // CR 601.2h, 602.2b: an object a cost names.
            Named::Target(slot) if cost => referent(Ok(target_ref(*slot)), Tier::Cost),
            Named::Paid(paid) => referent(Ok(paid.clone()), Tier::Cost),
            // CR 118.3: permanents that share a number of counters aren't one
            // object the cost names.
            Named::Selection
                if cost && matches!(self.paths.object(at), Some(ast::ObjectRef::Each(_))) =>
            {
                return Ok(None);
            }
            Named::Selection if cost => {
                referent(Ok(ResolvedRef::Past(Past::Picked(at.into()))), Tier::Cost)
            }
            // CR 115.1, 608.2b: a target is fixed as the block is put on the
            // stack, so any of its instructions can name it; one acted on
            // is more prominent than one only named.
            Named::Target(slot) => referent(
                Ok(target_ref(*slot)),
                if acted { Tier::Acted } else { Tier::Named },
            ),
            // CR 608.2c, 614.15: what the replaced half would have chosen or
            // found is what the words mean, and is not there.
            Named::Selection | Named::Produced { .. } if self.other_half(at, path) => {
                referent(Err("ref:evaluated"), Tier::Acted)
            }
            // A selection an instruction evaluates in a description, or
            // its own instruction is still choosing, has members only that
            // instruction can bind.
            // CR 608.2c: "each other creature becomes a copy of that
            // creature": the one targeted before, not each of the group.
            Named::Selection if !acted && self.after_target(anaphor, at) => return Ok(None),
            Named::Selection if !acted && same_step && self.describes(at, path) => {
                referent(Ok(bound_var(at)), Tier::Acted)
            }
            Named::Selection if !acted && !same_step && self.in_number(at) => return Ok(None),
            Named::Selection if !acted => return Err(no("ref:evaluated")),
            Named::Selection => {
                referent(Ok(ResolvedRef::Past(Past::Picked(at.into()))), Tier::Acted)
            }
            Named::TriggerRole { role, alias } => {
                let tier = if *alias {
                    Tier::Fallback
                } else {
                    Tier::Subject
                };
                // CR 603.2c: a grouped mention names multiple objects.
                if grouped {
                    let entry = if self.proves_event_members(anaphor, at) {
                        Ok(event_members(*role))
                    } else {
                        Err("ref:unrepresented")
                    };
                    referent(entry, tier)
                } else {
                    referent(Ok(event_object(*role)), tier)
                }
            }
            Named::UnprovedTriggerObject => referent(Err("ref:unrepresented"), Tier::Subject),
            Named::Source if self.permanent && self.kind != "spell" => {
                self.permanent_source_referent(anaphor, at)
            }
            // CR 201.5: a spell's own name or "this spell".
            Named::Source => referent(Ok(source()), Tier::Fallback),
            Named::Attached => referent(
                Ok(ResolvedRef::AttachedTo(Box::new(ResolvedRefAttachedTo {}))),
                if acted { Tier::Acted } else { Tier::Named },
            ),
            // CR 109.2, 608.2h: "that card" is not the permanent a card
            // became on the battlefield, but the card it was.
            Named::Produced {
                moved,
                onto_battlefield: true,
            } if anaphor.cls == Some(ast::ObjectFilterCls::Card) => match moved.as_slice() {
                [(Named::Target(slot), _)] if !self.permanent_targets.contains(slot) => {
                    referent(Ok(target_ref(*slot)), Tier::Acted)
                }
                _ => return Ok(None),
            },
            // A later instruction acts on the new objects; another
            // reference reads what the instruction named (CR 608.2h).
            Named::Produced {
                moved,
                onto_battlefield: false,
            } if !operand(path_local) && !moved.is_empty() => match moved.as_slice() {
                [(Named::Target(slot), _)] => referent(Ok(target_ref(*slot)), Tier::Acted),
                _ if self.exiled_read(at, path) => {
                    referent(Ok(ResolvedRef::Past(Past::Step(at.into()))), Tier::Acted)
                }
                _ => referent(Ok(ResolvedRef::Past(Past::Step(at.into()))), Tier::Acted),
            },
            Named::Produced {
                onto_battlefield, ..
            } => Referent {
                produced_from: self.acted_on(at).map(|from| (from, !onto_battlefield)),
                ..referent(Ok(ResolvedRef::Past(Past::Step(at.into()))), Tier::Acted)
            },
            Named::Player(_) => return Ok(None),
        }))
    }

    /// Referent and tier for a permanent ability's source mention.
    fn permanent_source_referent(&self, anaphor: &Anaphor<'_>, at: &str) -> Referent {
        let path = anaphor.path;
        // An earlier sentence's instruction that acts on the source
        // makes it a pronoun's antecedent as much as the event's
        // object. A damage source is not what its instruction acts
        // on.
        let sentence = |p: &str| sentence_of(p);
        // An earlier step of the anaphor's own sentence ("Untap
        // Grimgrin and put a +1/+1 counter on it") is as near.
        let earlier_step = mode_step(at).is_some_and(|step| {
            mode_step(path) != Some(step)
                && sentence(at) == sentence(path)
                && order(at) < order(path)
                && !path.starts_with(&format!("{step}/"))
        });
        let earlier = direct(mode_split(at).1)
            && !at.ends_with("/source")
            && (earlier_step
                || (sentence(at) != sentence(path)
                    && !path.starts_with(&format!("{}/", sentence(at)))));
        // CR 113.7a, 608.2h: a source that left is still read, and
        // still deals damage, by its last known information.
        let named = if self.left && crate::compose::block_account::acts_on(path) {
            Err("ref:moved")
        } else {
            Ok(source())
        };
        // CR 201.5: an ability names its own source "this" or by
        // name; a demonstrative ("that creature") means it only when
        // nothing else is named.
        let tier = if earlier && anaphor.it {
            Tier::Acted
        } else {
            Tier::Fallback
        };
        Referent {
            named,
            tier,
            at: at.to_owned(),
            produced_from: None,
            near: sentence_of(at) == sentence_of(path),
        }
    }

    /// CR 608.2c: what the mentions of one earlier sentence name together, for
    /// a plural that none of them fits alone ("target creature gets +3/+3 and
    /// up to one other target creature gets +2/+2. Those creatures ...").
    pub(super) fn together(&self, anaphor: &Anaphor<'_>) -> Option<ResolvedRef> {
        let each = Anaphor {
            one: true,
            it: false,
            ..*anaphor
        };
        let mut found: Vec<(&str, Referent)> = vec![];
        for (named, at) in &self.mentions {
            let counts = matches!(named, Named::Target(_) | Named::Produced { .. });
            if counts
                && order(at) < order(anaphor.path)
                && self.visible(&each, named, at).ok()?
                && self.agrees(&each, named, at, self.trigger)
                && let Ok(Some(one)) = self.referent(&each, named, at, false)
                && one.named.is_ok()
            {
                found.push((at, one));
            }
        }
        let latest = found.iter().map(|(at, _)| order(&sentence_of(at))).max()?;
        found.retain(|(at, _)| order(&sentence_of(at)) == latest);
        // CR 400.7: a moved object is the one it became.
        let replaced: Vec<ResolvedRef> = (found.iter())
            .filter_map(|(_, one)| Some(one.produced_from.as_ref()?.0.clone()))
            .collect();
        let mut parts = vec![];
        for (_, one) in found {
            let named = one.named.ok()?;
            if !replaced.contains(&named) && !parts.contains(&named) {
                parts.push(named);
            }
        }
        // Steps performed together are one instruction, which did all of it.
        let whole = |part: &ResolvedRef| match part {
            ResolvedRef::Past(Past::Step(at)) => {
                let (whole, _) = at.rsplit_once("/steps/")?;
                matches!(self.paths.effect(whole), Some(ast::Effect::Simultaneous(_)))
                    .then(|| whole.to_owned())
            }
            _ => None,
        };
        if parts.len() > 1
            && let Some(first) = parts.first().and_then(whole)
            && parts
                .iter()
                .all(|part| whole(part).as_ref() == Some(&first))
        {
            return Some(ResolvedRef::Past(Past::Step(first)));
        }
        (parts.len() > 1).then(|| ResolvedRef::Together(Box::new(ResolvedRefTogether { parts })))
    }

    /// CR 608.2c: steps performed together are one instruction ("untap target
    /// creature and each other creature that shares a color with it. Those
    /// creatures ..."). A plural after it that fits every part names them all.
    pub(super) fn performed_whole(
        &self,
        anaphor: &Anaphor<'_>,
        entry: &ResolvedRef,
    ) -> Option<ResolvedRef> {
        let at = entry.past()?.path()?;
        let step = instruction(at).filter(|step| at.starts_with(step))?;
        let (whole, _) = step.rsplit_once("/steps/")?;
        let Some(ast::Effect::Simultaneous(parts)) = self.paths.effect(whole) else {
            return None;
        };
        let event = |effect| steps::effect(effect).done;
        let fits = |part: &ast::Effect| {
            let printed = match steps::effect(part).on {
                steps::On::One(object) => object,
                _ => {
                    return anaphor.types.is_empty() && matches!(part, ast::Effect::CreateToken(_));
                }
            };
            let described = match printed {
                ast::ObjectRef::Target(one) => &one.filter,
                ast::ObjectRef::Filter(one) => &one.filter,
                ast::ObjectRef::Each(all) => &all.filter,
                ast::ObjectRef::All(all) => &all.filter,
                _ => return anaphor.types.is_empty(),
            };
            (anaphor.types.iter())
                .all(|kind| described.types.iter().flatten().any(|other| other == kind))
        };
        (parts.steps.iter())
            .all(|part| event(part) == event(&parts.steps[0]) && fits(part))
            .then(|| ResolvedRef::Past(Past::Step(whole.to_owned())))
    }

    /// Whether `at` lies in a loop that is done when `path` is read.
    pub(super) fn out_of_loop(&self, at: &str, path: &str) -> bool {
        at.match_indices("/effects/").any(|(end, _)| {
            end > 0
                && !within(&at[..end], path)
                && matches!(self.paths.effect(&at[..end]), Some(ast::Effect::ForEach(_)))
        })
    }

    /// CR 608.2c, 608.2h: whether `path` reads the one card the instruction
    /// at `step` exiled, with no other move between them but that of the
    /// cards a pick left: a present-tense
    /// "if it's a [filter]" condition, or the "remains exiled" bound of a play
    /// permission whose subject names that step. Such a read names
    /// the step's result, read as it is in exile while it stays there and by
    /// its last known information after it leaves. A condition must be its
    /// own instruction's resolving condition: a play permission's or an
    /// alternative cost's condition is read as the spell is cast (CR
    /// 601.3e), not as this instruction resolves. Whether the exile is face
    /// up is the lowering's check, on the step's kernel producer.
    fn exiled_read(&self, step: &str, path: &str) -> bool {
        let exiles = match self.paths.effect(step) {
            Some(ast::Effect::Exile(_) | ast::Effect::ExileUntil(_)) => true,
            Some(ast::Effect::MoveZone(effect)) => effect.to.zone == ast::Zone::Exile,
            _ => false,
        };
        let moved_since = self.moves.iter().any(|moved| {
            moved != step
                && after(step, moved)
                && after(moved, path)
                && in_scope(moved, path)
                && !self.moves_the_rest(moved)
        });
        // One printed object: "the top card of your library" or a single
        // chosen or named object. The lowering also checks that one player's
        // library is meant.
        let one = |amount: &ast::Amount| matches!(amount, ast::Amount::Fixed(n) if n.value == 1);
        let single = match (
            self.paths.effect(step),
            self.paths.object(&format!("{step}/what")),
        ) {
            // CR 610.3: an exile until the source leaves lists its subjects.
            (Some(ast::Effect::ExileUntil(exile)), _) => matches!(
                exile.what.as_slice(),
                [ast::ObjectRef::Target(target)] if one(&target.count)
            ),
            (_, Some(ast::ObjectRef::LibraryCards(cards))) => one(&cards.count),
            _ => self.produced_number(step) == Some(true) || self.exiles_one_looked_at(step),
        };
        // CR 400.7: "for as long as they remain exiled" bounds each card's
        // permission on its own, so it names however many the step exiled.
        exiles
            && !moved_since
            && (single && self.resolving_filter_test(path)
                || (single || self.several(path)) && self.remains_bound(step, path))
    }

    /// Whether the object printed at `path` is a plural pronoun.
    fn several(&self, path: &str) -> bool {
        match self.paths.object(path) {
            Some(ast::ObjectRef::Them(_)) => true,
            Some(ast::ObjectRef::That(mention)) => mention.plural.is_some(),
            _ => false,
        }
    }

    /// Whether the instruction at `step` exiles "it", the one card an
    /// earlier look or reveal of one library showed.
    fn exiles_one_looked_at(&self, step: &str) -> bool {
        let Some(ResolvedRef::Past(Past::Step(shown))) = self.acted_on(step) else {
            return false;
        };
        !self.several(&format!("{step}/what"))
            && self
                .paths
                .effect(&shown)
                .and_then(library_cards)
                .is_some_and(|(count, _)| matches!(count, ast::Amount::Fixed(n) if n.value == 1))
    }

    /// CR 608.2c: whether the instruction at `moved` moves "the rest", which
    /// leaves out every card picked before it.
    pub(super) fn moves_the_rest(&self, moved: &str) -> bool {
        matches!(self.acted_on(moved), Some(ResolvedRef::Past(Past::Rest(_))))
    }

    /// "If it's a [filter]", the resolving condition of an instruction.
    fn resolving_filter_test(&self, path: &str) -> bool {
        let Some(owner) = path.strip_suffix("/condition/what") else {
            return false;
        };
        owner.rsplit_once("/effects/").is_some_and(|(_, index)| {
            !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit())
        }) && matches!(
            self.paths.condition(&format!("{owner}/condition")),
            Some(ast::Condition::IsFilter(is)) if is.time.is_none()
        )
    }

    /// CR 611.2b, 400.7: "for as long as it remains exiled" bounding a play
    /// permission whose subject already names the step at `step`.
    fn remains_bound(&self, step: &str, path: &str) -> bool {
        let Some(owner) = path.strip_suffix("/duration/condition/what") else {
            return false;
        };
        let subject = format!("{owner}/permission/what");
        let exiled = ResolvedRef::Past(Past::Step(step.into()));
        matches!(
            self.paths.condition(&format!("{owner}/duration/condition")),
            Some(ast::Condition::Remains(_))
        ) && self.out.iter().any(|entry| {
            matches!(entry, RefEntry::Ref(row)
                if row.path == subject && *row.r#ref == exiled)
        })
    }
}

/// Agreement facts gathered across the candidates (stage 2).
#[derive(Default)]
pub(super) struct Agreement {
    /// The card a search or reveal of the anaphor's sentence found.
    pub(super) found: Vec<ResolvedRef>,
    /// A candidate of the anaphor's own sentence besides a found card.
    pub(super) near: bool,
    /// A candidate's description restates the noun's types.
    agree: bool,
    /// Candidates whose descriptions name another noun.
    disagree: Vec<Referent>,
    /// Selections a later instruction put onto the battlefield, known
    /// afterwards only as that permanent (CR 400.7).
    superseded: Vec<ResolvedRef>,
    /// Candidates whose printed number is not the anaphor's ("all
    /// creatures ... it", "a land ... them").
    miscounted: Vec<Referent>,
}

impl Agreement {
    pub(super) fn observe(
        &mut self,
        walker: &Walker<'_>,
        anaphor: &Anaphor<'_>,
        named: &Named,
        at: &str,
        candidate: &Referent,
    ) {
        let path = anaphor.path;
        if matches!(
            named,
            Named::Produced {
                onto_battlefield: true,
                ..
            }
        ) && let Some(RefEntry::Ref(row)) = walker
            .out
            .iter()
            .rev()
            .find(|entry| entry_path(entry) == format!("{at}/what"))
            && let ResolvedRef::Past(Past::Picked(moved)) = row.r#ref.as_ref()
        {
            self.superseded
                .push(ResolvedRef::Past(Past::Picked(moved.clone())));
        }
        if anaphor.one
            && matches!(named, Named::Selection)
            && let Ok(referent) = &candidate.named
            && (at.ends_with("/for")
                && sentence_of(at) == sentence_of(path)
                && after(mode_step(at).unwrap_or_default(), path)
                || at.ends_with("/until") && next_sentence(at) == Some(sentence_of(path)))
        {
            self.found.push(referent.clone());
        } else if candidate.named.is_ok() && sentence_of(at) == sentence_of(path) {
            self.near = true;
        }
        match walker.restates(path, at) {
            Some(true) => self.agree = true,
            Some(false) => self.disagree.push(candidate.clone()),
            None => {}
        }
        // CR 608.2c: "from it" and "from among them" pick from several cards.
        let one = anaphor.one && !pool(anaphor);
        // CR 608.2b-c: a target announced for each player is one of several
        // once the loop is done.
        let looped = walker.out_of_loop(at, path).then_some(false);
        if matches!(named, Named::Selection | Named::Target(_))
            && let Some(number) = looped
                .or_else(|| walker.paths.object(at).and_then(printed_number))
                .or_else(|| {
                    // "Until you reveal a land card" finds one card, so "those
                    // cards" are the revealed ones.
                    let scan = at.strip_suffix("/until")?;
                    until_count(walker.paths.effect(scan))
                        .filter(|one| *one || walker.all_revealed(anaphor))
                        .map(|_| true)
                })
            && number != one
        {
            self.miscounted.push(candidate.clone());
        }
    }

    pub(super) fn filter(&self, candidates: &mut Vec<Referent>) {
        // "Put a counter on target creature. That creature gains flying":
        // the noun restates an antecedent's described type.
        if self.agree {
            candidates.retain(|c| !self.disagree.contains(c));
        }
        candidates.retain(|c| {
            !c.named
                .as_ref()
                .is_ok_and(|named| self.superseded.contains(named))
        });
        // CR 608.2c: "destroy all creatures, then return a creature card
        // ... It's a black Zombie": a singular pronoun cannot name a group
        // an instruction printed, nor a plural one a single object.
        candidates.retain(|c| !self.miscounted.contains(c));
    }
}
