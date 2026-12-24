//! Battlefield entry hosts, entry question offers/answers/validation, and entry-group commits.
use std::collections::BTreeMap;

use mtg_contracts::{
    ChosenCostAction, KeywordAbility, TargetDomain,
    kir::{CounterKind, StaticEffect},
};

use super::{EntryAnswer, EntryQuestion, EntryReveals, subset};
use crate::engine::battlefield_entry::EntryChoice;
use crate::engine::faces::EnteringFace;
use crate::engine::{
    AttachmentHost, BatchCause, Candidate, CardKind, CommittedBatch, Decision, EntryAttack,
    EventGroup, Flag, ObjectId, PendingInput, PlayerId, ProposedEvent, Quantity, Reason, Rules,
    RulesTxn, Shape, Slot, SlotRole, Zone, events, faces, kir, publish,
};

/// How one effect brings its cards onto the battlefield.
#[derive(Clone, Copy, Default)]
pub(crate) struct EntryTerms<'a> {
    /// CR 110.2a: the player they enter under; none is each card's owner.
    pub under: Option<PlayerId>,
    pub face: EnteringFace,
    /// CR 301.5e, 303.4i: the effect names what the cards enter attached to;
    /// `Some(None)` is a named host that isn't there.
    pub onto: Option<Option<AttachmentHost>>,
    pub tapped: bool,
    pub attacking: Option<EntryAttack>,
    /// CR 122.6: counters the effect gives each entrant.
    pub counters: &'a [(CounterKind, Quantity)],
    /// CR 611.2e: the resolving move's changes apply to each entrant.
    pub changed: bool,
}

impl RulesTxn {
    /// CR 303.4f: the objects a found Aura could enchant as it enters: on
    /// the battlefield already, allowed by its enchant restriction under the
    /// controller it enters under (the `foreign` one, else its owner, CR
    /// 110.2a), never chosen as a target (Hexproof and Shroud do not apply),
    /// but never one with protection from it. `None` for a card that is no
    /// Aura.
    #[inline]
    pub(in crate::engine) fn entry_hosts(
        &self,
        aura: ObjectId,
        foreign: Option<PlayerId>,
    ) -> Result<Option<Vec<AttachmentHost>>, String> {
        entry_hosts(self, aura, foreign)
    }

    /// CR 303.4f, 800.4a: whether `aura` could have been answered onto a
    /// host that has since left with its departed owner. The host was a
    /// legal one when chosen: the answer was accepted only from
    /// `entry_hosts`, and restore replays that answer. So this reads no face
    /// of the host, only that the face the Aura enters with enchants a
    /// permanent.
    #[inline]
    fn departed_host_admissible(&self, aura: ObjectId) -> Result<bool, String> {
        departed_host_admissible(self, aura)
    }

    /// CR 303.4f-g, 304.4, 307.4: the found cards that enter, each Aura on
    /// its chosen host; the others stay in the library.
    #[inline]
    pub(in crate::engine) fn search_entrants(
        &self,
        found: &[ObjectId],
        hosts: &[(ObjectId, AttachmentHost)],
        terms: &EntryTerms<'_>,
    ) -> Result<Vec<(ObjectId, Option<AttachmentHost>)>, String> {
        search_entrants(self, found, hosts, terms)
    }

