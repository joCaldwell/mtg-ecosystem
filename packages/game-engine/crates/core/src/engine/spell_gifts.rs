//! CR 113.10, 601.2, 611.2f, 611.3a: what permanents and resolved rules give
//! the spells a player casts: tap keywords, triggers, cast options, prices
//! and timing. The one place that decides which gifts reach a cast.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use ability_layers::{GrantKey, StaticKey};
use cast::OptionRef;
use copiable_identity::ValuesKey;
use history_query::{HistoryContext, HistoryId};
use mtg_contracts::kir::{
    Amount, CostN, HistoryCast, HistoryPlayer, HistoryQuery, HistoryWindow, HistoryZone,
    InstallableRule, PlayPrice, Pred, SpellAbilityGrant, SpellOptionGift, SpellRule, SpellRuleGift,
    StaticEffect, StaticRule, Verb,
};
use optional_costs::KeyedOption;
use std::borrow::Cow;

/// A cast as a gift reads it.
pub(super) struct SpellCast<'a> {
    pub caster: PlayerId,
    pub from: Zone,
    /// The card, or the spell once it is on the stack, with the face it is
    /// cast as.
    pub object: Cow<'a, Object>,
    /// CR 708.4: a face-down spell's are its face-down values.
    pub characteristics: Cow<'a, Characteristics>,
    /// The spell once it is on the stack; none before the cast.
    pub entry: Option<StackId>,
}

impl<'a> SpellCast<'a> {
    /// The cast that put `entry` on the stack; none for a copy (CR 707.10).
    pub(super) fn of(txn: &'a RulesTxn, entry: &StackInstance) -> Result<Option<Self>, String> {
        let Some(from) = entry.cast_zone().filter(|_| entry.kind.is_spell()) else {
            return Ok(None);
        };
        let source = entry.source_id()?;
        let values = txn.derived_characteristics_with_sources(source, None)?;
        Ok(Some(Self {
            caster: entry.controller,
            from,
            object: Cow::Borrowed(txn.current(source)?),
            characteristics: Cow::Owned(values),
            entry: Some(entry.id),
        }))
    }

    /// CR 702.103b: [`Self::of`] the Aura an option would make `entry`.
    pub(super) fn of_aura(
        txn: &'a RulesTxn,
        entry: &StackInstance,
    ) -> Result<Option<Self>, String> {
        let characteristics = Cow::Owned(proposals::aura_values(txn, entry)?);
        Ok(Self::of(txn, entry)?.map(|cast| Self {
            characteristics,
            ..cast
        }))
    }

    pub(super) fn reaches(&self, from: Option<HistoryZone>, spells: &Pred) -> bool {
        from.is_none_or(|zone| history_query::zone_matches(zone, Some(self.from), self.caster))
            && spells.matches_characteristics(&self.characteristics) == Some(true)
    }

    /// CR 601.3e, 611.3a: whether the rule of `source` reaches it, by what the
    /// spell would be on the stack and with every number read now.
    fn granted_by(
        &self,
        txn: &RulesTxn,
        source: &Object,
        grant: &SpellAbilityGrant,
    ) -> Result<bool, String> {
        if (grant.spells.matches_characteristics(&self.characteristics)).is_some() {
            return Ok(self.reaches(grant.from, &grant.spells));
        }
        Ok(self.reaches(grant.from, &Pred::default())
            && txn.spell_told(&grant.spells, source, self)?)
    }

    /// CR 611.2f: what resolved rules give it: each lasting rule that
    /// matches, and each `next` rule it spent or, before the cast, would.
    pub(super) fn rules<'t>(
        &self,
        txn: &'t RulesTxn,
    ) -> impl Iterator<Item = (&'t ResolvedEffect, &'t SpellGift)> {
        txn.state.rules.effects.iter().filter_map(|effect| {
            let ResolvedEffectKind::SpellRule {
                caster,
                spells,
                from,
                next,
                gives,
                spent_by,
            } = &effect.kind
            else {
                return None;
            };
            let spent = if *next { *spent_by } else { None };
            let applies = if *next && self.entry.is_some() {
                spent == self.entry
            } else {
                spent.is_none() && *caster == self.caster && self.reaches(*from, spells)
            };
            applies.then_some((effect, gives))
        })
    }

    /// CR 611.3a: the `wanted` gifts battlefield statics give it now.
    pub(super) fn grants<'t>(
        &self,
        txn: &'t RulesTxn,
        wanted: impl Fn(&SpellRuleGift) -> bool,
    ) -> Result<Vec<(StaticKey, &'t SpellAbilityGrant)>, String> {
        let mut grants = vec![];
        if !any_static(txn) {
            return Ok(grants);
        }
        for (source, key, effect) in txn.battlefield_statics_keyed(None)? {
            let Some(StaticRule::SpellAbility(grant)) =
                txn.unpack_static_rule(source, effect, |r| {
                    matches!(r, StaticRule::SpellAbility(_))
                })?
            else {
                continue;
            };
            if wanted(&grant.gives)
                && txn.static_player(&grant.caster, txn.seats(source), self.caster)
                && self.granted_by(txn, source, grant)?
                && self.is_nth(txn, grant)?
            {
                grants.push((key, grant));
            }
        }
        Ok(grants)
    }

    /// CR 611.3a: whether it is the caster's `nth` matching cast of the
    /// turn. The history has a cast once it is complete (CR 601.2i), so
    /// until then it is one more than the casts before it.
    fn is_nth(&self, txn: &RulesTxn, grant: &SpellAbilityGrant) -> Result<bool, String> {
        let Some(nth) = grant.nth else {
            return Ok(true);
        };
        let history = &txn.state.rules.history;
        if let Some(entry) = self.entry.filter(|id| history.cast(*id).is_some()) {
            return nth_cast(txn, grant, entry, self.caster, self.caster);
        }
        let query = matching_casts(grant, HistoryWindow::Turn, HistoryPlayer::Controller);
        let before = txn.read_history(&query, HistoryContext::for_controller(self.caster))?;
        Ok(before == i64::from(nth - 1).into())
    }
}

