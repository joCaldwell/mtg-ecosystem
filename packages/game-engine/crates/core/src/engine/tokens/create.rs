//! Token creation batches, entry questions, payments, and replacement stamping.

use std::{collections::BTreeMap, sync::Arc};

use mtg_contracts::{
    CardFace, Definition, PredefinedToken, TokenRecipe,
    kir::{CounterKind, EventChange, Replacement, Rule, StaticEffect},
};

use super::{
    Entry, TokenIdentity, TokenOrigin, TokenTemplate, copies::token_copy_definition, settle_entry,
};
use crate::engine::{
    AttachmentHost, AttackDefender, BatchCause, CardId, CommittedBatch, CounterAmount, EntryAttack,
    EventFacts, EventGroup, Object, ObjectId, OccurrenceId, PlayerId, ProposedEvent, Quantity,
    RuleError, RulesTxn, TokenCreation, TokenCreationSpec, Zone, battlefield_entry,
    copiable_identity, entry_gift, kir, publish,
};

/// CR 119.4, 614.12a: the trial reserves life across all simultaneous
/// occurrences. Only its actual entrants authorize ordered payments.
#[derive(Clone, Default)]
pub struct TokenPayments {
    rows: Vec<(ObjectId, PlayerId, Quantity)>,
    settled: bool,
}

impl TokenPayments {
    fn events(&self) -> impl Iterator<Item = EventGroup> + '_ {
        self.rows
            .iter()
            .map(|(_, player, amount)| EventGroup::Occurrence {
                proposed: ProposedEvent::LoseLife {
                    player: *player,
                    amount: amount.clone(),
                },
            })
    }

    pub(in crate::engine) fn creation<'a>(
        &self,
        group: &'a EventGroup,
    ) -> Result<&'a EventGroup, String> {
        if !self.settled || self.rows.is_empty() {
            return Ok(group);
        }
        if let EventGroup::Ordered { children } = group
            && let Some((last, payments)) = children.split_last()
            && self.events().eq(payments.iter().cloned())
        {
            return Ok(last);
        }
        Err("invalid token entry payments".into())
    }
}

/// How a token enters attacking, and which of those made together it is.
type Attacking = (EntryAttack, mtg_view::TokenOf);

/// A token's face, whether it enters tapped, how it attacks, its counters and
/// what it enters attached to.
type TokenEntry<'a> = (
    CardFace,
    bool,
    Option<Attacking>,
    &'a [(CounterKind, Quantity)],
    Option<ObjectId>,
);

impl RulesTxn {
    #[inline]
    fn enter_token(
        &mut self,
        arg0: (&Self, u64),
        card: CardId,
        controller: PlayerId,
        identity: TokenIdentity,
        entry: TokenEntry<'_>,
    ) -> Result<Option<(ObjectId, Option<AttackDefender>)>, String> {
        enter_token(self, arg0, card, controller, identity, entry)
    }

    /// CR 111.1–2, 608.2f: each creator's share is a separate occurrence
    /// in the same batch. A zero count leaves no creation occurrence.
    #[inline]
    pub(in crate::engine) fn create_evaluated_tokens(
        &mut self,
        occurrences: Vec<ProposedEvent>,
        cause: (BatchCause, &kir::Task),
    ) -> Result<Vec<(OccurrenceId, EventFacts)>, String> {
        create_evaluated_tokens(self, occurrences, cause)
    }

    /// CR 111.1–3, 614.1, 614.16: replace the creation as a whole before
    /// allocating any identities. All entrants read the same prior and share
    /// one timestamp. The creating player owns and controls them.
    #[inline]
    pub(in crate::engine) fn apply_token_creation(
        &mut self,
        controller: PlayerId,
        source: Option<ObjectId>,
        count: u32,
        spec: &TokenCreationSpec,
        entry: (
            bool,
            Option<EntryAttack>,
            &[CounterAmount],
            Option<ObjectId>,
        ),
        common: Option<&Self>,
    ) -> Result<EventFacts, String> {
        apply_token_creation(self, controller, source, count, spec, entry, common)
    }

    #[inline]
    pub(in crate::engine) fn stamp_token_replacement(
        &mut self,
        actual: &EventFacts,
        key: copiable_identity::ValuesKey,
    ) -> Result<(), String> {
        stamp_token_replacement(self, actual, key)
    }
}

