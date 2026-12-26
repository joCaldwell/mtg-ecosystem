//! Prospective entry previews, entering as a copy, and entry replacement/counter application.

use std::collections::{BTreeMap, BTreeSet};

use mtg_contracts::{
    Definition, Duration, KeywordAbility, KeywordList, StaticAbility,
    kir::{Amount, ChoiceBy, Cond, CounterKind, Scope, StaticEffect},
};

use super::{CopyAdditions, EntryCopy, EntryModifiers, ProspectiveEntry, ProspectiveEntryState};
use crate::engine::{
    Binder, CopiedValues, CopyEnd, FaceDown, Object, ObjectId, PlayerId, Quantity, ResolvedChange,
    ResolvedEffectKind, RuleError, RulesTxn, StackInstance, TargetEntity, Zone, condition,
    copiable_identity, effects, history_query, kir, replacement, tokens,
};

impl RulesTxn {
    /// CR 614.12: evaluate just this entrant on the common prior battlefield.
    /// The fork contains the intended incarnation, face, controller, status
    /// and modifications so far. No ID, history or knowledge is committed.
    /// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(in crate::engine) fn prospective_entry(
        &self,
        entrant: &Object,
        token: Option<&tokens::TokenIdentity>,
    ) -> Result<ProspectiveEntry, String> {
        prospective_entry(self, entrant, token)
    }

    /// CR 616.1c, 707.5, 303.4f: enter as a copy, then choose what a copied
    /// Aura enchants.
    #[inline]
    pub(in crate::engine) fn enter_as_copy(
        &self,
        previous: ObjectId,
        entrant: &mut Object,
        token: Option<&tokens::TokenIdentity>,
    ) -> Result<EntryCopy, RuleError> {
        enter_as_copy(self, previous, entrant, token)
    }

    #[inline]
    pub(in crate::engine) fn apply_entry_replacements(
        &self,
        previous: ObjectId,
        entrant: &mut Object,
        modifiers: &EntryModifiers,
        token: Option<&tokens::TokenIdentity>,
        copied: Option<CopyAdditions>,
    ) -> Result<Vec<replacement::QuantityApplication>, RuleError> {
        apply_entry_replacements(self, previous, entrant, modifiers, token, copied)
    }

    /// CR 122.6, 614.12, 614.16: an entrant's own entry counters of one kind
    /// as quantity replacements on this (pre-entry) battlefield modify them.
    /// They are produced by a replacement, so effect-only clauses match. The
    /// entrant is tested as it would exist under its incoming controller. A
    /// replacement from the entrant itself applies only if it affects only
    /// that permanent (CR 614.12); quantity statics affect a general set, so
    /// its own never see its entry. Its controller sees the entering card
    /// unless it comes from a hidden zone or is a token.
    #[inline]
    fn entry_counters(
        &self,
        previous: ObjectId,
        entrant: &Object,
        token: Option<&tokens::TokenIdentity>,
        counter: &CounterKind,
        amount: &Quantity,
        givers: &[&replacement::EntryGiver],
    ) -> Result<replacement::QuantityApplication, RuleError> {
        entry_counters(self, previous, entrant, token, counter, amount, givers)
    }

    #[inline]
    pub(in crate::engine) fn entry_draft(
        &self,
        object: ObjectId,
        controller: PlayerId,
        face_down: Option<FaceDown>,
        modifiers: &EntryModifiers,
    ) -> Result<Object, String> {
        entry_draft(self, object, controller, face_down, modifiers)
    }

    #[cfg(feature = "testkit")]
    #[inline]
    pub(crate) fn prospective_characteristics(
        &self,
        object: ObjectId,
        controller: PlayerId,
    ) -> Result<mtg_contracts::Characteristics, String> {
        prospective_characteristics(self, object, controller)
    }
}

fn prospective_entry(
    txn: &RulesTxn,
    entrant: &Object,
    token: Option<&tokens::TokenIdentity>,
) -> Result<ProspectiveEntry, String> {
    let preview = entry_preview(txn, entrant, token)?;
    Ok(ProspectiveEntry {
        characteristics: preview.derived_characteristics_with_sources(entrant.id, None)?,
        printed_abilities_lost: preview.printed_abilities_lost(entrant.id)?,
    })
}

