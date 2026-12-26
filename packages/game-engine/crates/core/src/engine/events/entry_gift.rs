//! CR 614.12a, 614.13: "If this would enter, [discard or sacrifice something]
//! instead. If you do, put it onto the battlefield. If you don't, put it into
//! its owner's graveyard." What is given leaves in a batch of its own, right
//! before the entry it pays for.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::query::CharacteristicsFacts;
use battlefield_entry::{CopyAdditions, EntryCopy, EntryModifiers};
use mtg_contracts::StaticAbility;
use mtg_contracts::kir::{CounterKind, SharedCharacteristic};

/// An entry whose gift has been given, until the entry itself applies.
#[derive(Clone)]
pub struct SettledEntry {
    /// The moved object, or the token being created.
    object: ObjectId,
    /// The entrant as the copy it enters as; that is asked only once.
    entrant: Object,
    copied: Option<CopyAdditions>,
    given: Vec<ObjectId>,
    /// CR 702.82a: the counters it enters with for what was given.
    counters: Option<(CounterKind, Quantity)>,
    /// What gives them, until it is committed.
    gift: Vec<ProposedEvent>,
    /// `false`: too little was given, so it goes to the graveyard.
    pub(in crate::engine) paid: bool,
}

impl SettledEntry {
    /// Gives `entering` the copied values it settled with, and says which
    /// counters it enters with.
    pub(in crate::engine) fn enter(
        self,
        entering: &mut Object,
    ) -> (Option<CopyAdditions>, Option<(CounterKind, Quantity)>) {
        entering.copy = self.entrant.copy;
        entering.copy_ends = self.entrant.copy_ends;
        if self.entrant.attached_to != entering.attached_to {
            entering.attached_to = self.entrant.attached_to;
            entering.attachment_timestamp = entering.battlefield_entry_timestamp;
        }
        (self.copied, self.counters)
    }
}

/// The settled entry of `object`, used up.
pub(in crate::engine) fn take(txn: &mut RulesTxn, object: ObjectId) -> Option<SettledEntry> {
    let settled = &mut txn.settled_entries;
    let index = settled.iter().position(|entry| entry.object == object)?;
    Some(settled.remove(index))
}

/// Whether a permanent with these values may be asked for a gift as it
/// enters, also by what it enters as a copy of.
pub(in crate::engine) fn may_ask(definition: &Definition) -> bool {
    definition.static_abilities.iter().any(asks)
}

pub(in crate::engine) fn asks(ability: &StaticAbility) -> bool {
    matches!(
        ability.effect,
        StaticEffect::GiveToEnter { .. } | StaticEffect::EnterAsCopy { .. }
    )
}

/// Settles `entrant`, already the copy it enters as: what it is given, if it
/// has such an ability as it would exist on the battlefield (CR 614.12).
/// Nothing in `leaving` can be given: CR 614.13a excludes the entrant and
/// each object that enters or leaves with it.
pub(in crate::engine) fn settle(
    txn: &RulesTxn,
    (object, entrant): (ObjectId, &Object),
    token: Option<&tokens::TokenIdentity>,
    copied: Option<CopyAdditions>,
    leaving: &[ObjectId],
) -> Result<SettledEntry, RuleError> {
    let mut settled = SettledEntry {
        object,
        entrant: entrant.clone(),
        copied,
        given: vec![],
        counters: None,
        gift: vec![],
        paid: true,
    };
    let definition = battlefield_entry::entry_definition(txn, entrant, token)?;
    let Some((cost, optional, each)) =
        definition
            .static_abilities
            .iter()
            .find_map(|ability| match &ability.effect {
                StaticEffect::GiveToEnter {
                    cost,
                    optional,
                    each,
                } => Some((cost, *optional, each)),
                _ => None,
            })
    else {
        return Ok(settled);
    };
    let player = entrant.controller;
    if !txn.is_live(player) {
        return Ok(settled);
    }
    let entering = txn.prospective_entry(entrant, token)?;
    if entering.printed_abilities_lost {
        return Ok(settled);
    }
    let required = match cost.picked_count() {
        true => 0,
        false => cost.locked_count()? as usize,
    };
    let mut objects = match cost.act {
        // CR 702.38a: read of the entrant as it would be.
        Act::Reveal => {
            let kind = SharedCharacteristic::CreatureType;
            let entrant = std::iter::once(&entering.characteristics);
            let types = triggers::SharedValues::of_characteristics(kind, entrant);
            let mut found = vec![];
            for card in txn.state.rules.objects.values() {
                if card.zone == (Zone::Hand { owner: player })
                    && types.shared_by(&CharacteristicsFacts(&txn.characteristics(card.id)?))
                {
                    found.push(card.id);
                }
            }
            found
        }
        _ => txn.eligible_cost_objects(player, entrant.id, cost, false)?,
    };
    objects.retain(|id| {
        id.card != object.card
            && !leaving.contains(id)
            // A revealed card stays where it is, for the next one too.
            && (matches!(cost.act, Act::Reveal)
                || !txn.settled_entries.iter().any(|e| e.given.contains(id)))
    });
    objects.sort();
    // CR 609.3: a player who must give more than there is gives all of it.
    // CR 400.2: a "may" is asked even with nothing to give, and so is what a
    // hidden hand could have shown.
    let hidden = matches!(cost.act, Act::Reveal)
        && (txn.state.rules.objects.values()).any(|card| {
            card.zone == (Zone::Hand { owner: player })
                && card.id.card != object.card
                && !leaving.contains(&card.id)
        });
    settled.given = if !optional && !hidden && objects.len() <= required {
        objects
    } else {
        let question = kir::EntryQuestion::Give {
            entrant: object,
            objects,
            cost: cost.clone(),
            optional,
        };
        match txn.token_entry_answer(object, player, question)? {
            kir::EntryAnswer::Give { objects } => objects,
            _ => return Err("expected an entry gift".into()),
        }
    };
    settled.paid = each.is_some() || settled.given.len() == required;
    if let Some(each) = each
        && !settled.given.is_empty()
    {
        let mut count = (each.amount.as_fixed().cloned()).ok_or("an entry gift's fixed count")?;
        count.multiply(&Quantity::from(settled.given.len() as i64));
        settled.counters = Some((each.counter.clone(), count));
    }
    settled.gift = settled
        .given
        .iter()
        .map(|&id| payment::object_cost_event(txn, player, id, cost.act, Some(object)))
        .collect::<Result<_, _>>()?;
    Ok(settled)
}