    /// The next entry question of a battlefield search: first each found
    /// Aura's host, in object order (CR 303.4f; an Aura with no legal host
    /// is never asked and stays in the library, CR 303.4g), then each
    /// entrant whose entry life cost its controller can still pay after
    /// the payments already chosen (CR 119.4, 614.1c), then each entrant
    /// with an entry reveal, whether or not a hand card matches (CR
    /// 701.20a). `hosts`, `paid` and `revealed` must be exactly the answers
    /// given so far, in that order.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub(in crate::engine) fn next_entry_question(
        &self,
        player: PlayerId,
        found: &[ObjectId],
        hosts: &[(ObjectId, AttachmentHost)],
        paid: &[(ObjectId, bool)],
        revealed: &[(ObjectId, Option<ObjectId>)],
        terms: &EntryTerms<'_>,
    ) -> Result<Option<EntryQuestion>, String> {
        next_entry_question(self, player, found, hosts, paid, revealed, terms)
    }

    /// The saved answers of a battlefield search are, structurally, its own
    /// whether or not the searcher is still in the game: found cards in
    /// strictly increasing object order, distinct cards of the searcher's
    /// library within the maximum, and hosts then payments answered for
    /// found cards in that order, each at most once, with no earlier
    /// payable entrant skipped (life is read even after a departure).
    #[inline]
    pub(in crate::engine::kir) fn valid_entry_answers(
        &self,
        player: PlayerId,
        maximum: usize,
        found: &[ObjectId],
        hosts: &[(ObjectId, AttachmentHost)],
        paid: &[(ObjectId, bool)],
        revealed: &[(ObjectId, Option<ObjectId>)],
    ) -> Result<bool, String> {
        valid_entry_answers(self, player, maximum, found, hosts, paid, revealed)
    }

    /// CR 110.2a, 303.4f, 614.1c, 614.12, 701.20a: `entering` enters the
    /// battlefield together, each Aura attached to its chosen host, under
    /// the control its terms name. Chosen entry life payments precede the one simultaneous
    /// entry, and the revealed hand cards stay publicly known. `extra`
    /// occurrences join the same event.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub(crate) fn commit_entry_group(
        &mut self,
        cause: BatchCause,
        payer: Option<PlayerId>,
        entering: &[(ObjectId, Option<AttachmentHost>)],
        terms: &EntryTerms<'_>,
        paid: &[(ObjectId, bool)],
        revealed: &[(ObjectId, Option<ObjectId>)],
        extra: Vec<ProposedEvent>,
    ) -> Result<CommittedBatch, String> {
        commit_entry_group(self, cause, payer, entering, terms, paid, revealed, extra)
    }

    /// The decision that asks one card-entry question.
    #[inline]
    pub(in crate::engine) fn entry_question_decision(
        &self,
        player: PlayerId,
        question: EntryQuestion,
    ) -> Decision<Rules> {
        entry_question_decision(self, player, question, true)
    }

    /// The same question about an entrant that doesn't exist yet, such as
    /// a token being created: no slot names it (CR 111.1, 614.12a).
    #[inline]
    pub(in crate::engine) fn unshown_entry_question_decision(
        &self,
        player: PlayerId,
        question: EntryQuestion,
    ) -> Decision<Rules> {
        entry_question_decision(self, player, question, false)
    }

    /// Parse the answer to one card-entry question.
    #[inline]
    pub(in crate::engine) fn entry_question_answer(
        question: &EntryQuestion,
        input: &PendingInput,
    ) -> Result<EntryAnswer, String> {
        entry_question_answer(question, input)
    }

    /// Whether `answer` is one `question` offers.
    #[inline]
    pub(in crate::engine) fn entry_answer_offered(
        question: &EntryQuestion,
        answer: &EntryAnswer,
    ) -> bool {
        entry_answer_offered(question, answer)
    }

    /// Record the answer to one card-entry question.
    #[inline]
    pub(in crate::engine) fn answer_entry_question(
        question: EntryQuestion,
        input: &PendingInput,
        hosts: &mut Vec<(ObjectId, AttachmentHost)>,
        paid: &mut Vec<(ObjectId, bool)>,
        revealed: &mut EntryReveals,
    ) -> Result<(), String> {
        answer_entry_question(question, input, hosts, paid, revealed)
    }
}

fn entry_hosts(
    txn: &RulesTxn,
    aura: ObjectId,
    foreign: Option<PlayerId>,
) -> Result<Option<Vec<AttachmentHost>>, String> {
    // CR 712.11a: a card that enters with its other face is read as it.
    let other = txn.state.rules.objects.get(&aura.card);
    let other = other.is_some_and(|live| live.id.face != aura.face);
    let characteristics = match other {
        true => std::borrow::Cow::Borrowed(&txn.proposal_definition(aura, false)?.characteristics),
        false => txn.structural_characteristics(aura)?,
    };
    if !characteristics.is_aura() {
        return Ok(None);
    }
    // CR 303.4d: one that's also a creature can't enchant anything.
    if characteristics.has_type(CardKind::Creature) {
        return Ok(Some(vec![]));
    }
    let definition = match other {
        true => txn.proposal_definition(aura, false)?,
        false => txn.copiable_definition(aura)?,
    };
    if RulesTxn::aura_enchants_player(definition) {
        let mut hosts = vec![];
        for player in txn.live_players() {
            if !txn
                .player_keywords(player, None)?
                .contains(&KeywordAbility::ProtectionFromEverything)
            {
                hosts.push(AttachmentHost::Player { player });
            }
        }
        return Ok(Some(hosts));
    }
    // CR 110.2a, 303.4e: "you" is the player it enters under.
    let you = foreign.unwrap_or(txn.state.rules.cards[&aura.card].owner);
    let mut hosts = vec![];
    for object in txn.state.rules.objects.values() {
        if object.id != aura
            && object.present_on_battlefield()
            && txn.is_live(object.controller)
            && txn.enchant_allows(definition, object.id, you)?
            && txn.protected_from(object.id, &characteristics) == Ok(false)
        {
            hosts.push(AttachmentHost::Object(object.id));
        }
    }
    hosts.sort();
    Ok(Some(hosts))
}