pub(in crate::engine) fn entry_preview(
    txn: &RulesTxn,
    entrant: &Object,
    token: Option<&tokens::TokenIdentity>,
) -> Result<RulesTxn, String> {
    let mut preview = txn.fork();
    let previous = txn.state.rules.objects.get(&entrant.id.card).cloned();
    if let Some(spell) = previous.as_ref().filter(|o| o.zone == Zone::Stack) {
        preview.carry_spell_changes(spell.id, entrant.id)?;
    }
    preview.prospective_entry = Some(ProspectiveEntryState {
        entrant: entrant.id,
        previous,
    });
    if let Some(token) = token {
        preview.insert_token_definition(entrant.id.card, entrant.controller, token.clone());
    }
    preview
        .rules_mut()
        .objects
        .insert(entrant.id.card, entrant.clone());
    Ok(preview)
}

pub(in crate::engine) fn entry_definition<'a>(
    txn: &'a RulesTxn,
    entrant: &Object,
    token: Option<&'a tokens::TokenIdentity>,
) -> Result<&'a Definition, String> {
    Ok(
        if let Some(origin) = FaceDown::values(entrant.face_down, entrant.copy.as_ref()) {
            origin.definition(txn)?
        } else if let Some(CopiedValues::Card { key, .. }) = entrant.copy {
            // CR 707.5: the values it enters as a copy of.
            txn.face_definition(key)?
        } else if let Some(copy @ CopiedValues::Merged { .. }) = &entrant.copy {
            txn.copied_definition(entrant.id, None, Some(copy))?
                .current()?
        } else if let Some(token) = token {
            token.generated_definition()?
        } else {
            txn.proposal_definition(entrant.id, false)?
        },
    )
}

/// CR 707.5, 614.1c: the "enters as a copy" rule on `own`, the values a
/// permanent has before it becomes a copy.
pub(in crate::engine) fn own_entry_copy(own: &Definition) -> Option<(usize, &StaticEffect)> {
    own.static_abilities
        .iter()
        .map(|ability| &ability.effect)
        .enumerate()
        .find(|(_, effect)| matches!(effect, StaticEffect::EnterAsCopy { .. }))
}

/// The values that printed the "enters as a copy" rule `index` of `entrant`,
/// and its index there.
fn entry_rule_key(
    txn: &RulesTxn,
    entrant: &Object,
    index: usize,
) -> Result<(copiable_identity::ValuesKey, u32), String> {
    let index = u32::try_from(index).map_err(|_| "copy static index limit")?;
    match &entrant.copy {
        Some(CopiedValues::Card { key, .. }) => Ok((*key, index)),
        Some(copy @ CopiedValues::Merged { .. }) => txn
            .copied_definition(entrant.id, None, Some(copy))?
            .origin(copiable_identity::AbilityList::Statics, index),
        Some(CopiedValues::FaceDown { .. }) => Err("face-down copy rule".into()),
        None => Ok((copiable_identity::ValuesKey::of_spell(entrant.id), index)),
    }
}