/// Whether a static or a resolved rule may give spells something.
pub(super) fn any(txn: &RulesTxn) -> bool {
    let rule = |e: &ResolvedEffect| matches!(e.kind, ResolvedEffectKind::SpellRule { .. });
    any_static(txn) || txn.state.rules.effects.iter().any(rule)
}

/// Whether any static on the battlefield may give spells something.
pub(super) fn any_static(txn: &RulesTxn) -> bool {
    let summary = txn.static_summary();
    summary.unresolved || summary.spell_ability
}

/// CR 611.2f: the `next` rules the spell `id` spent.
pub(super) fn spent(
    txn: &RulesTxn,
    id: StackId,
) -> impl Iterator<Item = (&ResolvedEffect, &SpellGift)> {
    txn.state
        .rules
        .effects
        .iter()
        .filter_map(move |effect| match &effect.kind {
            ResolvedEffectKind::SpellRule {
                gives,
                spent_by: Some(by),
                ..
            } if *by == id => Some((effect, gives)),
            _ => None,
        })
}

fn matching_casts(
    grant: &SpellAbilityGrant,
    window: HistoryWindow,
    player: HistoryPlayer,
) -> HistoryQuery {
    let filter = HistoryCast {
        from: grant.from,
        spell: grant.spells.clone(),
        ..HistoryCast::default()
    };
    HistoryQuery::casts(window, player, filter)
}

/// CR 611.3a: whether the completed `cast` is the caster's `nth` this turn
/// that the grant's zone and filter admit, counting every cast of the turn up
/// to and including it, whether or not the grantor was there.
pub(super) fn nth_cast(
    txn: &RulesTxn,
    grant: &SpellAbilityGrant,
    cast: StackId,
    caster: PlayerId,
    controller: PlayerId,
) -> Result<bool, String> {
    let Some(nth) = grant.nth else {
        return Ok(true);
    };
    let query = matching_casts(
        grant,
        HistoryWindow::EventPrefix,
        HistoryPlayer::EventPlayer,
    );
    let event = HistoryId::Cast(cast);
    let context = HistoryContext {
        event_player: Some(caster),
        event: Some(&event),
        ..HistoryContext::for_controller(controller)
    };
    Ok(txn.read_history(&query, context)? == i64::from(nth).into())
}

/// CR 601.2b, 611.3a: whether the options permanents give `entry` are still to
/// be read. Once its options are announced it keeps those it chose, and one
/// that was offered none has none.
pub(super) fn options_ahead(txn: &RulesTxn, entry: &StackInstance) -> bool {
    entry.declaration.options.is_none()
        && entry.payment.lock.is_none()
        && entry.payment.paid.is_none()
        && match &txn.state.rules.frame {
            Frame::ChooseModes { .. } | Frame::AdditionalCosts { .. } => true,
            frame => (frame.announcement()).is_none_or(|cast| cast.stack_id != entry.id),
        }
}

/// CR 118.8-9, 601.2b: a cast option a permanent gave a spell. The spell
/// keeps it, so it is paid as announced whatever becomes of the permanent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GivenOption {
    /// The permanent's ability, by its place in the face `key` names.
    pub(super) grant: GrantKey,
    pub(super) key: ValuesKey,
    pub(super) option: CastOption,
}

impl GivenOption {
    /// The permanent whose ability gives it.
    pub fn source(&self) -> Option<ObjectId> {
        match self.grant {
            GrantKey::Static { grantor, .. } => Some(grantor),
            _ => None,
        }
    }