fn departed_host_admissible(txn: &RulesTxn, aura: ObjectId) -> Result<bool, String> {
    Ok(txn
        .card_definition(aura.card)?
        .face(aura.face)
        .ok_or("card has no selected face")?
        .spell
        .as_ref()
        .and_then(|spell| spell.targets.first())
        .is_some_and(|spec| {
            matches!(
                spec.domain,
                TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
            )
        }))
}

fn search_entrants(
    txn: &RulesTxn,
    found: &[ObjectId],
    hosts: &[(ObjectId, AttachmentHost)],
    terms: &EntryTerms<'_>,
) -> Result<Vec<(ObjectId, Option<AttachmentHost>)>, String> {
    let mut entrants = vec![];
    for object in found {
        let Some(entrant) = faces::entrant(txn, *object, terms.face)? else {
            continue;
        };
        match txn.entry_hosts(entrant, terms.under)? {
            // CR 301.5e, 303.4h: what can't be attached enters unattached.
            None => {
                let host = match terms.onto.flatten() {
                    Some(host) if txn.equipment_may_enter(*object, host)? => Some(host),
                    _ => None,
                };
                entrants.push((*object, host));
            }
            // CR 303.4g, 303.4i: a chosen host that has since left (its
            // controller conceded), or a named one it can't enchant,
            // leaves the Aura in its original zone.
            Some(legal) => {
                let chosen = || Some(hosts.iter().find(|(aura, _)| aura == object)?.1);
                if let Some(host) = terms.onto.unwrap_or_else(chosen)
                    && legal.contains(&host)
                {
                    entrants.push((*object, Some(host)));
                }
            }
        }
    }
    Ok(entrants)
}