/// CR 303.4f-g, 119.4, 614.12a, 701.20a: the token's own entry questions,
/// asked of its controller on the common prior battlefield before it exists,
/// with the move loop's questions: an Aura's host, unless its creation says
/// what it is `attached` to (CR 303.4i), then its entry payment or
/// reveal. `paying` is the life this event's earlier tokens already pay.
/// `false`: an Aura with no legal host isn't created.
fn ask_token_entry(
    prior: &RulesTxn,
    draft: &Object,
    identity: &TokenIdentity,
    (attached, modifiers): (Option<ObjectId>, &mut battlefield_entry::EntryModifiers),
    paying: &mut TokenPayments,
) -> Result<bool, RuleError> {
    let (id, controller) = (draft.id, draft.controller);
    // CR 707.8a: the face the copy enters with up.
    let definition = entered_face(identity, id)?;
    let choice = RulesTxn::printed_entry_choice(definition);
    if definition.characteristics.has_subtype("Aura") {
        let preview = battlefield_entry::entry_preview(prior, draft, Some(identity))?;
        if let Some(hosts) = preview.entry_hosts(id, Some(controller))? {
            let named = attached.map(AttachmentHost::Object);
            if hosts.is_empty() || named.is_some_and(|host| !hosts.contains(&host)) {
                return Ok(false);
            }
            let host = match named {
                Some(host) => host,
                None => {
                    let question = kir::EntryQuestion::Attach { aura: id, hosts };
                    let kir::EntryAnswer::Attach { host } =
                        prior.token_entry_answer(id, controller, question)?
                    else {
                        return Err("expected an entry host".into());
                    };
                    host
                }
            };
            modifiers.attached_to = Some(host);
        }
    }
    let Some(choice) = choice else {
        return Ok(true);
    };
    if !prior.is_live(controller)
        || prior
            .prospective_entry(draft, Some(identity))?
            .printed_abilities_lost
    {
        return Ok(true);
    }
    let accepted = match choice {
        // Only an affordable payment is asked (CR 119.4). A later run of
        // this creation, after the life is lost, reads the given answer.
        battlefield_entry::EntryChoice::Life(amount) => {
            if paying.settled {
                modifiers.accepted = Some(paying.rows.iter().any(|(object, player, life)| {
                    (*object, *player, life) == (id, controller, &amount)
                }));
                return Ok(true);
            }
            let mut total = amount.clone();
            for (_, payer, reserved) in &paying.rows {
                if *payer == controller {
                    total.add(reserved);
                }
            }
            let question = kir::EntryQuestion::Pay { entrant: id };
            let answer = match prior.recorded_token_entry_answer(id, controller, question.clone()) {
                Some(answer) => Some(answer),
                None if prior.can_pay_entry_life(controller, &total)? => {
                    Some(prior.token_entry_answer(id, controller, question)?)
                }
                None => None,
            };
            match answer {
                Some(kir::EntryAnswer::Pay { pays: true }) => {
                    if !prior.can_pay_entry_life(controller, &total)? {
                        return Err("unaffordable token entry".into());
                    }
                    paying.rows.push((id, controller, amount));
                    true
                }
                Some(kir::EntryAnswer::Pay { pays: false }) | None => false,
                Some(_) => return Err("expected an entry payment answer".into()),
            }
        }
        // Asked even with no matching card, so the hidden hand stays hidden
        // (CR 400.2).
        battlefield_entry::EntryChoice::Reveal(filter) => {
            let cards = prior.entry_reveal_candidates(controller, id, &filter);
            let question = kir::EntryQuestion::Reveal { entrant: id, cards };
            match prior.token_entry_answer(id, controller, question)? {
                kir::EntryAnswer::Reveal { card } => card.is_some(),
                _ => return Err("expected an entry reveal answer".into()),
            }
        }
    };
    modifiers.accepted = Some(accepted);
    Ok(true)
}

fn entered_face(identity: &TokenIdentity, id: ObjectId) -> Result<&Definition, String> {
    identity
        .generated_definition()?
        .face(id.face)
        .ok_or_else(|| "token has no entered face".into())
}

