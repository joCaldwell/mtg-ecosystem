//! Entry payment and reveal choices, suspended entry stepping, and entry validation.

use mtg_contracts::{
    Definition,
    kir::{Pred, StaticEffect},
};

use super::{EntryChoice, EntryModifiers, PendingEntry, named_face};
use crate::engine::{
    BatchCause, Candidate, Decision, DecisionSource, DecisionSourceKind, EventGroup, Flag, Frame,
    ObjectId, PendingInput, PlayerId, ProposedEvent, Quantity, Reason, Rules, RulesTxn, Shape,
    Slot, SlotRole, StackId, Zone, cast_uses, casting, events::EntryOverride, kir,
    permission_riders, publish, replacement,
};

enum EntryPayment {
    NoneRequired,
    ForceTapped,
    Declined,
    Paid { player: PlayerId, amount: Quantity },
    Revealed { player: PlayerId, card: ObjectId },
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn entry_choice(
        &self,
        object: ObjectId,
    ) -> Result<Option<EntryChoice>, String> {
        entry_choice(self, object)
    }

    #[inline]
    pub(in crate::engine) fn printed_entry_choice(definition: &Definition) -> Option<EntryChoice> {
        printed_entry_choice(definition)
    }

    #[inline]
    pub(in crate::engine) fn entry_life_cost(
        &self,
        object: ObjectId,
    ) -> Result<Option<Quantity>, String> {
        entry_life_cost(self, object)
    }

    #[inline]
    pub(in crate::engine) fn can_pay_entry_life(
        &self,
        controller: PlayerId,
        amount: &Quantity,
    ) -> Result<bool, String> {
        can_pay_entry_life(self, controller, amount)
    }

    /// CR 701.20a, 614.12: the cards of the incoming controller's hand that
    /// `entrant`'s reveal could show, in object order. The entrant itself
    /// is entering, so it is never one of them.
    #[inline]
    pub(in crate::engine) fn entry_reveal_candidates(
        &self,
        controller: PlayerId,
        entrant: ObjectId,
        filter: &Pred,
    ) -> Vec<ObjectId> {
        entry_reveal_candidates(self, controller, entrant, filter)
    }

    /// Whether `entrant`'s entry choice is offered now. A live controller is
    /// always asked about a reveal, even with no matching card (Decline is
    /// then the only option), so whether the entry waits never discloses
    /// the hidden hand (CR 400.2, 701.20a).
    #[inline]
    pub(in crate::engine) fn entry_choice_open(
        &self,
        controller: PlayerId,
        _entrant: ObjectId,
        choice: &EntryChoice,
    ) -> Result<bool, String> {
        entry_choice_open(self, controller, _entrant, choice)
    }

    /// CR 701.20a, 614.12: decline, or pick the one hand card to reveal as
    /// `entrant` enters. An existing entrant is the slot's subject; only the
    /// controller sees the offered hand cards, possibly none.
    #[inline]
    pub(in crate::engine) fn entry_reveal_decision(
        &self,
        controller: PlayerId,
        entrant: Option<ObjectId>,
        cards: &[ObjectId],
    ) -> Decision<Rules> {
        entry_reveal_decision(self, controller, entrant, cards)
    }

    /// The open entry decision for `entrant`, when its controller can make it.
    #[inline]
    pub(in crate::engine) fn entry_choice_decision(
        &self,
        controller: PlayerId,
        entrant: ObjectId,
        choice: &EntryChoice,
    ) -> Result<Option<Decision<Rules>>, String> {
        entry_choice_decision(self, controller, entrant, choice)
    }

    /// The reveal an answered entry reveal decision chose: `None` when
    /// declined, otherwise one of the offered hand cards.
    #[inline]
    pub(in crate::engine) fn entry_reveal_answer(
        input: &PendingInput,
        cards: &[ObjectId],
    ) -> Result<Option<ObjectId>, String> {
        entry_reveal_answer(input, cards)
    }

    /// Own a battlefield move until the entry decision and the move are complete.
    /// The calling rule resumes only after the entire entry batch commits.
    /// A forced tapped entry still offers an open entry choice and enters
    /// tapped either way (CR 614.1c, 614.12).
    #[inline]
    pub fn begin_battlefield_entry(
        &mut self,
        object: ObjectId,
        cause: BatchCause,
        resume: Frame,
        force_tapped: bool,
    ) -> Result<(), String> {
        begin_battlefield_entry(self, object, cause, resume, force_tapped)
    }