#[allow(clippy::too_many_arguments)]
fn next_entry_question(
    txn: &RulesTxn,
    player: PlayerId,
    found: &[ObjectId],
    hosts: &[(ObjectId, AttachmentHost)],
    paid: &[(ObjectId, bool)],
    revealed: &[(ObjectId, Option<ObjectId>)],
    terms: &EntryTerms<'_>,
) -> Result<Option<EntryQuestion>, String> {
    let entrant = |object: ObjectId| {
        faces::entrant(txn, object, terms.face)?.ok_or_else(|| "entrant has no face".to_owned())
    };
    let mut attached = hosts.iter().peekable();
    // CR 303.4f: a host the effect names is not asked for.
    for object in found.iter().filter(|_| terms.onto.is_none()) {
        let Some(aura) = faces::entrant(txn, *object, terms.face)? else {
            continue;
        };
        let Some(legal) = txn.entry_hosts(aura, terms.under)? else {
            continue;
        };
        // An answered Aura stays answered, even if its host has left
        // since (it then stays in the library at entry, CR 303.4g). A
        // host still here is exactly the legal incarnation chosen; one
        // gone left with its departed owner and could have been chosen.
        if let Some((_, host)) = attached.next_if(|(aura, _)| aura == object) {
            let chosen = match *host {
                AttachmentHost::Player { player } => {
                    txn.state.rules.original_seating.contains(&player)
                        && RulesTxn::aura_enchants_player(txn.proposal_definition(aura, false)?)
                }
                AttachmentHost::Object(id) => match txn.state.rules.objects.get(&id.card) {
                    Some(current) => current.id == id && legal.contains(host),
                    None => {
                        txn.state
                            .rules
                            .cards
                            .get(&id.card)
                            .is_some_and(|card| !txn.is_live(card.owner))
                            && txn.departed_host_admissible(aura)?
                    }
                },
            };
            if !chosen {
                return Err("search entry host invariant".into());
            }
            continue;
        }
        // CR 303.4g: no legal host, so nothing to ask; this includes
        // the last host leaving while the question was open.
        if legal.is_empty() {
            continue;
        }
        if attached.peek().is_some() {
            return Err("search entry attachment order".into());
        }
        if !paid.is_empty() || !revealed.is_empty() {
            return Err("search entry payment before an attachment".into());
        }
        return Ok(Some(EntryQuestion::Attach {
            aura: *object,
            hosts: legal,
        }));
    }
    if attached.next().is_some() {
        return Err("search entry attachment without an Aura".into());
    }
    let mut committed = Quantity::zero();
    let mut answered = paid.iter();
    for (object, _) in txn.search_entrants(found, hosts, terms)? {
        let Some(amount) = txn.entry_life_cost(entrant(object)?)? else {
            continue;
        };
        let mut total = committed.clone();
        total.add(&amount);
        if !txn.can_pay_entry_life(player, &total)? {
            continue;
        }
        match answered.next() {
            Some((asked, pays)) if *asked == object => {
                if *pays {
                    committed = total;
                }
            }
            Some(_) => return Err("search entry payment order".into()),
            None if revealed.is_empty() => {
                return Ok(Some(EntryQuestion::Pay { entrant: object }));
            }
            None => return Err("search entry reveal before a payment".into()),
        }
    }
    if answered.next().is_some() {
        return Err("search entry payment without an entrant".into());
    }
    let mut answered = revealed.iter();
    for (object, _) in txn.search_entrants(found, hosts, terms)? {
        let Some(EntryChoice::Reveal(filter)) = txn.entry_choice(entrant(object)?)? else {
            continue;
        };
        // Asked even with no matching card, so the hidden hand stays
        // hidden (CR 400.2).
        let cards = txn.entry_reveal_candidates(player, object, &filter);
        match answered.next() {
            Some((asked, card)) if *asked == object => {
                if card.is_some_and(|card| !cards.contains(&card)) {
                    return Err("search entry reveal is not a qualifying card".into());
                }
            }
            Some(_) => return Err("search entry reveal order".into()),
            None => {
                return Ok(Some(EntryQuestion::Reveal {
                    entrant: object,
                    cards,
                }));
            }
        }
    }
    if answered.next().is_some() {
        return Err("search entry reveal without an entrant".into());
    }
    Ok(None)
}