fn enter_token(
    txn: &mut RulesTxn,
    (prior, timestamp): (&RulesTxn, u64),
    card: CardId,
    controller: PlayerId,
    identity: TokenIdentity,
    (face, tapped, attacking, counters, attached): TokenEntry<'_>,
) -> Result<Option<(ObjectId, Option<AttackDefender>)>, String> {
    // CR 707.8a: a copy of a double-faced permanent with its back face up
    // enters with its back face up.
    let id = ObjectId {
        face,
        card,
        incarnation: 0,
    };
    let mut modifiers = battlefield_entry::EntryModifiers {
        tapped,
        counters,
        ..Default::default()
    };
    let draft = prior.new_zone_object(
        id,
        controller,
        Zone::Battlefield,
        None,
        Some(timestamp),
        &modifiers,
    );
    let answer = ask_token_entry(
        prior,
        &draft,
        &identity,
        (attached, &mut modifiers),
        &mut txn.token_payments,
    );
    if !txn.defer_replacement(answer)? {
        return Ok(None);
    }
    let mut entrant = prior.new_zone_object(
        id,
        controller,
        Zone::Battlefield,
        None,
        Some(timestamp),
        &modifiers,
    );
    let settled = match entry_gift::take(txn, id) {
        Some(settled) => settled,
        None => {
            let entered = prior.enter_as_copy(id, &mut entrant, Some(&identity));
            let battlefield_entry::EntryCopy::Entered(copied) = txn.defer_replacement(entered)?
            else {
                // CR 303.4g: a token that would enter as a hostless Aura is
                // not created.
                return Ok(None);
            };
            let settled = entry_gift::settle(txn, (id, &entrant), Some(&identity), copied, &[]);
            let settled = txn.defer_replacement(settled)?;
            if entry_gift::may_ask(entered_face(&identity, id)?) {
                txn.settled_entries.push(settled.clone());
            }
            settled
        }
    };
    // CR 614.6, 111.1: a token only ever exists on the battlefield.
    if !settled.paid {
        return Ok(None);
    }
    let copied;
    (copied, modifiers.given) = settled.enter(&mut entrant);
    let replacements =
        prior.apply_entry_replacements(id, &mut entrant, &modifiers, Some(&identity), copied);
    for placed in txn.defer_replacement(replacements)? {
        txn.record_quantity(placed);
    }
    // CR 508.4: what it attacks is chosen as it enters, from the settled
    // entrant.
    let defender = match attacking {
        Some((attack, place)) => {
            let token = Some((&identity, place));
            txn.defer_replacement(prior.settle_entry_attack(&entrant, token, attack))?
        }
        None => None,
    };
    txn.insert_token_definition(card, controller, identity);
    txn.rules_mut().objects.insert(card, entrant);
    settle_entry(txn, id, Entry::Created)?;
    if let Some(defender) = defender {
        txn.enter_attacking(id, defender);
    }
    Ok(Some((id, defender)))
}

fn create_evaluated_tokens(
    txn: &mut RulesTxn,
    occurrences: Vec<ProposedEvent>,
    (cause, task): (BatchCause, &kir::Task),
) -> Result<Vec<(OccurrenceId, EventFacts)>, String> {
    let BatchCause::Instruction {
        stack_id, cursor, ..
    } = cause
    else {
        return Err("token creation outside an instruction".into());
    };
    // CR 614.12: all questions use the board before the wave. A later
    // occurrence can ask even if the first one has no entry ability.
    let mut asks = false;
    for event in &occurrences {
        if let ProposedEvent::CreateTokens { spec, .. } = event {
            asks |= match spec {
                TokenCreationSpec::Copy { original, .. } => {
                    let view = txn.token_copy_view(*original)?;
                    let entered = view
                        .definition
                        .face(view.face)
                        .ok_or("card has no selected face")?;
                    RulesTxn::printed_entry_choice(entered).is_some()
                        || entry_gift::may_ask(entered)
                }
                TokenCreationSpec::Recipe { token } => token
                    .abilities
                    .static_abilities
                    .iter()
                    .any(entry_gift::asks),
            };
        }
    }
    let mut group = EventGroup::Simultaneous { occurrences };
    let trial = match asks {
        true => {
            let mut trial = txn.fork();
            match trial.commit_step_batch(cause.clone(), group.clone(), task) {
                Ok(batch) => {
                    let (payments, reveals) = token_entry_payments(txn, &trial, &batch)?;
                    for (player, shown) in reveals {
                        let cards: Vec<_> = shown.iter().map(|(_, card)| *card).collect();
                        for (entrant, card) in shown {
                            let hand = Zone::Hand { owner: player };
                            publish::table_events::push_reveal(
                                txn,
                                kir::Shown::All,
                                player,
                                hand,
                                &[card],
                                Some(entrant),
                            )?;
                        }
                        txn.remember_revealed_hand_cards(player, &cards)?;
                    }
                    if payments != trial.token_payments.rows {
                        return Err("token payments differ from actual entrants".into());
                    }
                    txn.token_payments = TokenPayments {
                        rows: payments,
                        settled: true,
                    };
                    if !txn.token_payments.rows.is_empty() {
                        let mut children: Vec<_> = txn.token_payments.events().collect();
                        children.push(group);
                        group = EventGroup::Ordered { children };
                    }
                    txn.settled_entries = std::mem::take(&mut trial.settled_entries);
                    entry_gift::give(txn, &cause)?;
                    Some(created_tokens(&batch))
                }
                Err(error) => {
                    txn.replacement_request = trial.replacement_request.take();
                    txn.rules_mut().typed_fault = trial.state.rules.typed_fault.clone();
                    return Err(error);
                }
            }
        }
        false => None,
    };
    let batch = txn.commit_step_batch(cause, group, task)?;
    txn.token_payments = TokenPayments::default();
    if trial.is_some_and(|objects| objects != created_tokens(&batch)) {
        return Err("token entry answers changed between trial and creation".into());
    }
    // CR 111.1: stamp each identity with the instruction and node address
    // that created it, including members a replacement added.
    let origin = TokenOrigin {
        stack_id,
        key: if txn.entry(stack_id)?.source.is_some() {
            crate::engine::emblems::ProgramKey::Face(txn.printed_key(txn.entry(stack_id)?)?)
        } else {
            crate::engine::emblems::ProgramKey::of(txn, txn.entry(stack_id)?)?
        },
        instruction: cursor,
        path: task.path().to_vec(),
    };
    let identities = Arc::make_mut(&mut txn.rules_mut().tokens);
    for creation in batch
        .occurrences
        .iter()
        .filter_map(|row| row.actual.creation.as_ref())
    {
        for object in &creation.objects {
            identities
                .get_mut(&object.card)
                .ok_or("creation without token identity")?
                .origin = Some(origin.clone());
        }
    }
    Ok(batch
        .occurrences
        .into_iter()
        .map(|row| (row.id, row.actual))
        .collect())
}