    /// The entering card its controller decides about while the entry
    /// waits, even from a hidden zone; nobody else sees it.
    #[inline]
    pub(in crate::engine) fn battlefield_entry_visible(
        &self,
        viewer: PlayerId,
        object: ObjectId,
    ) -> bool {
        battlefield_entry_visible(self, viewer, object)
    }

    #[inline]
    pub(in crate::engine) fn battlefield_entry_payment_source(
        &self,
        viewer: PlayerId,
        entry: &PendingEntry,
    ) -> Option<DecisionSource> {
        battlefield_entry_payment_source(self, viewer, entry)
    }

    #[inline]
    pub(in crate::engine) fn battlefield_entry_request(
        &self,
        entry: &PendingEntry,
    ) -> Result<Option<Decision<Rules>>, String> {
        battlefield_entry_request(self, entry)
    }

    #[inline]
    pub(in crate::engine) fn battlefield_entry_step(
        &mut self,
        entry: PendingEntry,
    ) -> Result<(), String> {
        battlefield_entry_step(self, entry)
    }

    #[inline]
    fn finish_battlefield_entry(
        &mut self,
        object: ObjectId,
        cause: BatchCause,
        resume: Frame,
        payment: EntryPayment,
        force_tapped: bool,
    ) -> Result<(), String> {
        finish_battlefield_entry(self, object, cause, resume, payment, force_tapped)
    }

    #[inline]
    pub(in crate::engine) fn validate_battlefield_entry(&self) -> Result<(), String> {
        validate_battlefield_entry(self)
    }
}

fn entry_choice(txn: &RulesTxn, object: ObjectId) -> Result<Option<EntryChoice>, String> {
    let current = txn
        .state
        .rules
        .objects
        .get(&object.card)
        .filter(|current| current.id.incarnation == object.incarnation)
        .ok_or("missing prospective entry object")?;
    let face_down = current.face_down.filter(|_| current.zone == Zone::Stack);
    let definition = if let Some(origin) = face_down {
        origin.definition(txn)?
    } else {
        txn.proposal_definition(object, false)?
    };
    let Some(choice) = RulesTxn::printed_entry_choice(definition) else {
        return Ok(None);
    };
    let entrant = txn.entry_draft(
        object,
        current.controller,
        face_down,
        &EntryModifiers::default(),
    )?;
    Ok((!txn
        .prospective_entry(&entrant, None)?
        .printed_abilities_lost)
        .then_some(choice))
}

fn printed_entry_choice(definition: &Definition) -> Option<EntryChoice> {
    definition
        .static_abilities
        .iter()
        .find_map(|ability| match &ability.effect {
            StaticEffect::PayLifeOrEnterTapped { amount } => {
                Some(EntryChoice::Life(amount.clone()))
            }
            StaticEffect::RevealOrEnterTapped { filter } => {
                Some(EntryChoice::Reveal(filter.clone()))
            }
            _ => None,
        })
}

fn entry_life_cost(txn: &RulesTxn, object: ObjectId) -> Result<Option<Quantity>, String> {
    Ok(match txn.entry_choice(object)? {
        Some(EntryChoice::Life(amount)) => Some(amount),
        _ => None,
    })
}

fn can_pay_entry_life(
    txn: &RulesTxn,
    controller: PlayerId,
    amount: &Quantity,
) -> Result<bool, String> {
    Ok(txn.is_live(controller) && txn.can_pay_life(controller, amount)?)
}

fn entry_reveal_candidates(
    txn: &RulesTxn,
    controller: PlayerId,
    entrant: ObjectId,
    filter: &Pred,
) -> Vec<ObjectId> {
    if !txn.is_live(controller) {
        return vec![];
    }
    let mut cards: Vec<_> = txn
        .state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == (Zone::Hand { owner: controller })
                && o.id.card != entrant.card
                && crate::query::matches_pred(&txn.object_facts(o), controller, filter).is_yes()
        })
        .map(|o| o.id)
        .collect();
    cards.sort();
    cards
}

fn entry_choice_open(
    txn: &RulesTxn,
    controller: PlayerId,
    _entrant: ObjectId,
    choice: &EntryChoice,
) -> Result<bool, String> {
    Ok(match choice {
        EntryChoice::Life(amount) => txn.can_pay_entry_life(controller, amount)?,
        EntryChoice::Reveal(_) => txn.is_live(controller),
    })
}

