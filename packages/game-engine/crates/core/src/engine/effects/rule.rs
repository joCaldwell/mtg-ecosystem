//! CR 611.2, 611.3, 613.11: the one reader of `kir::Rule`: what a static
//! ability that works now or a resolved instruction says, and what an
//! instruction's rule named as it was made.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::engine::combat::LiveRule;
use ability_layers::HeldRule;
use mtg_contracts::kir::{PlayerExpr, Rule, Scope, SpellRule, SpellRuleGift, Subject};

/// CR 608.2h, 611.2c: what a resolved rule's names meant as it was made.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleBound {
    /// Those its `player` was, in seat order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub players: Vec<PlayerId>,
    /// CR 400.7: the one incarnation of a held set it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<ObjectId>,
    /// The one its live class leaves out, while it was there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub except: Option<ObjectId>,
    /// Its combat rules with the players and permanents they name. One about
    /// a player or permanent that was gone says nothing and is left out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub combat: Vec<LiveRule>,
    /// What the event of a replacement it switches off names.
    #[serde(default, skip_serializing_if = "replacement::Bindings::is_empty")]
    pub names: replacement::Bindings,
    /// CR 113.10a: the place of its instruction among its face's grants
    /// (`Definition::grant_steps`), when it gives an ability or an option.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<u32>,
    /// How often its change of a price applies, if it counted something.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times: Option<Quantity>,
}

impl RuleBound {
    /// CR 611.2c: the incarnations whose handles the effect captures.
    pub(super) fn objects(&self) -> std::borrow::Cow<'_, [ObjectId]> {
        match &self.object {
            Some(object) => std::slice::from_ref(object).into(),
            None => self.names.objects().into(),
        }
    }
}

impl ResolvedEffect {
    pub fn rule(&self) -> Option<(&Rule, &RuleBound)> {
        match &self.kind {
            ResolvedEffectKind::Rule { rule, bound, .. } => Some((rule, bound)),
            _ => None,
        }
    }

    pub(in crate::engine) fn spell_rule(&self) -> Option<(&SpellRule, &RuleBound)> {
        match self.rule()? {
            (Rule::SpellAbility(rule), bound) => Some((rule, bound)),
            _ => None,
        }
    }

    /// CR 611.2f: the spell that used its `next` rule up.
    pub(in crate::engine) fn spent_by(&self) -> Option<StackId> {
        match self.kind {
            ResolvedEffectKind::Rule { spent_by, .. } => spent_by,
            _ => None,
        }
    }
}

/// A rule that applies now, and what says it.
#[derive(Clone, Copy)]
pub(in crate::engine) struct RuleNow<'a> {
    pub rule: &'a Rule,
    pub by: RuleBy<'a>,
}

#[derive(Clone, Copy)]
pub(in crate::engine) enum RuleBy<'a> {
    Static(HeldRule<'a>),
    Effect(&'a ResolvedEffect, &'a RuleBound),
}

/// An object a rule is asked about, with its values read once if one needs
/// them.
pub(in crate::engine) struct AskedObject<'a> {
    object: &'a Object,
    facts: Option<Facts<'a>>,
    sources: Option<&'a [CardId]>,
}

impl<'a> AskedObject<'a> {
    pub(in crate::engine) fn now(object: &'a Object, sources: Option<&'a [CardId]>) -> Self {
        Self {
            object,
            facts: None,
            sources,
        }
    }

    fn facts(&mut self, txn: &'a RulesTxn) -> Result<&Facts<'a>, String> {
        if self.facts.is_none() {
            self.facts = Some(txn.facts_now(self.object, self.sources)?);
        }
        Ok(self.facts.as_ref().expect("facts were just read"))
    }
}

impl<'a> RuleNow<'a> {
    pub(in crate::engine) fn effect(&self) -> EffectKey {
        match &self.by {
            RuleBy::Static(held) => held.effect(),
            RuleBy::Effect(effect, _) => EffectKey::Resolved { id: effect.id },
        }
    }

