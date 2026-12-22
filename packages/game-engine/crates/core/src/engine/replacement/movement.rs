//! CR 400.6, 614.5–6, 616: settle a zone proposal and retain only applied rules.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::engine::{battlefield_entry, events::MoveContext, tokens::TokenIdentity};
use mtg_contracts::kir::{
    Destination, EventChange, MoveCause, ObjectDesignation, Pred, ReplacedEvent, Replacement,
    Scope, StaticRule, ZoneExpr,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveOffer {
    address: Option<MoveAddress>,
    pub member: u32,
    pub original: Zone,
    pub proposed: Zone,
    pub applied: Vec<ReplacementKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    printed: Option<PrintedStatic>,
    pub commander_declined: bool,
    pub commander_consent: bool,
    /// CR 903.9c: the merged permanent's component the consent is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<ObjectId>,
    pub candidates: Vec<MoveCandidate>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveAddress {
    batch_offset: u64,
    path: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveCandidate {
    pub key: ReplacementKey,
    pub destination: Zone,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    printed: Option<PrintedStatic>,
}

impl MoveOffer {
    fn new(address: Option<MoveAddress>, member: u32, original: Zone) -> Self {
        Self {
            address,
            member,
            original,
            proposed: original,
            applied: vec![],
            printed: None,
            commander_declined: false,
            commander_consent: false,
            component: None,
            candidates: vec![],
        }
    }

    pub(super) fn valid(&self) -> bool {
        let ordered = self
            .candidates
            .windows(2)
            .all(|pair| pair[0].order() < pair[1].order());
        let unique = self.applied.iter().collect::<BTreeSet<_>>().len() == self.applied.len();
        ordered
            && unique
            && if self.commander_consent {
                matches!(
                    self.candidates.as_slice(),
                    [MoveCandidate { key: COMMANDER, .. }]
                )
            } else {
                self.candidates.len() > 1
            }
            && self.candidates.iter().all(|candidate| {
                candidate.destination != self.proposed
                    && !self.applied.contains(&candidate.key)
                    && !(self.commander_declined && candidate.key == COMMANDER)
            })
    }
}

/// CR 903.9b: the owner's optional move to the command zone.
pub(super) const COMMANDER: ReplacementKey = ReplacementKey::Rule {
    rule: MoveRule::Commander,
};
const EXILE_ON_LEAVE: ReplacementKey = ReplacementKey::Rule {
    rule: MoveRule::ExileOnLeave,
};
const FINALITY: ReplacementKey = ReplacementKey::Rule {
    rule: MoveRule::Finality,
};

impl MoveCandidate {
    /// The offer's order: static abilities by source and printed ability,
    /// then installed effects by age, then the game rules.
    fn order(&self) -> (u8, Option<ObjectId>, Option<PrintedStatic>, ReplacementKey) {
        let source = self.key.as_static().map(|(source, _)| source);
        let group = match self.key {
            ReplacementKey::Effect { .. } => u8::from(source.is_none()),
            ReplacementKey::Rule { .. } => 2,
        };
        (group, source, self.printed, self.key)
    }

    pub(super) fn option<S: mtg_view::Space>(self) -> ReplacementOption<S> {
        ReplacementOption::Move {
            destination: self.destination,
            grants_play: matches!(
                self.key,
                ReplacementKey::Rule {
                    rule: MoveRule::Adventure { .. }
                }
            ),
        }
    }
}

pub(in crate::engine) fn settle_move(
    txn: &RulesTxn,
    object: ObjectId,
    original: Zone,
    context: MoveContext<'_>,
    entrant: Option<&Object>,
) -> Result<Option<ZoneRedirect>, RuleError> {
    settle_subject(txn, txn.current(object)?, original, context, entrant)
}

/// `subject` is the row that moves, or a merged permanent's without some of
/// its components.
pub(super) fn settle_subject(
    txn: &RulesTxn,
    subject: &Object,
    original: Zone,
    context: MoveContext<'_>,
    entrant: Option<&Object>,
) -> Result<Option<ZoneRedirect>, RuleError> {
    let owner = txn.state.rules.cards[&subject.id.card].owner;
    let controller = if matches!(subject.zone, Zone::Stack | Zone::Battlefield) {
        subject.controller
    } else {
        owner
    };
    settle_proposal(
        MoveOffer::new(address(txn, context)?, context.member, original),
        owner,
        controller,
        entrant,
        |proposed, entrant| move_candidates(txn, subject, owner, proposed, entrant, context),
        |chooser, offer| txn.replacement_answer(request(txn, chooser, subject, offer)),
    )
}

fn address(txn: &RulesTxn, context: MoveContext<'_>) -> Result<Option<MoveAddress>, String> {
    let Some((batch, path)) = context.occurrence else {
        return Ok(None);
    };
    Ok(Some(MoveAddress {
        batch_offset: batch
            .checked_sub(txn.step_first_batch.unwrap_or(batch))
            .ok_or("move proposal predates its rule step")?,
        path: path.to_vec(),
    }))
}

/// CR 903.9b-c: whether `component`'s owner puts that commander, one of the
/// objects `permanent` was, into the command zone instead of `proposed`.
pub(super) fn commander_consent(
    txn: &RulesTxn,
    permanent: &Object,
    component: ObjectId,
    (original, proposed): (Zone, Zone),
    context: MoveContext<'_>,
) -> Result<bool, RuleError> {
    let owner = txn.state.rules.cards[&component.card].owner;
    let mut offer = MoveOffer::new(address(txn, context)?, context.member, original);
    offer.proposed = proposed;
    offer.component = Some(component);
    offer.commander_consent = true;
    offer.candidates = vec![MoveCandidate {
        key: COMMANDER,
        destination: Zone::Command { owner },
        printed: None,
    }];
    match txn.replacement_answer(request(txn, owner, permanent, offer))? {
        ReplacementAnswer::Move { key } => Ok(key.is_some()),
        _ => Err("expected a commander replacement answer".into()),
    }
}

#[derive(Default)]
pub(in crate::engine) struct EntryRules {
    pub tapped: bool,
    pub additions: BTreeMap<CounterKind, Quantity>,
    /// CR 723.3a: settled once the entrant is live (`tokens::settle_entry`).
    pub prepared: bool,
}

/// CR 614.12, 616.1c, 707.5: cards and tokens share one lookahead,
/// after the destination and the entrant's copiable values have settled.
pub(in crate::engine) fn entry_rules(
    txn: &RulesTxn,
    draft: &Object,
    token: Option<&TokenIdentity>,
    own: &Definition,
) -> Result<EntryRules, String> {
    let mut rules = EntryRules::default();
    // CR 614.12: the entrant's own rule must affect only itself.
    // Other rules must already function in the common prior, even
    // when this event brings several permanents in simultaneously.
    let external = txn
        .battlefield_static_sources(None)
        .filter(|source| source.id.card != draft.id.card)
        .map(|source| txn.copiable_definition(source.id).map(|d| (source, d)));
    let sources = std::iter::once(Ok((draft, own))).chain(external);
    let mut lookahead = None;
    for source in sources {
        let (source, definition) = source?;
        let self_entry = source.id == draft.id;
        for ability in &definition.static_abilities {
            let affects = match &ability.effect {
                StaticEffect::EntersTapped { affects, .. } if !draft.tapped && !rules.tapped => {
                    affects
                }
                StaticEffect::EntersWithCounters { affects, .. } => affects,
                StaticEffect::EntersDesignated { .. } => &Scope::Source,
                _ => continue,
            };
            if self_entry != matches!(affects, Scope::Source) {
                continue;
            }
            let (preview, characteristics, controller) = match &mut lookahead {
                Some(view) => view,
                None => {
                    let preview = battlefield_entry::entry_preview(txn, draft, token)?;
                    let characteristics =
                        preview.structural_characteristics(draft.id)?.into_owned();
                    let controller = preview
                        .derived_controllers()?
                        .get(&draft.id)
                        .copied()
                        .ok_or("entry proposal has no controller")?;
                    lookahead.insert((preview, characteristics, controller))
                }
            };
            if !preview.static_matches(affects, source, draft, characteristics, *controller)?
                || preview.printed_abilities_lost(source.id)?
            {
                continue;
            }
            match &ability.effect {
                StaticEffect::EntersTapped { condition, .. } => {
                    rules.tapped = match condition {
                        Some(condition) => txn.entry_condition(draft, condition)?,
                        None => true,
                    };
                }
                StaticEffect::EntersWithCounters { kind, amount, .. } => {
                    // Own amounts and recipient filters must agree on "you".
                    if *controller != draft.controller {
                        return Err("entry counter controller differs from the proposal".into());
                    }
                    if !self_entry {
                        let count = amount
                            .as_fixed()
                            .ok_or("nonfixed external entry addition")?;
                        rules.additions.entry(kind.clone()).or_default().add(count);
                    }
                }
                StaticEffect::EntersDesignated { designation } => {
                    // CR 723.3c: the exile copy's controller is the
                    // entrant's, settled at insertion.
                    if *controller != draft.controller {
                        return Err("entry designation controller differs from the proposal".into());
                    }
                    if *designation != ObjectDesignation::Prepared {
                        return Err("unadmitted entry designation".into());
                    }
                    rules.prepared = true;
                }
                _ => unreachable!(),
            }
        }
    }
    Ok(rules)
}

fn settle_proposal(
    mut offer: MoveOffer,
    owner: PlayerId,
    controller: PlayerId,
    entry: Option<&Object>,
    mut applicable: impl FnMut(Zone, Option<&Object>) -> Result<Vec<MoveCandidate>, String>,
    mut answer: impl FnMut(PlayerId, MoveOffer) -> Result<ReplacementAnswer, RuleError>,
) -> Result<Option<ZoneRedirect>, RuleError> {
    loop {
        // CR 614.12: a battlefield proposal reads the incoming draft, not
        // the card in its current zone.
        let entrant = entry.filter(|_| offer.proposed == Zone::Battlefield);
        let mut candidates = applicable(offer.proposed, entrant)?;
        if candidates
            .iter()
            .any(|candidate| candidate.destination == offer.proposed)
        {
            return Err("move replacement leaves its proposal unchanged".into());
        }
        candidates.retain(|candidate| {
            if candidate.key == COMMANDER {
                !offer.commander_declined
            } else {
                !offer.applied.contains(&candidate.key)
            }
        });
        candidates.sort_by_key(MoveCandidate::order);
        // CR 616.1e: these are ordinary destination alternatives. Group
        // identical outcomes before offering a choice. Each alternative
        // in a group has the same applicability after the rewrite.
        let mut options = Vec::with_capacity(candidates.len());
        for candidate in candidates {
            if !options
                .iter()
                .any(|other: &MoveCandidate| other.option::<Rules>() == candidate.option::<Rules>())
            {
                options.push(candidate);
            }
        }
        let [first, rest @ ..] = options.as_slice() else {
            break;
        };
        let chosen = if rest.is_empty() {
            *first
        } else {
            let mut question = offer.clone();
            question.candidates = options.clone();
            let ReplacementAnswer::Move { key: Some(key) } = answer(controller, question)? else {
                return Err("expected a move replacement selection".into());
            };
            *options
                .iter()
                .find(|candidate| candidate.key == key)
                .ok_or("move replacement selection outside its offer")?
        };
        // CR 903.9b: offer the owner an optional replacement. If the
        // owner already chose command from multiple outcomes, that choice
        // supplied consent. Decline is kept only for this proposal state.
        if chosen.key == COMMANDER && (rest.is_empty() || controller != owner) {
            let mut question = offer.clone();
            question.commander_consent = true;
            question.candidates = vec![chosen];
            match answer(owner, question)? {
                ReplacementAnswer::Move { key: None } => {
                    offer.commander_declined = true;
                    continue;
                }
                ReplacementAnswer::Move {
                    key: Some(COMMANDER),
                } => {}
                _ => return Err("expected a commander replacement answer".into()),
            }
        }
        offer.proposed = chosen.destination;
        offer.applied.push(chosen.key);
        offer.printed = offer.printed.or(chosen.printed);
        offer.commander_declined = false;
    }
    Ok(if offer.applied.is_empty() {
        None
    } else {
        Some(ZoneRedirect {
            proposed_destination: offer.original,
            destination: offer.proposed,
            applied: offer.applied,
            printed: offer.printed,
        })
    })
}

fn request(txn: &RulesTxn, chooser: PlayerId, subject: &Object, offer: MoveOffer) -> OrderRequest {
    OrderRequest {
        chooser,
        holder: TargetEntity::Object { object: subject.id },
        shown: txn
            .handle_for(chooser, subject.id)
            .is_ok()
            .then_some(subject.id),
        choice: ReplacementChoice::Move { offer },
    }
}

fn move_candidates(
    txn: &RulesTxn,
    subject: &Object,
    owner: PlayerId,
    destination: Zone,
    entrant: Option<&Object>,
    context: MoveContext<'_>,
) -> Result<Vec<MoveCandidate>, String> {
    let mut rules = vec![];
    let mut add = |rule, destination| {
        rules.push(MoveCandidate {
            key: ReplacementKey::Rule { rule },
            destination,
            printed: None,
        });
    };
    let to_graveyard = matches!(destination, Zone::Graveyard { .. });
    if subject.zone == Zone::Stack
        && let Some(entry) = txn
            .state
            .rules
            .stack
            .iter()
            .chain(txn.state.rules.detached.values())
            .find(|entry| entry.kind.is_spell() && entry.source == Some(subject.id))
    {
        if destination != Zone::Exile
            && match entry.departure {
                StackDeparture::Unchanged => false,
                StackDeparture::ExileInsteadOfGraveyard => to_graveyard,
                StackDeparture::ExileOnLeaveStack => true,
            }
        {
            add(MoveRule::StackDeparture { stack: entry.id }, Zone::Exile);
        }
        if to_graveyard && context.completing_spell == Some(entry.id) {
            if txn.cast_as_adventure(entry)? {
                add(MoveRule::Adventure { stack: entry.id }, Zone::Exile);
            }
            // CR 702.88a, 707.10: only a card cast from its controller's hand
            // rebounds; a copy was never cast.
            if entry.cast_from
                == (Zone::Hand {
                    owner: entry.controller,
                })
                && !txn.is_spell_copy(entry)
                && txn.stack_definition(entry)?.rebound.is_some()
            {
                add(MoveRule::Rebound { stack: entry.id }, Zone::Exile);
            }
            if entry.paid.is_some()
                && !txn.is_spell_copy(entry)
                && let Some(paid) = &entry.selected_additional_costs
                && let definition = txn.stack_definition(entry)?
                && paid.iter().any(|key| {
                    (definition.cast_option(*key))
                        .is_some_and(|option| option.then == Some(CastDeparture::OwnerHand))
                })
            {
                add(MoveRule::Buyback { stack: entry.id }, Zone::Hand { owner });
            }
        }
    }
    if subject.zone == Zone::Battlefield
        && subject.exile_on_leave
        && !matches!(destination, Zone::Battlefield | Zone::Exile)
    {
        // CR 702.84a, 616.2: a proposal redirected to command still
        // counts as leaving for a destination other than exile.
        add(MoveRule::ExileOnLeave, Zone::Exile);
    }
    // CR 122.1h: one or more finality counters create a single effect.
    if subject.zone == Zone::Battlefield
        && to_graveyard
        && subject.counter_count(&CounterKind::Finality) > Quantity::zero()
    {
        add(MoveRule::Finality, Zone::Exile);
    }
    // CR 903.9c: a merged permanent's commander is asked about on its own.
    if subject.merged.is_empty()
        && txn
            .state
            .rules
            .commanders
            .history(subject.id.card)
            .is_some()
        && matches!(destination, Zone::Hand { owner: p } | Zone::Library { owner: p } if p == owner)
    {
        add(MoveRule::Commander, Zone::Command { owner });
    }
    if subject.zone == Zone::Battlefield && to_graveyard {
        for effect in &txn.state.rules.effects {
            let moves = matches!(
                &effect.kind,
                ResolvedEffectKind::Replacement { replacement, .. }
                    if matches!(replacement.event, ReplacedEvent::Move { .. })
            );
            if moves && {
                let mut before = txn.object_before(subject.id)?;
                before.merged.clone_from(&subject.merged);
                installed_move_matches(txn, effect, &before, destination)?
            } {
                rules.push(MoveCandidate {
                    key: ReplacementKey::Effect {
                        effect: EffectKey::Resolved { id: effect.id },
                    },
                    destination: Zone::Exile,
                    printed: None,
                });
            }
        }
    }
    if destination != Zone::Exile {
        printed_moves(
            txn,
            subject,
            destination,
            entrant,
            context.discard,
            &mut rules,
        )?;
    }
    Ok(rules)
}

fn printed_moves(
    txn: &RulesTxn,
    subject: &Object,
    destination: Zone,
    entrant: Option<&Object>,
    discard: bool,
    rules: &mut Vec<MoveCandidate>,
) -> Result<(), String> {
    // CR 113.6, 614.1a: the own-object rule may function in any zone.
    // The external rules in this slice function only on the battlefield.
    // Coalesce the two enumerations when the subject is itself a source.
    let external = matches!(destination, Zone::Graveyard { .. });
    let sources = std::iter::once(subject).chain(
        txn.battlefield_static_sources(None)
            .filter(|source| external && source.id != subject.id),
    );
    let token = txn.state.rules.tokens.get(&subject.id.card);
    let is_token = if subject.zone == Zone::Battlefield {
        txn.is_token_card(subject.components())
    } else {
        token.is_some_and(|token| token.is_token(subject))
    };
    for source in sources {
        // CR 614.12, 708.3: the entrant's own rules are those it would
        // have on the battlefield; a face-down draft has none.
        let own_entry = entrant.filter(|_| source.id == subject.id);
        let abilities = &match own_entry {
            Some(draft) => battlefield_entry::entry_definition(txn, draft, None)?,
            None => txn.copiable_definition(source.id)?,
        }
        .static_abilities;
        for (index, ability) in abilities.iter().enumerate() {
            let Some((affects, instead)) =
                printed_move(ability, subject.zone, destination, discard)
            else {
                continue;
            };
            let matches = match affects {
                Scope::Source => source.id == subject.id,
                Scope::Matching {
                    filter,
                    member: None,
                    zone: ZoneExpr::Battlefield,
                } if source.present_on_battlefield()
                    && (token.is_none() || is_token || subject.zone == Zone::Battlefield) =>
                {
                    matches_subject(
                        filter,
                        &MoveSubjectFacts::Live {
                            txn,
                            subject,
                            token: is_token,
                        },
                        source.controller,
                    )?
                }
                _ => false,
            };
            if matches
                && !match own_entry {
                    Some(draft) => battlefield_entry::entry_preview(txn, draft, None)?
                        .printed_abilities_lost(draft.id)?,
                    None => txn.printed_abilities_lost(source.id)?,
                }
            {
                let index = u32::try_from(index).map_err(|_| "static ability index")?;
                let (key, ability) = txn.static_origin(source.id, index)?;
                rules.push(MoveCandidate {
                    key: ReplacementKey::static_ability(source.id, index),
                    destination: instead,
                    printed: Some(PrintedStatic { key, ability }),
                });
            }
        }
    }
    Ok(())
}

fn printed_move(
    ability: &StaticAbility,
    origin: Zone,
    destination: Zone,
    discard: bool,
) -> Option<(&Scope, Zone)> {
    let StaticEffect::Rule {
        rule: StaticRule::Replacement { replacement },
        condition: None,
    } = &ability.effect
    else {
        return None;
    };
    let Replacement {
        event:
            ReplacedEvent::Move {
                object,
                from,
                to,
                cause,
            },
        change: EventChange::Destination {
            to: Destination::Exile { .. },
        },
        ..
    } = replacement
    else {
        return None;
    };
    // CR 702.35a: a discard-caused rule functions in hand and replaces only
    // a discard.
    let caused = match cause {
        None => true,
        Some(MoveCause::Discard) => discard && matches!(origin, Zone::Hand { .. }),
    };
    (caused
        && from.as_ref().is_none_or(|zone| zone_matches(origin, zone))
        && zone_matches(destination, to))
    .then_some((object, Zone::Exile))
}

/// CR 614.6, 701.9: the chosen cost retains its settled move. An external
/// rule may have left the battlefield since then, so read its printed rule
/// and the paid object's frozen facts instead of enumerating live rules.
pub(in crate::engine) fn paid_move_destination(
    txn: &RulesTxn,
    before: &ObjectBefore,
    movement: &MoveOutcome,
    proposed: Zone,
) -> Result<bool, String> {
    let Some(redirect) = &movement.redirect else {
        return Ok(movement.destination == proposed);
    };
    if redirect.proposed_destination != proposed
        || redirect.destination == proposed
        || redirect.destination != movement.destination
    {
        return Ok(false);
    }
    // CR 702.84a, 903.9b, 616.2: unearth still replaces a departure
    // redirected to command. Once redirected to exile neither rule applies.
    if let Zone::Hand { owner } = proposed {
        if before.zone != Zone::Battlefield || owner != before.owner {
            return Ok(false);
        }
        let commander = || {
            txn.state
                .rules
                .commanders
                .history(before.object.card)
                .is_some()
        };
        return Ok(match redirect.applied.as_slice() {
            [COMMANDER] => {
                commander()
                    && !before.exile_on_leave
                    && movement.destination == Zone::Command { owner }
            }
            [prior @ .., EXILE_ON_LEAVE] => {
                before.exile_on_leave
                    && movement.destination == Zone::Exile
                    && (prior.is_empty() || matches!(prior, [COMMANDER] if commander()))
            }
            _ => false,
        });
    }
    // CR 701.9a: every paid move from hand to a graveyard is a discard.
    let discard =
        matches!(before.zone, Zone::Hand { .. }) && matches!(proposed, Zone::Graveyard { .. });
    // CR 614.5: the admitted rules replace the graveyard move with exile,
    // where neither another exile redirect nor the commander rule applies.
    let source = match redirect.applied.as_slice() {
        [
            ReplacementKey::Effect {
                effect: EffectKey::StaticAbility { source, .. },
            },
        ] => source,
        [EXILE_ON_LEAVE]
            if before.zone == Zone::Battlefield && matches!(proposed, Zone::Graveyard { .. }) =>
        {
            return Ok(before.exile_on_leave && movement.destination == Zone::Exile);
        }
        [FINALITY]
            if before.zone == Zone::Battlefield && matches!(proposed, Zone::Graveyard { .. }) =>
        {
            return Ok(movement.destination == Zone::Exile
                && before.counters.iter().any(|stack| {
                    stack.kind == CounterKind::Finality && stack.count > Quantity::zero()
                }));
        }
        [
            ReplacementKey::Effect {
                effect: EffectKey::Resolved { id: effect },
            },
        ] if before.zone == Zone::Battlefield && matches!(proposed, Zone::Graveyard { .. }) => {
            let Some(row) = txn.state.rules.effects.iter().find(|row| row.id == *effect) else {
                return Ok(false);
            };
            return Ok(movement.destination == Zone::Exile
                && installed_move_matches(txn, row, before, proposed)?);
        }
        _ => return Ok(false),
    };
    // CR 113.7a, 707.2: the static ability of the values the source had
    // as it applied, a copied one's included.
    let Some(PrintedStatic { key, ability }) = redirect.printed else {
        return Ok(false);
    };
    let Some((affects, destination)) = txn
        .face_definition(key)?
        .static_abilities
        .get(ability as usize)
        .and_then(|ability| printed_move(ability, before.zone, proposed, discard))
    else {
        return Ok(false);
    };
    if destination != redirect.destination {
        return Ok(false);
    }
    Ok(match affects {
        Scope::Source => *source == before.object,
        Scope::Matching {
            member: None,
            filter,
            zone: ZoneExpr::Battlefield,
        } if matches!(proposed, Zone::Graveyard { .. })
            && (*source != before.object || before.zone == Zone::Battlefield) =>
        {
            let token = txn.is_token_card(before.components());
            matches_subject(
                filter,
                &MoveSubjectFacts::Before { before, token },
                before.controller,
            )?
        }
        _ => false,
    })
}
/// CR 611.2c, 614.6: both live moves and paid-cost replay read the
/// permanent immediately before the proposed event.
fn installed_move_matches(
    txn: &RulesTxn,
    effect: &effects::ResolvedEffect,
    before: &ObjectBefore,
    destination: Zone,
) -> Result<bool, String> {
    let ResolvedEffectKind::Replacement {
        replacement, bound, ..
    } = &effect.kind
    else {
        return Ok(false);
    };
    let (
        ReplacedEvent::Move {
            object, from, to, ..
        },
        EventChange::Destination {
            to: Destination::Exile { .. },
        },
    ) = (&replacement.event, &replacement.change)
    else {
        return Ok(false);
    };
    if from
        .as_ref()
        .is_some_and(|zone| !zone_matches(before.zone, zone))
        || !zone_matches(destination, to)
    {
        return Ok(false);
    }
    // CR 611.2c: the objects the instruction named, then the rest of what it
    // says about them.
    let filter = match object.named() {
        Some((of, rest)) => {
            if !bound.names(of, before.object) {
                return Ok(false);
            }
            std::borrow::Cow::Owned(Pred(rest.to_vec()))
        }
        None => object.filter().ok_or("unbound move replacement")?,
    };
    txn.declaration_predicate(
        &filter,
        effects::Holder::resolved(effect.origin.controller),
        &before.restored_object(),
        &before.characteristics,
        &before.keywords,
    )
}

fn zone_matches(proposed: Zone, zone: &ZoneExpr) -> bool {
    matches!(
        (proposed, zone),
        (Zone::Battlefield, ZoneExpr::Battlefield)
            | (Zone::Exile, ZoneExpr::Exile)
            | (Zone::Graveyard { .. }, ZoneExpr::Graveyards)
            | (Zone::Stack, ZoneExpr::Stack)
    )
}

enum MoveSubjectFacts<'a> {
    Live {
        txn: &'a RulesTxn,
        subject: &'a Object,
        token: bool,
    },
    Before {
        before: &'a ObjectBefore,
        token: bool,
    },
}

impl crate::query::ObjectFacts for MoveSubjectFacts<'_> {
    fn zone(&self) -> Zone {
        match self {
            Self::Live { subject, .. } => subject.zone,
            Self::Before { before, .. } => before.zone,
        }
    }
    fn controller(&self) -> PlayerId {
        match self {
            Self::Live { subject, .. } => subject.controller,
            Self::Before { before, .. } => before.controller,
        }
    }
    fn is_token(&self) -> crate::query::Tri {
        match self {
            Self::Live { token, .. } | Self::Before { token, .. } => (*token).into(),
        }
    }
}

impl crate::query::TryObjectFacts for MoveSubjectFacts<'_> {
    type Error = String;
    type Facts = Self;

    fn base(&self) -> &Self {
        self
    }
    fn try_structural(&self) -> Result<Option<std::borrow::Cow<'_, Characteristics>>, String> {
        Ok(match self {
            Self::Live { txn, subject, .. } => {
                if subject.exiled_face_down.is_some() {
                    return Ok(None);
                }
                Some(std::borrow::Cow::Owned(txn.characteristics(subject.id)?))
            }
            Self::Before { before, .. } => {
                Some(std::borrow::Cow::Borrowed(&before.characteristics))
            }
        })
    }
}

fn matches_subject(
    filter: &Pred,
    subject: &MoveSubjectFacts<'_>,
    you: PlayerId,
) -> Result<bool, String> {
    use crate::query::Tri;
    match crate::query::try_matches_pred(subject, you.into(), filter)? {
        Tri::Yes => Ok(true),
        Tri::No => Ok(false),
        Tri::Unknown => match subject {
            MoveSubjectFacts::Live { subject, .. } if subject.exiled_face_down.is_some() => {
                Ok(false)
            }
            _ => Err("unaudited move replacement filter".into()),
        },
    }
}