fn created_tokens(batch: &CommittedBatch) -> Vec<ObjectId> {
    batch
        .occurrences
        .iter()
        .filter_map(|row| row.actual.creation.as_ref())
        .flat_map(|creation| creation.objects.iter().copied())
        .collect()
}

/// The life each created copy's controller pays (CR 119.4) and the cards
/// each reveals with its entrant (CR 701.20a), from the answers its trial
/// creation gave.
#[allow(clippy::type_complexity)]
fn token_entry_payments(
    txn: &RulesTxn,
    trial: &RulesTxn,
    batch: &CommittedBatch,
) -> Result<
    (
        Vec<(ObjectId, PlayerId, Quantity)>,
        BTreeMap<PlayerId, Vec<(ObjectId, ObjectId)>>,
    ),
    String,
> {
    let mut payments = vec![];
    let mut reveals = BTreeMap::<PlayerId, Vec<(ObjectId, ObjectId)>>::new();
    for creation in batch
        .occurrences
        .iter()
        .filter_map(|row| row.actual.creation.as_ref())
    {
        let player = creation.controller;
        for &object in &creation.objects {
            let definition = trial
                .state
                .rules
                .tokens
                .get(&object.card)
                .ok_or("created copy without token identity")?
                .generated_definition()?
                .face(object.face)
                .ok_or("created copy without its entered face")?;
            match RulesTxn::printed_entry_choice(definition) {
                Some(battlefield_entry::EntryChoice::Life(amount)) => {
                    let question = kir::EntryQuestion::Pay { entrant: object };
                    if txn.recorded_token_entry_answer(object, player, question)
                        == Some(kir::EntryAnswer::Pay { pays: true })
                    {
                        if !txn.is_live(player) || payments.iter().any(|(id, _, _)| *id == object) {
                            return Err("invalid token entry payer".into());
                        }
                        payments.push((object, player, amount));
                    }
                }
                Some(battlefield_entry::EntryChoice::Reveal(filter)) => {
                    let cards = txn.entry_reveal_candidates(player, object, &filter);
                    let question = kir::EntryQuestion::Reveal {
                        entrant: object,
                        cards,
                    };
                    if let Some(kir::EntryAnswer::Reveal { card: Some(card) }) =
                        txn.recorded_token_entry_answer(object, player, question)
                    {
                        reveals.entry(player).or_default().push((object, card));
                    }
                }
                None => {}
            }
        }
    }
    Ok((payments, reveals))
}