fn enter_as_copy(
    txn: &RulesTxn,
    previous: ObjectId,
    entrant: &mut Object,
    token: Option<&tokens::TokenIdentity>,
) -> Result<EntryCopy, RuleError> {
    let mut definition = entry_definition(txn, entrant, token)?;
    // CR 616.1c, 707.5: entering as a copy is applied before any other
    // entry replacement, and the copied values bring their own (CR 707.6).
    // CR 614.12: a copied "enters as a copy" rule then applies in turn; a
    // face whose rule already applied doesn't apply again (CR 614.5).
    // CR 611.2a, 613.7: a layer lasts as long as the rule that made it
    // says, never as its copied values say (CR 707.2); when the timed
    // layers end in cleanup, the latest untimed one is in effect.
    let mut rule = own_entry_copy(definition);
    let mut untimed = None;
    let mut applied_keys = BTreeSet::new();
    let mut copying = None;
    let mut last = None;
    while let Some((
        static_index,
        StaticEffect::EnterAsCopy {
            choices,
            optional,
            exceptions,
            counters: extra,
            tapped,
            duration,
        },
    )) = rule
        && !txn
            .prospective_entry(entrant, token)?
            .printed_abilities_lost
    {
        let candidates = match choices {
            mtg_contracts::kir::SetExpr::Matching {
                zone: mtg_contracts::kir::ZoneExpr::Battlefield,
                filter,
            } => txn.entry_candidates(entrant, filter)?,
            cards => (txn
                .static_members((&*entrant).into(), cards, effects::ReadAt::Now, &[])?
                .iter())
            .map(|card| card.id)
            .filter(|id| id.card != entrant.id.card)
            .collect(),
        };
        let Some(original) = (!candidates.is_empty())
            .then(|| txn.entry_copy(previous, entrant.controller, candidates, *optional, copying))
            .transpose()?
            .flatten()
        else {
            break;
        };
        let mut values = CopiedValues::of(txn, original)?;
        // CR 614.12: bind the static before replacing this iteration's face.
        let (key, index) = entry_rule_key(txn, entrant, static_index)?;
        values.except(
            exceptions,
            (key, copiable_identity::static_clause(index)),
            None,
        )?;
        entrant.copy_ends = match duration {
            None => {
                untimed = Some(values.clone());
                None
            }
            Some(Duration::UntilEndOfTurn) => Some(CopyEnd {
                then: untimed.clone(),
            }),
        };
        entrant.copy = Some(values);
        // CR 614.17c-d, 616.1f: the changed draft may now be banned,
        // before another copy, attachment or entry cost can be chosen.
        if token.is_none() && txn.entry_forbidden(txn.current(previous)?.zone, entrant)? {
            return Ok(EntryCopy::Forbidden);
        }
        copying = Some(original);
        definition = entry_definition(txn, entrant, token)?;
        // CR 707.9e: a later copy effect undoes an earlier one's
        // additional effects.
        last = Some((extra, *tapped));
        rule = own_entry_copy(definition);
        if let Some((index, _)) = rule {
            let (key, _) = entry_rule_key(txn, entrant, index)?;
            rule = rule.filter(|_| applied_keys.insert(key));
        }
    }
    let Some((extra, tapped)) = last else {
        return Ok(EntryCopy::Entered(None));
    };
    // CR 303.4f: a copied Aura's controller chooses what it enchants as it
    // enters, from hosts read with the copy applied; with none it doesn't
    // enter (CR 303.4g).
    if entrant.attached_to.is_none()
        && let Some(hosts) =
            entry_preview(txn, entrant, token)?.entry_hosts(entrant.id, Some(entrant.controller))?
    {
        if hosts.is_empty() {
            return Ok(EntryCopy::Hostless);
        }
        let question = kir::EntryQuestion::Attach {
            aura: entrant.id,
            hosts,
        };
        let kir::EntryAnswer::Attach { host } =
            txn.token_entry_answer(entrant.id, entrant.controller, question)?
        else {
            return Err("expected an entry host".into());
        };
        entrant.attached_to = Some(host);
        entrant.attachment_timestamp = entrant.battlefield_entry_timestamp;
    }
    Ok(EntryCopy::Entered(Some((extra.clone(), tapped))))
}