    /// CR 702.78b: whether it came from this very gift, as a record names it
    /// ([`ability_layers::grant_origin`]).
    pub(super) fn is_from(&self, grant: GrantKey, key: ValuesKey) -> bool {
        self.grant == grant && self.key == key
    }

    /// The gift as its card prints it, wherever the permanent is now.
    fn printed<'t>(&self, txn: &'t RulesTxn) -> Option<&'t SpellOptionGift> {
        let face = txn.face_definition(self.key).ok()?;
        let static_ability = match self.grant {
            GrantKey::Static { static_ability, .. } => static_ability,
            GrantKey::Effect { step, .. } => return installed_option(face, step),
            GrantKey::Borrowed { .. } => return None,
        };
        match &face.static_abilities.get(static_ability as usize)?.effect {
            StaticEffect::Rule {
                rule: StaticRule::SpellAbility(grant),
                ..
            } => match &grant.gives {
                SpellRuleGift::Option(given) => Some(given),
                _ => None,
            },
            _ => None,
        }
    }

    /// CR 702.78a, 702.153a: the trigger that comes with the option.
    pub(super) fn trigger<'t>(&self, txn: &'t RulesTxn) -> Option<&'t TriggeredAbility> {
        self.printed(txn)?.trigger.as_ref()
    }

    /// CR 107.3a, 702.56a: whether each payment repeats the spell's own mana
    /// cost, with its X and hybrid symbols.
    pub(super) fn own_mana(&self, txn: &RulesTxn) -> bool {
        (self.printed(txn)).is_some_and(|given| given.option.cost().own_mana())
    }

    /// The ability, when it may be used only so often each turn.
    pub(super) fn limited(&self) -> Option<cast_uses::StaticPlace> {
        match self.grant {
            GrantKey::Static {
                grantor,
                static_ability,
                ..
            } => Some(cast_uses::StaticPlace {
                source: grantor,
                key: self.key,
                ability: static_ability,
            }),
            _ => None,
        }
    }

    pub(super) fn is_limited(&self, txn: &RulesTxn) -> bool {
        self.printed(txn).is_some_and(|given| given.limit.is_some())
    }

    /// The save check: the option is what its card gives a spell with this
    /// `definition`. It reads no permanent, which may be gone.
    pub(super) fn valid(&self, txn: &RulesTxn, definition: &Definition) -> bool {
        (self.printed(txn)).is_some_and(|given| self.option == priced(given, definition))
    }
}

/// CR 702.56a, 601.2b: how often the completed `cast` paid the option that
/// came with the granted trigger `origin` names.
pub(super) fn times_paid(
    txn: &RulesTxn,
    cast: StackId,
    origin: &effects::GrantedOrigin,
) -> Result<Quantity, String> {
    let cast = (txn.state.rules.history.cast(cast)).ok_or("missing witnessed cast")?;
    let paid = cast.paid_costs.iter().filter(|row| {
        matches!(&row.option, OptionRef::Granted(given)
            if given.is_from(origin.grant, origin.key))
    });
    Ok(paid.map(|row| i64::from(row.times)).sum::<i64>().into())
}

/// CR 611.2a: the cast option the install step `step` of `face` gives.
fn installed_option(face: &Definition, step: u32) -> Option<&SpellOptionGift> {
    match face.grant_steps().get(step as usize)?.1 {
        Verb::InstallRule {
            rule:
                InstallableRule::SpellRule(SpellRule {
                    gives: SpellRuleGift::Option(given),
                    ..
                }),
            ..
        } => Some(given),
        _ => None,
    }
}

/// CR 601.3b: whether something could let a player cast a spell by an option
/// that carries its own timing.
pub(super) fn any_timed(txn: &RulesTxn) -> Result<bool, String> {
    Ok(any_static(txn)
        && (txn.battlefield_statics_keyed(None)?.iter()).any(|(_, _, effect)| {
            matches!(effect, StaticEffect::Rule {
                rule: StaticRule::SpellAbility(SpellAbilityGrant {
                    gives: SpellRuleGift::Option(given),
                    ..
                }),
                ..
            } if given.option.timing.is_some())
        }))
}

/// The option a gift is for a spell with this `definition`.
fn priced(given: &SpellOptionGift, definition: &Definition) -> CastOption {
    let mut option = (*given.option).clone();
    if option.cost().own_mana() {
        let own = definition.characteristics.mana_cost.clone();
        (option.price.0.iter_mut()).for_each(|cost| cost.mana = Some(own.clone().into()));
    }
    // CR 118.9, 202.3: "life equal to its mana value".
    for term in option.price.0.iter_mut().flat_map(|cost| &mut cost.terms.0) {
        if *term == PlayPrice::life_of_spell() {
            let value = definition.characteristics.printed_mana_value();
            *term = CostTerm::Life(CostN::Is(Amount::Fixed { value }));
        }
    }
    option
}