fn valid_entry_answers(
    txn: &RulesTxn,
    player: PlayerId,
    maximum: usize,
    found: &[ObjectId],
    hosts: &[(ObjectId, AttachmentHost)],
    paid: &[(ObjectId, bool)],
    revealed: &[(ObjectId, Option<ObjectId>)],
) -> Result<bool, String> {
    let owned = |o: &ObjectId| {
        txn.state
            .rules
            .cards
            .get(&o.card)
            .is_some_and(|card| card.owner == player)
    };
    let ordered = |ids: &[ObjectId]| {
        let positions = ids
            .iter()
            .map(|id| found.iter().position(|row| row == id))
            .collect::<Option<Vec<_>>>();
        positions.is_some_and(|positions| positions.windows(2).all(|w| w[0] < w[1]))
    };
    let auras: Vec<_> = hosts.iter().map(|(aura, _)| *aura).collect();
    for (aura, host) in hosts {
        let printed = &txn.card_definition(aura.card)?.characteristics;
        if !printed.is_aura() {
            return Ok(false);
        }
        // CR 303.4f: the chosen host is still the exact permanent the
        // Aura could enchant, or left with its departed owner; read by
        // printed definitions, so this holds after the searcher left.
        // COR-20: the Aura is read as the library card's face it was chosen
        // as, never as a live object.
        let face = txn
            .card_definition(aura.card)?
            .face(aura.face)
            .ok_or("card has no selected face")?;
        let Some(host) = host.object() else {
            if !host
                .player()
                .is_some_and(|player| txn.state.rules.original_seating.contains(&player))
                || !RulesTxn::aura_enchants_player(face)
            {
                return Ok(false);
            }
            continue;
        };
        let chosen = match txn.state.rules.objects.get(&host.card) {
            Some(current) => {
                current.id == host
                    && current.present_on_battlefield()
                    && txn.enchant_allows(face, host, txn.state.rules.cards[&aura.card].owner)?
                    && txn.protected_from(host, printed) == Ok(false)
            }
            None => {
                txn.state
                    .rules
                    .cards
                    .get(&host.card)
                    .is_some_and(|card| !txn.is_live(card.owner))
                    && txn.departed_host_admissible(*aura)?
            }
        };
        if !chosen {
            return Ok(false);
        }
    }
    let asked: Vec<_> = paid.iter().map(|(o, _)| *o).collect();
    let shown: Vec<_> = revealed.iter().map(|(o, _)| *o).collect();
    for (entrant, card) in revealed {
        let reveals = txn
            .card_definition(entrant.card)?
            .static_abilities
            .iter()
            .any(|a| matches!(a.effect, StaticEffect::RevealOrEnterTapped { .. }));
        if !reveals || card.is_some_and(|card| card.card == entrant.card || found.contains(&card)) {
            return Ok(false);
        }
    }
    if found.is_empty()
        || found.len() > maximum
        || !found.iter().all(owned)
        || !ordered(&auras)
        || !ordered(&asked)
        || !ordered(&shown)
        || hosts.iter().any(|(aura, host)| {
            host.object()
                .is_some_and(|host| *aura == host || found.contains(&host))
        })
    {
        return Ok(false);
    }
    // No answered payment may skip an earlier entrant whose cost the
    // remaining life covered (CR 119.4), by the printed definitions.
    let mut committed = Quantity::zero();
    let mut answered = paid.iter().peekable();
    for object in found {
        let Some(next) = answered.peek() else {
            break;
        };
        let definition = txn.card_definition(object.card)?;
        let Some(amount) = definition
            .static_abilities
            .iter()
            .find_map(|a| match &a.effect {
                StaticEffect::PayLifeOrEnterTapped { amount } => Some(amount.clone()),
                _ => None,
            })
        else {
            continue;
        };
        let mut total = committed.clone();
        total.add(&amount);
        // Only an affordable payment is ever asked (CR 119.4), and an
        // affordable one is never skipped.
        let affordable = txn.can_pay_life(player, &total)?;
        if next.0 == *object {
            if !affordable {
                return Ok(false);
            }
            if next.1 {
                committed = total;
            }
            answered.next();
        } else if affordable {
            return Ok(false);
        }
    }
    Ok(answered.next().is_none())
}

#[allow(clippy::too_many_arguments)]
fn commit_entry_group(
    txn: &mut RulesTxn,
    cause: BatchCause,
    payer: Option<PlayerId>,
    entering: &[(ObjectId, Option<AttachmentHost>)],
    terms: &EntryTerms<'_>,
    paid: &[(ObjectId, bool)],
    revealed: &[(ObjectId, Option<ObjectId>)],
    extra: Vec<ProposedEvent>,
) -> Result<CommittedBatch, String> {
    let mut occurrences: Vec<_> = entering
        .iter()
        .map(|(object, _)| ProposedEvent::Move {
            object: *object,
            destination: Zone::Battlefield,
        })
        .collect();
    occurrences.extend(extra);
    let entries = EventGroup::Simultaneous { occurrences };
    let EntryTerms {
        tapped,
        attacking,
        face,
        counters,
        changed,
        ..
    } = *terms;
    let mut overrides = vec![];
    let mut payments = vec![];
    let mut shown = BTreeMap::<PlayerId, Vec<ObjectId>>::new();
    for (object, host) in entering {
        // CR 110.2a: a card enters under the control of the player the
        // effect has put it onto the battlefield; with none named, its owner.
        let owner = txn.state.rules.cards[&object.card].owner;
        let player = payer.unwrap_or(owner);
        let mut controller = terms.under.filter(|p| owner != *p);
        if tapped && host.is_none() && controller.is_none() {
            // Exile is shared (CR 400.1), so it is admitted beside the
            // owner's own zones; the owner controls the entrant here.
            if !matches!(txn.current(*object)?.zone, Zone::Library { owner: p } | Zone::Graveyard { owner: p } | Zone::Hand { owner: p } if p == owner)
                && txn.current(*object)?.zone != Zone::Exile
            {
                return Err(
                    "tapped entry outside owner's library, hand, graveyard or exile".into(),
                );
            }
            controller = Some(owner);
        }
        let choice = match faces::entrant(txn, *object, face)? {
            Some(entrant) => txn.entry_choice(entrant)?,
            None => return Err("card can't enter with that face".into()),
        };
        let accepted = match &choice {
            Some(EntryChoice::Life(amount)) => {
                let pays = paid.iter().any(|(o, yes)| o == object && *yes);
                if pays {
                    payments.push(EventGroup::Occurrence {
                        proposed: ProposedEvent::LoseLife {
                            player,
                            amount: amount.clone(),
                        },
                    });
                }
                pays
            }
            Some(EntryChoice::Reveal(_)) => {
                let card = revealed
                    .iter()
                    .find(|(o, _)| o == object)
                    .and_then(|(_, card)| *card);
                if let Some(card) = card {
                    shown.entry(player).or_default().push(card);
                    let hand = Zone::Hand { owner: player };
                    publish::table_events::push_reveal(
                        txn,
                        kir::Shown::All,
                        player,
                        hand,
                        &[card],
                        Some(*object),
                    )?;
                }
                card.is_some()
            }
            None => false,
        };
        if controller.is_some()
            || choice.is_some()
            || tapped
            || host.is_some()
            || !counters.is_empty()
            || attacking.is_some()
            || face != EnteringFace::Front
            || changed
        {
            overrides.push((
                *object,
                events::EntryOverride {
                    tapped,
                    controller,
                    attached_to: *host,
                    accepted: (!tapped && choice.is_some()).then_some(accepted),
                    counters,
                    attacking,
                    face,
                    changed,
                    exiled_face_down: None,
                    bestowed: false,
                },
            ));
        }
    }
    // CR 701.20a: the revealed cards stay in the player's hand,
    // publicly known there by identity.
    for (player, cards) in shown {
        txn.remember_revealed_hand_cards(player, &cards)?;
    }
    let group = if payments.is_empty() {
        entries
    } else {
        payments.push(entries);
        EventGroup::Ordered { children: payments }
    };
    if overrides.is_empty() {
        txn.commit_batch(cause, group)
    } else {
        txn.commit_entry_batch(cause, group, &overrides)
    }
}