fn apply_entry_replacements(
    txn: &RulesTxn,
    previous: ObjectId,
    entrant: &mut Object,
    modifiers: &EntryModifiers,
    token: Option<&tokens::TokenIdentity>,
    copied: Option<CopyAdditions>,
) -> Result<Vec<replacement::QuantityApplication>, RuleError> {
    let definition = entry_definition(txn, entrant, token)?;
    let mut counters = BTreeMap::<CounterKind, Quantity>::new();
    if let Some((extra, tapped)) = copied {
        // CR 707.9f: "if it's a creature" reads the copy as the other
        // exceptions leave it. CR 707.9e: these counters aren't copiable;
        // they join the entrant's own (CR 122.6).
        let copied = txn
            .copied_definition(entrant.id, None, entrant.copy.as_ref())?
            .characteristics()?;
        for row in extra {
            let is = (row.only.as_ref())
                .is_none_or(|only| only.matches_characteristics(&copied) == Some(true));
            if is {
                let amount = match &row.amount {
                    amount if amount.is_announced_x() => spell_x(txn, modifiers)?,
                    amount => amount
                        .as_fixed()
                        .cloned()
                        .ok_or("entry-copy counters are a number or X")?,
                };
                counters
                    .entry(row.counter.clone())
                    .or_default()
                    .add(&amount);
            }
        }
        entrant.tapped |= tapped;
    }
    let cast = resolving_cast(txn, previous, modifiers)?.map(|spell| spell.id);
    let rules = replacement::entry_rules(txn, entrant, token, definition, cast)?;
    entrant.tapped |= rules.tapped;
    for mark in rules.marks {
        entrant.marks.give(mark);
    }
    // CR 306.5b: intrinsic loyalty is independent of printed abilities.
    if let Some(loyalty) = &definition.characteristics.loyalty {
        counters
            .entry(CounterKind::Loyalty)
            .or_default()
            .add(loyalty);
    }
    // CR 122.6, 614.1c: the effect's counters join the entrant's own in
    // one placement per kind, whether or not the entrant has entry statics.
    let given = match modifiers.counted {
        Some(only) if !modifiers.counters.is_empty() => {
            let entering = txn.prospective_entry(entrant, token)?.characteristics;
            match only.matches_characteristics(&entering) {
                Some(true) => modifiers.counters,
                _ => &[],
            }
        }
        _ => modifiers.counters,
    };
    for (kind, count) in given.iter().chain(&modifiers.given) {
        counters.entry(kind.clone()).or_default().add(count);
    }
    // CR 400.7d, 707.10: only the cast spell that became this permanent
    // supplies its choices and riders. A spell copy has neither.
    if let Some(spell) = resolving_cast(txn, previous, modifiers)? {
        if txn.stack_entry_complete(spell) && !history_query::paid_options(txn, spell).is_empty() {
            entrant.completion_costs = Some(Box::new(
                history_query::CompletedSpell::from_entry(txn, spell)?.costs,
            ));
        }
        // CR 614.1c: what its permission says of the spell cast.
        for does in crate::engine::casting::follows(txn, spell)? {
            entrant.tapped |= does.tapped();
            for given in does.counters() {
                let amount = given
                    .amount
                    .as_fixed()
                    .ok_or("a fixed number of counters")?;
                (counters.entry(given.counter.clone()).or_default()).add(amount);
            }
        }
        // CR 106.6a, 614.12: each rider of the mana spent to cast it is
        // read now with the entrant as Source, once per unit.
        for row in spell.cast.iter().flat_map(|cast| &cast.mana_entry_counters) {
            let mut count = match &row.amount {
                Amount::History { query } => txn.read_history(
                    query,
                    history_query::HistoryContext {
                        source: Some(entrant.id),
                        ..history_query::HistoryContext::for_controller(entrant.controller)
                    },
                )?,
                amount => amount
                    .as_fixed()
                    .cloned()
                    .ok_or("unsupported entry-counter rider amount")?,
            };
            count.multiply(&row.units);
            if count > Quantity::zero() {
                counters.entry(row.kind.clone()).or_default().add(&count);
            }
        }
    }
    own_entry_statics(
        txn,
        previous,
        entrant,
        definition,
        modifiers,
        token,
        &mut counters,
    )?;
    if counters.is_empty() && rules.givers.is_empty() {
        return Ok(vec![]);
    }
    let timestamp = entrant.keyword_timestamp.ok_or("missing entry timestamp")?;
    place_entry_counters(
        txn,
        previous,
        entrant,
        token,
        counters,
        &rules.givers,
        timestamp,
    )
}