fn entry_reveal_decision(
    txn: &RulesTxn,
    controller: PlayerId,
    entrant: Option<ObjectId>,
    cards: &[ObjectId],
) -> Decision<Rules> {
    let mut candidates = vec![Candidate::Flag {
        flag: Flag::Decline,
    }];
    candidates.extend(entrant.map(|object| Candidate::Object { object }));
    let first = candidates.len() as u32;
    candidates.extend(
        cards
            .iter()
            .map(|object| Candidate::Object { object: *object }),
    );
    let mut allowed = vec![0];
    allowed.extend(first..candidates.len() as u32);
    txn.decision(
        controller,
        Reason::OptionalEffect,
        candidates,
        Shape::Pick {
            slots: vec![Slot {
                role: SlotRole::Choice,
                subject: entrant.map(|_| 1),
                allowed,
                min: 1,
                max: 1,
                repeat: false,
            }],
            rules: vec![],
        },
    )
}

fn entry_choice_decision(
    txn: &RulesTxn,
    controller: PlayerId,
    entrant: ObjectId,
    choice: &EntryChoice,
) -> Result<Option<Decision<Rules>>, String> {
    Ok(match choice {
        // CR 119.4, 614.1c: the choice remains even if entry is forced tapped.
        // https://magic.wizards.com/en/news/feature/lorwyn-eclipsed-release-notes
        EntryChoice::Life(amount) => txn
            .can_pay_entry_life(controller, amount)?
            .then(|| txn.optional_effect_decision(controller, Some(entrant))),
        EntryChoice::Reveal(filter) => {
            let cards = txn.entry_reveal_candidates(controller, entrant, filter);
            txn.is_live(controller)
                .then(|| txn.entry_reveal_decision(controller, Some(entrant), &cards))
        }
    })
}

fn entry_reveal_answer(
    input: &PendingInput,
    cards: &[ObjectId],
) -> Result<Option<ObjectId>, String> {
    match input.one()? {
        Candidate::Flag {
            flag: Flag::Decline,
        } => Ok(None),
        Candidate::Object { object } if cards.contains(object) => Ok(Some(*object)),
        _ => Err("invalid entry reveal answer".into()),
    }
}

fn begin_battlefield_entry(
    txn: &mut RulesTxn,
    object: ObjectId,
    cause: BatchCause,
    resume: Frame,
    force_tapped: bool,
) -> Result<(), String> {
    // CR 305.1, 110.2a: a played land enters under the player who played
    // it, who may not own it (a card played from exile).
    let controller = match cause {
        BatchCause::LandPlay { player, .. } => player,
        _ => txn.current(object)?.controller,
    };
    let face = named_face(object, &cause);
    let open = match txn.entry_choice(ObjectId { face, ..object })? {
        Some(choice) => txn.entry_choice_open(controller, object, &choice)?,
        None => false,
    };
    if open {
        let resume = txn.save_frame(resume);
        txn.rules_mut().frame = Frame::BattlefieldEntry {
            entry: Box::new(PendingEntry {
                object,
                controller,
                cause,
                resume,
                force_tapped,
            }),
        };
        return Ok(());
    }
    let payment = if force_tapped {
        EntryPayment::ForceTapped
    } else {
        EntryPayment::NoneRequired
    };
    txn.finish_battlefield_entry(object, cause, resume, payment, force_tapped)
}

/// Read the same prospective face and external tap rules as the entry event.
pub(in crate::engine) fn entry_offer(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: ObjectId,
) -> Option<(EntryChoice, bool)> {
    let (face, forced) = match &txn.state.rules.frame {
        Frame::BattlefieldEntry { entry } if entry.object == object => {
            (entry.entrant(), entry.force_tapped)
        }
        _ => (object, false),
    };
    let choice = txn.entry_choice(face).ok()??;
    let draft = txn
        .entry_draft(face, viewer, None, &EntryModifiers::default())
        .ok()?;
    let definition = txn.proposal_definition(face, false).ok()?;
    Some((
        choice,
        forced
            || replacement::entry_rules(txn, &draft, None, definition, None)
                .ok()?
                .tapped,
    ))
}

fn battlefield_entry_visible(txn: &RulesTxn, viewer: PlayerId, object: ObjectId) -> bool {
    matches!(&txn.state.rules.frame, Frame::BattlefieldEntry { entry }
            if entry.controller == viewer && entry.object == object)
}

fn battlefield_entry_payment_source(
    txn: &RulesTxn,
    viewer: PlayerId,
    entry: &PendingEntry,
) -> Option<DecisionSource> {
    if viewer != entry.controller {
        return None;
    }
    // Bind the explanation to the card's current handle and use the
    // prospective face only for its printed name and entry cost.
    let face = entry.entrant();
    let definition = txn.proposal_definition(face, txn.is_face_down(face)).ok()?;
    let consequence = if entry.force_tapped {
        "It enters tapped either way."
    } else {
        "It enters tapped if you decline."
    };
    let question = match txn.entry_choice(face).ok()?? {
        EntryChoice::Life(amount) => {
            format!("Pay {amount} life as {} enters?", definition.name)
        }
        EntryChoice::Reveal(_) => format!(
            "Reveal a qualifying card from your hand as {} enters?",
            definition.name
        ),
    };
    Some(DecisionSource {
        kind: DecisionSourceKind::Effect,
        oracle_id: definition.oracle_id.clone(),
        object: Some(txn.handle_for(viewer, entry.object).ok()?),
        ability: None,
        text: format!("{question} {consequence}"),
    })
}