fn entry_question_decision(
    txn: &RulesTxn,
    player: PlayerId,
    question: EntryQuestion,
    shown: bool,
) -> Decision<Rules> {
    match question {
        EntryQuestion::Attach { aura, hosts } => {
            let subject = shown.then_some(Candidate::Object { object: aura });
            let first = u32::from(shown);
            let mut candidates: Vec<_> = subject.into_iter().collect();
            candidates.extend(hosts.iter().map(|host| match *host {
                AttachmentHost::Object(object) => Candidate::Object { object },
                AttachmentHost::Player { player } => Candidate::Player { player },
            }));
            txn.decision(
                player,
                Reason::EntryAttachment,
                candidates,
                Shape::Pick {
                    slots: vec![Slot {
                        role: SlotRole::Choice,
                        subject: shown.then_some(0),
                        allowed: (first..first + hosts.len() as u32).collect(),
                        min: 1,
                        max: 1,
                        repeat: false,
                    }],
                    rules: vec![],
                },
            )
        }
        EntryQuestion::Pay { entrant } => {
            txn.optional_effect_decision(player, shown.then_some(entrant))
        }
        EntryQuestion::Reveal { entrant, cards } => {
            txn.entry_reveal_decision(player, shown.then_some(entrant), &cards)
        }
        // A "may" gives one object or declines, as a reveal does.
        EntryQuestion::Give {
            entrant,
            objects,
            optional: true,
            ..
        } => txn.entry_reveal_decision(player, shown.then_some(entrant), &objects),
        EntryQuestion::Counters { entrant, .. } => {
            txn.optional_effect_decision(player, shown.then_some(entrant))
        }
        EntryQuestion::Give { objects, cost, .. } if cost.picked_count() => {
            txn.pick_up_to(player, Reason::Sacrifice, objects)
        }
        EntryQuestion::Give { objects, cost, .. } => {
            let count = cost.fixed_count().unwrap_or_default() as usize;
            let reason = match cost.action {
                ChosenCostAction::Discard => Reason::ResolveDiscard,
                _ => Reason::Sacrifice,
            };
            txn.pick_objects(player, reason, objects, count)
        }
        EntryQuestion::Attack { entrant, defenders } => {
            let subject = shown.then_some(Candidate::Object { object: entrant });
            let first = u32::from(shown);
            let mut candidates: Vec<_> = subject.into_iter().collect();
            candidates.extend(
                defenders
                    .iter()
                    .map(|defender| match defender.planeswalker {
                        Some(object) => Candidate::Object { object },
                        None => Candidate::Player {
                            player: defender.player,
                        },
                    }),
            );
            txn.decision(
                player,
                Reason::AttackDestination,
                candidates,
                Shape::Pick {
                    slots: vec![Slot {
                        role: SlotRole::Choice,
                        subject: shown.then_some(0),
                        allowed: (first..first + defenders.len() as u32).collect(),
                        min: 1,
                        max: 1,
                        repeat: false,
                    }],
                    rules: vec![],
                },
            )
        }
    }
}