    /// CR 613.7m: its place in the timestamp order.
    pub(in crate::engine) fn time(&self) -> (u64, u8) {
        match &self.by {
            RuleBy::Static(held) => (held.time, held.maker.rank()),
            RuleBy::Effect(effect, _) => (effect.timestamp, 0),
        }
    }

    /// CR 109.5: whose "you" its descriptions read.
    pub(in crate::engine) fn holder(&self, txn: &RulesTxn) -> Holder<'a> {
        match self.by {
            RuleBy::Static(held) => Holder::of(txn, held.maker),
            RuleBy::Effect(effect, _) => Holder::resolved(effect.origin.controller),
        }
    }

    /// CR 109.5: whether `who`, in what it says, is `player`.
    pub(in crate::engine) fn names(
        &self,
        txn: &RulesTxn,
        who: &PlayerExpr,
        player: PlayerId,
    ) -> bool {
        match self.by {
            RuleBy::Static(held) => txn.static_player(who, txn.seats(held.maker), player),
            RuleBy::Effect(effect, _) => txn.static_player(who, effect.origin.controller, player),
        }
    }

    /// Whether `player` is one of the players it speaks of.
    pub(in crate::engine) fn is_about(&self, txn: &RulesTxn, player: PlayerId) -> bool {
        match self.by {
            RuleBy::Static(held) => (self.rule.player())
                .is_some_and(|who| txn.static_player(who, txn.seats(held.maker), player)),
            RuleBy::Effect(_, bound) => bound.players.contains(&player),
        }
    }

    /// CR 400.7, 611.2c, 611.3a: whether `asked` is one of the things it
    /// speaks of now.
    pub(in crate::engine) fn reaches(
        &self,
        txn: &'a RulesTxn,
        asked: &mut AskedObject<'a>,
    ) -> Result<bool, String> {
        let id = asked.object.id;
        match (self.rule.subject(), self.by) {
            (Some(Subject::Held { .. }), RuleBy::Effect(_, bound)) => Ok(bound.object == Some(id)),
            (Some(Subject::Live { scope, .. }), RuleBy::Static(held)) => match scope {
                Scope::Source => Ok(held.maker.is(id)),
                scope => txn.action_scope_matches(scope, held.maker, asked.facts(txn)?, None),
            },
            (
                Some(Subject::Live {
                    scope: Scope::Matching { filter, .. },
                    of,
                    ..
                }),
                RuleBy::Effect(_, bound),
            ) => Ok(bound.except != Some(id)
                && (of.is_none() || bound.players.contains(&asked.object.controller))
                && txn.static_predicate(filter, self.holder(txn), asked.facts(txn)?)?),
            _ => Ok(false),
        }
    }
}

impl RulesTxn {
    /// CR 604.1, 611.2-3: every rule `wanted` takes that applies now, those
    /// of static abilities first. They are read only if `stated` says that
    /// one may be there. `sources` limits the statics read as in the other
    /// `*_with_sources` queries; a resolved rule is no static ability.
    pub(in crate::engine) fn rules_now<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
        stated: fn(&state::StaticSummary) -> bool,
        wanted: impl Fn(&Rule) -> bool,
    ) -> Result<Vec<RuleNow<'a>>, String> {
        debug_assert!(sources.is_none_or(|s| s == self.static_source_index()));
        let mut rules = vec![];
        let summary = self.static_summary();
        if summary.unresolved || stated(&summary) {
            let held = self.static_rules(sources, |rule| wanted(rule))?.into_iter();
            rules.extend(held.map(|held| RuleNow {
                rule: held.rule,
                by: RuleBy::Static(held),
            }));
        }
        for effect in self.state.rules.effects.iter() {
            if let Some((rule, bound)) = effect.rule()
                && wanted(rule)
            {
                let by = RuleBy::Effect(effect, bound);
                rules.push(RuleNow { rule, by });
            }
        }
        Ok(rules)
    }
}

/// The gifts whose text is read from the effect's face, by its step there.
pub(super) fn given_by_step(rule: &SpellRule) -> bool {
    matches!(
        rule.gives,
        SpellRuleGift::Trigger { .. } | SpellRuleGift::Option(_)
    )
}
