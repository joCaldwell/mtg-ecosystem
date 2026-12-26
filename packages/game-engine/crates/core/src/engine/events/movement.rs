//! CR 400.7, 731.3: put one permanent, spell or card into its next zone, a
//! merged permanent as every object it was.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn apply_move(
        &mut self,
        object: ObjectId,
        destination: Zone,
        intent: (Option<(PlayerId, CardFace)>, bool),
        movement: MoveContext<'_>,
        modifiers: battlefield_entry::EntryModifiers,
    ) -> Result<Option<MoveOutcome>, String> {
        apply_move(self, object, destination, intent, movement, modifiers)
    }
}

impl MoveOutcome {
    /// CR 400.7, 731.3c: each object this move made, a merged permanent's in
    /// the order they were put down, first on top.
    pub fn arrivals(&self) -> impl DoubleEndedIterator<Item = ComponentMove> + '_ {
        let whole = self.components.is_empty().then_some(ComponentMove {
            previous: self.previous,
            successor: self.successor,
            destination: self.destination,
        });
        whole.into_iter().chain(self.components.iter().copied())
    }

    /// The new objects in the zone the whole object was put into.
    pub fn landed(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.arrivals()
            .filter(|part| part.destination == self.destination)
            .map(|part| part.successor)
    }

    /// Whether this move made `object`.
    pub fn made(&self, object: ObjectId) -> bool {
        self.arrivals().any(|part| part.successor == object)
    }
}