fn battlefield_entry_request(
    txn: &RulesTxn,
    entry: &PendingEntry,
) -> Result<Option<Decision<Rules>>, String> {
    if txn.current(entry.object).is_err() || !txn.is_live(entry.controller) {
        return Ok(None);
    }
    let choice = txn
        .entry_choice(entry.entrant())?
        .ok_or("missing entry choice")?;
    txn.entry_choice_decision(entry.controller, entry.object, &choice)
}

fn battlefield_entry_step(txn: &mut RulesTxn, entry: PendingEntry) -> Result<(), String> {
    let resume = txn.saved_frame(entry.resume)?.clone();
    let input = txn.rules_mut().pending.take();
    if txn.current(entry.object).is_err() || !txn.is_live(entry.controller) {
        txn.rules_mut().frame = resume;
        return Ok(());
    }
    let choice = txn
        .entry_choice(entry.entrant())?
        .ok_or("missing entry choice")?;
    let payment = if txn.entry_choice_open(entry.controller, entry.object, &choice)? {
        let input = input.ok_or("missing entry decision")?;
        if input.player != entry.controller {
            return Err("wrong entering controller".into());
        }
        match choice {
            EntryChoice::Life(amount) => {
                if input.flag(Flag::Accept)? {
                    EntryPayment::Paid {
                        player: entry.controller,
                        amount,
                    }
                } else {
                    EntryPayment::Declined
                }
            }
            EntryChoice::Reveal(filter) => {
                let cards = txn.entry_reveal_candidates(entry.controller, entry.object, &filter);
                match RulesTxn::entry_reveal_answer(&input, &cards)? {
                    Some(card) => EntryPayment::Revealed {
                        player: entry.controller,
                        card,
                    },
                    None => EntryPayment::Declined,
                }
            }
        }
    } else {
        EntryPayment::Declined
    };
    txn.finish_battlefield_entry(
        entry.object,
        entry.cause,
        resume,
        payment,
        entry.force_tapped,
    )
}

fn finish_battlefield_entry(
    txn: &mut RulesTxn,
    object: ObjectId,
    cause: BatchCause,
    resume: Frame,
    payment: EntryPayment,
    force_tapped: bool,
) -> Result<(), String> {
    let mut children = vec![];
    if let EntryPayment::Paid { player, amount } = &payment {
        children.push(EventGroup::Occurrence {
            proposed: ProposedEvent::LoseLife {
                player: *player,
                amount: amount.clone(),
            },
        });
    }
    // CR 701.20a: the revealed card stays in its owner's hand, publicly
    // known there by identity.
    if let EntryPayment::Revealed { player, card } = &payment {
        let hand = Zone::Hand { owner: *player };
        publish::table_events::push_reveal(
            txn,
            kir::Shown::All,
            *player,
            hand,
            &[*card],
            Some(object),
        )?;
        txn.remember_revealed_hand_cards(*player, &[*card])?;
    }
    children.push(EventGroup::Occurrence {
        proposed: ProposedEvent::Move {
            object,
            destination: Zone::Battlefield,
        },
    });
    let land_play = matches!(cause, BatchCause::LandPlay { .. });
    // CR 608.2g: a land played as an instruction resolves continues that
    // resolution; no state-based action or priority comes between.
    let priority_land_play = land_play && matches!(resume, Frame::Priority);
    let mut under = None;
    if let BatchCause::LandPlay {
        player, permission, ..
    } = &cause
    {
        children.push(EventGroup::Occurrence {
            proposed: ProposedEvent::LandPlayed { player: *player },
        });
        under = permission.clone().map(|id| (*player, id));
    }
    txn.rules_mut().frame = resume;
    match payment {
        EntryPayment::NoneRequired if !land_play => {
            txn.commit_batch(cause, children.pop().ok_or("missing entry move")?)?;
        }
        EntryPayment::NoneRequired => {
            txn.commit_batch(cause, EventGroup::Ordered { children })?;
        }
        EntryPayment::ForceTapped
        | EntryPayment::Declined
        | EntryPayment::Paid { .. }
        | EntryPayment::Revealed { .. } => {
            let entry = EntryOverride {
                tapped: force_tapped,
                accepted: (!force_tapped).then_some(matches!(
                    payment,
                    EntryPayment::Paid { .. } | EntryPayment::Revealed { .. }
                )),
                ..EntryOverride::default()
            };
            txn.commit_entry_batch(cause, EventGroup::Ordered { children }, &[(object, entry)])?;
        }
    }
    if let Some((player, id)) = under {
        let land = txn.object_id(object.card).ok_or("missing played land")?;
        cast_uses::spend_permission(txn, player, &id, land)?;
        if let Some(ability) = cast_uses::StaticPlace::of_permission(&id) {
            // CR 611.2: an effect names what made it by a stack entry; a land
            // play has none (CR 305.1), so it takes the next one's number.
            let id = StackId(txn.state.rules.next_stack_id);
            txn.rules_mut().next_stack_id =
                (id.0.checked_add(1)).ok_or("stack ID resource limit")?;
            permission_riders::give(txn, ability, player, land, id)?;
        }
    }
    if priority_land_play {
        txn.rules_mut().passes.clear();
        txn.stabilize()?;
    }
    Ok(())
}