/// Settles every card `events` moves onto the battlefield and commits what
/// their controllers give.
pub(super) fn settle_moves(
    txn: &mut RulesTxn,
    cause: &BatchCause,
    events: &[&ProposedEvent],
    authority: BatchAuthority<'_>,
) -> Result<(), String> {
    let mut entrants = vec![];
    let mut moving = vec![];
    for event in events {
        if let ProposedEvent::Move {
            object,
            destination,
        } = event
        {
            moving.push(*object);
            if *destination == Zone::Battlefield {
                entrants.push(*object);
            }
        }
    }
    for object in entrants {
        let current = txn.current(object)?.clone();
        let owner = txn.state.rules.cards[&object.card].owner;
        let (intended, modifiers) = entry_terms(txn, authority, object, Zone::Battlefield)?;
        let to = Zone::Battlefield;
        let mut entrant =
            move_draft::move_draft(txn, &current, owner, to, (intended, false), &modifiers)?;
        if !may_ask(battlefield_entry::entry_definition(txn, &entrant, None)?)
            || txn.entry_forbidden(current.zone, &entrant)?
        {
            continue;
        }
        let entered = txn.enter_as_copy(object, &mut entrant, None);
        let EntryCopy::Entered(copied) = txn.defer_replacement(entered)? else {
            continue;
        };
        let entry = settle(txn, (object, &entrant), None, copied, &moving);
        let entry = txn.defer_replacement(entry)?;
        txn.settled_entries.push(entry);
    }
    give(txn, cause)
}

/// Commits the gifts of every settled entry as one event.
pub(in crate::engine) fn give(txn: &mut RulesTxn, cause: &BatchCause) -> Result<(), String> {
    let occurrences: Vec<_> = txn
        .settled_entries
        .iter_mut()
        .flat_map(|entry| std::mem::take(&mut entry.gift))
        .collect();
    if !occurrences.is_empty() {
        let group = EventGroup::Simultaneous { occurrences };
        txn.commit_batch(cause.clone(), group)?;
    }
    Ok(())
}

/// CR 110.2a, 712.8: who a moved object enters under, with which face, and
/// how its batch or its spell's paid option changes the entry.
pub(super) fn entry_terms<'a>(
    txn: &RulesTxn,
    authority: BatchAuthority<'a>,
    object: ObjectId,
    destination: Zone,
) -> Result<(Option<(PlayerId, CardFace)>, EntryModifiers<'a>), String> {
    let intended = match authority {
        BatchAuthority::SpellToStack { player, face, .. } => Some((player, face)),
        BatchAuthority::BattlefieldEntry {
            land: Some((source, player, face)),
            ..
        } if source == object && destination == Zone::Battlefield => Some((player, face)),
        _ => None,
    };
    let entry = if matches!(destination, Zone::Battlefield | Zone::Exile) {
        entry_override(authority.entry_overrides(), object)
    } else {
        EntryOverride::default()
    };
    let intended = entry
        .controller
        .map(|player| (player, object.face))
        .or(intended);
    let resolving_spell = authority.resolving_spell(object);
    let spell = resolving_spell.map(|spell| txn.entry(spell)).transpose()?;
    // CR 702.190b: tapped, and attacking what the returned creature did.
    let sneaked = match spell {
        Some(spell) => (txn.paid_permanent_completion(spell)?)
            .is_some_and(|completion| completion.attacking)
            .then_some(spell),
        None => None,
    };
    let attack = || {
        let defender = txn.paid_cost_attack(sneaked?)?;
        Some(EntryAttack::Defender { defender })
    };
    let modifiers = EntryModifiers {
        tapped: entry.tapped || sneaked.is_some(),
        counters: entry.counters,
        counted: entry.counted,
        given: None,
        accepted: entry.accepted,
        attached_to: entry.attached_to,
        resolving_spell,
        attacking: entry.attacking.or_else(attack),
        face: entry.face,
        exiled_face_down: entry.exiled_face_down,
        bestowed: entry.bestowed,
    };
    Ok((intended, modifiers))
}