fn apply_move(
    txn: &mut RulesTxn,
    object: ObjectId,
    destination: Zone,
    intent: (Option<(PlayerId, CardFace)>, bool),
    movement: MoveContext<'_>,
    modifiers: battlefield_entry::EntryModifiers,
) -> Result<Option<MoveOutcome>, String> {
    let object = &object;
    let o = txn.current(*object)?.clone();
    let owner = txn
        .state
        .rules
        .cards
        .get(&object.card)
        .ok_or("missing movement card")?
        .owner;
    if !o.merged.is_empty() {
        return leave_merged(txn, &o, owner, destination, movement, &modifiers).map(Some);
    }
    let intended_exile = destination == Zone::Exile;
    let draft = |txn: &RulesTxn, destination| {
        let prior = movement.prior.unwrap_or(txn);
        move_draft::move_draft(prior, &o, owner, destination, intent, &modifiers)
    };
    let mut proposed = destination;
    let mut entering = draft(txn, proposed)?;
    let mut copied = None;
    let mut counters = None;
    let mut attacking = None;
    // CR 616.1c: entering as a copy is applied before any other replacement
    // of the entry.
    // CR 614.17c: read before anything could replace the entry.
    if proposed == Zone::Battlefield {
        let prior = movement.prior.unwrap_or(txn);
        if prior.entry_forbidden(o.zone, &entering)? {
            return Ok(None);
        }
    }
    let given = (proposed == Zone::Battlefield)
        .then(|| entry_gift::take(txn, *object))
        .flatten();
    if let Some(given) = given {
        // CR 614.6: without its gift it goes to the graveyard instead.
        if given.paid {
            (copied, counters) = given.enter(&mut entering);
        } else {
            proposed = Zone::Graveyard { owner };
        }
    } else if proposed == Zone::Battlefield {
        let prior = movement.prior.unwrap_or(txn);
        let entered = prior.enter_as_copy(*object, &mut entering, None);
        match txn.defer_replacement(entered)? {
            battlefield_entry::EntryCopy::Entered(additions) => copied = additions,
            // CR 303.4g: from the stack it goes to its owner's graveyard;
            // from any other zone it stays where it is.
            battlefield_entry::EntryCopy::Hostless if o.zone == Zone::Stack => {
                proposed = Zone::Graveyard { owner };
            }
            battlefield_entry::EntryCopy::Hostless | battlefield_entry::EntryCopy::Forbidden => {
                return Ok(None);
            }
        }
    }
    // CR 614.12: what a card would be on the battlefield, should an effect
    // put it there instead of discarding it.
    let instead = (movement.discard)
        .then(|| draft(txn, Zone::Battlefield))
        .transpose()?;
    let entrant = match &instead {
        None => (proposed == Zone::Battlefield).then_some(&entering),
        instead => instead.as_ref(),
    };
    let prior = movement.prior.unwrap_or(txn);
    let redirect = match movement.settled {
        Some(redirect) if redirect.proposed_destination == proposed => Some(redirect.clone()),
        Some(_) => return Err("completion destination changed after settlement".into()),
        None => {
            let settlement =
                super::replacement::settle_move(prior, *object, proposed, movement, entrant);
            txn.defer_replacement(settlement)?
        }
    };
    let settled = redirect.as_ref().map_or(proposed, |r| r.destination);
    if settled != destination {
        entering = draft(txn, settled)?;
        copied = None;
    }
    let destination = settled;
    // CR 614.6: read before anything of the move is written.
    let settled = movement.prior.unwrap_or(txn);
    let bodies = replacement::body::move_bodies(settled, *object, redirect.as_ref())?;
    let revealed = replacement::body::reveals(settled, redirect.as_ref())?;
    let given = replacement::body::entry_counters(settled, redirect.as_ref())?;
    let modifiers = battlefield_entry::EntryModifiers {
        given: counters,
        ..modifiers
    };
    let modifiers = match given.as_slice() {
        [] => modifiers,
        counters => battlefield_entry::EntryModifiers {
            counters,
            ..modifiers
        },
    };
    let destination = &destination;
    let successor = entering.id;
    let face_down_entry = entering.face_down.is_some();
    if intent.1 && (*destination != Zone::Stack || successor.face != CardFace::Front) {
        return Err("face-down cast outside the stack".into());
    }
    // CR 304.4, 307.4, 712.11b: an instant or sorcery cannot enter, unless
    // face down with permanent types (CR 708.2a).
    if *destination == Zone::Battlefield
        && !face_down_entry
        && matches!(
            txn.card_definition(object.card)?
                .face(successor.face)
                .ok_or("card has no selected face")?
                .characteristics
                .kind,
            CardKind::Instant | CardKind::Sorcery
        )
    {
        return Err("an instant or sorcery cannot enter the battlefield".into());
    }
    // CR 111.8: once a token has left the battlefield it cannot move again.
    if txn
        .state
        .rules
        .tokens
        .get(&object.card)
        .is_some_and(|t| t.is_token(&o))
        && o.zone != Zone::Battlefield
    {
        return Err("token cannot move again after leaving battlefield".into());
    }
    txn.retain_source_lki(*object, o.zone == Zone::Battlefield)?;
    if o.zone == Zone::Battlefield && o.phased_out.is_some() {
        txn.strand_indirect_members(*object);
    }
    if let Zone::Hand { owner: p }
    | Zone::Graveyard { owner: p }
    | Zone::Library { owner: p }
    | Zone::Command { owner: p } = destination
        && *p != owner
    {
        return Err("zone owner invariant".into());
    }
    if txn
        .state
        .rules
        .match_state
        .as_ref()
        .is_some_and(|m| m.setup.is_none())
        && o.zone == (Zone::Library { owner })
        && *destination == (Zone::Hand { owner })
    {
        let oracle_id = txn.state.rules.cards[&object.card].oracle_id.clone();
        txn.remember_draw(owner, oracle_id);
    }
    forget_uses(txn, *object);
    settle_arrival(
        txn,
        *object,
        &o,
        &mut entering,
        (intended_exile, redirect.as_ref()),
        movement,
        &modifiers,
    )?;
    if *destination == Zone::Battlefield {
        let timestamp = txn.allocate_timestamp(movement.prior)?;
        if entering.battlefield_entry_timestamp != Some(timestamp) {
            return Err("move proposal timestamp differs from settlement".into());
        }
        let prior = movement.prior.unwrap_or(txn);
        let replacements =
            prior.apply_entry_replacements(*object, &mut entering, &modifiers, None, copied);
        for placed in txn.defer_replacement(replacements)? {
            txn.record_quantity(placed);
        }
        // CR 508.4: what it attacks is chosen as it enters, from the settled
        // entrant.
        if let Some(attack) = modifiers.attacking {
            let prior = movement.prior.unwrap_or(txn);
            let settled = prior.settle_entry_attack(&entering, None, attack);
            attacking = txn.defer_replacement(settled)?;
        }
    }
    depart(txn, &o)?;
    land(txn, entering, redirect.is_some())?;
    if let Some(defender) = attacking {
        txn.enter_attacking(successor, defender);
    }
    if o.zone == Zone::Stack && *destination == Zone::Battlefield {
        txn.carry_spell_changes(*object, successor)?;
    }
    let resolved_card = o.zone == Zone::Stack
        && movement.completing_spell.is_some()
        && !txn.state.rules.tokens.contains_key(&object.card);
    let cast = resolved_card.then_some(object.face);
    tokens::settle_entry(txn, successor, tokens::Entry::Moved { cast })?;
    show_arrival(
        txn,
        *object,
        &o,
        o.face_down.is_some() || revealed,
        successor,
    )?;
    let moved = MoveOutcome {
        previous: *object,
        successor,
        from: o.zone,
        destination: *destination,
        redirect,
        components: vec![],
    };
    replacement::body::queue_moved(txn, bodies, &moved)?;
    Ok(Some(moved))
}