/// CR 122.1, 400.7: a move gives its successor one placement per kind, from
/// its own amount and the `givers` of that kind.
pub(in crate::engine) fn place_entry_counters(
    txn: &RulesTxn,
    previous: ObjectId,
    entrant: &mut Object,
    token: Option<&tokens::TokenIdentity>,
    mut counters: BTreeMap<CounterKind, Quantity>,
    givers: &[replacement::EntryGiver],
    timestamp: u64,
) -> Result<Vec<replacement::QuantityApplication>, RuleError> {
    for giver in givers {
        counters.entry(giver.kind.clone()).or_default();
    }
    let mut applied = Vec::with_capacity(counters.len());
    for (kind, count) in counters {
        let givers: Vec<_> = givers.iter().filter(|giver| giver.kind == kind).collect();
        let placed = txn.entry_counters(previous, entrant, token, &kind, &count, &givers)?;
        entrant.add_counters(&kind, &placed.amount, timestamp);
        applied.push(placed);
    }
    Ok(applied)
}

/// CR 614.12: the abilities other effects give `entrant` that change how it
/// enters, as it would exist on the battlefield.
fn given_entry_statics(
    txn: &RulesTxn,
    previous: ObjectId,
    entrant: &Object,
    token: Option<&tokens::TokenIdentity>,
) -> Result<Vec<StaticAbility>, String> {
    let summary = txn.static_summary();
    let of_spell = || {
        txn.state.rules.effects.iter().any(|effect| {
            matches!(&effect.kind, ResolvedEffectKind::Continuous { targets, changes, .. }
                if targets.contains(&previous)
                    && changes.iter().any(|c| matches!(c, ResolvedChange::GrantAbility { .. })))
        })
    };
    if !summary.unresolved && !summary.gives_statics && !of_spell() {
        return Ok(vec![]);
    }
    let preview = entry_preview(txn, entrant, token)?;
    Ok(preview
        .given_to_entrant(entrant)?
        .into_iter()
        .filter(|held| held.effect().replaces_only_own_entry())
        .map(|held| held.ability.clone())
        .collect())
}

/// CR 614.12a, 702.136b: the instances that ask whether `previous` takes its
/// counters, in the order they ask.
pub(in crate::engine) fn entry_counter_asks(
    txn: &RulesTxn,
    previous: ObjectId,
    controller: PlayerId,
) -> Result<Vec<u32>, String> {
    let draft = txn.entry_draft(previous, controller, None, &EntryModifiers::default())?;
    let definition = entry_definition(txn, &draft, None)?;
    let given = given_entry_statics(txn, previous, &draft, None)?;
    Ok((definition.static_abilities.iter().chain(&given).zip(0..))
        .filter(|(ability, _)| {
            matches!(
                ability.effect,
                StaticEffect::EntersWithCounters {
                    affects: Scope::Source,
                    instead: true,
                    ..
                }
            )
        })
        .map(|(_, instance)| instance)
        .collect())
}