fn entry_question_answer(
    question: &EntryQuestion,
    input: &PendingInput,
) -> Result<EntryAnswer, String> {
    Ok(match question {
        EntryQuestion::Attach { hosts: legal, .. } => {
            let host = match *input.one()? {
                Candidate::Object { object } => AttachmentHost::Object(object),
                Candidate::Player { player } => AttachmentHost::Player { player },
                _ => return Err("expected an attachment host".into()),
            };
            if !legal.contains(&host) {
                return Err("entry host is not a legal host".into());
            }
            EntryAnswer::Attach { host }
        }
        EntryQuestion::Pay { .. } => EntryAnswer::Pay {
            pays: input.flag(Flag::Accept)?,
        },
        EntryQuestion::Reveal { cards, .. } => EntryAnswer::Reveal {
            card: RulesTxn::entry_reveal_answer(input, cards)?,
        },
        EntryQuestion::Give {
            objects,
            optional: true,
            ..
        } => EntryAnswer::Give {
            objects: RulesTxn::entry_reveal_answer(input, objects)?
                .into_iter()
                .collect(),
        },
        EntryQuestion::Give { objects, .. } => {
            let given = input.objects()?;
            if !subset(objects, &given) {
                return Err("an entry gift that was not offered".into());
            }
            EntryAnswer::Give { objects: given }
        }
        EntryQuestion::Counters { .. } => EntryAnswer::Counters {
            taken: input.flag(Flag::Accept)?,
        },
        EntryQuestion::Attack { defenders, .. } => {
            let defender = match *input.one()? {
                Candidate::Object { object } => {
                    defenders.iter().find(|d| d.planeswalker == Some(object))
                }
                Candidate::Player { player } => defenders
                    .iter()
                    .find(|d| d.planeswalker.is_none() && d.player == player),
                _ => return Err("expected an attack destination".into()),
            };
            EntryAnswer::Attack {
                defender: *defender.ok_or("attack destination is not offered")?,
            }
        }
    })
}

fn entry_answer_offered(question: &EntryQuestion, answer: &EntryAnswer) -> bool {
    match (question, answer) {
        (EntryQuestion::Attach { hosts, .. }, EntryAnswer::Attach { host }) => hosts.contains(host),
        (EntryQuestion::Pay { .. }, EntryAnswer::Pay { .. })
        | (EntryQuestion::Counters { .. }, EntryAnswer::Counters { .. }) => true,
        (EntryQuestion::Reveal { cards, .. }, EntryAnswer::Reveal { card }) => {
            card.is_none_or(|card| cards.contains(&card))
        }
        (
            EntryQuestion::Give {
                objects,
                cost,
                optional,
                ..
            },
            EntryAnswer::Give { objects: given },
        ) => {
            subset(objects, given)
                && (given.len() == cost.fixed_count().unwrap_or_default() as usize
                    || *optional && given.is_empty()
                    || cost.picked_count())
        }
        (EntryQuestion::Attack { defenders, .. }, EntryAnswer::Attack { defender }) => {
            defenders.contains(defender)
        }
        _ => false,
    }
}

fn answer_entry_question(
    question: EntryQuestion,
    input: &PendingInput,
    hosts: &mut Vec<(ObjectId, AttachmentHost)>,
    paid: &mut Vec<(ObjectId, bool)>,
    revealed: &mut EntryReveals,
) -> Result<(), String> {
    match (entry_question_answer(&question, input)?, question) {
        (EntryAnswer::Attach { host }, EntryQuestion::Attach { aura, .. }) => {
            hosts.push((aura, host));
        }
        (EntryAnswer::Pay { pays }, EntryQuestion::Pay { entrant }) => paid.push((entrant, pays)),
        (EntryAnswer::Reveal { card }, EntryQuestion::Reveal { entrant, .. }) => {
            revealed.push((entrant, card));
        }
        _ => return Err("entry answer for another question".into()),
    }
    Ok(())
}