/// CR 731.3: a merged permanent leaves as one permanent; every object it was
/// becomes its own new object.
fn leave_merged(
    txn: &mut RulesTxn,
    o: &Object,
    owner: PlayerId,
    destination: Zone,
    movement: MoveContext<'_>,
    modifiers: &battlefield_entry::EntryModifiers,
) -> Result<MoveOutcome, String> {
    if o.zone != Zone::Battlefield || matches!(destination, Zone::Battlefield | Zone::Stack) {
        return Err("a merged permanent only leaves the battlefield".into());
    }
    let prior = movement.prior.unwrap_or(txn);
    let settled = super::replacement::settle_merged(prior, o, destination, movement);
    let settled = txn.defer_replacement(settled)?;
    let redirect = settled.redirect;
    let prior = movement.prior.unwrap_or(txn);
    let bodies = replacement::body::move_bodies(prior, o.id, redirect.as_ref())?;
    let revealed = replacement::body::reveals(prior, redirect.as_ref())?;
    let mut arrivals = Vec::with_capacity(settled.places.len());
    for (previous, zone) in settled.places {
        if txn.state.rules.cards[&previous.card].owner != owner {
            return Err("a merged permanent has one owner".into());
        }
        let part = Object {
            id: previous,
            ..o.clone()
        };
        let prior = movement.prior.unwrap_or(txn);
        let mut entering =
            move_draft::move_draft(prior, &part, owner, zone, (None, false), modifiers)?;
        settle_arrival(
            txn,
            previous,
            o,
            &mut entering,
            (destination == Zone::Exile, redirect.as_ref()),
            movement,
            modifiers,
        )?;
        arrivals.push((previous, entering));
    }
    txn.retain_source_lki(o.id, true)?;
    if o.phased_out.is_some() {
        txn.strand_indirect_members(o.id);
    }
    forget_uses(txn, o.id);
    depart(txn, o)?;
    let mut components = Vec::with_capacity(arrivals.len());
    let settled: Vec<_> = arrivals.iter().map(|(previous, _)| *previous).collect();
    // The last placed in a pile is its top, and under a library its bottom.
    let on_top = redirect.is_some();
    let (library, piles): (Vec<_>, Vec<_>) = arrivals
        .into_iter()
        .partition(|(_, entering)| !on_top && matches!(entering.zone, Zone::Library { .. }));
    for (previous, entering) in piles.into_iter().rev().chain(library) {
        let (successor, zone) = (entering.id, entering.zone);
        land(txn, entering, on_top)?;
        tokens::settle_entry(txn, successor, tokens::Entry::Moved { cast: None })?;
        let shown = o.hides(previous) || revealed;
        show_arrival(txn, previous, o, shown, successor)?;
        components.push(ComponentMove {
            previous,
            successor,
            destination: zone,
        });
    }
    components.sort_by_key(|part| settled.iter().position(|id| *id == part.previous));
    let host = components
        .iter()
        .find(|part| part.previous == o.id)
        .ok_or("a merged permanent without its own component")?;
    let moved = MoveOutcome {
        previous: o.id,
        successor: host.successor,
        from: o.zone,
        destination: redirect.as_ref().map_or(destination, |r| r.destination),
        redirect,
        components,
    };
    replacement::body::queue_moved(txn, bodies, &moved)?;
    Ok(moved)
}