/// The entrant's own entry statics: its entry choice and the counters it
/// enters with (CR 614.1c, 614.12, 715.3a).
fn own_entry_statics(
    txn: &RulesTxn,
    previous: ObjectId,
    entrant: &mut Object,
    definition: &Definition,
    modifiers: &EntryModifiers,
    token: Option<&tokens::TokenIdentity>,
    counters: &mut BTreeMap<CounterKind, Quantity>,
) -> Result<(), RuleError> {
    let given = given_entry_statics(txn, previous, entrant, token)?;
    if given.is_empty()
        && !definition.characteristics.is_saga()
        && !definition.static_abilities.iter().any(|ability| {
            matches!(
                ability.effect,
                StaticEffect::PayLifeOrEnterTapped { .. }
                    | StaticEffect::RevealOrEnterTapped { .. }
                    | StaticEffect::EntersWithCounters {
                        affects: Scope::Source,
                        ..
                    }
                    | StaticEffect::ChooseOnEntry { .. }
            )
        })
    {
        return Ok(());
    }
    let prospective = txn.prospective_entry(entrant, token)?;
    let lost = prospective.printed_abilities_lost;
    if lost && given.is_empty() {
        return Ok(());
    }
    if !modifiers.tapped
        && !lost
        && let Some(choice) = RulesTxn::printed_entry_choice(definition)
    {
        // CR 614.12a: an independently forced tapped entry doesn't cancel
        // the entrant's already offered payment.
        entrant.tapped |= match modifiers.accepted {
            Some(accepted) => !accepted,
            None if !txn.entry_choice_open(entrant.controller, previous, &choice)? => true,
            None => {
                return Err("payable entry requires a battlefield entry continuation".into());
            }
        };
    }
    // CR 614.12: the choices belong to this incoming incarnation. Any
    // unanswered request suspends the entire entry transaction.
    if !lost && definition.entry_choices().next().is_some() {
        let shown = |chooser: PlayerId| {
            txn.current(previous)
                .ok()
                .filter(|object| {
                    object.face_down.is_none()
                        && (!matches!(object.zone, Zone::Library { .. } | Zone::Hand { .. })
                            || matches!(object.zone, Zone::Hand { owner } if owner == chooser))
                })
                .map(|object| object.id)
        };
        let turn = txn.state.rules.turn.number;
        for choice in definition.entry_choices() {
            // CR 702.104a: or the player just chosen.
            let chooser = match &choice.chooser {
                ChoiceBy::Decision { player, .. } if let Some(link) = player.answer_link() => {
                    (txn.kept(&*entrant).player(link)).ok_or("no player was chosen on entry")?
                }
                _ => entrant.controller,
            };
            let picked = txn.chosen_on_entry(previous, chooser, shown(chooser), choice.clone())?;
            let hidden = choice.chooser.is_secret();
            entrant.keep(choice.link, hidden, turn, chooser, picked);
        }
    }
    // CR 122.6, 614.1c, 715.3a: these counters are part of the entry,
    // one contained placement per kind.
    let printed = match lost {
        true => &[][..],
        false => &definition.static_abilities,
    };
    for (instance, ability) in printed.iter().chain(&given).enumerate() {
        let gained;
        let (kind, count) = match &ability.effect {
            StaticEffect::EntersWithCounters {
                affects: Scope::Source,
                kind,
                amount,
                condition,
                keywords,
                instead,
            } => {
                gained = (keywords, *instead);
                // CR 400.7d, 614.12: only this entrant's spell can supply a
                // cast. Spell copies carry choices without a cast.
                let cast = resolving_cast(txn, previous, modifiers)?.map(|spell| spell.id);
                let history = |query| {
                    txn.read_history(
                        query,
                        history_query::HistoryContext {
                            cast,
                            entrant: Some(entrant),
                            ..history_query::HistoryContext::for_controller(entrant.controller)
                        },
                    )
                };
                if let Some(Cond::ChoseWord { of, word }) = condition {
                    if !txn.kept(&*entrant).has_word(of, word) {
                        continue;
                    }
                } else if let Some(condition) = condition {
                    let holds = match condition.entry_history_test() {
                        Some((query, cmp, value, positive)) => {
                            condition::compare(&history(query)?, cmp, value) == positive
                        }
                        None => txn.entry_condition(entrant, condition)?,
                    };
                    if !holds {
                        continue;
                    }
                }
                // CR 105.1, 903.8: a cast history is read like the condition;
                // an entry without a cast spent no mana. CR 614.12: other
                // dynamic amounts read the common prior, relative to the
                // incoming controller checked by entry_rules.
                let count = match amount {
                    Amount::History { query } => history(query)?,
                    amount if amount.is_announced_x() => spell_x(txn, modifiers)?,
                    Amount::Times { factor, of } if let Amount::History { query } = &**of => {
                        let mut count = history(query)?;
                        count.multiply(factor);
                        count
                    }
                    _ => Binder::holding(&*entrant, effects::ReadAt::Now).amount(txn, amount)?,
                };
                (kind, count)
            }
            _ => continue,
        };
        // CR 614.12a, 702.136b: each such ability asks before it enters.
        let (keywords, instead) = gained;
        let mut taken = None;
        if instead {
            let question = kir::EntryQuestion::Counters {
                entrant: previous,
                counter: kind.clone(),
                count: count.clone(),
                otherwise: keywords.clone(),
                instance: u32::try_from(instance).map_err(|_| "entry static limit")?,
            };
            let kir::EntryAnswer::Counters { taken: answer } =
                txn.token_entry_answer(previous, entrant.controller, question)?
            else {
                return Err("expected an answer about entry counters".into());
            };
            taken = Some(answer);
        }
        if taken != Some(true) {
            entrant.entered_with.extend(keywords.iter().map(|k| k.name));
        }
        if taken != Some(false) && count > Quantity::zero() {
            counters.entry(kind.clone()).or_default().add(&count);
        }
    }
    // CR 715.3a: one with read ahead enters with the chosen number instead.
    if !lost
        && prospective.characteristics.is_saga()
        && !definition.keywords.has(KeywordAbility::ReadAhead)
    {
        counters
            .entry(CounterKind::Lore)
            .or_default()
            .add(&1.into());
    }
    Ok(())
}