/// CR 702.103b: the spells a cast can still be.
#[derive(Clone, Copy)]
pub(super) struct Forms {
    /// The one its card is.
    card: bool,
    /// The Aura an option makes it.
    aura: bool,
}

impl Forms {
    /// Those a cast with these options `own` can be; one begun `late` for the
    /// Aura has to be it (CR 601.3e, 702.103d).
    pub(super) fn open(definition: &Definition, late: bool, own: &[KeyedOption<'_>]) -> Self {
        let aura = own.iter().any(|(_, option)| option.makes_aura());
        Self {
            card: !(aura && late && definition.bestows()),
            aura,
        }
    }
}

/// CR 601.2b, 702.103b: the options permanents give a cast. A spell cast
/// bestowed is an Aura as it is put on the stack, so its gifts are the ones
/// for that Aura; the choice and what depends on it are announced together.
pub(super) struct GivenOptions {
    card: Vec<KeyedOption<'static>>,
    /// CR 118.9a: no alternatives, as bestow is one.
    aura: Vec<KeyedOption<'static>>,
}

impl GivenOptions {
    /// `reads` the cast as the Aura or as its card; none for a copy.
    pub(super) fn read<'a>(
        txn: &RulesTxn,
        definition: &Definition,
        forms: Forms,
        instead: bool,
        reads: impl Fn(bool) -> Result<Option<SpellCast<'a>>, String>,
    ) -> Result<Self, String> {
        let given = |open: bool, aura: bool| match open && any(txn) {
            true => (reads(aura)?).map_or(Ok(vec![]), |cast| {
                given_options(txn, &cast, definition, instead && !aura)
            }),
            false => Ok(vec![]),
        };
        Ok(Self {
            card: given(forms.card, false)?,
            aura: given(forms.aura, true)?,
        })
    }

    /// Whether the spell its card is, or the Aura, is given `key`.
    pub(super) fn has(&self, aura: bool, key: &OptionRef) -> bool {
        let given = if aura { &self.aura } else { &self.card };
        given.iter().any(|(option, _)| option == key)
    }

    /// Those either is given, each once.
    pub(super) fn either<'a>(self) -> Vec<KeyedOption<'a>> {
        let mut given: Vec<KeyedOption<'a>> = self.card;
        for option in self.aura {
            if !given.iter().any(|(key, _)| *key == option.0) {
                given.push(option);
            }
        }
        given
    }
}

/// CR 118.8-9, 601.2b: the options permanents give this cast now, the
/// alternatives only when `instead` lets it take one (CR 118.9a). Each gift
/// is an option of its own (CR 702.78b), but alternatives that cost the same
/// and count nothing are one.
pub(super) fn given_options(
    txn: &RulesTxn,
    cast: &SpellCast<'_>,
    definition: &Definition,
    instead: bool,
) -> Result<Vec<KeyedOption<'static>>, String> {
    let mut options: Vec<KeyedOption<'static>> = vec![];
    let no_mana_cost = definition.characteristics.front_face_mana_value.is_some();
    let wanted = |gift: &SpellRuleGift| {
        matches!(gift, SpellRuleGift::Option(given)
            if (instead || !given.option.alternative())
                // CR 118.6: a spell without a mana cost can't repeat it.
                && !(given.option.cost().own_mana() && no_mana_cost))
    };
    let mut gifts = vec![];
    for (key, grant) in cast.grants(txn, wanted)? {
        if let SpellRuleGift::Option(gift) = &grant.gives {
            gifts.push((ability_layers::grant_origin(txn, key.grant(0)?)?, gift));
        }
    }
    for (effect, gives) in cast.rules(txn) {
        if let &SpellGift::Option { step } = gives
            && instead
        {
            let key = effect
                .origin
                .face_key()
                .ok_or("missing spell option face")?;
            let gift = installed_option(txn.face_definition(key)?, step)
                .ok_or("missing installed cast option")?;
            let grant = GrantKey::Effect {
                effect: EffectKey::Resolved { id: effect.id },
                step,
                change: 0,
            };
            gifts.push(((key, grant), gift));
        }
    }
    for ((key, grant), gift) in gifts {
        let option = priced(gift, definition);
        let given = GivenOption {
            grant,
            key,
            option: option.clone(),
        };
        if (given.limited()).is_some_and(|ability| !ability.open(txn, cast.caster)) {
            continue;
        }
        let same = option.alternative()
            && gift.limit.is_none()
            && options.iter().any(|(other, cost)| {
                **cost == option
                    && matches!(other, OptionRef::Granted(other)
                        if !other.is_limited(txn))
            });
        if !same {
            options.push((OptionRef::Granted(Box::new(given)), Cow::Owned(option)));
        }
    }
    Ok(options)
}