/// CR 400.7: nothing remembers how often the object that left was used.
fn forget_uses(txn: &mut RulesTxn, object: ObjectId) {
    txn.rules_mut()
        .activation_uses
        .retain(|k| k.source != object);
}

/// What `entering`, the next object of `previous`'s card, has as it arrives
/// in a zone other than the battlefield. `o` is the row that left; `exile`
/// says whether the move was to exile before `redirect` applied.
fn settle_arrival(
    txn: &mut RulesTxn,
    previous: ObjectId,
    o: &Object,
    entering: &mut Object,
    (exile, redirect): (bool, Option<&ZoneRedirect>),
    movement: MoveContext<'_>,
    modifiers: &battlefield_entry::EntryModifiers,
) -> Result<(), String> {
    txn.rules_mut()
        .commander_returns
        .retain(|id| id.card != previous.card);
    if txn.state.rules.commanders.history(previous.card).is_some()
        && matches!(entering.zone, Zone::Graveyard { .. } | Zone::Exile)
    {
        txn.rules_mut().commander_returns.insert(entering.id);
    }
    // CR 716.3d: the permission belongs to the applied Adventure rule
    // and to this actual exile incarnation.
    if entering.zone == Zone::Exile
        && !txn.state.rules.tokens.contains_key(&previous.card)
        && redirect.is_some_and(|change| {
            change.applied.iter().any(|key| {
                matches!(
                    key,
                    ReplacementKey::Rule {
                        rule: MoveRule::Inset {
                            finish: mtg_contracts::Finish::ExileAndPlayFront,
                            ..
                        }
                    }
                )
            })
        })
    {
        entering.exile_permission = Some(ExilePermission {
            player: o.controller,
            designation: ExileDesignation::Adventure,
            action: mtg_contracts::kir::PlayAction::Play,
            after_turn: None,
        });
    }
    let mut exile_counters = BTreeMap::<mtg_contracts::kir::CounterKind, Quantity>::new();
    if exile && entering.zone == Zone::Exile {
        for (kind, count) in modifiers.counters {
            exile_counters.entry(kind.clone()).or_default().add(count);
        }
    }
    // CR 406.3: the one entry of a card exiled face down; only the players
    // its instruction allows may look at it (CR 702.75a's inspector).
    // CR 702.143a: a foretold card is face down; its owner may look at it
    // and cast it on a later turn by its designation. CR 702.62a: a
    // suspended card is exiled face up with its counters.
    let mut face_down = modifiers.exiled_face_down;
    if let Some(player) = movement.hand_exile
        && entering.zone == Zone::Exile
        && o.zone == (Zone::Hand { owner: player })
        && let Some(action) = txn.physical_definition(previous.card)?.hand_exile.clone()
    {
        match action.exiled {
            HandExiled::Foretold { .. } => {
                face_down = Some(FaceDownExile::seen_by(txn.seating(), player));
                entering.exile_permission = Some(ExilePermission {
                    player,
                    designation: ExileDesignation::Foretold,
                    action: mtg_contracts::kir::PlayAction::Cast,
                    after_turn: Some(txn.state.rules.turn.number),
                });
            }
            // CR 702.170a.
            HandExiled::Plotted {} => {
                entering.exile_permission = Some(ExilePermission {
                    player,
                    designation: ExileDesignation::Plotted,
                    action: mtg_contracts::kir::PlayAction::Cast,
                    after_turn: Some(txn.state.rules.turn.number),
                });
            }
            HandExiled::WithCounters { counter, amount } => {
                exile_counters
                    .entry(counter)
                    .or_default()
                    .add(&Quantity::from(i64::from(amount)));
            }
        }
    }
    if entering.zone == Zone::Exile {
        entering.exiled_face_down = face_down.map(|down| down.piled(txn.state.rules.next_batch_id));
    }
    // CR 400.7, 613.7d/m: only the final destination earns a time.
    // The new nonbattlefield object already has its owner's APNAP rank.
    if ability_layers::public_zone(entering.zone).is_some()
        && entering.exiled_face_down.is_none()
        && ability_layers::public_grantor(txn.physical_definition(previous.card)?, entering.zone)
    {
        let boundary = movement.member_time.or_else(|| {
            movement
                .prior
                .map(|prior| prior.state.rules.timestamps.next())
        });
        entering.keyword_timestamp = Some(timestamps::allocate_shared(txn, boundary)?);
    }
    if entering.zone == Zone::Exile && !exile_counters.is_empty() {
        let timestamp = txn.allocate_timestamp(movement.prior)?;
        let placements = battlefield_entry::place_entry_counters(
            movement.prior.unwrap_or(txn),
            previous,
            entering,
            None,
            exile_counters,
            &[],
            timestamp,
        );
        for placed in txn.defer_replacement(placements)? {
            txn.record_quantity(placed);
        }
    }
    Ok(())
}