fn apply_token_creation(
    txn: &mut RulesTxn,
    controller: PlayerId,
    source: Option<ObjectId>,
    count: u32,
    spec: &TokenCreationSpec,
    (tapped, attacking, counters, attached): (
        bool,
        Option<EntryAttack>,
        &[CounterAmount],
        Option<ObjectId>,
    ),
    common: Option<&RulesTxn>,
) -> Result<EventFacts, String> {
    if !txn.is_live(controller) || count == 0 {
        return Err("invalid token creator or count".into());
    }
    let (original, token) = match spec {
        // CR 707.2: any present battlefield permanent, or a departed one's
        // last known facts (`token_copy_view`); which face is up, or
        // whether it is face down, is `copiable_values`' question.
        TokenCreationSpec::Copy { original, .. } => (Some(*original), None),
        TokenCreationSpec::Recipe { token } => {
            token.validate()?;
            if !token.evaluated() {
                return Err("token power and toughness not determined".into());
            }
            (None, Some(token.clone()))
        }
    };
    // CR 111.10: a predefined token is one whose whole recipe is its row's.
    let predefined = token.as_deref().and_then(PredefinedToken::of);
    let prior = common.ok_or("creation outside a simultaneous group")?;
    let timestamp = txn.allocate_timestamp(common)?;

    // CR 707.2, 707.8a, 708.2: a copy takes its original's copiable values
    // and enters with the same face up, or face up with the face-down values
    // of a face-down original; CR 707.9: its recipe's exceptions change
    // them. Any other token is face up on its front and has only its
    // recipe's values (CR 111.3-4), so its creator is not read.
    let (base, face, original_face_down, original_copy, copied_oracle_id) = match original {
        Some(original) => {
            let mut view = txn.token_copy_view(original)?;
            if let TokenCreationSpec::Copy { exceptions, .. } = spec {
                copiable_identity::change_definition(&mut view.definition, exceptions);
            }
            (
                Some(view.definition),
                view.face,
                view.face_down,
                view.copy,
                view.copied_oracle_id,
            )
        }
        None => (None, CardFace::Front, None, None, None),
    };
    let counters: Vec<_> = (counters.iter())
        .map(|given| (given.counter.clone(), given.amount.clone()))
        .collect();
    let mut objects = Vec::new();
    let mut attackers = Vec::new();

    for number in 1..=count {
        let place = mtg_view::TokenOf { number, of: count };
        let card = txn.next_token_card()?;
        let (spec, definition) = match spec {
            TokenCreationSpec::Copy { original, .. } => (
                TokenTemplate::TokenCopy {
                    original: *original,
                    original_face_down,
                    original_copy: original_copy.clone(),
                    copied_oracle_id: copied_oracle_id.clone(),
                },
                token_copy_definition(base.as_ref().ok_or("token copy has no original")?, card),
            ),
            TokenCreationSpec::Recipe { token } => (
                TokenTemplate::Recipe(token.as_ref().clone()),
                token.definition(format!("token:{}", card.0)),
            ),
        };
        if let Some((object, defender)) = txn.enter_token(
            (prior, timestamp),
            card,
            controller,
            TokenIdentity {
                source,
                spec,
                origin: None,
                replaced_by: None,
                definition: Some(definition),
            },
            (
                face,
                tapped,
                attacking.map(|attack| (attack, place)),
                &counters,
                attached,
            ),
        )? {
            objects.push(object);
            attackers.push(defender);
        }
    }
    // CR 508.4: each token's defender, recorded only for tokens created
    // attacking (`None` for one that entered but never attacks).
    if attacking.is_none() {
        attackers.clear();
    }
    Ok(EventFacts {
        creation: Some(TokenCreation {
            objects,
            controller,
            original,
            token,
            predefined,
            attacking: attackers,
        }),
        ..Default::default()
    })
}

/// CR 614.1a, 614.6: whether the face `key` names prints a creation
/// replacement whose substituted or added recipe made `created`.
pub(super) fn replacement_made(
    txn: &RulesTxn,
    key: copiable_identity::ValuesKey,
    created: &TokenRecipe,
) -> Result<bool, String> {
    Ok(txn
        .face_definition(key)?
        .static_abilities
        .iter()
        .any(|ability| match &ability.effect {
            StaticEffect::Rule {
                rule:
                    Rule::Replacement {
                        replacement:
                            Replacement {
                                change: EventChange::Tokens { change },
                                ..
                            },
                    },
                ..
            } => change.recipes().iter().any(|recipe| recipe.made(created)),
            _ => false,
        }))
}

/// CR 614.6: stamp the tokens one settled creation row made with the values
/// whose replacement recipe made them.
fn stamp_token_replacement(
    txn: &mut RulesTxn,
    actual: &EventFacts,
    key: copiable_identity::ValuesKey,
) -> Result<(), String> {
    let creation = actual
        .creation
        .as_ref()
        .ok_or("replaced creation without tokens")?;
    let identities = Arc::make_mut(&mut txn.rules_mut().tokens);
    for object in &creation.objects {
        identities
            .get_mut(&object.card)
            .ok_or("creation without token identity")?
            .replaced_by = Some(key);
    }
    Ok(())
}