#[cfg(feature = "testkit")]
std::thread_local! {
    static ALLOW_FIXTURE_ENTRY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(feature = "testkit")]
pub(crate) fn with_fixture_entry_allowed<R>(f: impl FnOnce() -> R) -> R {
    ALLOW_FIXTURE_ENTRY.with(|flag| {
        let prev = flag.replace(true);
        struct Reset(bool);
        impl Drop for Reset {
            fn drop(&mut self) {
                ALLOW_FIXTURE_ENTRY.with(|f| f.set(self.0));
            }
        }
        let _reset = Reset(prev);
        f()
    })
}

#[cfg(feature = "testkit")]
fn fixture_entry_allowed() -> bool {
    ALLOW_FIXTURE_ENTRY.with(std::cell::Cell::get)
}

#[cfg(not(feature = "testkit"))]
fn fixture_entry_allowed() -> bool {
    false
}

fn validate_battlefield_entry(txn: &RulesTxn) -> Result<(), String> {
    let Frame::BattlefieldEntry { entry } = &txn.state.rules.frame else {
        return Ok(());
    };
    let resume = txn.saved_frame(entry.resume)?;
    match &entry.cause {
        &BatchCause::LandPlay {
            player,
            source,
            decision_id,
            face,
            ref permission,
        } => {
            let live = txn.is_live(player);
            // The only intervening decision can be the optional entry choice.
            // Departure clears that pending input but retains the journal.
            let accepted = txn
                .state
                .audit
                .journal
                .iter()
                .rev()
                .skip(usize::from(txn.state.rules.pending.is_some()))
                .take(if live { 1 } else { 2 })
                .any(|input| input.player == player && input.decision_id == decision_id);
            if player != entry.controller
                || source != entry.object
                || !matches!(resume, Frame::Priority | Frame::Kernel { .. })
                || !accepted
            {
                return Err("invalid suspended land play origin".into());
            }
            if live {
                txn.validate_land_play_in_frame(player, source.card, face, resume)
                    .map_err(|error| format!("invalid suspended land play: {error}"))?;
                let object = txn.current(source)?;
                let under = permission.as_ref();
                if entry.force_tapped != casting::enters_tapped(txn, under, player, object, face)? {
                    return Err("invalid suspended land play entry".into());
                }
                let ways = match resume {
                    Frame::Priority => casting::land_ways(txn, player, object, face)?,
                    _ => vec![],
                };
                let mut recorded = (ways.into_iter())
                    .map(|way| casting::recorded_land_permission(txn, way.id))
                    .peekable();
                let holds = match recorded.peek() {
                    None => permission.is_none(),
                    Some(_) => recorded.any(|way| way == *permission),
                };
                if !holds {
                    return Err("invalid suspended land play permission".into());
                }
            }
        }
        // A future resolving caller must validate its own saved continuation.
        BatchCause::Fixture if fixture_entry_allowed() => {}
        _ => return Err("invalid suspended battlefield entry cause".into()),
    }
    if let Ok(object) = txn.current(entry.object) {
        if object.zone == Zone::Battlefield
            || entry.land_player().unwrap_or(object.controller) != entry.controller
            || txn.entry_choice(entry.entrant())?.is_none()
        {
            return Err("invalid suspended battlefield entry".into());
        }
    } else if txn.is_live(entry.controller) {
        return Err("missing suspended battlefield entrant".into());
    }
    Ok(())
}