/// The object leaves combat, its zone and every effect bound to it.
fn depart(txn: &mut RulesTxn, o: &Object) -> Result<(), String> {
    txn.remove_from_combat(o.id);
    txn.remove_object_bound_effects(o.id);
    txn.remove_graveyard_member(o.id, o.zone)?;
    for library in txn.rules_mut().libraries.values_mut() {
        library.retain(|c| *c != o.id.card);
    }
    Ok(())
}

/// Puts `entering` into its zone. In a library it is the bottom card, unless
/// a replacement effect sent it there, which says "on top".
fn land(txn: &mut RulesTxn, entering: Object, replaced: bool) -> Result<(), String> {
    let card = entering.id.card;
    if let Zone::Library { owner } = entering.zone {
        let library = txn.rules_mut().libraries.entry(owner).or_default();
        library.insert(if replaced { 0 } else { library.len() }, card);
    }
    txn.rules_mut().objects.insert(card, entering);
    Ok(())
}

/// What every player learns or keeps knowing of `successor`, whose previous
/// object was face down or was revealed on the way if `shown`.
fn show_arrival(
    txn: &mut RulesTxn,
    previous: ObjectId,
    o: &Object,
    shown: bool,
    successor: ObjectId,
) -> Result<(), String> {
    let destination = txn.current(successor)?.zone;
    let owner = txn.state.rules.cards[&previous.card].owner;
    // CR 708.9: a face-down permanent or spell leaving for any zone other
    // than the battlefield is revealed to all players as it moves. Public
    // zones show it; a hand or library keeps that public knowledge.
    if shown && txn.current(successor)?.face_down.is_none() {
        if destination != Zone::Battlefield {
            publish::table_events::push_reveal(
                txn,
                kir::Shown::All,
                owner,
                o.zone,
                &[previous],
                None,
            )?;
        }
        match destination {
            Zone::Hand { owner } => txn.remember_revealed_hand(owner, &[successor])?,
            Zone::Library { .. } if !txn.state.rules.tokens.contains_key(&previous.card) => {
                txn.remember_revealed_library_top(successor);
            }
            _ => {}
        }
    } else if matches!(destination, Zone::Library { .. })
        && !matches!(o.zone, Zone::Hand { .. } | Zone::Library { .. })
        && o.exiled_face_down.is_none()
        && !txn.state.rules.tokens.contains_key(&previous.card)
    {
        // CR 400.2: a card seen in a public zone stays known where it lands;
        // a token or copy ceases there (CR 704.5d-e) and is never remembered.
        txn.remember_revealed_library_top(successor);
    }
    Ok(())
}