/// CR 107.3m: the X of the spell whose resolution causes this entry, zero for
/// any other entry.
fn spell_x(txn: &RulesTxn, modifiers: &EntryModifiers) -> Result<Quantity, String> {
    let spell = modifiers
        .resolving_spell
        .map(|id| txn.entry(id))
        .transpose()?;
    Ok(spell
        .and_then(|spell| spell.declaration.x.clone())
        .unwrap_or_default())
}

/// CR 400.7d, 608.3: the spell whose resolution makes `previous` enter.
/// Only it supplies its cast's facts; any other entry has none.
fn resolving_cast<'a>(
    txn: &'a RulesTxn,
    previous: ObjectId,
    modifiers: &EntryModifiers,
) -> Result<Option<&'a StackInstance>, String> {
    Ok(modifiers
        .resolving_spell
        .map(|id| txn.entry(id))
        .transpose()?
        .filter(|spell| spell.kind.is_spell() && spell.source == Some(previous)))
}

fn entry_counters(
    txn: &RulesTxn,
    previous: ObjectId,
    entrant: &Object,
    token: Option<&tokens::TokenIdentity>,
    counter: &CounterKind,
    amount: &Quantity,
    givers: &[&replacement::EntryGiver],
) -> Result<replacement::QuantityApplication, RuleError> {
    // CR 122.6a: the entering permanent's controller puts its counters on.
    let controller = (entrant.zone == Zone::Battlefield).then_some(entrant.controller);
    let seen = if controller.is_some() && txn.has_counter_rules()? {
        Some(entry_preview(txn, entrant, token)?)
    } else {
        None
    };
    let shown = txn.current(previous).ok().filter(|o| {
        o.face_down.is_none()
            && !matches!(o.zone, Zone::Hand { .. } | Zone::Library { .. })
            && !txn.state.rules.tokens.contains_key(&o.id.card)
    });
    replacement::replace_entry_quantity(
        txn,
        replacement::QuantityMember::Counters {
            holder: TargetEntity::Object { object: entrant.id },
            controller,
            placer: controller,
            counter,
            shown: shown.map(|o| o.id),
            damage_source: None,
            seen: seen.as_ref(),
        },
        amount,
        true,
        givers,
    )
}

fn entry_draft(
    txn: &RulesTxn,
    object: ObjectId,
    controller: PlayerId,
    face_down: Option<FaceDown>,
    modifiers: &EntryModifiers,
) -> Result<Object, String> {
    let id = ObjectId {
        incarnation: object
            .incarnation
            .checked_add(1)
            .ok_or("incarnation resource limit")?,
        ..object
    };
    Ok(txn.new_zone_object(
        id,
        controller,
        Zone::Battlefield,
        face_down,
        Some(txn.state.rules.timestamps.next()),
        modifiers,
    ))
}

#[cfg(feature = "testkit")]
fn prospective_characteristics(
    txn: &RulesTxn,
    object: ObjectId,
    controller: PlayerId,
) -> Result<mtg_contracts::Characteristics, String> {
    let current = txn.current(object)?;
    let entrant = txn.entry_draft(
        object,
        controller,
        current.face_down.filter(|_| current.zone == Zone::Stack),
        &EntryModifiers::default(),
    )?;
    Ok(txn.prospective_entry(&entrant, None)?.characteristics)
}
